import { invoke, isTauri } from "@tauri-apps/api/core";
import type {
  GatewayConfig,
  EmbeddingConfig,
  ContextIndexStatus,
  RetrievalResult,
  ChapterContext,
  ProjectDocument,
  ProjectSummary,
  Storyboard,
  StoryboardInput,
} from "./types";

function invokeCommand<T>(command: string, args: Record<string, unknown>): Promise<T> {
  if (!isTauri()) {
    return Promise.reject(new Error("当前是网页预览，请使用 pnpm tauri dev 启动桌面版"));
  }

  return invoke<T>(command, args).catch((error: unknown) => {
    if (typeof error === "string") throw new Error(error);
    if (error instanceof Error) throw error;
    throw new Error("Rust 后端调用失败");
  });
}

export function testGateway(config: GatewayConfig) {
  return invokeCommand<{ ok: true; modelCount: number | null }>("test_gateway", { config });
}

export function loadGatewayApiKey(baseUrl: string) {
  return invokeCommand<string | null>("load_gateway_api_key", { baseUrl });
}

export function saveGatewayApiKey(baseUrl: string, apiKey: string) {
  return invokeCommand<void>("save_gateway_api_key", { baseUrl, apiKey });
}

export function listProjects() {
  return invokeCommand<ProjectSummary[]>("list_projects", {});
}

export function loadProject(projectId: string) {
  return invokeCommand<ProjectDocument | null>("load_project", { projectId });
}

export function saveProject(project: ProjectDocument) {
  return invokeCommand<ProjectSummary>("save_project", { project });
}

export function deleteProject(projectId: string) {
  return invokeCommand<void>("delete_project", { projectId });
}

export async function createStoryboard(config: GatewayConfig, input: StoryboardInput, retrievedContext = "") {
  return invokeCommand<{ storyboard: Storyboard; context: ChapterContext }>("create_storyboard", {
    config,
    input,
    retrievedContext: retrievedContext || null,
  });
}

export function testEmbeddingGateway(config: EmbeddingConfig) {
  return invokeCommand<{ ok: true; model: string; dimensions: number }>("test_embedding_gateway", { config });
}

export function loadEmbeddingApiKey(baseUrl: string) {
  return invokeCommand<string | null>("load_embedding_api_key", { baseUrl });
}

export function saveEmbeddingApiKey(baseUrl: string, apiKey: string) {
  return invokeCommand<void>("save_embedding_api_key", { baseUrl, apiKey });
}

export function getContextIndexStatus(projectId: string, config: EmbeddingConfig) {
  return invokeCommand<ContextIndexStatus>("get_context_index_status", { projectId, config });
}

export function reindexProjectContext(projectId: string, config: EmbeddingConfig, force = false) {
  return invokeCommand<ContextIndexStatus>("reindex_project_context", { projectId, config, force });
}

export function retrieveChapterContext(projectId: string, chapterId: string, config: EmbeddingConfig) {
  return invokeCommand<RetrievalResult>("retrieve_chapter_context", { projectId, chapterId, config });
}

export function cancelContextIndex() {
  return invokeCommand<void>("cancel_context_index", {});
}

export function createPanelImage(
  config: GatewayConfig,
  prompt: string,
  size: string,
  quality: string,
  referenceImages: string[] = [],
) {
  return invokeCommand<{ imageUrl: string; revisedPrompt: string }>("generate_panel_image", {
    config,
    input: { prompt, size, quality, referenceImages },
  });
}

export function resolveImageAsset(source: string) {
  if (!source.trim()) return Promise.reject(new Error("图片地址不能为空"));
  if (!isTauri()) {
    if (source.startsWith("data:") || source.startsWith("blob:")) return Promise.resolve(source);
    return fetch(source)
      .then((response) => {
        if (!response.ok) throw new Error(`图片下载失败 (${response.status})`);
        return response.blob();
      })
      .then((blob) => new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = () => reject(new Error("图片读取失败"));
        reader.readAsDataURL(blob);
      }));
  }
  return invokeCommand<string>("resolve_image_asset", { source });
}
