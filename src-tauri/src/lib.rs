use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use reqwest::{multipart, Client, Response, Url};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::HashSet;
use std::fs;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, Manager};

mod rag;

const STORYBOARD_TIMEOUT: Duration = Duration::from_secs(180);
const IMAGE_TIMEOUT: Duration = Duration::from_secs(300);
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(20);
const MAX_REFERENCE_IMAGES: usize = 8;
const MAX_REFERENCE_IMAGE_BYTES: usize = 15 * 1024 * 1024;
const CREDENTIAL_SERVICE: &str = "com.null.video-to-comic-workflow.gateway";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GatewayConfig {
    base_url: String,
    api_key: String,
    text_model: String,
    image_model: String,
}

impl GatewayConfig {
    fn validate(&self) -> Result<(), String> {
        if self.base_url.trim().is_empty() {
            return Err("请填写中转站地址".into());
        }
        if self.api_key.trim().is_empty() {
            return Err("请填写 API Key".into());
        }
        if self.text_model.trim().is_empty() {
            return Err("请填写文字模型".into());
        }
        if self.image_model.trim().is_empty() {
            return Err("请填写生图模型".into());
        }
        api_url(&self.base_url, "/models")?;
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoryboardInput {
    title: String,
    source_text: String,
    source_type: String,
    panel_count: usize,
    #[serde(default = "default_panel_count_mode")]
    panel_count_mode: String,
    art_style: String,
    aspect_ratio: String,
}

fn default_panel_count_mode() -> String {
    "fixed".into()
}

impl StoryboardInput {
    fn validate(&self) -> Result<(), String> {
        if self.source_text.trim().is_empty() {
            return Err("请输入剧情或小说内容".into());
        }
        if self.source_text.chars().count() > 120_000 {
            return Err("MVP 单次最多处理 12 万字，请先拆分章节".into());
        }
        if !matches!(self.panel_count_mode.as_str(), "fixed" | "auto") {
            return Err("不支持的分镜数量模式".into());
        }
        if self.panel_count_mode == "fixed" && !(3..=64).contains(&self.panel_count) {
            return Err("固定分镜数量需要在 3 到 64 之间".into());
        }
        if !matches!(self.source_type.as_str(), "plot" | "novel") {
            return Err("不支持的内容类型".into());
        }
        if !matches!(
            self.aspect_ratio.as_str(),
            "square" | "landscape" | "portrait"
        ) {
            return Err("不支持的画面比例".into());
        }
        Ok(())
    }

    fn automatic_panel_range(&self) -> (usize, usize) {
        if self.source_type == "plot" {
            return (6, 24);
        }
        match self.source_text.chars().count() {
            0..=1_499 => (8, 20),
            1_500..=3_999 => (16, 36),
            _ => (24, 48),
        }
    }

    fn panel_limit(&self) -> usize {
        if self.panel_count_mode == "auto" {
            self.automatic_panel_range().1
        } else {
            self.panel_count
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ImageGenerationInput {
    prompt: String,
    size: String,
    quality: String,
    #[serde(default)]
    reference_images: Vec<String>,
}

impl ImageGenerationInput {
    fn validate(&self) -> Result<(), String> {
        if self.prompt.trim().is_empty() {
            return Err("生图提示词不能为空".into());
        }
        if self.prompt.chars().count() > 24_000 {
            return Err("生图提示词过长".into());
        }
        validate_image_size(&self.size)?;
        if !matches!(self.quality.as_str(), "low" | "medium" | "high" | "auto") {
            return Err("不支持的图片质量".into());
        }
        if self.reference_images.len() > MAX_REFERENCE_IMAGES {
            return Err(format!("单次最多使用 {MAX_REFERENCE_IMAGES} 张角色参考图"));
        }
        if self
            .reference_images
            .iter()
            .any(|source| source.trim().is_empty())
        {
            return Err("角色参考图不能为空".into());
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CharacterReferenceImage {
    id: String,
    label: String,
    image_url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Character {
    id: String,
    name: String,
    description: String,
    role: String,
    locked: bool,
    reference_images: Vec<CharacterReferenceImage>,
    reference_status: String,
    reference_error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Scene {
    id: String,
    name: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    reference_images: Vec<CharacterReferenceImage>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoryboardPanel {
    id: String,
    order: usize,
    scene: String,
    #[serde(default)]
    scene_id: String,
    shot_type: String,
    visual: String,
    narration: String,
    dialogue: String,
    character_ids: Vec<String>,
    image_prompt: String,
    image_url: String,
    image_status: String,
    image_error: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Storyboard {
    title: String,
    logline: String,
    characters: Vec<Character>,
    #[serde(default)]
    scenes: Vec<Scene>,
    panels: Vec<StoryboardPanel>,
    #[serde(default)]
    comic_layout: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct NovelChapter {
    id: String,
    order: usize,
    title: String,
    source_text: String,
    summary: String,
    #[serde(default)]
    context: Option<ChapterContext>,
    storyboard: Option<Storyboard>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ContextEvent {
    summary: String,
    #[serde(default)]
    character_ids: Vec<String>,
    #[serde(default)]
    scene_ids: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct CharacterState {
    character_id: String,
    name: String,
    state: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SceneState {
    scene_id: String,
    name: String,
    state: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoryThread {
    id: String,
    text: String,
    status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChapterContext {
    summary: String,
    #[serde(default)]
    events: Vec<ContextEvent>,
    #[serde(default)]
    character_states: Vec<CharacterState>,
    #[serde(default)]
    scene_states: Vec<SceneState>,
    #[serde(default)]
    story_threads: Vec<StoryThread>,
    #[serde(default)]
    ending_panel_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct StoryboardResponse {
    storyboard: Storyboard,
    context: ChapterContext,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct GatewayTestResponse {
    ok: bool,
    model_count: Option<usize>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct ImageGenerationResponse {
    image_url: String,
    revised_prompt: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectDocument {
    id: String,
    input: StoryboardInput,
    storyboard: Option<Storyboard>,
    art_quality: String,
    current_view: String,
    #[serde(default)]
    chapters: Vec<NovelChapter>,
    #[serde(default)]
    active_chapter_id: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct ProjectSummary {
    id: String,
    title: String,
    source_type: String,
    panel_count: usize,
    character_count: usize,
    completed_count: usize,
    created_at: i64,
    updated_at: i64,
}

fn api_url(base_url: &str, path: &str) -> Result<String, String> {
    let normalized = base_url.trim().trim_end_matches('/');
    let parsed = Url::parse(normalized)
        .map_err(|_| "中转站地址必须是有效的 http:// 或 https:// URL".to_string())?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err("中转站地址必须以 http:// 或 https:// 开头".into());
    }
    Ok(format!("{normalized}{path}"))
}

fn credential_entry(base_url: &str) -> Result<keyring::Entry, String> {
    api_url(base_url, "/models")?;
    let account = base_url.trim().trim_end_matches('/');
    keyring::Entry::new(CREDENTIAL_SERVICE, account)
        .map_err(|_| "无法访问 Windows 凭据管理器".to_string())
}

fn now_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .try_into()
        .unwrap_or(i64::MAX)
}

fn initialize_database(connection: &Connection) -> Result<(), String> {
    connection
        .busy_timeout(Duration::from_secs(5))
        .map_err(|_| "无法配置项目数据库".to_string())?;
    connection
        .execute_batch(
            r#"
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;
            CREATE TABLE IF NOT EXISTS projects (
                id TEXT PRIMARY KEY NOT NULL,
                title TEXT NOT NULL,
                source_type TEXT NOT NULL,
                panel_count INTEGER NOT NULL DEFAULT 0,
                character_count INTEGER NOT NULL DEFAULT 0,
                completed_count INTEGER NOT NULL DEFAULT 0,
                data_json TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS projects_updated_at_idx
                ON projects(updated_at DESC);
            CREATE TABLE IF NOT EXISTS chapters (
                project_id TEXT NOT NULL,
                id TEXT NOT NULL,
                order_index INTEGER NOT NULL,
                title TEXT NOT NULL,
                source_text TEXT NOT NULL,
                summary TEXT NOT NULL,
                storyboard_json TEXT,
                context_json TEXT,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (project_id, id),
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS chapters_project_order_idx
                ON chapters(project_id, order_index);
            "#,
        )
        .map_err(|_| "无法初始化项目数据库".to_string())?;
    let has_context_column = connection
        .prepare("PRAGMA table_info(chapters)")
        .and_then(|mut statement| {
            let rows = statement.query_map([], |row| row.get::<_, String>(1))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
        })
        .map_err(|_| "无法检查章节数据库结构".to_string())?
        .iter()
        .any(|column| column == "context_json");
    if !has_context_column {
        connection
            .execute("ALTER TABLE chapters ADD COLUMN context_json TEXT", [])
            .map_err(|_| "无法升级章节记忆存储".to_string())?;
    }
    connection
        .execute_batch(
            r#"
            CREATE TABLE IF NOT EXISTS context_chunks (
                id TEXT PRIMARY KEY NOT NULL,
                project_id TEXT NOT NULL,
                chapter_id TEXT NOT NULL,
                chapter_order INTEGER NOT NULL,
                content_type TEXT NOT NULL,
                content_text TEXT NOT NULL,
                character_ids_json TEXT NOT NULL DEFAULT '[]',
                scene_ids_json TEXT NOT NULL DEFAULT '[]',
                source_panel_ids_json TEXT NOT NULL DEFAULT '[]',
                content_hash TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                FOREIGN KEY (project_id) REFERENCES projects(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS context_chunks_project_chapter_idx
                ON context_chunks(project_id, chapter_order, chapter_id);
            CREATE TABLE IF NOT EXISTS context_embeddings (
                chunk_id TEXT NOT NULL,
                provider TEXT NOT NULL,
                model TEXT NOT NULL,
                dimensions INTEGER NOT NULL,
                embedding_blob BLOB NOT NULL,
                updated_at INTEGER NOT NULL,
                PRIMARY KEY (chunk_id, provider, model),
                FOREIGN KEY (chunk_id) REFERENCES context_chunks(id) ON DELETE CASCADE
            );
            CREATE INDEX IF NOT EXISTS context_embeddings_model_idx
                ON context_embeddings(provider, model);
            PRAGMA user_version = 3;
            "#,
        )
        .map_err(|_| "无法初始化上下文索引".to_string())
}

fn open_project_database(app: &AppHandle) -> Result<Connection, String> {
    let directory = app
        .path()
        .app_data_dir()
        .map_err(|_| "无法获取应用数据目录".to_string())?;
    fs::create_dir_all(&directory).map_err(|_| "无法创建应用数据目录".to_string())?;
    let connection = Connection::open(directory.join("storyboard-studio.sqlite3"))
        .map_err(|_| "无法打开项目数据库".to_string())?;
    initialize_database(&connection)?;
    Ok(connection)
}

fn validate_project(project: &ProjectDocument) -> Result<(), String> {
    if project.id.is_empty()
        || project.id.len() > 128
        || !project
            .id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
    {
        return Err("项目 ID 无效".into());
    }
    if !matches!(project.art_quality.as_str(), "low" | "medium" | "high") {
        return Err("项目图片质量无效".into());
    }
    if !matches!(
        project.current_view.as_str(),
        "source" | "characters" | "storyboard" | "layout"
    ) {
        return Err("项目工作区状态无效".into());
    }
    let mut chapter_ids = HashSet::new();
    for chapter in &project.chapters {
        if chapter.id.is_empty()
            || chapter.id.len() > 128
            || !chapter.id.chars().all(|character| {
                character.is_ascii_alphanumeric() || matches!(character, '-' | '_')
            })
            || !chapter_ids.insert(chapter.id.as_str())
        {
            return Err("章节 ID 无效或重复".into());
        }
        if chapter.title.chars().count() > 200 {
            return Err("章节标题不能超过 200 字".into());
        }
        if chapter.source_text.chars().count() > 120_000 {
            return Err(format!("“{}”超过 12 万字，请先拆分章节", chapter.title));
        }
    }
    if !project.active_chapter_id.is_empty()
        && !chapter_ids.contains(project.active_chapter_id.as_str())
    {
        return Err("当前章节不存在".into());
    }
    Ok(())
}

fn project_title(project: &ProjectDocument) -> String {
    let input_title = project.input.title.trim();
    let storyboard_title = project
        .storyboard
        .as_ref()
        .map(|storyboard| storyboard.title.trim())
        .filter(|title| !title.is_empty());
    (project.input.source_type == "novel")
        .then_some(input_title)
        .filter(|title| !title.is_empty())
        .or(storyboard_title)
        .or_else(|| (!input_title.is_empty()).then_some(input_title))
        .unwrap_or("未命名项目")
        .to_string()
}

fn project_counts(project: &ProjectDocument) -> (usize, usize, usize) {
    let storyboards = if project.input.source_type == "novel" && !project.chapters.is_empty() {
        project
            .chapters
            .iter()
            .filter_map(|chapter| chapter.storyboard.as_ref())
            .collect::<Vec<_>>()
    } else {
        project.storyboard.iter().collect::<Vec<_>>()
    };
    let panel_count = storyboards
        .iter()
        .map(|storyboard| storyboard.panels.len())
        .sum();
    let completed_count = storyboards
        .iter()
        .flat_map(|storyboard| storyboard.panels.iter())
        .filter(|panel| panel.image_status == "done")
        .count();
    let character_count = storyboards
        .iter()
        .flat_map(|storyboard| storyboard.characters.iter())
        .map(|character| character.name.trim().to_lowercase())
        .filter(|name| !name.is_empty())
        .collect::<HashSet<_>>()
        .len();
    (panel_count, character_count, completed_count)
}

fn summary_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<ProjectSummary> {
    Ok(ProjectSummary {
        id: row.get(0)?,
        title: row.get(1)?,
        source_type: row.get(2)?,
        panel_count: row.get::<_, i64>(3)?.max(0) as usize,
        character_count: row.get::<_, i64>(4)?.max(0) as usize,
        completed_count: row.get::<_, i64>(5)?.max(0) as usize,
        created_at: row.get(6)?,
        updated_at: row.get(7)?,
    })
}

fn save_project_to_connection(
    connection: &Connection,
    project: &ProjectDocument,
) -> Result<ProjectSummary, String> {
    validate_project(project)?;
    let title = project_title(project);
    let (panel_count, character_count, completed_count) = project_counts(project);
    let mut project_header = project.clone();
    project_header.chapters.clear();
    if project.input.source_type == "novel" {
        project_header.storyboard = None;
    }
    let data_json =
        serde_json::to_string(&project_header).map_err(|_| "项目内容无法序列化".to_string())?;
    let now = now_millis();
    let transaction = connection
        .unchecked_transaction()
        .map_err(|_| "无法开始项目保存事务".to_string())?;
    transaction
        .execute(
            r#"
            INSERT INTO projects (
                id, title, source_type, panel_count, character_count,
                completed_count, data_json, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                source_type = excluded.source_type,
                panel_count = excluded.panel_count,
                character_count = excluded.character_count,
                completed_count = excluded.completed_count,
                data_json = excluded.data_json,
                updated_at = excluded.updated_at
            "#,
            params![
                project.id,
                title,
                project.input.source_type,
                panel_count as i64,
                character_count as i64,
                completed_count as i64,
                data_json,
                now
            ],
        )
        .map_err(|_| "项目保存失败".to_string())?;
    let existing_chapter_ids = {
        let mut statement = transaction
            .prepare("SELECT id FROM chapters WHERE project_id = ?1")
            .map_err(|_| "无法检查已有章节".to_string())?;
        let rows = statement
            .query_map(params![project.id], |row| row.get::<_, String>(0))
            .map_err(|_| "无法检查已有章节".to_string())?;
        rows.collect::<rusqlite::Result<Vec<_>>>()
            .map_err(|_| "已有章节数据损坏".to_string())?
    };
    for chapter in &project.chapters {
        let storyboard_json = chapter
            .storyboard
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| "章节分镜无法序列化".to_string())?;
        let context_json = chapter
            .context
            .as_ref()
            .map(serde_json::to_string)
            .transpose()
            .map_err(|_| "章节记忆无法序列化".to_string())?;
        transaction
            .execute(
                r#"
                INSERT INTO chapters (
                    project_id, id, order_index, title, source_text,
                    summary, storyboard_json, context_json, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
                ON CONFLICT(project_id, id) DO UPDATE SET
                    order_index = excluded.order_index,
                    title = excluded.title,
                    source_text = excluded.source_text,
                    summary = excluded.summary,
                    storyboard_json = excluded.storyboard_json,
                    context_json = excluded.context_json,
                    updated_at = excluded.updated_at
                "#,
                params![
                    project.id,
                    chapter.id,
                    chapter.order as i64,
                    chapter.title,
                    chapter.source_text,
                    chapter.summary,
                    storyboard_json,
                    context_json,
                    now
                ],
            )
            .map_err(|_| "章节保存失败".to_string())?;
    }
    let active_chapter_ids = project
        .chapters
        .iter()
        .map(|chapter| chapter.id.as_str())
        .collect::<HashSet<_>>();
    for chapter_id in existing_chapter_ids
        .iter()
        .filter(|chapter_id| !active_chapter_ids.contains(chapter_id.as_str()))
    {
        transaction
            .execute(
                "DELETE FROM context_chunks WHERE project_id = ?1 AND chapter_id = ?2",
                params![project.id, chapter_id],
            )
            .map_err(|_| "旧章节索引清理失败".to_string())?;
        transaction
            .execute(
                "DELETE FROM chapters WHERE project_id = ?1 AND id = ?2",
                params![project.id, chapter_id],
            )
            .map_err(|_| "旧章节数据清理失败".to_string())?;
    }
    transaction
        .commit()
        .map_err(|_| "项目保存事务提交失败".to_string())?;
    connection
        .query_row(
            "SELECT id, title, source_type, panel_count, character_count, completed_count, created_at, updated_at FROM projects WHERE id = ?1",
            params![project.id],
            summary_from_row,
        )
        .map_err(|_| "无法读取保存后的项目".to_string())
}

fn list_projects_from_connection(connection: &Connection) -> Result<Vec<ProjectSummary>, String> {
    let mut statement = connection
        .prepare(
            "SELECT id, title, source_type, panel_count, character_count, completed_count, created_at, updated_at FROM projects ORDER BY updated_at DESC",
        )
        .map_err(|_| "无法读取项目列表".to_string())?;
    let rows = statement
        .query_map([], summary_from_row)
        .map_err(|_| "无法读取项目列表".to_string())?;
    rows.collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "项目列表数据损坏".to_string())
}

fn load_project_from_connection(
    connection: &Connection,
    project_id: &str,
) -> Result<Option<ProjectDocument>, String> {
    let data_json = connection
        .query_row(
            "SELECT data_json FROM projects WHERE id = ?1",
            params![project_id],
            |row| row.get::<_, String>(0),
        )
        .optional()
        .map_err(|_| "项目读取失败".to_string())?;
    let Some(data_json) = data_json else {
        return Ok(None);
    };
    let mut project: ProjectDocument =
        serde_json::from_str(&data_json).map_err(|_| "项目内容已损坏".to_string())?;
    let mut statement = connection
        .prepare(
            "SELECT id, order_index, title, source_text, summary, storyboard_json, context_json FROM chapters WHERE project_id = ?1 ORDER BY order_index, rowid",
        )
        .map_err(|_| "章节列表读取失败".to_string())?;
    let rows = statement
        .query_map(params![project_id], |row| {
            let storyboard_json: Option<String> = row.get(5)?;
            let storyboard = storyboard_json
                .map(|value| serde_json::from_str::<Storyboard>(&value))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        5,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?;
            let context_json: Option<String> = row.get(6)?;
            let context = context_json
                .map(|value| serde_json::from_str::<ChapterContext>(&value))
                .transpose()
                .map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(
                        6,
                        rusqlite::types::Type::Text,
                        Box::new(error),
                    )
                })?;
            Ok(NovelChapter {
                id: row.get(0)?,
                order: row.get::<_, i64>(1)?.max(0) as usize,
                title: row.get(2)?,
                source_text: row.get(3)?,
                summary: row.get(4)?,
                context,
                storyboard,
            })
        })
        .map_err(|_| "章节列表读取失败".to_string())?;
    let stored_chapters = rows
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(|_| "章节内容已损坏".to_string())?;
    if !stored_chapters.is_empty() {
        project.chapters = stored_chapters;
    }
    Ok(Some(project))
}

fn build_client(timeout: Duration) -> Result<Client, String> {
    Client::builder()
        .timeout(timeout)
        .user_agent("Storyboard-Studio/0.1")
        .build()
        .map_err(|error| format!("无法创建网络客户端：{error}"))
}

async fn checked_response(response: Response) -> Result<Response, String> {
    if response.status().is_success() {
        return Ok(response);
    }

    let status = response.status();
    let fallback = format!("中转站请求失败 ({status})");
    let body = response.text().await.unwrap_or_default();
    let message = parse_gateway_error(&body).unwrap_or(fallback);
    Err(message)
}

fn parse_gateway_error(body: &str) -> Option<String> {
    let value: Value = serde_json::from_str(body).ok()?;
    if let Some(message) = value.get("error").and_then(Value::as_str) {
        return Some(message.to_string());
    }
    if let Some(message) = value
        .get("error")
        .and_then(|error| error.get("message"))
        .and_then(Value::as_str)
    {
        return Some(message.to_string());
    }
    value
        .get("message")
        .and_then(Value::as_str)
        .map(str::to_string)
}

async fn post_json(
    client: &Client,
    config: &GatewayConfig,
    path: &str,
    payload: &Value,
) -> Result<Response, String> {
    let response = client
        .post(api_url(&config.base_url, path)?)
        .bearer_auth(config.api_key.trim())
        .json(payload)
        .send()
        .await
        .map_err(map_request_error)?;
    checked_response(response).await
}

fn map_request_error(error: reqwest::Error) -> String {
    if error.is_timeout() {
        "中转站响应超时，请稍后重试".into()
    } else if error.is_connect() {
        "无法连接中转站，请检查地址和网络".into()
    } else {
        format!("中转站请求失败：{error}")
    }
}

fn value_string(value: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_str))
        .unwrap_or_default()
        .to_string()
}

fn value_strings(value: &Value, keys: &[&str]) -> Vec<String> {
    keys.iter()
        .find_map(|key| value.get(*key).and_then(Value::as_array))
        .map(|items| {
            items
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn extract_json_object(content: &str) -> Result<Value, String> {
    let trimmed = content.trim();
    let without_prefix = trimmed
        .strip_prefix("```json")
        .or_else(|| trimmed.strip_prefix("```JSON"))
        .or_else(|| trimmed.strip_prefix("```"))
        .unwrap_or(trimmed)
        .trim();
    let without_fence = without_prefix
        .strip_suffix("```")
        .unwrap_or(without_prefix)
        .trim();

    if let Ok(value) = serde_json::from_str(without_fence) {
        return Ok(value);
    }

    let start = without_fence
        .find('{')
        .ok_or_else(|| "文字模型没有返回有效的分镜 JSON".to_string())?;
    let end = without_fence
        .rfind('}')
        .filter(|end| *end > start)
        .ok_or_else(|| "文字模型没有返回有效的分镜 JSON".to_string())?;
    serde_json::from_str(&without_fence[start..=end])
        .map_err(|_| "文字模型没有返回有效的分镜 JSON".to_string())
}

fn extract_chat_content(body: &Value) -> Option<String> {
    let content = body
        .get("choices")?
        .as_array()?
        .first()?
        .get("message")?
        .get("content")?;

    if let Some(text) = content.as_str() {
        return Some(text.to_string());
    }

    content.as_array().map(|items| {
        items
            .iter()
            .filter_map(|item| item.get("text").and_then(Value::as_str))
            .collect::<String>()
    })
}

fn normalize_storyboard(value: &Value, input: &StoryboardInput) -> Result<Storyboard, String> {
    let raw_characters = value
        .get("characters")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let characters = raw_characters
        .iter()
        .take(8)
        .enumerate()
        .map(|(index, character)| Character {
            id: {
                let id = value_string(character, &["id"]);
                if id.is_empty() {
                    format!("character-{}", index + 1)
                } else {
                    id
                }
            },
            name: {
                let name = value_string(character, &["name"]);
                if name.is_empty() {
                    format!("角色 {}", index + 1)
                } else {
                    name
                }
            },
            description: value_string(character, &["description"]),
            role: {
                let role = value_string(character, &["role"]);
                if role.eq_ignore_ascii_case("main") || role == "主角" || index == 0 {
                    "main".into()
                } else {
                    "supporting".into()
                }
            },
            locked: false,
            reference_images: Vec::new(),
            reference_status: "idle".into(),
            reference_error: String::new(),
        })
        .collect::<Vec<_>>();

    let raw_panels = value
        .get("panels")
        .and_then(Value::as_array)
        .filter(|panels| !panels.is_empty())
        .ok_or_else(|| "文字模型没有生成有效分镜".to_string())?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();

    let mut panels = raw_panels
        .iter()
        .take(input.panel_limit())
        .enumerate()
        .map(|(index, panel)| {
            let visual = {
                let text = value_string(panel, &["visual", "description"]);
                if text.is_empty() {
                    "等待补充画面描述".to_string()
                } else {
                    text
                }
            };
            let raw_prompt = {
                let prompt = value_string(panel, &["imagePrompt", "image_prompt"]);
                if prompt.is_empty() {
                    visual.clone()
                } else {
                    prompt
                }
            };
            let requested_characters =
                value_strings(panel, &["characterIds", "character_ids", "characters"]);
            let searchable_text = format!(
                "{} {} {} {} {}",
                visual,
                value_string(panel, &["scene"]),
                value_string(panel, &["narration"]),
                value_string(panel, &["dialogue"]),
                raw_prompt
            );
            let mut character_ids = characters
                .iter()
                .filter(|character| {
                    requested_characters
                        .iter()
                        .any(|requested| requested == &character.id || requested == &character.name)
                        || (requested_characters.is_empty()
                            && searchable_text.contains(&character.name))
                })
                .map(|character| character.id.clone())
                .collect::<Vec<_>>();
            character_ids.dedup();
            let mut prompt_parts = vec![raw_prompt];
            prompt_parts.push(format!("统一画风：{}", input.art_style));
            prompt_parts.push(
                "单幅漫画分镜，无文字、无字幕、无对话框、无水印，构图清晰，人物外观严格一致。"
                    .into(),
            );

            StoryboardPanel {
                id: format!("panel-{timestamp}-{}", index + 1),
                order: index + 1,
                scene: {
                    let scene = value_string(panel, &["scene"]);
                    if scene.is_empty() {
                        format!("场景 {}", index + 1)
                    } else {
                        scene
                    }
                },
                scene_id: String::new(),
                shot_type: {
                    let shot_type = value_string(panel, &["shotType", "shot_type"]);
                    if shot_type.is_empty() {
                        "中景".into()
                    } else {
                        shot_type
                    }
                },
                visual,
                narration: value_string(panel, &["narration"]),
                dialogue: value_string(panel, &["dialogue"]),
                character_ids,
                image_prompt: prompt_parts.join("\n"),
                image_url: String::new(),
                image_status: "idle".into(),
                image_error: String::new(),
            }
        })
        .collect::<Vec<_>>();

    let mut scenes = Vec::<Scene>::new();
    for panel in &mut panels {
        let scene_id = if let Some(scene) = scenes.iter().find(|scene| scene.name == panel.scene) {
            scene.id.clone()
        } else {
            let id = format!("scene-{timestamp}-{}", scenes.len() + 1);
            scenes.push(Scene {
                id: id.clone(),
                name: panel.scene.clone(),
                description: String::new(),
                reference_images: Vec::new(),
            });
            id
        };
        panel.scene_id = scene_id;
    }

    let title = {
        let title = value_string(value, &["title"]);
        if title.is_empty() {
            if input.title.trim().is_empty() {
                "未命名项目".into()
            } else {
                input.title.clone()
            }
        } else {
            title
        }
    };

    Ok(Storyboard {
        title,
        logline: value_string(value, &["logline", "summary"]),
        characters,
        scenes,
        panels,
        comic_layout: None,
    })
}

fn normalize_chapter_context(value: &Value, storyboard: &Storyboard) -> ChapterContext {
    let raw = value
        .get("context")
        .or_else(|| value.get("chapterContext"))
        .unwrap_or(&Value::Null);
    let events = raw
        .get("events")
        .and_then(Value::as_array)
        .map(|items| {
            items.iter().filter_map(|item| {
                let summary = value_string(item, &["summary", "text"]);
                (!summary.trim().is_empty()).then(|| ContextEvent {
                    summary,
                    character_ids: value_strings(item, &["characterIds", "character_ids"]),
                    scene_ids: value_strings(item, &["sceneIds", "scene_ids"]),
                })
            }).collect()
        })
        .unwrap_or_default();
    let character_states = raw
        .get("characterStates")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| {
            let state = value_string(item, &["state", "description"]);
            (!state.trim().is_empty()).then(|| CharacterState {
                character_id: value_string(item, &["characterId", "character_id"]),
                name: value_string(item, &["name"]),
                state,
            })
        }).collect())
        .unwrap_or_default();
    let scene_states = raw
        .get("sceneStates")
        .and_then(Value::as_array)
        .map(|items| items.iter().filter_map(|item| {
            let state = value_string(item, &["state", "description"]);
            (!state.trim().is_empty()).then(|| SceneState {
                scene_id: value_string(item, &["sceneId", "scene_id"]),
                name: value_string(item, &["name"]),
                state,
            })
        }).collect())
        .unwrap_or_default();
    let story_threads = raw
        .get("storyThreads")
        .and_then(Value::as_array)
        .map(|items| items.iter().enumerate().filter_map(|(index, item)| {
            let text = value_string(item, &["text", "description"]);
            (!text.trim().is_empty()).then(|| StoryThread {
                id: {
                    let id = value_string(item, &["id"]);
                    if id.is_empty() { format!("thread-{}", index + 1) } else { id }
                },
                text,
                status: if value_string(item, &["status"]) == "resolved" { "resolved" } else { "open" }.into(),
            })
        }).collect())
        .unwrap_or_default();
    ChapterContext {
        summary: {
            let summary = value_string(raw, &["summary"]);
            if summary.is_empty() { storyboard.logline.clone() } else { summary }
        },
        events,
        character_states,
        scene_states,
        story_threads,
        ending_panel_ids: storyboard.panels.iter().rev().take(3).rev().map(|panel| panel.id.clone()).collect(),
    }
}

fn storyboard_prompt(input: &StoryboardInput, retrieved_context: Option<&str>) -> String {
    let source_name = if input.source_type == "novel" {
        "小说"
    } else {
        "剧情"
    };
    let panel_count_instruction = if input.panel_count_mode == "auto" {
        let (minimum, maximum) = input.automatic_panel_range();
        format!(
            "请根据事件密度、对白量、情绪停顿、动作连续性和转场自行决定分镜数量，最终必须在 {minimum} 到 {maximum} 格之间。完整保留关键事件，不要为了减少格数把多个动作硬塞进同一格。"
        )
    } else {
        format!("请改编成恰好 {} 个连续漫画分镜。", input.panel_count)
    };
    format!(
        r#"你是一名专业漫画分镜导演。请把用户提供的{source_name}改编为连续漫画分镜。{panel_count_instruction}

要求：
1. 先提取主要人物，给出可供生图模型重复使用的固定外观描述，包括年龄感、脸型、发型、服装和显著特征，并标记 main 或 supporting。
2. 每格只表达一个清晰动作或情绪节点，前后动作连续。
3. imagePrompt 必须是可独立使用的中文生图提示词，写清人物、动作、环境、光线、构图和机位。
4. 画风统一为“{art_style}”，画面比例为“{aspect_ratio}”。
5. 不要让图片模型生成对白框或文字，文字只放在 dialogue 和 narration。
6. 每格 characterIds 必须列出实际出场角色的 id，没有角色时为空数组。
7. 同时提取本章记忆，包括事件、角色结束状态、场景结束状态和伏笔；status 只能是 open 或 resolved。
8. 只返回 JSON，不要解释。

JSON 结构：
{{
  "title": "作品名",
  "logline": "一句话梗概",
  "characters": [
    {{ "id": "character-1", "name": "姓名", "role": "main", "description": "固定外观描述" }}
  ],
  "panels": [
    {{
      "scene": "地点 / 时间",
      "shotType": "景别和机位",
      "visual": "画面内容",
      "narration": "旁白，没有则为空",
      "dialogue": "对白，没有则为空",
      "characterIds": ["character-1"],
      "imagePrompt": "完整生图提示词"
    }}
  ],
  "context": {{
    "summary": "本章摘要",
    "events": [{{ "summary": "事件", "characterIds": ["character-1"], "sceneIds": [] }}],
    "characterStates": [{{ "characterId": "character-1", "name": "姓名", "state": "本章结束时的位置、身体、目标、已知信息和携带物" }}],
    "sceneStates": [{{ "sceneId": "", "name": "地点", "state": "本章结束时的时间、天气、光线、道具和破坏状态" }}],
    "storyThreads": [{{ "id": "thread-1", "text": "伏笔内容", "status": "open" }}]
  }}
}}

历史上下文（只用于保持连续性；与当前正文冲突时以当前正文为准）：
{retrieved_context}

项目标题：{title}
原始内容：
{source_text}"#,
        panel_count_instruction = panel_count_instruction,
        art_style = input.art_style,
        aspect_ratio = input.aspect_ratio,
        title = if input.title.trim().is_empty() {
            "由内容拟定"
        } else {
            &input.title
        },
        retrieved_context = retrieved_context.filter(|value| !value.trim().is_empty()).unwrap_or("无"),
        source_text = input.source_text,
    )
}

fn validate_image_size(size: &str) -> Result<(), String> {
    if size == "auto" {
        return Ok(());
    }
    let (width, height) = size
        .split_once('x')
        .ok_or_else(|| "图片尺寸必须是 auto 或 WIDTHxHEIGHT".to_string())?;
    let width = width
        .parse::<u32>()
        .map_err(|_| "图片宽度不是有效数字".to_string())?;
    let height = height
        .parse::<u32>()
        .map_err(|_| "图片高度不是有效数字".to_string())?;
    if width == 0 || height == 0 || width % 16 != 0 || height % 16 != 0 {
        return Err("图片宽高必须是 16 的倍数".into());
    }
    if width.max(height) > 3_840 {
        return Err("图片最长边不能超过 3840".into());
    }
    let shorter = width.min(height) as f64;
    let longer = width.max(height) as f64;
    if longer / shorter > 3.0 {
        return Err("图片宽高比不能超过 3:1".into());
    }
    let pixels = u64::from(width) * u64::from(height);
    if !(655_360..=8_294_400).contains(&pixels) {
        return Err("图片总像素必须在 655360 到 8294400 之间".into());
    }
    Ok(())
}

fn image_payload(config: &GatewayConfig, input: &ImageGenerationInput) -> Value {
    json!({
        "model": config.image_model.trim(),
        "prompt": input.prompt.trim(),
        "size": input.size,
        "quality": input.quality,
        "n": 1
    })
}

struct ReferenceAsset {
    bytes: Vec<u8>,
    mime: &'static str,
    extension: &'static str,
}

fn image_format(
    bytes: &[u8],
    declared_mime: Option<&str>,
) -> Result<(&'static str, &'static str), String> {
    let normalized = declared_mime
        .unwrap_or_default()
        .split(';')
        .next()
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    match normalized.as_str() {
        "image/png" => return Ok(("image/png", "png")),
        "image/jpeg" | "image/jpg" => return Ok(("image/jpeg", "jpg")),
        "image/webp" => return Ok(("image/webp", "webp")),
        _ => {}
    }
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Ok(("image/png", "png"))
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Ok(("image/jpeg", "jpg"))
    } else if bytes.len() >= 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        Ok(("image/webp", "webp"))
    } else {
        Err("角色参考图仅支持 PNG、JPEG 或 WebP".into())
    }
}

fn reference_asset(bytes: Vec<u8>, declared_mime: Option<&str>) -> Result<ReferenceAsset, String> {
    if bytes.is_empty() {
        return Err("角色参考图内容为空".into());
    }
    if bytes.len() > MAX_REFERENCE_IMAGE_BYTES {
        return Err("单张角色参考图不能超过 15 MB".into());
    }
    let (mime, extension) = image_format(&bytes, declared_mime)?;
    Ok(ReferenceAsset {
        bytes,
        mime,
        extension,
    })
}

fn decode_reference_data_url(source: &str) -> Result<ReferenceAsset, String> {
    if source.len() > MAX_REFERENCE_IMAGE_BYTES * 2 {
        return Err("单张角色参考图不能超过 15 MB".into());
    }
    let (metadata, encoded) = source
        .split_once(',')
        .ok_or_else(|| "角色参考图 data URL 无效".to_string())?;
    let mime = metadata
        .strip_prefix("data:")
        .and_then(|metadata| metadata.strip_suffix(";base64"))
        .ok_or_else(|| "角色参考图必须使用 base64 data URL".to_string())?;
    let bytes = BASE64_STANDARD
        .decode(encoded)
        .map_err(|_| "角色参考图 base64 无法解析".to_string())?;
    reference_asset(bytes, Some(mime))
}

async fn load_reference_image(client: &Client, source: &str) -> Result<ReferenceAsset, String> {
    if source.starts_with("data:") {
        return decode_reference_data_url(source);
    }

    let url = Url::parse(source).map_err(|_| "角色参考图 URL 无效".to_string())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err("角色参考图必须是 data URL 或 http(s) URL".into());
    }
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|_| "无法下载角色参考图".to_string())?;
    if !response.status().is_success() {
        return Err(format!("角色参考图下载失败 ({})", response.status()));
    }
    if response
        .content_length()
        .is_some_and(|length| length > MAX_REFERENCE_IMAGE_BYTES as u64)
    {
        return Err("单张角色参考图不能超过 15 MB".into());
    }
    let declared_mime = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let bytes = response
        .bytes()
        .await
        .map_err(|_| "角色参考图下载不完整".to_string())?
        .to_vec();
    reference_asset(bytes, declared_mime.as_deref())
}

fn asset_data_url(asset: ReferenceAsset) -> String {
    format!("data:{};base64,{}", asset.mime, BASE64_STANDARD.encode(asset.bytes))
}

#[tauri::command]
async fn resolve_image_asset(source: String) -> Result<String, String> {
    if source.trim().is_empty() {
        return Err("图片地址不能为空".into());
    }
    let client = build_client(IMAGE_TIMEOUT)?;
    load_reference_image(&client, source.trim())
        .await
        .map(asset_data_url)
}

async fn post_image_edit(
    client: &Client,
    config: &GatewayConfig,
    input: &ImageGenerationInput,
) -> Result<Response, String> {
    let mut form = multipart::Form::new()
        .text("model", config.image_model.trim().to_string())
        .text("prompt", input.prompt.trim().to_string())
        .text("size", input.size.clone())
        .text("quality", input.quality.clone())
        .text("n", "1");

    for (index, source) in input.reference_images.iter().enumerate() {
        let asset = load_reference_image(client, source).await?;
        let file_name = format!("character-reference-{}.{}", index + 1, asset.extension);
        let part = multipart::Part::bytes(asset.bytes)
            .file_name(file_name)
            .mime_str(asset.mime)
            .map_err(|_| "无法构建角色参考图请求".to_string())?;
        form = form.part("image[]", part);
    }

    let response = client
        .post(api_url(&config.base_url, "/images/edits")?)
        .bearer_auth(config.api_key.trim())
        .multipart(form)
        .send()
        .await
        .map_err(map_request_error)?;
    checked_response(response).await
}

fn parse_image_response(body: &Value) -> Result<ImageGenerationResponse, String> {
    let image = body
        .get("data")
        .and_then(Value::as_array)
        .and_then(|data| data.first())
        .ok_or_else(|| "中转站未返回图片数据".to_string())?;
    let image_url = if let Some(base64) = image.get("b64_json").and_then(Value::as_str) {
        format!("data:image/png;base64,{base64}")
    } else if let Some(url) = image.get("url").and_then(Value::as_str) {
        url.to_string()
    } else {
        return Err("中转站未返回图片数据".into());
    };

    Ok(ImageGenerationResponse {
        image_url,
        revised_prompt: image
            .get("revised_prompt")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
    })
}

#[tauri::command]
async fn test_gateway(config: GatewayConfig) -> Result<GatewayTestResponse, String> {
    config.validate()?;
    let client = build_client(CONNECTION_TIMEOUT)?;
    let response = client
        .get(api_url(&config.base_url, "/models")?)
        .bearer_auth(config.api_key.trim())
        .send()
        .await
        .map_err(map_request_error)?;
    let body: Value = checked_response(response)
        .await?
        .json()
        .await
        .map_err(|_| "中转站返回了无法解析的模型列表".to_string())?;
    let model_count = body.get("data").and_then(Value::as_array).map(Vec::len);
    Ok(GatewayTestResponse {
        ok: true,
        model_count,
    })
}

#[tauri::command]
fn load_gateway_api_key(base_url: String) -> Result<Option<String>, String> {
    let entry = credential_entry(&base_url)?;
    match entry.get_password() {
        Ok(api_key) => Ok(Some(api_key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法从 Windows 凭据管理器读取 API Key".into()),
    }
}

#[tauri::command]
fn save_gateway_api_key(base_url: String, api_key: String) -> Result<(), String> {
    if api_key.trim().is_empty() {
        return Err("API Key 不能为空".into());
    }
    credential_entry(&base_url)?
        .set_password(api_key.trim())
        .map_err(|_| "无法将 API Key 保存到 Windows 凭据管理器".to_string())
}

#[tauri::command]
async fn list_projects(app: AppHandle) -> Result<Vec<ProjectSummary>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        list_projects_from_connection(&connection)
    })
    .await
    .map_err(|_| "项目列表任务失败".to_string())?
}

#[tauri::command]
async fn load_project(
    app: AppHandle,
    project_id: String,
) -> Result<Option<ProjectDocument>, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        load_project_from_connection(&connection, &project_id)
    })
    .await
    .map_err(|_| "项目读取任务失败".to_string())?
}

#[tauri::command]
async fn save_project(app: AppHandle, project: ProjectDocument) -> Result<ProjectSummary, String> {
    tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        save_project_to_connection(&connection, &project)
    })
    .await
    .map_err(|_| "项目保存任务失败".to_string())?
}

#[tauri::command]
async fn delete_project(app: AppHandle, project_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        connection
            .execute("DELETE FROM projects WHERE id = ?1", params![project_id])
            .map_err(|_| "项目删除失败".to_string())?;
        Ok(())
    })
    .await
    .map_err(|_| "项目删除任务失败".to_string())?
}

#[tauri::command]
async fn create_storyboard(
    config: GatewayConfig,
    input: StoryboardInput,
    retrieved_context: Option<String>,
) -> Result<StoryboardResponse, String> {
    config.validate()?;
    input.validate()?;
    let client = build_client(STORYBOARD_TIMEOUT)?;
    let mut payload = json!({
        "model": config.text_model.trim(),
        "messages": [
            { "role": "system", "content": "你只输出严格、可解析的 JSON。" },
            { "role": "user", "content": storyboard_prompt(&input, retrieved_context.as_deref()) }
        ],
        "temperature": 0.6,
        "response_format": { "type": "json_object" }
    });

    let response = match post_json(&client, &config, "/chat/completions", &payload).await {
        Ok(response) => response,
        Err(message)
            if message.to_ascii_lowercase().contains("response_format")
                || message.to_ascii_lowercase().contains("response format")
                || message.to_ascii_lowercase().contains("json_object")
                || message.to_ascii_lowercase().contains("unsupported") =>
        {
            payload
                .as_object_mut()
                .expect("storyboard payload is an object")
                .remove("response_format");
            post_json(&client, &config, "/chat/completions", &payload).await?
        }
        Err(message) => return Err(message),
    };

    let body: Value = response
        .json()
        .await
        .map_err(|_| "文字模型返回了无法解析的响应".to_string())?;
    let content = extract_chat_content(&body)
        .filter(|content| !content.trim().is_empty())
        .ok_or_else(|| "文字模型返回为空".to_string())?;
    let storyboard_value = extract_json_object(&content)?;
    let storyboard = normalize_storyboard(&storyboard_value, &input)?;
    Ok(StoryboardResponse {
        context: normalize_chapter_context(&storyboard_value, &storyboard),
        storyboard,
    })
}

#[tauri::command]
async fn generate_panel_image(
    config: GatewayConfig,
    input: ImageGenerationInput,
) -> Result<ImageGenerationResponse, String> {
    config.validate()?;
    input.validate()?;
    let client = build_client(IMAGE_TIMEOUT)?;
    let response = if input.reference_images.is_empty() {
        post_json(
            &client,
            &config,
            "/images/generations",
            &image_payload(&config, &input),
        )
        .await?
    } else {
        post_image_edit(&client, &config, &input).await?
    };
    let body: Value = response
        .json()
        .await
        .map_err(|_| "中转站返回了无法解析的图片响应".to_string())?;
    let mut result = parse_image_response(&body)?;
    if result.image_url.starts_with("http://") || result.image_url.starts_with("https://") {
        let asset = load_reference_image(&client, &result.image_url).await?;
        result.image_url = asset_data_url(asset);
    }
    Ok(result)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .manage(rag::RagTaskState::default())
        .invoke_handler(tauri::generate_handler![
            load_gateway_api_key,
            save_gateway_api_key,
            list_projects,
            load_project,
            save_project,
            delete_project,
            test_gateway,
            rag::test_embedding_gateway,
            rag::load_embedding_api_key,
            rag::save_embedding_api_key,
            rag::get_context_index_status,
            rag::reindex_project_context,
            rag::retrieve_chapter_context,
            rag::cancel_context_index,
            create_storyboard,
            generate_panel_image,
            resolve_image_asset
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::{TcpListener, TcpStream};
    use std::sync::mpsc::{self, Receiver};
    use std::thread;
    use std::time::Instant;

    #[derive(Debug)]
    struct MockRequest {
        method: String,
        path: String,
        headers: String,
        body: String,
    }

    fn gateway_config() -> GatewayConfig {
        GatewayConfig {
            base_url: "https://gateway.example/v1".into(),
            api_key: "test-key".into(),
            text_model: "test-text".into(),
            image_model: "gpt-image-2".into(),
        }
    }

    fn storyboard_input() -> StoryboardInput {
        StoryboardInput {
            title: "雨夜来客".into(),
            source_text: "一段测试剧情".into(),
            source_type: "plot".into(),
            panel_count: 3,
            panel_count_mode: "fixed".into(),
            art_style: "电影感国漫".into(),
            aspect_ratio: "landscape".into(),
        }
    }

    #[test]
    fn automatic_panel_count_scales_with_chapter_length() {
        let mut input = storyboard_input();
        input.source_type = "novel".into();
        input.panel_count_mode = "auto".into();
        input.source_text = "长篇正文。".repeat(1_500);

        assert_eq!(input.automatic_panel_range(), (24, 48));
        assert_eq!(input.panel_limit(), 48);
        let prompt = storyboard_prompt(&input, None);
        assert!(prompt.contains("最终必须在 24 到 48 格之间"));
    }

    #[test]
    fn fixed_panel_count_remains_exact() {
        let mut input = storyboard_input();
        input.panel_count = 37;

        assert_eq!(input.panel_limit(), 37);
        assert!(storyboard_prompt(&input, None).contains("恰好 37 个连续漫画分镜"));
    }

    fn read_mock_request(stream: &mut TcpStream) -> Result<MockRequest, String> {
        stream
            .set_read_timeout(Some(Duration::from_secs(2)))
            .map_err(|error| error.to_string())?;
        let mut bytes = Vec::new();
        let mut chunk = [0_u8; 4096];
        let (header_end, content_length) = loop {
            let read = stream.read(&mut chunk).map_err(|error| error.to_string())?;
            if read == 0 {
                return Err("连接在请求读取完成前关闭".into());
            }
            bytes.extend_from_slice(&chunk[..read]);
            if let Some(header_end) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
                let headers = String::from_utf8_lossy(&bytes[..header_end]);
                let content_length = headers
                    .lines()
                    .find_map(|line| {
                        let (name, value) = line.split_once(':')?;
                        name.eq_ignore_ascii_case("content-length")
                            .then(|| value.trim().parse::<usize>().ok())
                            .flatten()
                    })
                    .unwrap_or(0);
                break (header_end, content_length);
            }
        };

        let body_start = header_end + 4;
        while bytes.len() < body_start + content_length {
            let read = stream.read(&mut chunk).map_err(|error| error.to_string())?;
            if read == 0 {
                return Err("连接在请求体读取完成前关闭".into());
            }
            bytes.extend_from_slice(&chunk[..read]);
        }

        let header_text = String::from_utf8_lossy(&bytes[..header_end]).to_string();
        let request_line = header_text
            .lines()
            .next()
            .ok_or_else(|| "缺少 HTTP 请求行".to_string())?;
        let mut request_parts = request_line.split_whitespace();
        let method = request_parts.next().unwrap_or_default().to_string();
        let path = request_parts.next().unwrap_or_default().to_string();
        let body =
            String::from_utf8_lossy(&bytes[body_start..body_start + content_length]).to_string();

        Ok(MockRequest {
            method,
            path,
            headers: header_text,
            body,
        })
    }

    fn mock_response(path: &str) -> String {
        match path {
            "/v1/models" => json!({
                "data": [{ "id": "test-text" }, { "id": "gpt-image-2" }]
            })
            .to_string(),
            "/v1/chat/completions" => {
                let storyboard = json!({
                    "title": "本地测试",
                    "logline": "验证 Rust 中转调用链",
                    "characters": [{
                        "id": "character-1",
                        "name": "林夏",
                        "description": "黑色短发，灰色风衣"
                    }],
                    "panels": [
                        { "scene": "门厅", "shotType": "远景", "visual": "林夏进门", "imagePrompt": "雨夜门厅" },
                        { "scene": "走廊", "shotType": "特写", "visual": "拾起照片", "imagePrompt": "照片特写" },
                        { "scene": "窗边", "shotType": "中景", "visual": "陌生人出现", "imagePrompt": "窗边人影" }
                    ]
                });
                json!({ "choices": [{ "message": { "content": storyboard.to_string() } }] })
                    .to_string()
            }
            "/v1/images/generations" | "/v1/images/edits" => {
                json!({ "data": [{ "b64_json": "aW1hZ2U=", "revised_prompt": "refined" }] })
                    .to_string()
            }
            _ => json!({ "error": { "message": "not found" } }).to_string(),
        }
    }

    fn spawn_mock_gateway() -> (String, Receiver<MockRequest>, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock gateway");
        listener
            .set_nonblocking(true)
            .expect("configure mock gateway");
        let address = listener.local_addr().expect("read mock gateway address");
        let (sender, receiver) = mpsc::channel();
        let handle = thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(10);
            let mut handled = 0;
            while handled < 4 && Instant::now() < deadline {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let Ok(request) = read_mock_request(&mut stream) else {
                            continue;
                        };
                        let status = if matches!(
                            request.path.as_str(),
                            "/v1/models"
                                | "/v1/chat/completions"
                                | "/v1/images/generations"
                                | "/v1/images/edits"
                        ) {
                            "200 OK"
                        } else {
                            "404 Not Found"
                        };
                        let body = mock_response(&request.path);
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len()
                        );
                        stream
                            .write_all(response.as_bytes())
                            .expect("write mock response");
                        sender.send(request).expect("capture mock request");
                        handled += 1;
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("mock gateway accept failed: {error}"),
                }
            }
            assert_eq!(handled, 4, "mock gateway did not receive every request");
        });
        (format!("http://{address}/v1"), receiver, handle)
    }

    #[test]
    fn builds_gateway_urls_without_dropping_v1() {
        assert_eq!(
            api_url("https://gateway.example/v1/", "/images/generations").unwrap(),
            "https://gateway.example/v1/images/generations"
        );
        assert!(api_url("file:///tmp/gateway", "/models").is_err());
    }

    #[test]
    fn validates_gpt_image_sizes() {
        assert!(validate_image_size("auto").is_ok());
        assert!(validate_image_size("1536x1024").is_ok());
        assert!(validate_image_size("1024x1536").is_ok());
        assert!(validate_image_size("1000x1000").is_err());
        assert!(validate_image_size("4096x1024").is_err());
    }

    #[test]
    fn parses_fenced_storyboard_json() {
        let value =
            extract_json_object("```json\n{\"title\":\"测试\",\"panels\":[{}]}\n```").unwrap();
        assert_eq!(value["title"], "测试");
    }

    #[test]
    fn normalizes_storyboard_and_links_characters() {
        let value = json!({
            "title": "测试作品",
            "characters": [{
                "id": "hero",
                "name": "林夏",
                "description": "黑色短发，灰色风衣"
            }],
            "panels": [{
                "scene": "公寓 / 深夜",
                "shotType": "特写",
                "visual": "林夏捡起照片",
                "imagePrompt": "雨夜中的手部特写"
            }]
        });
        let storyboard = normalize_storyboard(&value, &storyboard_input()).unwrap();
        assert_eq!(storyboard.panels.len(), 1);
        assert_eq!(storyboard.panels[0].character_ids, vec!["hero"]);
        assert!(!storyboard.panels[0].image_prompt.contains("人物设定"));
        assert_eq!(storyboard.panels[0].image_status, "idle");
    }

    #[test]
    fn image_payload_omits_response_format() {
        let input = ImageGenerationInput {
            prompt: "测试画面".into(),
            size: "1024x1024".into(),
            quality: "medium".into(),
            reference_images: Vec::new(),
        };
        let payload = image_payload(&gateway_config(), &input);
        assert_eq!(payload["model"], "gpt-image-2");
        assert!(payload.get("response_format").is_none());
    }

    #[test]
    fn parses_image_url_and_base64_responses() {
        let url_result = parse_image_response(&json!({
            "data": [{ "url": "https://cdn.example/panel.png", "revised_prompt": "refined" }]
        }))
        .unwrap();
        assert_eq!(url_result.image_url, "https://cdn.example/panel.png");
        assert_eq!(url_result.revised_prompt, "refined");

        let base64_result = parse_image_response(&json!({
            "data": [{ "b64_json": "aW1hZ2U=" }]
        }))
        .unwrap();
        assert_eq!(base64_result.image_url, "data:image/png;base64,aW1hZ2U=");
    }

    #[test]
    fn legacy_storyboard_without_comic_layout_still_deserializes() {
        let storyboard = normalize_storyboard(
            &json!({
                "title": "旧项目",
                "characters": [],
                "panels": [{ "visual": "旧分镜", "imagePrompt": "旧画面" }]
            }),
            &storyboard_input(),
        )
        .unwrap();
        let mut value = serde_json::to_value(storyboard).unwrap();
        value.as_object_mut().unwrap().remove("comicLayout");
        value.as_object_mut().unwrap().remove("scenes");
        value["panels"][0].as_object_mut().unwrap().remove("sceneId");
        let restored: Storyboard = serde_json::from_value(value).unwrap();
        assert!(restored.comic_layout.is_none());
        assert!(restored.scenes.is_empty());
        assert!(restored.panels[0].scene_id.is_empty());
        assert_eq!(restored.panels.len(), 1);
    }

    #[test]
    fn upgrades_v2_database_with_context_storage() {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(r#"
            PRAGMA user_version = 2;
            CREATE TABLE projects (
                id TEXT PRIMARY KEY NOT NULL, title TEXT NOT NULL, source_type TEXT NOT NULL,
                panel_count INTEGER NOT NULL DEFAULT 0, character_count INTEGER NOT NULL DEFAULT 0,
                completed_count INTEGER NOT NULL DEFAULT 0, data_json TEXT NOT NULL,
                created_at INTEGER NOT NULL, updated_at INTEGER NOT NULL
            );
            CREATE TABLE chapters (
                project_id TEXT NOT NULL, id TEXT NOT NULL, order_index INTEGER NOT NULL,
                title TEXT NOT NULL, source_text TEXT NOT NULL, summary TEXT NOT NULL,
                storyboard_json TEXT, updated_at INTEGER NOT NULL,
                PRIMARY KEY (project_id, id)
            );
        "#).unwrap();
        initialize_database(&connection).unwrap();
        let columns = connection
            .prepare("PRAGMA table_info(chapters)")
            .unwrap()
            .query_map([], |row| row.get::<_, String>(1))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert!(columns.iter().any(|column| column == "context_json"));
        assert_eq!(connection.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0)).unwrap(), 3);
        assert_eq!(connection.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'context_embeddings'", [], |row| row.get::<_, i64>(0)).unwrap(), 1);
    }

    #[test]
    fn resolves_data_url_assets_without_network() {
        let resolved = tauri::async_runtime::block_on(resolve_image_asset(
            "data:image/png;base64,iVBORw0KGgo=".into(),
        ))
        .unwrap();
        assert!(resolved.starts_with("data:image/png;base64,"));
    }

    #[test]
    fn extracts_nested_gateway_error() {
        assert_eq!(
            parse_gateway_error(r#"{"error":{"message":"模型不存在"}}"#).as_deref(),
            Some("模型不存在")
        );
    }

    #[test]
    fn sqlite_project_store_preserves_storyboard_and_reference_images() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_database(&connection).unwrap();
        let mut storyboard = normalize_storyboard(
            &json!({
                "title": "雨夜项目",
                "characters": [{ "id": "hero", "name": "林夏", "description": "黑色短发" }],
                "panels": [{ "visual": "林夏走进公寓", "imagePrompt": "雨夜公寓" }]
            }),
            &storyboard_input(),
        )
        .unwrap();
        storyboard.characters[0]
            .reference_images
            .push(CharacterReferenceImage {
                id: "reference-1".into(),
                label: "正面".into(),
                image_url: "data:image/png;base64,iVBORw0KGgo=".into(),
            });
        storyboard.scenes[0]
            .reference_images
            .push(CharacterReferenceImage {
                id: "scene-reference-1".into(),
                label: "雨夜公寓".into(),
                image_url: "data:image/png;base64,iVBORw0KGgo=".into(),
            });
        storyboard.panels[0].image_status = "done".into();
        storyboard.comic_layout = Some(json!({
            "version": 1,
            "preset": "b5",
            "dpi": 300,
            "pages": [{ "id": "page-1", "placements": [] }]
        }));
        let project = ProjectDocument {
            id: "project-test".into(),
            input: storyboard_input(),
            storyboard: Some(storyboard),
            art_quality: "medium".into(),
            current_view: "storyboard".into(),
            chapters: Vec::new(),
            active_chapter_id: String::new(),
        };

        let summary = save_project_to_connection(&connection, &project).unwrap();
        assert_eq!(summary.title, "雨夜项目");
        assert_eq!(summary.character_count, 1);
        assert_eq!(summary.completed_count, 1);
        assert_eq!(list_projects_from_connection(&connection).unwrap().len(), 1);

        let loaded = load_project_from_connection(&connection, "project-test")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.current_view, "storyboard");
        let loaded_storyboard = loaded.storyboard.unwrap();
        assert_eq!(
            loaded_storyboard.characters[0].reference_images[0].label,
            "正面"
        );
        assert_eq!(loaded_storyboard.scenes[0].reference_images[0].label, "雨夜公寓");
        assert_eq!(loaded_storyboard.panels[0].scene_id, loaded_storyboard.scenes[0].id);
        assert_eq!(loaded_storyboard.comic_layout.unwrap()["preset"], "b5");
    }

    #[test]
    fn sqlite_stores_novel_chapters_separately_and_restores_them() {
        let connection = Connection::open_in_memory().unwrap();
        initialize_database(&connection).unwrap();
        let mut input = storyboard_input();
        input.source_type = "novel".into();
        input.source_text.clear();
        let chapter_storyboard = normalize_storyboard(
            &json!({
                "title": "长夜 · 第一章",
                "characters": [{ "id": "hero", "name": "林夏", "description": "黑色短发" }],
                "panels": [{ "visual": "林夏走进公寓", "imagePrompt": "雨夜公寓" }]
            }),
            &storyboard_input(),
        )
        .unwrap();
        let project = ProjectDocument {
            id: "novel-project".into(),
            input,
            storyboard: None,
            art_quality: "medium".into(),
            current_view: "storyboard".into(),
            chapters: vec![NovelChapter {
                id: "chapter-one".into(),
                order: 1,
                title: "第一章 雨夜".into(),
                source_text: "林夏在雨夜回到公寓。".into(),
                summary: "雨夜归来。".into(),
                context: Some(ChapterContext {
                    summary: "林夏在雨夜回到公寓。".into(),
                    story_threads: vec![StoryThread { id: "thread-1".into(), text: "哥哥失踪".into(), status: "open".into() }],
                    ..ChapterContext::default()
                }),
                storyboard: Some(chapter_storyboard),
            }],
            active_chapter_id: "chapter-one".into(),
        };

        let summary = save_project_to_connection(&connection, &project).unwrap();
        assert_eq!(summary.panel_count, 1);
        assert_eq!(summary.character_count, 1);

        let stored_header: String = connection
            .query_row(
                "SELECT data_json FROM projects WHERE id = ?1",
                params![project.id],
                |row| row.get(0),
            )
            .unwrap();
        assert!(!stored_header.contains("林夏在雨夜回到公寓"));

        let loaded = load_project_from_connection(&connection, "novel-project")
            .unwrap()
            .unwrap();
        assert_eq!(loaded.active_chapter_id, "chapter-one");
        assert_eq!(loaded.chapters.len(), 1);
        assert_eq!(loaded.chapters[0].title, "第一章 雨夜");
        assert_eq!(
            loaded.chapters[0].storyboard.as_ref().unwrap().panels.len(),
            1
        );
        assert_eq!(loaded.chapters[0].context.as_ref().unwrap().story_threads[0].text, "哥哥失踪");
    }

    #[test]
    fn rust_commands_work_with_an_openai_compatible_gateway() {
        let (base_url, requests, server) = spawn_mock_gateway();
        let config = GatewayConfig {
            base_url,
            api_key: "dummy-test-key".into(),
            text_model: "test-text".into(),
            image_model: "gpt-image-2".into(),
        };

        tauri::async_runtime::block_on(async {
            let connection = test_gateway(config.clone()).await.unwrap();
            assert!(connection.ok);
            assert_eq!(connection.model_count, Some(2));

            let storyboard = create_storyboard(config.clone(), storyboard_input(), None)
                .await
                .unwrap()
                .storyboard;
            assert_eq!(storyboard.title, "本地测试");
            assert_eq!(storyboard.panels.len(), 3);

            let image = generate_panel_image(
                config.clone(),
                ImageGenerationInput {
                    prompt: storyboard.panels[0].image_prompt.clone(),
                    size: "1536x1024".into(),
                    quality: "medium".into(),
                    reference_images: Vec::new(),
                },
            )
            .await
            .unwrap();
            assert_eq!(image.image_url, "data:image/png;base64,aW1hZ2U=");

            let edited = generate_panel_image(
                config,
                ImageGenerationInput {
                    prompt: "保持角色外观，生成下一格".into(),
                    size: "1536x1024".into(),
                    quality: "high".into(),
                    reference_images: vec!["data:image/png;base64,iVBORw0KGgo=".into()],
                },
            )
            .await
            .unwrap();
            assert_eq!(edited.revised_prompt, "refined");
        });

        let captured = (0..4)
            .map(|_| requests.recv_timeout(Duration::from_secs(2)).unwrap())
            .collect::<Vec<_>>();
        server.join().unwrap();
        assert_eq!(captured[0].method, "GET");
        assert_eq!(captured[0].path, "/v1/models");
        assert_eq!(captured[1].method, "POST");
        assert_eq!(captured[1].path, "/v1/chat/completions");
        assert_eq!(captured[2].method, "POST");
        assert_eq!(captured[2].path, "/v1/images/generations");
        assert_eq!(captured[3].method, "POST");
        assert_eq!(captured[3].path, "/v1/images/edits");
        for request in &captured {
            assert!(request
                .headers
                .to_ascii_lowercase()
                .contains("authorization: bearer dummy-test-key"));
        }

        let chat_payload: Value = serde_json::from_str(&captured[1].body).unwrap();
        assert_eq!(chat_payload["model"], "test-text");
        let image_payload: Value = serde_json::from_str(&captured[2].body).unwrap();
        assert_eq!(image_payload["model"], "gpt-image-2");
        assert_eq!(image_payload["size"], "1536x1024");
        assert!(image_payload.get("response_format").is_none());
        let edit_headers = captured[3].headers.to_ascii_lowercase();
        assert!(edit_headers.contains("content-type: multipart/form-data; boundary="));
        assert!(captured[3].body.contains("name=\"image[]\""));
        assert!(captured[3].body.contains("name=\"model\""));
        assert!(captured[3].body.contains("gpt-image-2"));
        assert!(!captured[3].body.contains("response_format"));
    }
}
