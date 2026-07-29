# 分镜工坊 MVP

Tauri 2 + Vue 3 桌面应用。输入剧情梗概、短篇小说或单个章节，由 Rust 后端调用 OpenAI 兼容中转站生成结构化漫画分镜，再通过 GPT Image 逐格生成画面。

## 当前能力

- 剧情和小说两种输入模式
- 长篇小说章节库，支持 TXT/Markdown 导入、中文章号识别、重复标题去重、搜索与分页
- 章节新增、排序、光标拆分、标题自动拆分、合并和删除，每章独立保存角色与分镜
- 不限制小说总章节数；单章超过 12 万字时自动二次拆分
- 3 到 16 格分镜规划
- 自动提取人物固定外观描述
- 独立角色设定工作流，支持编辑、锁定与每角色最多 4 张参考图
- 角色多视图生成、本地多图上传和分镜出场角色绑定
- 分镜场景、机位、画面、旁白、对白和提示词编辑
- NVIDIA Embeddings 驱动的小说上下文检索、本地 SQLite 向量索引和章节记忆
- B5/A4/数字页面排版、1～6 格模板、分镜交换和画格尺寸调整
- 图片缩放与焦点裁切，对白、内心、旁白和拟声词可视化排版
- 分页 PNG ZIP、PDF 与 Webtoon 长图/自动分段导出
- 单格生成、批量 1～8 并发可调、停止继续排队和失败重试
- 横版、竖版、方形三种图片尺寸
- 兼容图片 URL 与 `b64_json` 响应
- 非图片项目草稿自动保存和完整项目 JSON 导出
- 中转站请求、错误解析和 GPT Image 参数校验全部在 Rust 中完成
- SQLite 多项目库，可新建、切换、续作和删除剧情/小说项目
- API Key 按中转站地址保存在 Windows 凭据管理器

## 启动桌面版

```powershell
pnpm install
pnpm tauri dev
```

仅预览前端界面：

```powershell
pnpm dev
```

网页预览不能调用 Rust 命令。完整功能必须通过 `pnpm tauri dev` 或安装后的桌面应用运行。

## 构建

```powershell
pnpm build
cargo test --manifest-path .\src-tauri\Cargo.toml
pnpm tauri build
```

## 中转站要求

配置的 Base URL 应包含 `/v1`，例如：

```text
https://gateway.example.com/v1
```

中转站至少需要支持：

```text
GET  /v1/models
POST /v1/chat/completions
POST /v1/images/generations
POST /v1/images/edits
```

文字模型和图片模型名称均可在应用内修改。默认值为 `gpt-5.6-terra` 和 `gpt-image-2`。

Rust 生图请求不会发送 `response_format`，同时兼容以下两种结果：

```json
{ "data": [{ "b64_json": "..." }] }
```

```json
{ "data": [{ "url": "https://..." }] }
```

没有角色参考图时使用 `/images/generations`；存在参考图时自动改用 multipart `/images/edits`，字段名为 `image[]`。单格最多携带 8 张 PNG、JPEG 或 WebP 参考图，每张不超过 15 MB。

## Rust 适配层

Rust 命令位于 `src-tauri/src/lib.rs`：

```text
test_gateway          测试 GET /models
create_storyboard     调用文字模型并规范化分镜 JSON
generate_panel_image 调用 GPT Image 并返回 URL 或 data URL
list_projects         列出 SQLite 项目
load_project          恢复完整项目
save_project          自动保存项目
delete_project        删除项目
```

接口遵循 `gpt-image-2` 技能约束：尺寸必须是 `auto` 或有效的 `WIDTHxHEIGHT`，宽高为 16 的倍数，最长边不超过 3840，宽高比不超过 3:1，总像素在 655360 到 8294400 之间，质量为 `auto/low/medium/high`。

## 密钥和项目存储

API Key 不写入 `localStorage` 或 SQLite，而是按 Base URL 保存在 Windows 凭据管理器中。应用启动时会自动恢复当前中转站对应的 Key，Rust 不会记录或输出密钥。Base URL 和模型名称保存在本地 WebView 配置中。

项目正文、角色、多张角色参考图、分镜、漫画页面、章节记忆和生成图片会自动保存到应用数据目录中的 `storyboard-studio.sqlite3`。小说章节使用独立的 `chapters` 表并在单个事务内保存，不受浏览器 `localStorage` 配额影响。启用上下文检索后，小说切片和 `f32` 向量也保存在该数据库中；Embedding API Key 与生成模型 Key 分别保存在 Windows 凭据管理器。首次升级会把原来的单个本地草稿迁移为第一个 SQLite 项目。项目可导出为版本 5 JSON，旧版项目会在后台自动补建索引。

旧项目首次进入“排版与导出”时会自动按每页 4 格建立 B5、300 DPI、右到左的默认页面，不会修改已有分镜和图片。成品导出前会检查空页面、缺失图片、重复分镜和越界文字框；远程图片在桌面版中会先由 Rust 后端转换为本地 data URL，避免 Canvas 跨域限制。

面向多用户或云端部署时，仍需要用户认证、服务端密钥加密、供应商 URL 白名单、任务数据库和对象存储。
