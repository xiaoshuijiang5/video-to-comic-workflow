use super::*;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use tauri::State;

const EMBEDDING_TIMEOUT: Duration = Duration::from_secs(30);
const EMBEDDING_BATCH_SIZE: usize = 32;
const EMBEDDING_CREDENTIAL_SERVICE: &str = "com.null.video-to-comic-workflow.embedding";
const TARGET_CHUNK_CHARS: usize = 800;
const CHUNK_OVERLAP_CHARS: usize = 120;
const MAX_QUERY_CHUNKS: usize = 8;
const MAX_RETRIEVED_ITEMS: usize = 12;
const MAX_RETRIEVED_CHARS: usize = 8_000;

#[derive(Default)]
pub(crate) struct RagTaskState {
    generation: AtomicU64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EmbeddingConfig {
    enabled: bool,
    provider: String,
    base_url: String,
    api_key: String,
    model: String,
}

impl EmbeddingConfig {
    fn validate(&self) -> Result<(), String> {
        if !self.enabled {
            return Err("上下文检索尚未启用".into());
        }
        if !matches!(self.provider.as_str(), "nvidia" | "custom") {
            return Err("不支持的向量服务类型".into());
        }
        if self.base_url.trim().is_empty() || self.api_key.trim().is_empty() {
            return Err("请填写向量服务地址和 API Key".into());
        }
        if self.model.trim().is_empty() {
            return Err("请填写向量模型".into());
        }
        api_url(&self.base_url, "/embeddings")?;
        Ok(())
    }
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct EmbeddingTestResponse {
    ok: bool,
    model: String,
    dimensions: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RetrievedContextItem {
    id: String,
    chapter_id: String,
    chapter_order: usize,
    chapter_title: String,
    content_type: String,
    text: String,
    score: f32,
    character_ids: Vec<String>,
    scene_ids: Vec<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RetrievalResult {
    items: Vec<RetrievedContextItem>,
    fallback: bool,
    message: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ChapterIndexStatus {
    chapter_id: String,
    status: String,
    indexed_chunks: usize,
    total_chunks: usize,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct ContextIndexStatus {
    status: String,
    indexed_chunks: usize,
    total_chunks: usize,
    dimensions: Option<usize>,
    message: String,
    chapters: Vec<ChapterIndexStatus>,
}

#[derive(Debug, Clone)]
struct ContextChunk {
    id: String,
    project_id: String,
    chapter_id: String,
    chapter_order: usize,
    content_type: String,
    text: String,
    character_ids: Vec<String>,
    scene_ids: Vec<String>,
    source_panel_ids: Vec<String>,
    content_hash: String,
}

fn embedding_credential_entry(base_url: &str) -> Result<keyring::Entry, String> {
    api_url(base_url, "/embeddings")?;
    let account = base_url.trim().trim_end_matches('/');
    keyring::Entry::new(EMBEDDING_CREDENTIAL_SERVICE, account)
        .map_err(|_| "无法访问 Windows 凭据管理器".to_string())
}

fn hash_text(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(part.as_bytes());
        hasher.update([0]);
    }
    format!("{:x}", hasher.finalize())
}

fn tail_chars(value: &str, count: usize) -> String {
    let chars = value.chars().collect::<Vec<_>>();
    chars[chars.len().saturating_sub(count)..].iter().collect()
}

fn split_text(source: &str) -> Vec<String> {
    let normalized = source.replace("\r\n", "\n").trim().to_string();
    if normalized.is_empty() {
        return Vec::new();
    }
    let paragraphs = normalized
        .split("\n\n")
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    let mut chunks = Vec::new();
    let mut current = String::new();
    for paragraph in paragraphs {
        let paragraph_len = paragraph.chars().count();
        if paragraph_len > TARGET_CHUNK_CHARS {
            if !current.is_empty() {
                chunks.push(current.clone());
                current.clear();
            }
            let chars = paragraph.chars().collect::<Vec<_>>();
            let step = TARGET_CHUNK_CHARS - CHUNK_OVERLAP_CHARS;
            let mut offset = 0;
            while offset < chars.len() {
                let end = (offset + TARGET_CHUNK_CHARS).min(chars.len());
                chunks.push(chars[offset..end].iter().collect());
                if end == chars.len() {
                    break;
                }
                offset += step;
            }
            continue;
        }
        let projected =
            current.chars().count() + paragraph_len + usize::from(!current.is_empty()) * 2;
        if !current.is_empty() && projected > TARGET_CHUNK_CHARS {
            chunks.push(current.clone());
            current = tail_chars(&current, CHUNK_OVERLAP_CHARS);
        }
        if !current.is_empty() {
            current.push_str("\n\n");
        }
        current.push_str(paragraph);
    }
    if !current.trim().is_empty() {
        chunks.push(current);
    }
    chunks
}

fn push_chunk(
    chunks: &mut Vec<ContextChunk>,
    project_id: &str,
    chapter: &NovelChapter,
    content_type: &str,
    text: String,
    character_ids: Vec<String>,
    scene_ids: Vec<String>,
    source_panel_ids: Vec<String>,
) {
    let text = text.trim().to_string();
    if text.is_empty() {
        return;
    }
    let index = chunks
        .iter()
        .filter(|chunk| chunk.chapter_id == chapter.id && chunk.content_type == content_type)
        .count();
    let id = format!("{}:{}:{}", chapter.id, content_type, index);
    let content_hash = hash_text(&[
        &text,
        content_type,
        &character_ids.join("|"),
        &scene_ids.join("|"),
        &source_panel_ids.join("|"),
    ]);
    chunks.push(ContextChunk {
        id,
        project_id: project_id.to_string(),
        chapter_id: chapter.id.clone(),
        chapter_order: chapter.order,
        content_type: content_type.to_string(),
        text,
        character_ids,
        scene_ids,
        source_panel_ids,
        content_hash,
    });
}

fn project_chunks(project: &ProjectDocument) -> Vec<ContextChunk> {
    let mut chunks = Vec::new();
    for chapter in &project.chapters {
        push_chunk(
            &mut chunks,
            &project.id,
            chapter,
            "chapter_summary",
            chapter
                .context
                .as_ref()
                .map(|context| context.summary.clone())
                .filter(|summary| !summary.trim().is_empty())
                .unwrap_or_else(|| chapter.summary.clone()),
            Vec::new(),
            Vec::new(),
            Vec::new(),
        );
        for text in split_text(&chapter.source_text) {
            push_chunk(
                &mut chunks,
                &project.id,
                chapter,
                "source",
                text,
                Vec::new(),
                Vec::new(),
                Vec::new(),
            );
        }
        if let Some(context) = &chapter.context {
            for event in &context.events {
                push_chunk(
                    &mut chunks,
                    &project.id,
                    chapter,
                    "plot_event",
                    event.summary.clone(),
                    event.character_ids.clone(),
                    event.scene_ids.clone(),
                    Vec::new(),
                );
            }
            for state in &context.character_states {
                push_chunk(
                    &mut chunks,
                    &project.id,
                    chapter,
                    "character_state",
                    format!("{}：{}", state.name, state.state),
                    vec![state.character_id.clone()],
                    Vec::new(),
                    Vec::new(),
                );
            }
            for state in &context.scene_states {
                push_chunk(
                    &mut chunks,
                    &project.id,
                    chapter,
                    "scene_state",
                    format!("{}：{}", state.name, state.state),
                    Vec::new(),
                    vec![state.scene_id.clone()],
                    Vec::new(),
                );
            }
            for thread in &context.story_threads {
                push_chunk(
                    &mut chunks,
                    &project.id,
                    chapter,
                    "story_thread",
                    format!(
                        "{}：{}",
                        if thread.status == "resolved" {
                            "已回收"
                        } else {
                            "未回收"
                        },
                        thread.text
                    ),
                    Vec::new(),
                    Vec::new(),
                    Vec::new(),
                );
            }
        }
        if let Some(storyboard) = &chapter.storyboard {
            let ending_ids = chapter
                .context
                .as_ref()
                .map(|context| {
                    context
                        .ending_panel_ids
                        .iter()
                        .cloned()
                        .collect::<HashSet<_>>()
                })
                .unwrap_or_default();
            let panels = if ending_ids.is_empty() {
                storyboard.panels.iter().rev().take(3).collect::<Vec<_>>()
            } else {
                storyboard
                    .panels
                    .iter()
                    .filter(|panel| ending_ids.contains(&panel.id))
                    .collect::<Vec<_>>()
            };
            for panel in panels.into_iter().rev() {
                push_chunk(
                    &mut chunks,
                    &project.id,
                    chapter,
                    "panel_ending",
                    [
                        panel.scene.as_str(),
                        panel.visual.as_str(),
                        panel.narration.as_str(),
                        panel.dialogue.as_str(),
                    ]
                    .into_iter()
                    .filter(|part| !part.trim().is_empty())
                    .collect::<Vec<_>>()
                    .join("；"),
                    panel.character_ids.clone(),
                    vec![panel.scene_id.clone()],
                    vec![panel.id.clone()],
                );
            }
        }
    }
    chunks
}

fn vector_to_blob(vector: &[f32]) -> Vec<u8> {
    vector
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

fn blob_to_vector(blob: &[u8]) -> Option<Vec<f32>> {
    if blob.is_empty() || blob.len() % 4 != 0 {
        return None;
    }
    Some(
        blob.chunks_exact(4)
            .map(|bytes| f32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
            .collect(),
    )
}

fn cosine(left: &[f32], right: &[f32]) -> f32 {
    if left.len() != right.len() || left.is_empty() {
        return 0.0;
    }
    let mut dot = 0.0;
    let mut left_norm = 0.0;
    let mut right_norm = 0.0;
    for (a, b) in left.iter().zip(right) {
        dot += a * b;
        left_norm += a * a;
        right_norm += b * b;
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        0.0
    } else {
        dot / (left_norm.sqrt() * right_norm.sqrt())
    }
}

fn embedding_payload(config: &EmbeddingConfig, texts: &[String], input_type: &str) -> Value {
    json!({
        "model": config.model.trim(),
        "input": texts,
        "input_type": input_type,
        "encoding_format": "float",
        "truncate": "END"
    })
}

async fn embed_texts(
    config: &EmbeddingConfig,
    texts: &[String],
    input_type: &str,
) -> Result<Vec<Vec<f32>>, String> {
    config.validate()?;
    if texts.is_empty() {
        return Ok(Vec::new());
    }
    let client = build_client(EMBEDDING_TIMEOUT)?;
    let payload = embedding_payload(config, texts, input_type);
    let url = api_url(&config.base_url, "/embeddings")?;
    let mut last_error = String::new();
    for attempt in 0..=3 {
        let response = client
            .post(&url)
            .bearer_auth(config.api_key.trim())
            .json(&payload)
            .send()
            .await
            .map_err(map_request_error)?;
        let status = response.status();
        if status.is_success() {
            let content_type = response
                .headers()
                .get(reqwest::header::CONTENT_TYPE)
                .and_then(|value| value.to_str().ok())
                .unwrap_or("未知类型")
                .to_string();
            let body_text = response
                .text()
                .await
                .map_err(|error| format!("无法读取向量响应：{error}"))?;
            let body: Value = serde_json::from_str(&body_text).map_err(|error| {
                format!(
                    "向量服务响应不是有效 JSON（HTTP {status}，{content_type}，{} 字节，解析位置第 {} 行第 {} 列）",
                    body_text.len(),
                    error.line(),
                    error.column()
                )
            })?;
            let data = body
                .get("data")
                .and_then(Value::as_array)
                .ok_or_else(|| "向量服务没有返回 data".to_string())?;
            let mut indexed = data
                .iter()
                .map(|item| {
                    let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
                    let vector = item
                        .get("embedding")
                        .and_then(Value::as_array)
                        .ok_or_else(|| "向量服务返回了无效向量".to_string())?
                        .iter()
                        .map(|value| value.as_f64().map(|number| number as f32))
                        .collect::<Option<Vec<_>>>()
                        .ok_or_else(|| "向量中包含无效数值".to_string())?;
                    if vector.is_empty() || vector.iter().any(|value| !value.is_finite()) {
                        return Err("向量中包含无效数值".to_string());
                    }
                    Ok((index, vector))
                })
                .collect::<Result<Vec<_>, String>>()?;
            indexed.sort_by_key(|(index, _)| *index);
            let vectors = indexed
                .into_iter()
                .map(|(_, vector)| vector)
                .collect::<Vec<_>>();
            if vectors.len() != texts.len() {
                return Err("向量数量与输入数量不一致".into());
            }
            let dimensions = vectors[0].len();
            if vectors.iter().any(|vector| vector.len() != dimensions) {
                return Err("向量服务返回了不一致的维度".into());
            }
            return Ok(vectors);
        }
        let body = response.text().await.unwrap_or_default();
        last_error =
            parse_gateway_error(&body).unwrap_or_else(|| format!("向量服务请求失败 ({status})"));
        if attempt == 3 || !(status.as_u16() == 429 || status.is_server_error()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(400 * 2_u64.pow(attempt))).await;
    }
    Err(last_error)
}

fn prepare_chunks(
    connection: &Connection,
    project_id: &str,
    chunks: &[ContextChunk],
    config: &EmbeddingConfig,
    force: bool,
) -> Result<Vec<ContextChunk>, String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(|_| "无法开始索引事务".to_string())?;
    if force {
        transaction
            .execute(
                "DELETE FROM context_embeddings WHERE provider = ?1 AND model = ?2 AND chunk_id IN (SELECT id FROM context_chunks WHERE project_id = ?3)",
                params![config.provider, config.model, project_id],
            )
            .map_err(|_| "无法清理旧向量".to_string())?;
    }
    let desired_ids = chunks
        .iter()
        .map(|chunk| chunk.id.as_str())
        .collect::<HashSet<_>>();
    let existing = {
        let mut statement = transaction
            .prepare("SELECT id, content_hash FROM context_chunks WHERE project_id = ?1")
            .map_err(|_| "无法读取现有索引".to_string())?;
        let rows = statement
            .query_map(params![project_id], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(|_| "无法读取现有索引".to_string())?;
        rows.collect::<rusqlite::Result<HashMap<_, _>>>()
            .map_err(|_| "现有索引数据损坏".to_string())?
    };
    for id in existing
        .keys()
        .filter(|id| !desired_ids.contains(id.as_str()))
    {
        transaction
            .execute("DELETE FROM context_chunks WHERE id = ?1", params![id])
            .map_err(|_| "无法删除过期索引".to_string())?;
    }
    let now = now_millis();
    for chunk in chunks {
        if existing
            .get(&chunk.id)
            .is_some_and(|hash| hash != &chunk.content_hash)
        {
            transaction
                .execute(
                    "DELETE FROM context_embeddings WHERE chunk_id = ?1",
                    params![chunk.id],
                )
                .map_err(|_| "无法更新变化的向量".to_string())?;
        }
        transaction
            .execute(
                r#"INSERT INTO context_chunks (
                    id, project_id, chapter_id, chapter_order, content_type,
                    content_text, character_ids_json, scene_ids_json,
                    source_panel_ids_json, content_hash, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                ON CONFLICT(id) DO UPDATE SET
                    chapter_order = excluded.chapter_order,
                    content_type = excluded.content_type,
                    content_text = excluded.content_text,
                    character_ids_json = excluded.character_ids_json,
                    scene_ids_json = excluded.scene_ids_json,
                    source_panel_ids_json = excluded.source_panel_ids_json,
                    content_hash = excluded.content_hash,
                    updated_at = excluded.updated_at"#,
                params![
                    chunk.id,
                    chunk.project_id,
                    chunk.chapter_id,
                    chunk.chapter_order as i64,
                    chunk.content_type,
                    chunk.text,
                    serde_json::to_string(&chunk.character_ids).unwrap_or_else(|_| "[]".into()),
                    serde_json::to_string(&chunk.scene_ids).unwrap_or_else(|_| "[]".into()),
                    serde_json::to_string(&chunk.source_panel_ids).unwrap_or_else(|_| "[]".into()),
                    chunk.content_hash,
                    now,
                ],
            )
            .map_err(|_| "无法保存上下文切片".to_string())?;
    }
    transaction
        .execute(
            "DELETE FROM context_embeddings WHERE chunk_id IN (SELECT id FROM context_chunks WHERE project_id = ?1) AND (provider != ?2 OR model != ?3)",
            params![project_id, config.provider, config.model],
        )
        .map_err(|_| "无法清理其他模型向量".to_string())?;
    transaction
        .commit()
        .map_err(|_| "无法提交索引事务".to_string())?;

    let mut pending = Vec::new();
    let mut statement = connection
        .prepare("SELECT COUNT(*) FROM context_embeddings WHERE chunk_id = ?1 AND provider = ?2 AND model = ?3")
        .map_err(|_| "无法检查向量状态".to_string())?;
    for chunk in chunks {
        let count: i64 = statement
            .query_row(params![chunk.id, config.provider, config.model], |row| {
                row.get(0)
            })
            .map_err(|_| "无法检查向量状态".to_string())?;
        if count == 0 {
            pending.push(chunk.clone());
        }
    }
    Ok(pending)
}

fn save_embeddings(
    connection: &Connection,
    chunks: &[ContextChunk],
    vectors: &[Vec<f32>],
    config: &EmbeddingConfig,
) -> Result<(), String> {
    let transaction = connection
        .unchecked_transaction()
        .map_err(|_| "无法开始向量保存事务".to_string())?;
    let now = now_millis();
    for (chunk, vector) in chunks.iter().zip(vectors) {
        transaction
            .execute(
                r#"INSERT INTO context_embeddings (
                    chunk_id, provider, model, dimensions, embedding_blob, updated_at
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                ON CONFLICT(chunk_id, provider, model) DO UPDATE SET
                    dimensions = excluded.dimensions,
                    embedding_blob = excluded.embedding_blob,
                    updated_at = excluded.updated_at"#,
                params![
                    chunk.id,
                    config.provider,
                    config.model,
                    vector.len() as i64,
                    vector_to_blob(vector),
                    now,
                ],
            )
            .map_err(|_| "无法保存上下文向量".to_string())?;
    }
    transaction
        .commit()
        .map_err(|_| "无法提交向量保存事务".to_string())
}

fn representative_queries(chapter: &NovelChapter) -> Vec<String> {
    let chunks = split_text(&chapter.source_text);
    if chunks.len() <= MAX_QUERY_CHUNKS {
        return chunks
            .into_iter()
            .map(|text| format!("{}\n{}", chapter.title, text))
            .collect();
    }
    let mut indexes = (0..MAX_QUERY_CHUNKS)
        .map(|slot| slot * (chunks.len() - 1) / (MAX_QUERY_CHUNKS - 1))
        .collect::<Vec<_>>();
    indexes.dedup();
    indexes
        .into_iter()
        .map(|index| format!("{}\n{}", chapter.title, chunks[index]))
        .collect()
}

fn fallback_context(
    project: &ProjectDocument,
    current: &NovelChapter,
    message: String,
) -> RetrievalResult {
    let mut items = Vec::new();
    for chapter in project
        .chapters
        .iter()
        .filter(|chapter| chapter.order < current.order)
        .rev()
        .take(3)
    {
        if !chapter.summary.trim().is_empty() {
            items.push(RetrievedContextItem {
                id: format!("fallback:{}:summary", chapter.id),
                chapter_id: chapter.id.clone(),
                chapter_order: chapter.order,
                chapter_title: chapter.title.clone(),
                content_type: "chapter_summary".into(),
                text: chapter.summary.clone(),
                score: 1.0,
                character_ids: Vec::new(),
                scene_ids: Vec::new(),
            });
        }
        if chapter.order + 1 == current.order {
            if let Some(storyboard) = &chapter.storyboard {
                for panel in storyboard.panels.iter().rev().take(3).rev() {
                    items.push(RetrievedContextItem {
                        id: format!("fallback:{}:{}", chapter.id, panel.id),
                        chapter_id: chapter.id.clone(),
                        chapter_order: chapter.order,
                        chapter_title: chapter.title.clone(),
                        content_type: "panel_ending".into(),
                        text: [
                            panel.scene.as_str(),
                            panel.visual.as_str(),
                            panel.narration.as_str(),
                            panel.dialogue.as_str(),
                        ]
                        .into_iter()
                        .filter(|part| !part.trim().is_empty())
                        .collect::<Vec<_>>()
                        .join("；"),
                        score: 1.0,
                        character_ids: panel.character_ids.clone(),
                        scene_ids: vec![panel.scene_id.clone()],
                    });
                }
            }
        }
    }
    items.truncate(MAX_RETRIEVED_ITEMS);
    RetrievalResult {
        items,
        fallback: true,
        message,
    }
}

#[derive(Clone)]
struct RankedCandidate {
    item: RetrievedContextItem,
    vector: Vec<f32>,
    base_score: f32,
}

fn rank_candidates(
    candidates: Vec<RankedCandidate>,
    current_order: usize,
) -> Vec<RetrievedContextItem> {
    let candidates = candidates
        .into_iter()
        .filter(|candidate| candidate.item.chapter_order < current_order)
        .collect::<Vec<_>>();
    let previous_order = current_order.saturating_sub(1);
    let mut forced = candidates
        .iter()
        .filter(|candidate| {
            candidate.item.chapter_order == previous_order
                && matches!(
                    candidate.item.content_type.as_str(),
                    "chapter_summary" | "panel_ending"
                )
        })
        .cloned()
        .collect::<Vec<_>>();
    forced.sort_by(|left, right| right.item.score.total_cmp(&left.item.score));
    forced.truncate(4);
    let mut selected = forced;
    let mut remaining = candidates
        .into_iter()
        .filter(|candidate| {
            !selected
                .iter()
                .any(|item| item.item.id == candidate.item.id)
        })
        .collect::<Vec<_>>();
    while selected.len() < MAX_RETRIEVED_ITEMS && !remaining.is_empty() {
        let (best_index, _) = remaining
            .iter()
            .enumerate()
            .map(|(index, candidate)| {
                let redundancy = selected
                    .iter()
                    .map(|chosen| cosine(&candidate.vector, &chosen.vector))
                    .fold(0.0_f32, f32::max);
                (index, candidate.base_score * 0.75 - redundancy * 0.25)
            })
            .max_by(|(_, left), (_, right)| left.total_cmp(right))
            .unwrap();
        selected.push(remaining.remove(best_index));
    }
    let mut used_chars = 0;
    selected
        .into_iter()
        .filter_map(|candidate| {
            let chars = candidate.item.text.chars().count();
            if used_chars + chars > MAX_RETRIEVED_CHARS {
                None
            } else {
                used_chars += chars;
                Some(candidate.item)
            }
        })
        .collect()
}

#[tauri::command]
pub(crate) async fn test_embedding_gateway(
    config: EmbeddingConfig,
) -> Result<EmbeddingTestResponse, String> {
    let vectors = embed_texts(&config, &["雨夜里，人物回到旧城区。".into()], "query").await?;
    Ok(EmbeddingTestResponse {
        ok: true,
        model: config.model,
        dimensions: vectors.first().map(Vec::len).unwrap_or_default(),
    })
}

#[tauri::command]
pub(crate) fn load_embedding_api_key(base_url: String) -> Result<Option<String>, String> {
    match embedding_credential_entry(&base_url)?.get_password() {
        Ok(api_key) => Ok(Some(api_key)),
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(_) => Err("无法从 Windows 凭据管理器读取向量 API Key".into()),
    }
}

#[tauri::command]
pub(crate) fn save_embedding_api_key(base_url: String, api_key: String) -> Result<(), String> {
    if api_key.trim().is_empty() {
        return Err("向量 API Key 不能为空".into());
    }
    embedding_credential_entry(&base_url)?
        .set_password(api_key.trim())
        .map_err(|_| "无法将向量 API Key 保存到 Windows 凭据管理器".to_string())
}

#[tauri::command]
pub(crate) fn cancel_context_index(state: State<'_, RagTaskState>) {
    state.generation.fetch_add(1, Ordering::SeqCst);
}

#[tauri::command]
pub(crate) async fn reindex_project_context(
    app: AppHandle,
    state: State<'_, RagTaskState>,
    project_id: String,
    config: EmbeddingConfig,
    force: bool,
) -> Result<ContextIndexStatus, String> {
    config.validate()?;
    let token = state.generation.load(Ordering::SeqCst);
    let project = {
        let app = app.clone();
        let id = project_id.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let connection = open_project_database(&app)?;
            load_project_from_connection(&connection, &id)?.ok_or_else(|| "项目不存在".to_string())
        })
        .await
        .map_err(|_| "索引读取任务失败".to_string())??
    };
    if project.input.source_type != "novel" {
        return Err("只有小说项目需要上下文索引".into());
    }
    let chunks = project_chunks(&project);
    let pending = {
        let app = app.clone();
        let id = project_id.clone();
        let chunks = chunks.clone();
        let config = config.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let connection = open_project_database(&app)?;
            prepare_chunks(&connection, &id, &chunks, &config, force)
        })
        .await
        .map_err(|_| "索引准备任务失败".to_string())??
    };
    for batch in pending.chunks(EMBEDDING_BATCH_SIZE) {
        if state.generation.load(Ordering::SeqCst) != token {
            return Err("索引任务已取消".into());
        }
        let texts = batch
            .iter()
            .map(|chunk| chunk.text.clone())
            .collect::<Vec<_>>();
        let vectors = embed_texts(&config, &texts, "passage").await?;
        if state.generation.load(Ordering::SeqCst) != token {
            return Err("索引任务已取消".into());
        }
        let app = app.clone();
        let batch = batch.to_vec();
        let config = config.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let connection = open_project_database(&app)?;
            save_embeddings(&connection, &batch, &vectors, &config)
        })
        .await
        .map_err(|_| "向量保存任务失败".to_string())??;
    }
    get_context_index_status(app, project_id, config).await
}

#[tauri::command]
pub(crate) async fn get_context_index_status(
    app: AppHandle,
    project_id: String,
    config: EmbeddingConfig,
) -> Result<ContextIndexStatus, String> {
    if !config.enabled {
        return Ok(ContextIndexStatus {
            status: "disabled".into(),
            indexed_chunks: 0,
            total_chunks: 0,
            dimensions: None,
            message: "上下文检索未启用".into(),
            chapters: Vec::new(),
        });
    }
    let project = {
        let app = app.clone();
        let id = project_id.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let connection = open_project_database(&app)?;
            load_project_from_connection(&connection, &id)?.ok_or_else(|| "项目不存在".to_string())
        })
        .await
        .map_err(|_| "索引状态读取失败".to_string())??
    };
    let chunks = project_chunks(&project);
    let total_chunks = chunks.len();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        let mut indexed = HashMap::<String, (String, usize)>::new();
        let mut statement = connection
            .prepare(
                r#"SELECT c.id, c.content_hash, e.dimensions
                   FROM context_chunks c
                   JOIN context_embeddings e ON e.chunk_id = c.id
                   WHERE c.project_id = ?1 AND e.provider = ?2 AND e.model = ?3"#,
            )
            .map_err(|_| "无法读取索引状态".to_string())?;
        let rows = statement
            .query_map(params![project_id, config.provider, config.model], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, i64>(2)? as usize,
                ))
            })
            .map_err(|_| "无法读取索引状态".to_string())?;
        for row in rows {
            let (id, hash, dimensions) = row.map_err(|_| "索引状态数据损坏".to_string())?;
            indexed.insert(id, (hash, dimensions));
        }
        let mut chapter_statuses = Vec::new();
        let mut indexed_total = 0;
        let mut dimensions = None;
        for chapter in &project.chapters {
            let chapter_chunks = chunks
                .iter()
                .filter(|chunk| chunk.chapter_id == chapter.id)
                .collect::<Vec<_>>();
            let indexed_chunks = chapter_chunks
                .iter()
                .filter(|chunk| {
                    indexed.get(&chunk.id).is_some_and(|(hash, dim)| {
                        dimensions = Some(*dim);
                        hash == &chunk.content_hash
                    })
                })
                .count();
            indexed_total += indexed_chunks;
            chapter_statuses.push(ChapterIndexStatus {
                chapter_id: chapter.id.clone(),
                status: if indexed_chunks == chapter_chunks.len() && !chapter_chunks.is_empty() {
                    "indexed"
                } else {
                    "pending"
                }
                .into(),
                indexed_chunks,
                total_chunks: chapter_chunks.len(),
            });
        }
        Ok::<_, String>((indexed_total, dimensions, chapter_statuses))
    })
    .await
    .map_err(|_| "索引状态任务失败".to_string())??;
    let ready = result.0 == total_chunks && total_chunks > 0;
    Ok(ContextIndexStatus {
        status: if ready { "ready" } else { "pending" }.into(),
        indexed_chunks: result.0,
        total_chunks,
        dimensions: result.1,
        message: if ready {
            "索引已就绪"
        } else {
            "存在待更新章节"
        }
        .into(),
        chapters: result.2,
    })
}

#[tauri::command]
pub(crate) async fn retrieve_chapter_context(
    app: AppHandle,
    project_id: String,
    chapter_id: String,
    config: EmbeddingConfig,
) -> Result<RetrievalResult, String> {
    let project = {
        let app = app.clone();
        let id = project_id.clone();
        tauri::async_runtime::spawn_blocking(move || {
            let connection = open_project_database(&app)?;
            load_project_from_connection(&connection, &id)?.ok_or_else(|| "项目不存在".to_string())
        })
        .await
        .map_err(|_| "检索读取任务失败".to_string())??
    };
    let current = project
        .chapters
        .iter()
        .find(|chapter| chapter.id == chapter_id)
        .cloned()
        .ok_or_else(|| "当前章节不存在".to_string())?;
    if current.order <= 1 {
        return Ok(RetrievalResult {
            items: Vec::new(),
            fallback: false,
            message: "第一章没有历史上下文".into(),
        });
    }
    if !config.enabled || config.validate().is_err() {
        return Ok(fallback_context(
            &project,
            &current,
            "向量检索未配置，已使用最近章节".into(),
        ));
    }
    let queries = representative_queries(&current);
    let query_vectors = match embed_texts(&config, &queries, "query").await {
        Ok(vectors) => vectors,
        Err(error) => {
            return Ok(fallback_context(
                &project,
                &current,
                format!("向量检索失败：{error}"),
            ))
        }
    };
    let source = current.source_text.clone();
    let current_order = current.order;
    let retrieval_project = project.clone();
    let candidates = tauri::async_runtime::spawn_blocking(move || {
        let connection = open_project_database(&app)?;
        let mut statement = connection
            .prepare(
                r#"SELECT c.id, c.chapter_id, c.chapter_order, ch.title,
                          c.content_type, c.content_text, c.character_ids_json,
                          c.scene_ids_json, e.embedding_blob
                   FROM context_chunks c
                   JOIN context_embeddings e ON e.chunk_id = c.id
                   JOIN chapters ch ON ch.project_id = c.project_id AND ch.id = c.chapter_id
                   WHERE c.project_id = ?1 AND c.chapter_order < ?2
                     AND e.provider = ?3 AND e.model = ?4"#,
            )
            .map_err(|_| "无法读取本地向量".to_string())?;
        let rows = statement
            .query_map(
                params![
                    project_id,
                    current_order as i64,
                    config.provider,
                    config.model
                ],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)? as usize,
                        row.get::<_, String>(3)?,
                        row.get::<_, String>(4)?,
                        row.get::<_, String>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, String>(7)?,
                        row.get::<_, Vec<u8>>(8)?,
                    ))
                },
            )
            .map_err(|_| "无法读取本地向量".to_string())?;
        let mut ranked = Vec::new();
        for row in rows {
            let (
                id,
                chapter_id,
                chapter_order,
                chapter_title,
                content_type,
                text,
                character_json,
                scene_json,
                blob,
            ) = row.map_err(|_| "本地向量数据损坏".to_string())?;
            let Some(vector) = blob_to_vector(&blob) else {
                continue;
            };
            let similarity = query_vectors
                .iter()
                .map(|query| cosine(query, &vector))
                .fold(-1.0_f32, f32::max);
            let character_ids =
                serde_json::from_str::<Vec<String>>(&character_json).unwrap_or_default();
            let scene_ids = serde_json::from_str::<Vec<String>>(&scene_json).unwrap_or_default();
            let exact = retrieval_project
                .chapters
                .iter()
                .filter(|chapter| chapter.order < current_order)
                .flat_map(|chapter| chapter.storyboard.iter())
                .flat_map(|storyboard| {
                    storyboard
                        .characters
                        .iter()
                        .map(|character| character.name.as_str())
                        .chain(storyboard.scenes.iter().map(|scene| scene.name.as_str()))
                })
                .any(|term| {
                    term.chars().count() >= 2 && source.contains(term) && text.contains(term)
                });
            let recency = chapter_order as f32 / current_order.saturating_sub(1).max(1) as f32;
            let thread_bonus =
                f32::from(content_type == "story_thread" && text.starts_with("未回收"));
            let score =
                similarity * 0.6 + f32::from(exact) * 0.2 + recency * 0.1 + thread_bonus * 0.1;
            ranked.push(RankedCandidate {
                item: RetrievedContextItem {
                    id,
                    chapter_id,
                    chapter_order,
                    chapter_title,
                    content_type,
                    text,
                    score,
                    character_ids,
                    scene_ids,
                },
                vector,
                base_score: score,
            });
        }
        ranked.sort_by(|left, right| right.base_score.total_cmp(&left.base_score));
        let mut seen = HashSet::new();
        ranked.retain(|candidate| seen.insert(hash_text(&[&candidate.item.text])));
        ranked.truncate(40);
        Ok::<_, String>(rank_candidates(ranked, current_order))
    })
    .await
    .map_err(|_| "本地检索任务失败".to_string())??;
    if candidates.is_empty() {
        return Ok(fallback_context(
            &project,
            &current,
            "本地索引暂无匹配，已使用最近章节".into(),
        ));
    }
    Ok(RetrievalResult {
        items: candidates,
        fallback: false,
        message: "已使用本地语义检索".into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_chunking_keeps_overlap_and_bounds() {
        let source = "段落一。".repeat(180) + "\n\n" + &"段落二。".repeat(180);
        let chunks = split_text(&source);
        assert!(chunks.len() >= 2);
        assert!(chunks
            .iter()
            .all(|chunk| chunk.chars().count() <= TARGET_CHUNK_CHARS + CHUNK_OVERLAP_CHARS));
    }

    #[test]
    fn vector_blob_round_trip_and_cosine_work() {
        let vector = vec![0.5, -0.25, 0.75];
        assert_eq!(blob_to_vector(&vector_to_blob(&vector)).unwrap(), vector);
        assert!((cosine(&vector, &vector) - 1.0).abs() < 0.0001);
        assert_eq!(cosine(&vector, &[1.0]), 0.0);
    }

    #[test]
    fn representative_queries_are_capped() {
        let chapter = NovelChapter {
            id: "chapter".into(),
            order: 2,
            title: "第二章".into(),
            source_text: "正文。".repeat(4_000),
            summary: String::new(),
            context: None,
            storyboard: None,
        };
        assert!(representative_queries(&chapter).len() <= MAX_QUERY_CHUNKS);
    }

    #[test]
    fn nvidia_payload_distinguishes_query_and_passage() {
        let config = EmbeddingConfig {
            enabled: true,
            provider: "nvidia".into(),
            base_url: "https://integrate.api.nvidia.com/v1".into(),
            api_key: "secret".into(),
            model: "nvidia/nv-embedqa-e5-v5".into(),
        };
        let texts = vec!["测试".to_string()];
        assert_eq!(
            embedding_payload(&config, &texts, "query")["input_type"],
            "query"
        );
        assert_eq!(
            embedding_payload(&config, &texts, "passage")["input_type"],
            "passage"
        );
        assert_eq!(
            embedding_payload(&config, &texts, "passage")["model"],
            config.model
        );
    }

    #[test]
    fn ranking_excludes_current_and_future_chapters() {
        let candidate = |id: &str, chapter_order: usize| RankedCandidate {
            item: RetrievedContextItem {
                id: id.into(),
                chapter_id: format!("chapter-{chapter_order}"),
                chapter_order,
                chapter_title: format!("Chapter {chapter_order}"),
                content_type: "source".into(),
                text: format!("Content {chapter_order}"),
                score: 1.0,
                character_ids: Vec::new(),
                scene_ids: Vec::new(),
            },
            vector: vec![1.0, 0.0],
            base_score: 1.0,
        };

        let ranked = rank_candidates(
            vec![
                candidate("past", 2),
                candidate("current", 3),
                candidate("future", 4),
            ],
            3,
        );

        assert_eq!(ranked.len(), 1);
        assert_eq!(ranked[0].id, "past");
    }
}
