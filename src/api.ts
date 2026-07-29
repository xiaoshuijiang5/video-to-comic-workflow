import { invoke, isTauri } from "@tauri-apps/api/core";
import type {
  GatewayConfig,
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

export async function createStoryboard(config: GatewayConfig, input: StoryboardInput) {
  const result = await invokeCommand<{ storyboard: Storyboard }>("create_storyboard", {
    config,
    input,
  });
  return result.storyboard;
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
