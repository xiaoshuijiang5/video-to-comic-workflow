<script setup lang="ts">
import { computed, nextTick, onMounted, ref, watch } from "vue";
import { isTauri } from "@tauri-apps/api/core";
import {
  AlertCircle,
  ArrowDown,
  ArrowLeft,
  ArrowUp,
  BookOpenText,
  Check,
  ChevronRight,
  CircleStop,
  Download,
  Eye,
  EyeOff,
  FileText,
  FolderOpen,
  GripVertical,
  Image as ImageIcon,
  Lock,
  LockOpen,
  LoaderCircle,
  Minus,
  PanelsTopLeft,
  Plus,
  RefreshCw,
  Search,
  Scissors,
  Settings2,
  Sparkles,
  Trash2,
  Upload,
  UserPlus,
  WandSparkles,
  X,
} from "@lucide/vue";
import ComicLayoutEditor from "./ComicLayoutEditor.vue";
import {
  cancelContextIndex,
  createPanelImage,
  createStoryboard,
  deleteProject as deleteStoredProject,
  listProjects,
  loadEmbeddingApiKey,
  loadGatewayApiKey,
  loadProject,
  saveProject,
  saveEmbeddingApiKey,
  saveGatewayApiKey,
  getContextIndexStatus,
  reindexProjectContext,
  retrieveChapterContext,
  testEmbeddingGateway,
  testGateway,
} from "./api";
import type {
  AspectRatio,
  Character,
  ChapterContext,
  ContextIndexStatus,
  EmbeddingConfig,
  GatewayConfig,
  ImageQuality,
  NovelChapter,
  ProjectDraft,
  ProjectDocument,
  ProjectSummary,
  RetrievalResult,
  Scene,
  Storyboard,
  StoryboardInput,
  StoryboardPanel,
  WorkspaceView,
} from "./types";

const DRAFT_KEY = "storyboard-studio-draft-v1";
const CONFIG_KEY = "storyboard-studio-config-v1";
const CURRENT_PROJECT_KEY = "storyboard-studio-current-project-v1";

function defaultSourceInput(): StoryboardInput {
  return {
    title: "",
    sourceText: "",
    sourceType: "plot",
    panelCount: 6,
    panelCountMode: "fixed",
    artStyle: "电影感国漫，细腻线稿，克制配色，戏剧性光影",
    aspectRatio: "landscape",
    imageSizePreset: "1k",
    imageWidth: 1024,
    imageHeight: 640,
  };
}

const sourceInput = ref<StoryboardInput>(defaultSourceInput());
const gateway = ref<GatewayConfig>({
  baseUrl: "",
  apiKey: "",
  textModel: "gpt-5.6-terra",
  imageModel: "gpt-image-2",
});
const embedding = ref<EmbeddingConfig>({
  enabled: true,
  provider: "nvidia",
  baseUrl: "https://integrate.api.nvidia.com/v1",
  apiKey: "",
  model: "nvidia/nv-embedqa-e5-v5",
});
const storyboard = ref<Storyboard | null>(null);
const selectedPanelId = ref("");
const selectedCharacterId = ref("");
const characterFileInput = ref<HTMLInputElement | null>(null);
const sceneFileInput = ref<HTMLInputElement | null>(null);
const uploadSceneId = ref("");
const selectedSceneId = ref("");
const draggedPanelId = ref("");
const draggedSceneId = ref("");
const novelFileInput = ref<HTMLInputElement | null>(null);
const chapterTextArea = ref<HTMLTextAreaElement | null>(null);
const currentView = ref<WorkspaceView>("source");
const currentProjectId = ref<string>(crypto.randomUUID());
const chapters = ref<NovelChapter[]>([]);
const activeChapterId = ref("");
const chapterQuery = ref("");
const chapterPage = ref(1);
const projectSummaries = ref<ProjectSummary[]>([]);
const projectsOpen = ref(false);
const savingProject = ref(false);
const loadingProject = ref(false);
const hydratingProject = ref(false);
const artQuality = ref<ImageQuality>("medium");
const generationConcurrency = ref(2);
const settingsOpen = ref(false);
const showApiKey = ref(false);
const testingGateway = ref(false);
const gatewayStatus = ref<"idle" | "success" | "error">("idle");
const gatewayMessage = ref("");
const showEmbeddingApiKey = ref(false);
const testingEmbedding = ref(false);
const embeddingStatus = ref<"idle" | "success" | "error">("idle");
const embeddingMessage = ref("");
const contextIndex = ref<ContextIndexStatus | null>(null);
const indexingContext = ref(false);
const retrievedContext = ref<RetrievalResult | null>(null);
const contextDrawerOpen = ref(false);
const generatingStoryboard = ref(false);
const generatingAll = ref(false);
const cancelRequested = ref(false);
const notice = ref<{ type: "success" | "error"; message: string } | null>(null);

const selectedPanel = computed(() =>
  storyboard.value?.panels.find((panel) => panel.id === selectedPanelId.value),
);
const selectedCharacter = computed(() =>
  storyboard.value?.characters.find((character) => character.id === selectedCharacterId.value),
);
const selectedScene = computed(() =>
  storyboard.value?.scenes.find((scene) => scene.id === selectedSceneId.value),
);
const activeChapter = computed(() =>
  chapters.value.find((chapter) => chapter.id === activeChapterId.value) || null,
);
const activeSourceText = computed({
  get: () =>
    sourceInput.value.sourceType === "novel"
      ? activeChapter.value?.sourceText || ""
      : sourceInput.value.sourceText,
  set: (value: string) => {
    if (sourceInput.value.sourceType === "novel") {
      if (activeChapter.value) activeChapter.value.sourceText = value;
    } else {
      sourceInput.value.sourceText = value;
    }
  },
});
const sourceLength = computed(() => activeSourceText.value.trim().length);
const automaticPanelRange = computed(() => {
  if (sourceInput.value.sourceType === "plot") return "6-24 格";
  if (sourceLength.value < 1_500) return "8-20 格";
  if (sourceLength.value < 4_000) return "16-36 格";
  return "24-48 格";
});
const novelTotalLength = computed(() =>
  chapters.value.reduce((total, chapter) => total + chapter.sourceText.trim().length, 0),
);
const filteredChapters = computed(() => {
  const query = chapterQuery.value.trim().toLocaleLowerCase();
  if (!query) return chapters.value;
  return chapters.value.filter((chapter) => chapter.title.toLocaleLowerCase().includes(query));
});
const chapterPageSize = 100;
const chapterPageCount = computed(() => Math.max(1, Math.ceil(filteredChapters.value.length / chapterPageSize)));
const visibleChapters = computed(() => {
  const start = (chapterPage.value - 1) * chapterPageSize;
  return filteredChapters.value.slice(start, start + chapterPageSize);
});
const chapterRangeStart = computed(() =>
  filteredChapters.value.length ? (chapterPage.value - 1) * chapterPageSize + 1 : 0,
);
const chapterRangeEnd = computed(() =>
  Math.min(chapterPage.value * chapterPageSize, filteredChapters.value.length),
);
const completedCount = computed(
  () => storyboard.value?.panels.filter((panel) => panel.imageStatus === "done").length || 0,
);
const generatingCount = computed(
  () => storyboard.value?.panels.filter((panel) => panel.imageStatus === "generating").length || 0,
);
const gatewayReady = computed(
  () => Boolean(gateway.value.baseUrl && gateway.value.apiKey && gateway.value.textModel && gateway.value.imageModel),
);
const embeddingReady = computed(
  () => !embedding.value.enabled || Boolean(embedding.value.baseUrl && embedding.value.apiKey && embedding.value.model),
);
const imageSize = computed(() => {
  if (sourceInput.value.imageSizePreset === "custom") {
    return `${Math.round(sourceInput.value.imageWidth || 0)}x${Math.round(sourceInput.value.imageHeight || 0)}`;
  }
  const sizes: Record<"1k" | "2k", Record<AspectRatio, string>> = {
    "1k": {
      square: "1024x1024",
      landscape: "1024x640",
      portrait: "640x1024",
    },
    "2k": {
      square: "2048x2048",
      landscape: "2048x1280",
      portrait: "1280x2048",
    },
  };
  return sizes[sourceInput.value.imageSizePreset === "2k" ? "2k" : "1k"][sourceInput.value.aspectRatio];
});
const imageSizeError = computed(() => {
  const [width, height] = imageSize.value.split("x").map(Number);
  if (!Number.isInteger(width) || !Number.isInteger(height) || width <= 0 || height <= 0) return "请输入有效的宽高";
  if (width % 16 || height % 16) return "宽高必须是 16 的倍数";
  if (Math.max(width, height) > 3_840) return "最长边不能超过 3840 px";
  if (Math.max(width, height) / Math.min(width, height) > 3) return "宽高比不能超过 3:1";
  const pixels = width * height;
  if (pixels < 655_360 || pixels > 8_294_400) return "总像素需在 655,360～8,294,400 之间";
  return "";
});

function requireImageSize() {
  if (!imageSizeError.value) return true;
  showNotice("error", imageSizeError.value);
  return false;
}

let projectSaveTimer: number | undefined;
let contextIndexTimer: number | undefined;
let contextIndexDirty = false;
let lastProjectSaveError = "";

const contextIndexFingerprint = computed(() => JSON.stringify({
  sourceType: sourceInput.value.sourceType,
  title: sourceInput.value.title,
  chapters: chapters.value.map((chapter) => ({
    id: chapter.id,
    order: chapter.order,
    title: chapter.title,
    sourceText: chapter.sourceText,
    summary: chapter.summary,
    context: chapter.context,
    storyboard: chapter.storyboard
      ? {
          logline: chapter.storyboard.logline,
          characters: chapter.storyboard.characters.map(({ id, name }) => ({ id, name })),
          scenes: chapter.storyboard.scenes.map(({ id, name, description }) => ({ id, name, description })),
          panels: chapter.storyboard.panels.map((panel) => ({
            id: panel.id,
            order: panel.order,
            scene: panel.scene,
            sceneId: panel.sceneId,
            visual: panel.visual,
            narration: panel.narration,
            dialogue: panel.dialogue,
            characterIds: panel.characterIds,
          })),
        }
      : null,
  })),
}));

function projectDocument(): ProjectDocument {
  syncActiveChapterStoryboard();
  return JSON.parse(
    JSON.stringify({
      id: currentProjectId.value,
      input: sourceInput.value,
      storyboard: sourceInput.value.sourceType === "novel" ? null : storyboard.value,
      artQuality: artQuality.value,
      currentView: currentView.value,
      chapters: chapters.value,
      activeChapterId: activeChapterId.value,
    }),
  ) as ProjectDocument;
}

function updateProjectSummary(summary: ProjectSummary) {
  const index = projectSummaries.value.findIndex((project) => project.id === summary.id);
  if (index >= 0) projectSummaries.value.splice(index, 1, summary);
  else projectSummaries.value.push(summary);
  projectSummaries.value.sort((a, b) => b.updatedAt - a.updatedAt);
}

async function saveCurrentProject() {
  if (!isTauri() || hydratingProject.value) return;
  savingProject.value = true;
  try {
    const summary = await saveProject(projectDocument());
    updateProjectSummary(summary);
    localStorage.setItem(CURRENT_PROJECT_KEY, currentProjectId.value);
    lastProjectSaveError = "";
  } catch (error) {
    const message = error instanceof Error ? error.message : "项目保存失败";
    if (message !== lastProjectSaveError) showNotice("error", message);
    lastProjectSaveError = message;
  } finally {
    savingProject.value = false;
  }
}

function scheduleProjectSave() {
  if (!isTauri() || hydratingProject.value) return;
  window.clearTimeout(projectSaveTimer);
  projectSaveTimer = window.setTimeout(() => void saveCurrentProject(), 700);
}

async function flushProjectSave() {
  window.clearTimeout(projectSaveTimer);
  await saveCurrentProject();
}

function applyProject(project: ProjectDocument) {
  hydratingProject.value = true;
  currentProjectId.value = project.id;
  sourceInput.value = { ...defaultSourceInput(), ...project.input };
  chapters.value = (project.chapters || []).map(hydrateChapter);
  activeChapterId.value = project.activeChapterId || chapters.value[0]?.id || "";
  chapterQuery.value = "";
  if (sourceInput.value.sourceType === "novel") {
    if (!chapters.value.length) {
      const migrated = makeChapter("第 1 章", sourceInput.value.sourceText, project.storyboard);
      chapters.value = [migrated];
      activeChapterId.value = migrated.id;
    }
    sourceInput.value.sourceText = "";
    storyboard.value = activeChapter.value?.storyboard
      ? hydrateStoryboard(activeChapter.value.storyboard)
      : null;
    if (activeChapter.value) activeChapter.value.storyboard = storyboard.value;
    revealChapter(activeChapterId.value);
  } else {
    storyboard.value = project.storyboard ? hydrateStoryboard(project.storyboard) : null;
  }
  artQuality.value = project.artQuality;
  currentView.value = storyboard.value ? project.currentView : "source";
  selectedPanelId.value = storyboard.value?.panels[0]?.id || "";
  selectedCharacterId.value = storyboard.value?.characters[0]?.id || "";
  localStorage.setItem(CURRENT_PROJECT_KEY, project.id);
  hydratingProject.value = false;
  void startContextIndex();
}

function scheduleContextReindex() {
  if (!isTauri() || hydratingProject.value || sourceInput.value.sourceType !== "novel" || !embeddingReady.value) return;
  contextIndexDirty = true;
  window.clearTimeout(contextIndexTimer);
  contextIndexTimer = window.setTimeout(() => {
    if (indexingContext.value) return;
    if (savingProject.value) {
      scheduleContextReindex();
      return;
    }
    void startContextIndex();
  }, 2_500);
}

async function openStoredProject(projectId: string, saveBeforeOpen = true) {
  if (projectId === currentProjectId.value && !loadingProject.value) {
    projectsOpen.value = false;
    return;
  }
  if (saveBeforeOpen) await flushProjectSave();
  if (isTauri()) await cancelContextIndex().catch(() => undefined);
  loadingProject.value = true;
  try {
    const project = await loadProject(projectId);
    if (!project) throw new Error("项目不存在或已被删除");
    applyProject(project);
    projectsOpen.value = false;
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "项目打开失败");
  } finally {
    loadingProject.value = false;
  }
}

async function createNewProject(saveBeforeCreate = true) {
  if (saveBeforeCreate) await flushProjectSave();
  if (isTauri()) await cancelContextIndex().catch(() => undefined);
  hydratingProject.value = true;
  currentProjectId.value = crypto.randomUUID();
  sourceInput.value = defaultSourceInput();
  storyboard.value = null;
  chapters.value = [];
  activeChapterId.value = "";
  chapterQuery.value = "";
  chapterPage.value = 1;
  selectedPanelId.value = "";
  selectedCharacterId.value = "";
  artQuality.value = "medium";
  currentView.value = "source";
  hydratingProject.value = false;
  projectsOpen.value = false;
  await saveCurrentProject();
}

async function removeStoredProject(project: ProjectSummary) {
  if (!window.confirm(`确定删除“${project.title}”吗？此操作无法撤销。`)) return;
  try {
    await deleteStoredProject(project.id);
    projectSummaries.value = projectSummaries.value.filter((item) => item.id !== project.id);
    if (project.id === currentProjectId.value) {
      const next = projectSummaries.value[0];
      if (next) await openStoredProject(next.id, false);
      else await createNewProject(false);
    }
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "项目删除失败");
  }
}

function formatProjectTime(timestamp: number) {
  return new Intl.DateTimeFormat("zh-CN", {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  }).format(new Date(timestamp));
}

function makeChapter(title: string, sourceText = "", chapterStoryboard: Storyboard | null = null): NovelChapter {
  return {
    id: `chapter-${crypto.randomUUID()}`,
    order: chapters.value.length + 1,
    title,
    sourceText,
    summary: chapterStoryboard?.logline || "",
    context: undefined,
    storyboard: chapterStoryboard ? hydrateStoryboard(chapterStoryboard) : null,
  };
}

function hydrateChapterContext(value?: ChapterContext): ChapterContext | undefined {
  if (!value) return undefined;
  return {
    summary: value.summary || "",
    events: Array.isArray(value.events) ? value.events : [],
    characterStates: Array.isArray(value.characterStates) ? value.characterStates : [],
    sceneStates: Array.isArray(value.sceneStates) ? value.sceneStates : [],
    storyThreads: Array.isArray(value.storyThreads) ? value.storyThreads : [],
    endingPanelIds: Array.isArray(value.endingPanelIds) ? value.endingPanelIds : [],
  };
}

function hydrateChapter(chapter: NovelChapter, index: number): NovelChapter {
  return {
    id: chapter.id || `chapter-${crypto.randomUUID()}`,
    order: index + 1,
    title: chapter.title || `第 ${index + 1} 章`,
    sourceText: chapter.sourceText || "",
    summary: chapter.summary || chapter.storyboard?.logline || "",
    context: hydrateChapterContext(chapter.context),
    storyboard: chapter.storyboard ? hydrateStoryboard(chapter.storyboard) : null,
  };
}

function syncActiveChapterStoryboard() {
  if (sourceInput.value.sourceType === "novel" && activeChapter.value) {
    activeChapter.value.storyboard = storyboard.value;
    if (storyboard.value?.logline && !activeChapter.value.summary.trim()) {
      activeChapter.value.summary = storyboard.value.logline;
    }
  }
}

function resetStoryboardSelection() {
  selectedPanelId.value = storyboard.value?.panels[0]?.id || "";
  selectedCharacterId.value = storyboard.value?.characters[0]?.id || "";
}

function revealChapter(chapterId: string) {
  if (chapterQuery.value) return;
  const index = chapters.value.findIndex((chapter) => chapter.id === chapterId);
  if (index >= 0) chapterPage.value = Math.floor(index / chapterPageSize) + 1;
}

function setSourceType(type: StoryboardInput["sourceType"]) {
  if (sourceInput.value.sourceType === type) return;
  if (type === "novel") {
    if (!chapters.value.length) {
      const chapter = makeChapter("第 1 章", sourceInput.value.sourceText, storyboard.value);
      chapters.value = [chapter];
      activeChapterId.value = chapter.id;
    }
    sourceInput.value.sourceType = "novel";
    sourceInput.value.sourceText = "";
    storyboard.value = activeChapter.value?.storyboard || null;
  } else {
    syncActiveChapterStoryboard();
    sourceInput.value.sourceText = activeChapter.value?.sourceText || "";
    sourceInput.value.sourceType = "plot";
    storyboard.value = activeChapter.value?.storyboard || storyboard.value;
  }
  resetStoryboardSelection();
  currentView.value = "source";
}

function selectChapter(chapter: NovelChapter) {
  if (chapter.id === activeChapterId.value) return;
  if (generatingStoryboard.value || generatingAll.value) {
    showNotice("error", "生成任务进行中，暂时不能切换章节");
    return;
  }
  syncActiveChapterStoryboard();
  activeChapterId.value = chapter.id;
  revealChapter(chapter.id);
  storyboard.value = chapter.storyboard ? hydrateStoryboard(chapter.storyboard) : null;
  chapter.storyboard = storyboard.value;
  resetStoryboardSelection();
  currentView.value = "source";
}

function addChapter() {
  syncActiveChapterStoryboard();
  const chapter = makeChapter(`第 ${chapters.value.length + 1} 章`);
  chapters.value.push(chapter);
  selectChapter(chapter);
  nextTick(() => chapterTextArea.value?.focus());
}

function moveChapter(direction: -1 | 1) {
  const chapter = activeChapter.value;
  if (!chapter) return;
  const index = chapters.value.findIndex((item) => item.id === chapter.id);
  const target = index + direction;
  if (target < 0 || target >= chapters.value.length) return;
  const [item] = chapters.value.splice(index, 1);
  chapters.value.splice(target, 0, item);
  chapters.value.forEach((current, order) => (current.order = order + 1));
}

function deleteChapter() {
  const chapter = activeChapter.value;
  if (!chapter) return;
  if (!window.confirm(`确定删除“${chapter.title}”及其分镜吗？此操作无法撤销。`)) return;
  const index = chapters.value.findIndex((item) => item.id === chapter.id);
  chapters.value.splice(index, 1);
  chapters.value.forEach((current, order) => (current.order = order + 1));
  if (!chapters.value.length) {
    const replacement = makeChapter("第 1 章");
    chapters.value.push(replacement);
  }
  const next = chapters.value[Math.min(index, chapters.value.length - 1)];
  activeChapterId.value = next.id;
  revealChapter(next.id);
  storyboard.value = next.storyboard ? hydrateStoryboard(next.storyboard) : null;
  next.storyboard = storyboard.value;
  resetStoryboardSelection();
}

function splitChapterAtCursor() {
  const chapter = activeChapter.value;
  if (!chapter) return;
  const cursor = chapterTextArea.value?.selectionStart ?? Math.floor(chapter.sourceText.length / 2);
  const before = chapter.sourceText.slice(0, cursor).trim();
  const after = chapter.sourceText.slice(cursor).trim();
  if (!before || !after) {
    showNotice("error", "请把光标放在要拆分的位置");
    return;
  }
  if (chapter.storyboard && !window.confirm("拆分章节会清除该章已有分镜，确定继续吗？")) return;
  const index = chapters.value.findIndex((item) => item.id === chapter.id);
  chapter.sourceText = before;
  chapter.summary = "";
  chapter.storyboard = null;
  const next = makeChapter(`${chapter.title}（下）`, after);
  chapters.value.splice(index + 1, 0, next);
  chapters.value.forEach((current, order) => (current.order = order + 1));
  storyboard.value = null;
  resetStoryboardSelection();
  showNotice("success", "已从光标位置拆成两章");
}

function mergeWithPreviousChapter() {
  const chapter = activeChapter.value;
  if (!chapter) return;
  const index = chapters.value.findIndex((item) => item.id === chapter.id);
  if (index <= 0) return;
  const previous = chapters.value[index - 1];
  if ((previous.storyboard || chapter.storyboard) && !window.confirm("合并会清除这两章已有分镜，确定继续吗？")) return;
  previous.sourceText = `${previous.sourceText.trim()}\n\n${chapter.sourceText.trim()}`.trim();
  previous.summary = [previous.summary, chapter.summary].filter(Boolean).join("；");
  previous.storyboard = null;
  chapters.value.splice(index, 1);
  chapters.value.forEach((current, order) => (current.order = order + 1));
  activeChapterId.value = previous.id;
  storyboard.value = null;
  resetStoryboardSelection();
  showNotice("success", `已合并到“${previous.title}”`);
}

function chunkChapterText(source: string, targetLength = 100_000) {
  const normalized = source.replace(/\r\n/g, "\n").trim();
  if (normalized.length <= 120_000) return [normalized];
  const paragraphs = normalized.split(/\n{2,}/).map((part) => part.trim()).filter(Boolean);
  const chunks: string[] = [];
  let current = "";
  for (const paragraph of paragraphs) {
    if (paragraph.length > 120_000) {
      if (current) chunks.push(current);
      current = "";
      for (let offset = 0; offset < paragraph.length; offset += targetLength) {
        chunks.push(paragraph.slice(offset, offset + targetLength));
      }
    } else if (current && current.length + paragraph.length + 2 > targetLength) {
      chunks.push(current);
      current = paragraph;
    } else {
      current = current ? `${current}\n\n${paragraph}` : paragraph;
    }
  }
  if (current) chunks.push(current);
  return chunks.length ? chunks : [normalized];
}

function parseChapterNumber(value: string) {
  const normalized = value.replace(/[０-９]/g, (digit) =>
    String.fromCharCode(digit.charCodeAt(0) - 0xfee0),
  );
  if (/^\d+$/.test(normalized)) return Number(normalized);
  const digits: Record<string, number> = {
    零: 0, 〇: 0, 一: 1, 二: 2, 两: 2, 三: 3, 四: 4,
    五: 5, 六: 6, 七: 7, 八: 8, 九: 9,
  };
  const units: Record<string, number> = { 十: 10, 百: 100, 千: 1_000, 万: 10_000 };
  let total = 0;
  let section = 0;
  let digit = 0;
  for (const character of normalized) {
    if (character in digits) {
      digit = digits[character];
      continue;
    }
    const unit = units[character];
    if (!unit) return null;
    if (unit === 10_000) {
      total += (section + digit) * unit;
      section = 0;
      digit = 0;
    } else {
      section += (digit || 1) * unit;
      digit = 0;
    }
  }
  return total + section + digit;
}

function parseNovelChapters(source: string, fallbackTitle: string) {
  const normalized = source.replace(/^\uFEFF/, "").replace(/\r\n/g, "\n").trim();
  const lines = normalized.split("\n");
  const headingPattern = /^\s*(?:第[0-9０-９〇零一二三四五六七八九十百千万两]+[章节卷回部篇][^\n]{0,80}|(?:chapter|chap\.?)\s*[0-9０-９ivxlcdm]+[^\n]{0,80})\s*$/i;
  let headings = lines
    .map((line, index) => (headingPattern.test(line) ? index : -1))
    .filter((index) => index >= 0);
  const numberedHeadings = headings.flatMap((index) => {
    const match = lines[index].match(/^\s*第([0-9０-９〇零一二三四五六七八九十百千万两]+)章/i);
    const number = match ? parseChapterNumber(match[1]) : null;
    return number && Number.isFinite(number) ? [{ index, number }] : [];
  });
  const uniqueNumbers = new Set(numberedHeadings.map((heading) => heading.number));
  if (numberedHeadings.length >= 50 && numberedHeadings.length > uniqueNumbers.size * 1.25) {
    const deduplicated = [numberedHeadings[0]];
    let lastNumber = numberedHeadings[0].number;
    let lastIndex = numberedHeadings[0].index;
    for (const heading of numberedHeadings.slice(1)) {
      const gap = heading.number - lastNumber;
      if (gap > 0 && gap <= 5) {
        deduplicated.push(heading);
        lastNumber = heading.number;
        lastIndex = heading.index;
      } else if (heading.number === 1 && lastNumber >= 100 && heading.index - lastIndex > 100) {
        deduplicated.push(heading);
        lastNumber = 1;
        lastIndex = heading.index;
      }
    }
    headings = deduplicated.map((heading) => heading.index);
  }
  const sections: Array<{ title: string; content: string }> = [];
  if (headings.length) {
    const frontMatterLines = lines.slice(0, headings[0]).map((line) => line.trim()).filter(Boolean);
    const meaningfulFrontMatter = frontMatterLines.filter((line) =>
      !/^(?:正文|目录|内容简介|[-=_*—－]{3,})$/i.test(line)
      && !/(?:版权归|仅供交流|支持正版|www\.|电子书.*整理|网络收集)/i.test(line),
    );
    const preface = meaningfulFrontMatter.length === 1 && meaningfulFrontMatter[0].length <= 80
      ? ""
      : meaningfulFrontMatter.join("\n").trim();
    if (preface) sections.push({ title: "序章", content: preface });
    headings.forEach((lineIndex, index) => {
      sections.push({
        title: lines[lineIndex].trim(),
        content: lines.slice(lineIndex + 1, headings[index + 1] ?? lines.length).join("\n").trim(),
      });
    });
  } else {
    sections.push({ title: fallbackTitle || "第 1 章", content: normalized });
  }

  return sections.flatMap((section) => {
    const parts = chunkChapterText(section.content, headings.length ? 100_000 : 18_000);
    return parts.map((content, index) => ({
      title: parts.length > 1 ? `${section.title}（${index + 1}）` : section.title,
      content,
    }));
  }).filter((section) => section.content);
}

function autoSplitActiveChapter() {
  const chapter = activeChapter.value;
  if (!chapter?.sourceText.trim()) {
    showNotice("error", "请先粘贴或输入小说正文");
    return;
  }
  const parsed = parseNovelChapters(chapter.sourceText, chapter.title);
  if (parsed.length <= 1) {
    showNotice("error", "没有识别到多个章节标题");
    return;
  }
  if (chapter.storyboard && !window.confirm("自动拆分会清除当前章节已有分镜，确定继续吗？")) return;
  const index = chapters.value.findIndex((item) => item.id === chapter.id);
  const replacements = parsed.map((item, parsedIndex) => ({
    ...makeChapter(item.title, item.content),
    order: index + parsedIndex + 1,
  }));
  chapters.value.splice(index, 1, ...replacements);
  chapters.value.forEach((current, order) => (current.order = order + 1));
  activeChapterId.value = replacements[0].id;
  storyboard.value = null;
  resetStoryboardSelection();
  revealChapter(replacements[0].id);
  showNotice("success", `已识别并拆分为 ${replacements.length} 章`);
}

function openNovelImport() {
  novelFileInput.value?.click();
}

async function handleNovelImport(event: Event) {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  if (file.size > 20 * 1024 * 1024) {
    showNotice("error", "小说文件不能超过 20 MB");
    return;
  }
  const hasExistingContent = chapters.value.some((chapter) => chapter.sourceText.trim() || chapter.storyboard);
  if (hasExistingContent && !window.confirm("导入会替换当前小说的全部章节，确定继续吗？")) return;
  try {
    const bytes = await file.arrayBuffer();
    let text: string;
    try {
      text = new TextDecoder("utf-8", { fatal: true }).decode(bytes);
    } catch {
      text = new TextDecoder("gb18030").decode(bytes);
    }
    const filename = file.name.replace(/\.(txt|md|markdown)$/i, "");
    const parsed = parseNovelChapters(text, filename);
    if (!parsed.length) throw new Error("文件中没有可导入的正文");
    chapters.value = parsed.map((chapter, index) => ({
      ...makeChapter(chapter.title, chapter.content),
      order: index + 1,
    }));
    activeChapterId.value = chapters.value[0].id;
    chapterQuery.value = "";
    chapterPage.value = 1;
    storyboard.value = null;
    resetStoryboardSelection();
    if (!sourceInput.value.title.trim()) sourceInput.value.title = filename;
    showNotice("success", `已导入 ${chapters.value.length} 个章节`);
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "小说导入失败");
  }
}

function chapterStatus(chapter: NovelChapter) {
  if (!chapter.sourceText.trim()) return "待输入";
  if (!chapter.storyboard) return "待拆解";
  const completed = chapter.storyboard.panels.filter((panel) => panel.imageStatus === "done").length;
  return completed ? `${completed}/${chapter.storyboard.panels.length} 已出图` : `${chapter.storyboard.panels.length} 格分镜`;
}

function inheritedNovelCharacters() {
  const candidates = chapters.value
    .flatMap((chapter) => chapter.storyboard?.characters || [])
    .filter((character) => character.locked);
  const unique = new Map<string, Character>();
  for (const character of candidates) {
    const key = character.name.trim().toLocaleLowerCase();
    if (key && (!unique.has(key) || character.referenceImages.length > (unique.get(key)?.referenceImages.length || 0))) {
      unique.set(key, character);
    }
  }
  return [...unique.values()];
}

function showNotice(type: "success" | "error", message: string) {
  notice.value = { type, message };
  window.setTimeout(() => {
    if (notice.value?.message === message) notice.value = null;
  }, 4200);
}

function requireGateway() {
  if (gatewayReady.value) return true;
  settingsOpen.value = true;
  showNotice("error", "请先完成中转站配置");
  return false;
}

async function handleGatewayTest() {
  if (!gatewayReady.value) {
    gatewayStatus.value = "error";
    gatewayMessage.value = "请填写完整配置";
    return;
  }
  testingGateway.value = true;
  gatewayStatus.value = "idle";
  gatewayMessage.value = "";
  try {
    const result = await testGateway(gateway.value);
    gatewayStatus.value = "success";
    gatewayMessage.value = result.modelCount === null ? "连接成功" : `连接成功，发现 ${result.modelCount} 个模型`;
  } catch (error) {
    gatewayStatus.value = "error";
    gatewayMessage.value = error instanceof Error ? error.message : "连接失败";
  } finally {
    testingGateway.value = false;
  }
}

function chapterIndexLabel(chapter: NovelChapter) {
  if (!embedding.value.enabled) return "检索关闭";
  if (indexingContext.value) return "索引中";
  const status = contextIndex.value?.chapters.find((item) => item.chapterId === chapter.id);
  if (!status) return "待索引";
  return status.status === "indexed" ? "已索引" : "待更新";
}

async function handleEmbeddingTest() {
  if (!embedding.value.enabled) {
    embeddingStatus.value = "success";
    embeddingMessage.value = "上下文检索已关闭";
    return;
  }
  if (!embeddingReady.value) {
    embeddingStatus.value = "error";
    embeddingMessage.value = "请填写完整的向量服务配置";
    return;
  }
  testingEmbedding.value = true;
  embeddingStatus.value = "idle";
  embeddingMessage.value = "";
  try {
    const result = await testEmbeddingGateway(embedding.value);
    embeddingStatus.value = "success";
    embeddingMessage.value = `连接成功 · ${result.model} · ${result.dimensions} 维`;
  } catch (error) {
    embeddingStatus.value = "error";
    embeddingMessage.value = error instanceof Error ? error.message : "向量服务连接失败";
  } finally {
    testingEmbedding.value = false;
  }
}

async function refreshContextIndexStatus() {
  if (!isTauri() || sourceInput.value.sourceType !== "novel" || !embedding.value.enabled) {
    contextIndex.value = null;
    return;
  }
  try {
    contextIndex.value = await getContextIndexStatus(currentProjectId.value, embedding.value);
  } catch (error) {
    contextIndex.value = {
      status: "error",
      indexedChunks: 0,
      totalChunks: 0,
      dimensions: null,
      message: error instanceof Error ? error.message : "无法读取索引状态",
      chapters: [],
    };
  }
}

async function startContextIndex(force = false) {
  if (!isTauri() || indexingContext.value || sourceInput.value.sourceType !== "novel") return;
  if (!embedding.value.enabled || !embeddingReady.value || !chapters.value.some((chapter) => chapter.sourceText.trim())) {
    await refreshContextIndexStatus();
    return;
  }
  contextIndexDirty = false;
  indexingContext.value = true;
  try {
    await refreshContextIndexStatus();
    if (contextIndex.value) {
      contextIndex.value = { ...contextIndex.value, status: "indexing", message: "正在建立索引" };
    }
    contextIndex.value = await reindexProjectContext(currentProjectId.value, embedding.value, force);
  } catch (error) {
    const message = error instanceof Error ? error.message : "上下文索引失败";
    if (!message.includes("已取消")) {
      contextIndex.value = {
        status: "error",
        indexedChunks: contextIndex.value?.indexedChunks || 0,
        totalChunks: contextIndex.value?.totalChunks || 0,
        dimensions: contextIndex.value?.dimensions || null,
        message,
        chapters: contextIndex.value?.chapters || [],
      };
    }
  } finally {
    indexingContext.value = false;
    if (contextIndexDirty) scheduleContextReindex();
  }
}

async function stopContextIndex() {
  if (!isTauri()) return;
  await cancelContextIndex();
  indexingContext.value = false;
}

function retrievedContextText(result: RetrievalResult) {
  return result.items
    .map((item) => `[第 ${item.chapterOrder} 章 · ${item.chapterTitle} · ${item.contentType}]\n${item.text}`)
    .join("\n\n");
}

async function handleCreateStoryboard() {
  if (!activeSourceText.value.trim()) {
    showNotice("error", "请输入剧情或小说内容");
    return;
  }
  if (!requireGateway()) return;
  generatingStoryboard.value = true;
  try {
    let contextText = "";
    if (sourceInput.value.sourceType === "novel" && activeChapter.value) {
      await flushProjectSave();
      try {
        retrievedContext.value = await retrieveChapterContext(
          currentProjectId.value,
          activeChapter.value.id,
          embedding.value,
        );
        contextText = retrievedContextText(retrievedContext.value);
      } catch (error) {
        retrievedContext.value = {
          items: [],
          fallback: true,
          message: error instanceof Error ? error.message : "上下文检索失败，本次继续生成",
        };
      }
    } else {
      retrievedContext.value = null;
    }
    const lockedCharacters = sourceInput.value.sourceType === "novel"
      ? inheritedNovelCharacters()
      : storyboard.value?.characters.filter((character) => character.locked) || [];
    const requestInput: StoryboardInput = {
      ...sourceInput.value,
      title: sourceInput.value.sourceType === "novel" && activeChapter.value
        ? [sourceInput.value.title, activeChapter.value.title].filter(Boolean).join(" · ")
        : sourceInput.value.title,
      sourceText: activeSourceText.value,
    };
    const result = await createStoryboard(gateway.value, requestInput, contextText);
    const nextStoryboard = hydrateStoryboard(result.storyboard);
    storyboard.value = mergeLockedCharacters(nextStoryboard, lockedCharacters);
    if (sourceInput.value.sourceType === "novel" && activeChapter.value) {
      activeChapter.value.storyboard = storyboard.value;
      activeChapter.value.context = hydrateChapterContext(result.context);
      activeChapter.value.summary = result.context.summary || storyboard.value.logline;
    }
    selectedPanelId.value = storyboard.value.panels[0]?.id || "";
    selectedCharacterId.value = storyboard.value.characters[0]?.id || "";
    currentView.value = storyboard.value.characters.length ? "characters" : "storyboard";
    showNotice("success", `已生成 ${storyboard.value.panels.length} 个分镜`);
    if (sourceInput.value.sourceType === "novel") {
      await flushProjectSave();
      void startContextIndex();
    }
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "分镜生成失败");
  } finally {
    generatingStoryboard.value = false;
  }
}

function panelCharacters(panel: StoryboardPanel) {
  if (!storyboard.value) return [];
  return storyboard.value.characters.filter((character) => panel.characterIds.includes(character.id));
}

function panelPrompt(panel: StoryboardPanel) {
  const characters = panelCharacters(panel);
  if (!characters.length) return panel.imagePrompt;
  const characterBible = characters
    .map((character) => `${character.name}：${character.description}`)
    .join("；");
  return [
    panel.imagePrompt,
    `本格角色固定设定：${characterBible}`,
    "严格参考随附角色图，保持脸型、发型、服装和配色一致。",
  ].join("\n");
}

function panelReferenceImages(panel: StoryboardPanel) {
  const characterImages = panelCharacters(panel)
    .flatMap((character) => character.referenceImages.map((reference) => reference.imageUrl))
    .filter(Boolean);
  const sceneImages = storyboard.value?.scenes
    .find((scene) => scene.id === panel.sceneId)
    ?.referenceImages.map((reference) => reference.imageUrl) || [];
  return [...sceneImages, ...characterImages].filter(Boolean).slice(0, 8);
}

async function generatePanel(panel: StoryboardPanel) {
  if (!requireGateway() || !requireImageSize() || panel.imageStatus === "generating") return;
  panel.imageStatus = "generating";
  panel.imageError = "";
  try {
    const result = await createPanelImage(
      gateway.value,
      panelPrompt(panel),
      imageSize.value,
      artQuality.value,
      panelReferenceImages(panel),
    );
    panel.imageUrl = result.imageUrl;
    panel.imageStatus = "done";
  } catch (error) {
    panel.imageStatus = "error";
    panel.imageError = error instanceof Error ? error.message : "图片生成失败";
  }
}

async function handleGenerateAll() {
  if (!storyboard.value || !requireGateway() || !requireImageSize()) return;
  const queue = storyboard.value.panels.filter((panel) => panel.imageStatus !== "done");
  if (!queue.length) {
    showNotice("success", "全部分镜已经生成");
    return;
  }

  generatingAll.value = true;
  cancelRequested.value = false;
  queue.forEach((panel) => {
    if (panel.imageStatus !== "generating") panel.imageStatus = "queued";
  });
  let cursor = 0;
  const worker = async () => {
    while (cursor < queue.length && !cancelRequested.value) {
      const panel = queue[cursor++];
      await generatePanel(panel);
    }
  };
  const workerCount = Math.min(queue.length, generationConcurrency.value);
  await Promise.all(Array.from({ length: workerCount }, () => worker()));
  queue.forEach((panel) => {
    if (panel.imageStatus === "queued") panel.imageStatus = "idle";
  });
  generatingAll.value = false;
  if (cancelRequested.value) showNotice("success", "已停止继续排队，当前请求会完成");
}

function stopGenerateAll() {
  cancelRequested.value = true;
}

function movePanel(panel: StoryboardPanel, direction: -1 | 1) {
  if (!storyboard.value) return;
  const index = storyboard.value.panels.findIndex((item) => item.id === panel.id);
  const target = index + direction;
  if (index < 0 || target < 0 || target >= storyboard.value.panels.length) return;
  const [item] = storyboard.value.panels.splice(index, 1);
  storyboard.value.panels.splice(target, 0, item);
  storyboard.value.panels.forEach((current, order) => (current.order = order + 1));
}

function movePanelTo(panelId: string, targetId: string) {
  if (!storyboard.value || panelId === targetId) return;
  const source = storyboard.value.panels.findIndex((panel) => panel.id === panelId);
  const target = storyboard.value.panels.findIndex((panel) => panel.id === targetId);
  if (source < 0 || target < 0) return;
  const [panel] = storyboard.value.panels.splice(source, 1);
  storyboard.value.panels.splice(target, 0, panel);
  storyboard.value.panels.forEach((item, index) => (item.order = index + 1));
}

function normalizePanelOrder() {
  if (!storyboard.value) return;
  const assigned = new Set<string>();
  const ordered = storyboard.value.scenes.flatMap((scene) =>
    storyboard.value!.panels.filter((panel) => {
      if (panel.sceneId !== scene.id) return false;
      assigned.add(panel.id);
      return true;
    }),
  );
  ordered.push(...storyboard.value.panels.filter((panel) => !assigned.has(panel.id)));
  storyboard.value.panels.splice(0, storyboard.value.panels.length, ...ordered);
  storyboard.value.panels.forEach((panel, index) => (panel.order = index + 1));
}

function dropPanelOnPanel(panelId: string, targetId: string, sceneId: string) {
  assignPanelScene(panelId, sceneId);
  movePanelTo(panelId, targetId);
  normalizePanelOrder();
}

function movePanelToSceneEnd(panelId: string, sceneId: string) {
  if (!storyboard.value) return;
  assignPanelScene(panelId, sceneId);
  const source = storyboard.value.panels.findIndex((panel) => panel.id === panelId);
  if (source < 0) return;
  const [panel] = storyboard.value.panels.splice(source, 1);
  storyboard.value.panels.push(panel);
  normalizePanelOrder();
}

function moveSceneTo(sceneId: string, targetId: string) {
  if (!storyboard.value || sceneId === targetId) return;
  const source = storyboard.value.scenes.findIndex((scene) => scene.id === sceneId);
  const target = storyboard.value.scenes.findIndex((scene) => scene.id === targetId);
  if (source < 0 || target < 0) return;
  const [scene] = storyboard.value.scenes.splice(source, 1);
  storyboard.value.scenes.splice(target, 0, scene);
  normalizePanelOrder();
}

function assignPanelScene(panelId: string, sceneId: string) {
  if (!storyboard.value) return;
  const panel = storyboard.value.panels.find((item) => item.id === panelId);
  const scene = storyboard.value.scenes.find((item) => item.id === sceneId);
  if (!panel || !scene) return;
  panel.sceneId = scene.id;
  panel.scene = scene.name;
  selectedSceneId.value = scene.id;
}

function syncPanelScene(panel: StoryboardPanel) {
  const scene = storyboard.value?.scenes.find((item) => item.id === panel.sceneId);
  if (scene) panel.scene = scene.name;
}

function renameScene(scene: Scene) {
  if (!storyboard.value) return;
  storyboard.value.panels
    .filter((panel) => panel.sceneId === scene.id)
    .forEach((panel) => (panel.scene = scene.name));
}

function addScene() {
  if (!storyboard.value) return;
  const scene: Scene = {
    id: `scene-local-${Date.now()}`,
    name: `新场景 ${storyboard.value.scenes.length + 1}`,
    description: "",
    referenceImages: [],
  };
  storyboard.value.scenes.push(scene);
  selectedSceneId.value = scene.id;
}

function deleteScene(scene: Scene) {
  if (!storyboard.value) return;
  if (storyboard.value.scenes.length <= 1) {
    showNotice("error", "至少保留一个场景");
    return;
  }
  const fallback = storyboard.value.scenes.find((item) => item.id !== scene.id)!;
  storyboard.value.panels
    .filter((panel) => panel.sceneId === scene.id)
    .forEach((panel) => {
      panel.sceneId = fallback.id;
      panel.scene = fallback.name;
    });
  storyboard.value.scenes = storyboard.value.scenes.filter((item) => item.id !== scene.id);
  selectedSceneId.value = fallback.id;
  normalizePanelOrder();
}

function deletePanel(panel: StoryboardPanel) {
  if (!storyboard.value) return;
  const index = storyboard.value.panels.findIndex((item) => item.id === panel.id);
  storyboard.value.panels.splice(index, 1);
  storyboard.value.panels.forEach((current, order) => (current.order = order + 1));
  selectedPanelId.value = storyboard.value.panels[Math.min(index, storyboard.value.panels.length - 1)]?.id || "";
}

function addPanel(sceneId = selectedSceneId.value) {
  if (!storyboard.value) return;
  const scene = storyboard.value.scenes.find((item) => item.id === sceneId) || storyboard.value.scenes[0];
  const panel: StoryboardPanel = {
    id: `panel-local-${Date.now()}`,
    order: storyboard.value.panels.length + 1,
    scene: scene?.name || "新场景",
    sceneId: scene?.id || "",
    shotType: "中景",
    visual: "",
    narration: "",
    dialogue: "",
    characterIds: [],
    imagePrompt: `漫画分镜，${sourceInput.value.artStyle}，无文字、无水印。`,
    imageUrl: "",
    imageStatus: "idle",
    imageError: "",
  };
  storyboard.value.panels.push(panel);
  normalizePanelOrder();
  selectedPanelId.value = panel.id;
  nextTick(() => document.querySelector(".inspector")?.scrollTo({ top: 0, behavior: "smooth" }));
}

function hydrateStoryboard(value: Storyboard): Storyboard {
  const characters = (value.characters || []).map((character, index) => {
    const legacy = character as Partial<Character>;
    const role: Character["role"] = legacy.role === "supporting" ? "supporting" : index === 0 ? "main" : "supporting";
    return {
      ...character,
      role,
      locked: Boolean(legacy.locked),
      referenceImages: Array.isArray(legacy.referenceImages) ? legacy.referenceImages : [],
      referenceStatus: "idle" as const,
      referenceError: "",
    };
  });
  const characterIds = new Set(characters.map((character) => character.id));
  const scenes: Scene[] = (Array.isArray(value.scenes) ? value.scenes : []).map((scene) => ({
    ...scene,
    description: scene.description || "",
    referenceImages: Array.isArray(scene.referenceImages) ? scene.referenceImages : [],
  }));
  for (const panel of value.panels || []) {
    if (!scenes.some((scene) => scene.name === panel.scene)) {
      scenes.push({
        id: `scene-${crypto.randomUUID()}`,
        name: panel.scene || "未命名场景",
        description: "",
        referenceImages: [],
      });
    }
  }
  const panels = (value.panels || []).map((panel) => {
    const linked = Array.isArray(panel.characterIds)
      ? panel.characterIds.filter((id) => characterIds.has(id))
      : characters
          .filter((character) =>
            `${panel.visual} ${panel.dialogue} ${panel.imagePrompt}`.includes(character.name),
          )
          .map((character) => character.id);
    const scene = scenes.find((item) => item.id === panel.sceneId)
      || scenes.find((item) => item.name === panel.scene);
    return { ...panel, characterIds: linked, sceneId: scene?.id || "" };
  });
  return { ...value, characters, scenes, panels };
}

function mergeLockedCharacters(next: Storyboard, lockedCharacters: Character[]) {
  const used = new Set<string>();
  const characters = next.characters.map((character) => {
    const locked = lockedCharacters.find(
      (candidate) => candidate.name.trim().toLocaleLowerCase() === character.name.trim().toLocaleLowerCase(),
    );
    if (!locked) return character;
    used.add(locked.id);
    return { ...locked, id: character.id, referenceStatus: "idle" as const, referenceError: "" };
  });
  characters.push(...lockedCharacters.filter((character) => !used.has(character.id)));
  return { ...next, characters };
}

function addCharacter() {
  if (!storyboard.value) return;
  if (storyboard.value.characters.length >= 8) {
    showNotice("error", "单个项目最多保留 8 个主要角色");
    return;
  }
  const character: Character = {
    id: `character-local-${Date.now()}`,
    name: `新角色 ${storyboard.value.characters.length + 1}`,
    description: "",
    role: "supporting",
    locked: false,
    referenceImages: [],
    referenceStatus: "idle",
    referenceError: "",
  };
  storyboard.value.characters.push(character);
  selectedCharacterId.value = character.id;
}

function deleteCharacter(character: Character) {
  if (!storyboard.value) return;
  const index = storyboard.value.characters.findIndex((item) => item.id === character.id);
  storyboard.value.characters.splice(index, 1);
  storyboard.value.panels.forEach((panel) => {
    panel.characterIds = panel.characterIds.filter((id) => id !== character.id);
  });
  selectedCharacterId.value = storyboard.value.characters[Math.min(index, storyboard.value.characters.length - 1)]?.id || "";
}

function togglePanelCharacter(panel: StoryboardPanel, characterId: string) {
  panel.characterIds = panel.characterIds.includes(characterId)
    ? panel.characterIds.filter((id) => id !== characterId)
    : [...panel.characterIds, characterId];
}

function fileToDataUrl(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(new Error(`无法读取 ${file.name}`));
    reader.readAsDataURL(file);
  });
}

function openReferenceUpload() {
  characterFileInput.value?.click();
}

function openSceneUpload(scene: Scene) {
  uploadSceneId.value = scene.id;
  sceneFileInput.value?.click();
}

async function handleSceneUpload(event: Event) {
  const input = event.target as HTMLInputElement;
  const files = Array.from(input.files || []);
  input.value = "";
  const scene = storyboard.value?.scenes.find((item) => item.id === uploadSceneId.value);
  if (!scene || !files.length) return;
  const remaining = 4 - scene.referenceImages.length;
  try {
    for (const file of files.slice(0, remaining)) {
      if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) {
        throw new Error(`${file.name} 不是 PNG、JPEG 或 WebP`);
      }
      if (file.size > 15 * 1024 * 1024) throw new Error(`${file.name} 超过 15 MB`);
      scene.referenceImages.push({
        id: `scene-reference-${Date.now()}-${scene.referenceImages.length + 1}`,
        label: file.name.replace(/\.[^.]+$/, ""),
        imageUrl: await fileToDataUrl(file),
      });
    }
    if (files.length > remaining) showNotice("error", "每个场景最多保留 4 张参考图");
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "场景图读取失败");
  }
}

async function handleReferenceUpload(event: Event) {
  const input = event.target as HTMLInputElement;
  const files = Array.from(input.files || []);
  input.value = "";
  const character = selectedCharacter.value;
  if (!character || !files.length) return;
  const remaining = 4 - character.referenceImages.length;
  if (remaining <= 0) {
    showNotice("error", "每个角色最多保留 4 张参考图");
    return;
  }
  const accepted = files.slice(0, remaining);
  try {
    for (const file of accepted) {
      if (!["image/png", "image/jpeg", "image/webp"].includes(file.type)) {
        throw new Error(`${file.name} 不是 PNG、JPEG 或 WebP`);
      }
      if (file.size > 15 * 1024 * 1024) throw new Error(`${file.name} 超过 15 MB`);
      character.referenceImages.push({
        id: `reference-upload-${Date.now()}-${character.referenceImages.length + 1}`,
        label: file.name.replace(/\.[^.]+$/, ""),
        imageUrl: await fileToDataUrl(file),
      });
    }
    if (files.length > accepted.length) showNotice("error", "每个角色最多保留 4 张参考图");
  } catch (error) {
    showNotice("error", error instanceof Error ? error.message : "参考图读取失败");
  }
}

function removeReferenceImage(character: Character, referenceId: string) {
  character.referenceImages = character.referenceImages.filter((reference) => reference.id !== referenceId);
}

async function generateCharacterReference(character: Character) {
  if (!requireGateway() || !requireImageSize() || character.referenceStatus === "generating") return;
  if (!character.name.trim() || !character.description.trim()) {
    showNotice("error", "请先填写角色名称和固定外观");
    return;
  }
  if (character.referenceImages.length >= 4) {
    showNotice("error", "每个角色最多保留 4 张参考图");
    return;
  }
  character.referenceStatus = "generating";
  character.referenceError = "";
  const prompt = [
    "专业漫画角色多视图设定图，同一角色并排展示正面、侧面、背面和全身三分之四视角，四个视图必须保持同一张脸、同一发型、同一服装和一致比例。",
    `角色：${character.name}。${character.description}`,
    `统一画风：${sourceInput.value.artStyle}`,
    "干净浅色背景，无文字、无标签、无水印，角色全身完整，设定图构图。",
  ].join("\n");
  try {
    const result = await createPanelImage(
      gateway.value,
      prompt,
      imageSize.value,
      artQuality.value,
      character.referenceImages.map((reference) => reference.imageUrl).filter(Boolean),
    );
    character.referenceImages.push({
      id: `reference-ai-${Date.now()}`,
      label: `多视图 ${character.referenceImages.length + 1}`,
      imageUrl: result.imageUrl,
    });
    character.referenceStatus = "idle";
  } catch (error) {
    character.referenceStatus = "error";
    character.referenceError = error instanceof Error ? error.message : "角色参考图生成失败";
  }
}

function fillExample() {
  setSourceType("plot");
  sourceInput.value = {
    ...sourceInput.value,
    title: "雨夜来客",
    sourceType: "plot",
    sourceText:
      "深夜暴雨，年轻女记者林夏回到旧城区的公寓。她发现门缝下压着一张泛黄照片，照片上是十年前失踪的哥哥。走廊尽头传来脚步声，一个撑黑伞的陌生人站在窗边，只说了一句：你哥哥还活着。电灯骤然熄灭，陌生人消失，只留下地面上一串带泥的脚印。林夏握紧照片，决定追出去。",
  };
}

async function saveSettings() {
  if (!gateway.value.baseUrl || !gateway.value.apiKey) {
    gatewayStatus.value = "error";
    gatewayMessage.value = "请填写中转站地址和 API Key";
    return;
  }
  try {
    await saveGatewayApiKey(gateway.value.baseUrl, gateway.value.apiKey);
  } catch (error) {
    gatewayStatus.value = "error";
    gatewayMessage.value = error instanceof Error ? error.message : "API Key 保存失败";
    return;
  }
  if (embedding.value.enabled) {
    if (!embedding.value.baseUrl || !embedding.value.apiKey || !embedding.value.model) {
      embeddingStatus.value = "error";
      embeddingMessage.value = "请填写完整的向量服务配置";
      return;
    }
    try {
      await saveEmbeddingApiKey(embedding.value.baseUrl, embedding.value.apiKey);
    } catch (error) {
      embeddingStatus.value = "error";
      embeddingMessage.value = error instanceof Error ? error.message : "向量 API Key 保存失败";
      return;
    }
  }
  localStorage.setItem(
    CONFIG_KEY,
    JSON.stringify({
      baseUrl: gateway.value.baseUrl,
      textModel: gateway.value.textModel,
      imageModel: gateway.value.imageModel,
      generationConcurrency: generationConcurrency.value,
      embedding: {
        enabled: embedding.value.enabled,
        provider: embedding.value.provider,
        baseUrl: embedding.value.baseUrl,
        model: embedding.value.model,
      },
    }),
  );
  settingsOpen.value = false;
  showNotice("success", "模型与检索配置已保存");
  if (sourceInput.value.sourceType === "novel") void startContextIndex(true);
}

function exportProject() {
  syncActiveChapterStoryboard();
  const payload = {
    version: 5,
    exportedAt: new Date().toISOString(),
    input: sourceInput.value,
    storyboard: sourceInput.value.sourceType === "novel" ? null : storyboard.value,
    chapters: chapters.value,
    activeChapterId: activeChapterId.value,
  };
  const blob = new Blob([JSON.stringify(payload, null, 2)], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `${storyboard.value?.title || sourceInput.value.title || "storyboard"}.json`;
  link.click();
  URL.revokeObjectURL(url);
}

function persistDraft() {
  if (isTauri()) return;
  if (sourceInput.value.sourceType === "novel" && novelTotalLength.value > 500_000) {
    localStorage.removeItem(DRAFT_KEY);
    return;
  }
  const cleanStoryboardValue = (value: Storyboard | null) => value
    ? {
        ...value,
        characters: value.characters.map((character) => ({
          ...character,
          referenceImages: [],
          referenceStatus: "idle" as const,
          referenceError: "",
        })),
        panels: value.panels.map((panel) => ({
          ...panel,
          imageUrl: "",
          imageStatus: "idle" as const,
          imageError: "",
        })),
      }
    : null;
  syncActiveChapterStoryboard();
  const draft: ProjectDraft = {
    input: sourceInput.value,
    storyboard: sourceInput.value.sourceType === "novel" ? null : cleanStoryboardValue(storyboard.value),
    artQuality: artQuality.value,
    chapters: chapters.value.map((chapter) => ({
      ...chapter,
      storyboard: cleanStoryboardValue(chapter.storyboard),
    })),
    activeChapterId: activeChapterId.value,
  };
  try {
    localStorage.setItem(DRAFT_KEY, JSON.stringify(draft));
  } catch {
    localStorage.removeItem(DRAFT_KEY);
  }
}

watch(
  [sourceInput, storyboard, artQuality, currentView, chapters, activeChapterId],
  () => {
    persistDraft();
    scheduleProjectSave();
  },
  { deep: true },
);

watch(contextIndexFingerprint, scheduleContextReindex, { flush: "sync" });

watch(chapterQuery, () => {
  chapterPage.value = 1;
});

watch(chapterPageCount, (count) => {
  if (chapterPage.value > count) chapterPage.value = count;
});

watch(storyboard, (value) => {
  if (!value?.scenes.some((scene) => scene.id === selectedSceneId.value)) {
    selectedSceneId.value = value?.scenes[0]?.id || "";
  }
});

onMounted(async () => {
  hydratingProject.value = true;
  if (import.meta.env.DEV && new URLSearchParams(window.location.search).get("demo") === "layout") {
    const { layoutDemoStoryboard } = await import("./layout-demo");
    storyboard.value = layoutDemoStoryboard();
    sourceInput.value.title = storyboard.value.title;
    selectedPanelId.value = storyboard.value.panels[0]?.id || "";
    selectedCharacterId.value = storyboard.value.characters[0]?.id || "";
    currentView.value = "layout";
    hydratingProject.value = false;
    return;
  }
  try {
    const config = JSON.parse(localStorage.getItem(CONFIG_KEY) || "null");
    if (config) {
      const storedConcurrency = Number(config.generationConcurrency);
      generationConcurrency.value = Number.isInteger(storedConcurrency)
        ? Math.max(1, Math.min(8, storedConcurrency))
        : 2;
      gateway.value = {
        ...gateway.value,
        baseUrl: typeof config.baseUrl === "string" ? config.baseUrl : gateway.value.baseUrl,
        textModel: typeof config.textModel === "string" ? config.textModel : gateway.value.textModel,
        imageModel: typeof config.imageModel === "string" ? config.imageModel : gateway.value.imageModel,
        apiKey: "",
      };
      if (config.embedding && typeof config.embedding === "object") {
        embedding.value = {
          ...embedding.value,
          enabled: config.embedding.enabled !== false,
          provider: config.embedding.provider === "custom" ? "custom" : "nvidia",
          baseUrl: typeof config.embedding.baseUrl === "string" ? config.embedding.baseUrl : embedding.value.baseUrl,
          model: typeof config.embedding.model === "string" ? config.embedding.model : embedding.value.model,
          apiKey: "",
        };
      }
      if (gateway.value.baseUrl) {
        try {
          gateway.value.apiKey = (await loadGatewayApiKey(gateway.value.baseUrl)) || "";
        } catch {
          gateway.value.apiKey = "";
        }
      }
      if (embedding.value.baseUrl) {
        try {
          embedding.value.apiKey = (await loadEmbeddingApiKey(embedding.value.baseUrl)) || "";
        } catch {
          embedding.value.apiKey = "";
        }
      }
    }
    const draft = JSON.parse(localStorage.getItem(DRAFT_KEY) || "null") as ProjectDraft | null;
    if (draft?.input) sourceInput.value = draft.input;
    if (draft?.chapters?.length) {
      chapters.value = draft.chapters.map(hydrateChapter);
      activeChapterId.value = draft.activeChapterId || chapters.value[0].id;
    }
    if (sourceInput.value.sourceType === "novel") {
      if (!chapters.value.length) {
        const chapter = makeChapter("第 1 章", sourceInput.value.sourceText, draft?.storyboard || null);
        chapters.value = [chapter];
        activeChapterId.value = chapter.id;
      }
      sourceInput.value.sourceText = "";
      storyboard.value = activeChapter.value?.storyboard
        ? hydrateStoryboard(activeChapter.value.storyboard)
        : null;
      if (activeChapter.value) activeChapter.value.storyboard = storyboard.value;
      resetStoryboardSelection();
    } else if (draft?.storyboard) {
      storyboard.value = hydrateStoryboard(draft.storyboard);
      resetStoryboardSelection();
    }
    if (draft?.artQuality) artQuality.value = draft.artQuality;
  } catch {
    localStorage.removeItem(DRAFT_KEY);
  }

  if (!isTauri()) {
    hydratingProject.value = false;
    return;
  }
  try {
    projectSummaries.value = await listProjects();
    if (projectSummaries.value.length) {
      const lastProjectId = localStorage.getItem(CURRENT_PROJECT_KEY);
      const target = projectSummaries.value.find((project) => project.id === lastProjectId) || projectSummaries.value[0];
      const storedProject = await loadProject(target.id);
      if (storedProject) applyProject(storedProject);
      else hydratingProject.value = false;
    } else {
      hydratingProject.value = false;
      await saveCurrentProject();
    }
  } catch (error) {
    hydratingProject.value = false;
    showNotice("error", error instanceof Error ? error.message : "项目数据库打开失败");
  }
});
</script>

<template>
  <div class="app-frame">
    <header class="topbar">
      <div class="brand-block">
        <span class="brand-mark"><PanelsTopLeft :size="19" /></span>
        <div>
          <strong>分镜工坊</strong>
          <span>MVP</span>
        </div>
      </div>

      <div class="project-heading">
        <span>{{ sourceInput.title || storyboard?.title || "未命名项目" }}</span>
        <small>{{ savingProject ? "保存中" : sourceInput.sourceType === "novel" ? `${chapters.length} 章${activeChapter ? ` · ${activeChapter.title}` : ""}` : storyboard ? `${storyboard.panels.length} 格分镜` : "剧情" }}</small>
      </div>

      <div class="topbar-actions">
        <span class="connection-state" :class="{ ready: gatewayReady }">
          <i></i>{{ gatewayReady ? "中转站已配置" : "中转站未配置" }}
        </span>
        <button class="icon-button" title="项目库" @click="projectsOpen = true">
          <FolderOpen :size="18" />
        </button>
        <button class="icon-button" title="中转站设置" @click="settingsOpen = true">
          <Settings2 :size="18" />
        </button>
      </div>
    </header>

    <div class="app-body">
      <aside class="sidebar">
        <nav class="workflow-nav" aria-label="创作流程">
          <button :class="{ active: currentView === 'source' }" @click="currentView = 'source'">
            <span class="step-index">1</span>
            <span><b>{{ sourceInput.sourceType === "novel" ? "章节管理" : "原始内容" }}</b><small>{{ sourceInput.sourceType === "novel" ? `${chapters.length} 章 · ${novelTotalLength.toLocaleString()} 字` : sourceLength ? `${sourceLength} 字` : "待输入" }}</small></span>
            <ChevronRight :size="16" />
          </button>
          <button
            :disabled="!storyboard"
            :class="{ active: currentView === 'characters' }"
            @click="storyboard && (currentView = 'characters')"
          >
            <span class="step-index">2</span>
            <span><b>角色设定</b><small>{{ storyboard ? `${storyboard.characters.length} 位角色` : "未提取" }}</small></span>
            <ChevronRight :size="16" />
          </button>
          <button
            :disabled="!storyboard"
            :class="{ active: currentView === 'storyboard' }"
            @click="storyboard && (currentView = 'storyboard')"
          >
            <span class="step-index">3</span>
            <span><b>分镜与画面</b><small>{{ storyboard ? `${completedCount}/${storyboard.panels.length} 已出图` : "未生成" }}</small></span>
            <ChevronRight :size="16" />
          </button>
          <button
            :disabled="!storyboard"
            :class="{ active: currentView === 'layout' }"
            @click="storyboard && (currentView = 'layout')"
          >
            <span class="step-index">4</span>
            <span><b>排版与导出</b><small>{{ storyboard?.comicLayout ? `${storyboard.comicLayout.pages.length} 页` : "待排版" }}</small></span>
            <ChevronRight :size="16" />
          </button>
        </nav>

        <div class="sidebar-status" v-if="storyboard">
          <div class="status-row"><span>出图进度</span><b>{{ completedCount }}/{{ storyboard.panels.length }}</b></div>
          <div class="progress-track"><i :style="{ width: `${(completedCount / storyboard.panels.length) * 100}%` }"></i></div>
          <span v-if="generatingCount">{{ generatingCount }} 个请求处理中</span>
          <span v-else>草稿已自动保存</span>
        </div>
      </aside>

      <main class="workspace">
        <section v-if="currentView === 'source'" class="source-view">
          <div class="workspace-toolbar">
            <div>
              <span class="section-kicker">项目输入</span>
              <h1>{{ sourceInput.sourceType === "novel" ? "小说章节" : "原始内容" }}</h1>
            </div>
            <div class="toolbar-actions">
              <button class="text-button" @click="fillExample"><FileText :size="16" />填入示例</button>
              <button v-if="retrievedContext" class="secondary-button" @click="contextDrawerOpen = true"><Search :size="16" />引用上下文 {{ retrievedContext.items.length }}</button>
              <button class="primary-button" :disabled="generatingStoryboard || !sourceLength" @click="handleCreateStoryboard">
                <LoaderCircle v-if="generatingStoryboard" class="spin" :size="17" />
                <WandSparkles v-else :size="17" />
                {{ generatingStoryboard ? "正在拆解" : sourceInput.sourceType === "novel" ? storyboard ? "重新生成本章" : "生成本章分镜" : storyboard ? "重新生成分镜" : "生成分镜" }}
              </button>
            </div>
          </div>

          <div class="source-layout">
            <div class="writing-area" :class="{ 'novel-writing-area': sourceInput.sourceType === 'novel' }">
              <div class="field-row compact-row">
                <label class="field grow-field">
                  <span>项目标题</span>
                  <input v-model="sourceInput.title" placeholder="自动从内容生成" />
                </label>
                <div class="field source-type-field">
                  <span>内容类型</span>
                  <div class="segmented-control">
                    <button :class="{ selected: sourceInput.sourceType === 'plot' }" @click="setSourceType('plot')">
                      <Sparkles :size="15" />剧情
                    </button>
                    <button :class="{ selected: sourceInput.sourceType === 'novel' }" @click="setSourceType('novel')">
                      <BookOpenText :size="15" />小说
                    </button>
                  </div>
                </div>
              </div>

              <label v-if="sourceInput.sourceType === 'plot'" class="field source-field">
                <span>正文</span>
                <textarea
                  v-model="activeSourceText"
                  maxlength="120000"
                  placeholder="粘贴剧情梗概、短篇小说或单个章节..."
                ></textarea>
                <small>{{ sourceLength.toLocaleString() }} / 120,000</small>
              </label>

              <div v-else class="chapter-workbench">
                <aside class="chapter-browser">
                  <div class="chapter-browser-heading">
                    <div><span>章节</span><b>{{ filteredChapters.length === chapters.length ? chapters.length : `${filteredChapters.length}/${chapters.length}` }}</b></div>
                    <div>
                      <button class="icon-button" title="导入 TXT 或 Markdown" @click="openNovelImport"><Upload :size="16" /></button>
                      <button class="icon-button" title="添加章节" @click="addChapter"><Plus :size="17" /></button>
                    </div>
                    <input ref="novelFileInput" class="hidden-file-input" type="file" accept=".txt,.md,.markdown,text/plain,text/markdown" @change="handleNovelImport" />
                  </div>
                  <label class="chapter-search">
                    <Search :size="14" />
                    <input v-model="chapterQuery" placeholder="搜索章节标题" />
                    <button v-if="chapterQuery" title="清除搜索" @click="chapterQuery = ''"><X :size="13" /></button>
                  </label>
                  <div class="chapter-list">
                    <button
                      v-for="chapter in visibleChapters"
                      :key="chapter.id"
                      :class="{ selected: chapter.id === activeChapterId }"
                      @click="selectChapter(chapter)"
                    >
                      <span>{{ String(chapter.order).padStart(2, "0") }}</span>
                      <div><b>{{ chapter.title }}</b><small>{{ chapter.sourceText.trim().length.toLocaleString() }} 字 · {{ chapterStatus(chapter) }} · {{ chapterIndexLabel(chapter) }}</small></div>
                      <ChevronRight :size="15" />
                    </button>
                  </div>
                  <div v-if="chapterPageCount > 1" class="chapter-pagination">
                    <button class="icon-button" title="上一页" :disabled="chapterPage === 1" @click="chapterPage--"><ArrowLeft :size="15" /></button>
                    <span>{{ chapterRangeStart }}-{{ chapterRangeEnd }} / {{ filteredChapters.length }}</span>
                    <button class="icon-button" title="下一页" :disabled="chapterPage === chapterPageCount" @click="chapterPage++"><ChevronRight :size="15" /></button>
                  </div>
                </aside>

                <section v-if="activeChapter" class="chapter-editor">
                  <div class="chapter-editor-heading">
                    <label class="field">
                      <span>章节标题</span>
                      <input v-model="activeChapter.title" maxlength="200" />
                    </label>
                    <div class="chapter-actions">
                      <button class="icon-button" title="章节上移" :disabled="activeChapter.order === 1" @click="moveChapter(-1)"><ArrowUp :size="16" /></button>
                      <button class="icon-button" title="章节下移" :disabled="activeChapter.order === chapters.length" @click="moveChapter(1)"><ArrowDown :size="16" /></button>
                      <button class="icon-button" title="识别正文中的章节标题" @click="autoSplitActiveChapter"><BookOpenText :size="16" /></button>
                      <button class="icon-button" title="从光标位置拆分" @click="splitChapterAtCursor"><Scissors :size="16" /></button>
                      <button class="icon-button merge-chapter-button" title="合并到上一章" :disabled="activeChapter.order === 1" @click="mergeWithPreviousChapter"><PanelsTopLeft :size="16" /></button>
                      <button class="icon-button danger-icon" title="删除章节" @click="deleteChapter"><Trash2 :size="16" /></button>
                    </div>
                  </div>
                  <label class="field chapter-source-field">
                    <span>章节正文</span>
                    <textarea ref="chapterTextArea" v-model="activeSourceText" maxlength="120000" placeholder="输入本章正文，或从左上角导入整本 TXT..."></textarea>
                    <small>{{ sourceLength.toLocaleString() }} / 120,000</small>
                  </label>
                  <label class="field chapter-summary-field">
                    <span>章节摘要</span>
                    <textarea v-model="activeChapter.summary" rows="2" placeholder="生成分镜后会自动写入，也可以手动补充"></textarea>
                  </label>
                  <details v-if="activeChapter.context" class="chapter-memory">
                    <summary>章节记忆 <span>{{ activeChapter.context.events.length }} 个事件 · {{ activeChapter.context.storyThreads.length }} 条伏笔</span></summary>
                    <label class="field"><span>连续性摘要</span><textarea v-model="activeChapter.context.summary" rows="3"></textarea></label>
                    <div v-if="activeChapter.context.events.length" class="memory-list">
                      <span>剧情事件</span>
                      <textarea v-for="(event, index) in activeChapter.context.events" :key="`event-${index}`" v-model="event.summary" rows="2"></textarea>
                    </div>
                    <div v-if="activeChapter.context.characterStates.length" class="memory-list">
                      <span>角色状态</span>
                      <label v-for="(state, index) in activeChapter.context.characterStates" :key="`character-state-${index}`"><b>{{ state.name || state.characterId }}</b><textarea v-model="state.state" rows="2"></textarea></label>
                    </div>
                    <div v-if="activeChapter.context.sceneStates.length" class="memory-list">
                      <span>场景状态</span>
                      <label v-for="(state, index) in activeChapter.context.sceneStates" :key="`scene-state-${index}`"><b>{{ state.name || state.sceneId }}</b><textarea v-model="state.state" rows="2"></textarea></label>
                    </div>
                    <div v-if="activeChapter.context.storyThreads.length" class="memory-list">
                      <span>伏笔</span>
                      <label v-for="thread in activeChapter.context.storyThreads" :key="thread.id"><select v-model="thread.status"><option value="open">未回收</option><option value="resolved">已回收</option></select><textarea v-model="thread.text" rows="2"></textarea></label>
                    </div>
                  </details>
                </section>
              </div>
            </div>

            <aside class="generation-options">
              <div class="options-heading">
                <h2>生成设置</h2>
                <span>{{ sourceInput.panelCountMode === "auto" ? automaticPanelRange : `${sourceInput.panelCount} 格` }}</span>
              </div>

              <div class="field">
                <span>分镜数量</span>
                <div class="segmented-control panel-count-mode">
                  <button :class="{ selected: sourceInput.panelCountMode !== 'auto' }" @click="sourceInput.panelCountMode = 'fixed'">固定</button>
                  <button :class="{ selected: sourceInput.panelCountMode === 'auto' }" @click="sourceInput.panelCountMode = 'auto'"><Sparkles :size="14" />AI 自动</button>
                </div>
                <div v-if="sourceInput.panelCountMode !== 'auto'" class="stepper">
                  <button title="减少" :disabled="sourceInput.panelCount <= 3" @click="sourceInput.panelCount--"><Minus :size="16" /></button>
                  <b>{{ sourceInput.panelCount }}</b>
                  <button title="增加" :disabled="sourceInput.panelCount >= 64" @click="sourceInput.panelCount++"><Plus :size="16" /></button>
                </div>
                <div v-else class="automatic-panel-count"><Sparkles :size="15" /><b>{{ automaticPanelRange }}</b></div>
              </div>

              <label class="field">
                <span>统一画风</span>
                <textarea v-model="sourceInput.artStyle" class="style-input" rows="4"></textarea>
              </label>

              <div class="field">
                <span>画面比例</span>
                <div class="ratio-options">
                  <button :class="{ selected: sourceInput.aspectRatio === 'landscape' }" @click="sourceInput.aspectRatio = 'landscape'">
                    <i class="ratio-shape landscape"></i><b>横版</b><small>横向构图</small>
                  </button>
                  <button :class="{ selected: sourceInput.aspectRatio === 'portrait' }" @click="sourceInput.aspectRatio = 'portrait'">
                    <i class="ratio-shape portrait"></i><b>竖版</b><small>纵向构图</small>
                  </button>
                  <button :class="{ selected: sourceInput.aspectRatio === 'square' }" @click="sourceInput.aspectRatio = 'square'">
                    <i class="ratio-shape square"></i><b>方形</b><small>1:1 构图</small>
                  </button>
                </div>
              </div>

              <div class="field">
                <span>输出尺寸</span>
                <div class="segmented-control resolution-options">
                  <button :class="{ selected: (sourceInput.imageSizePreset || '1k') === '1k' }" @click="sourceInput.imageSizePreset = '1k'">1K 省钱</button>
                  <button :class="{ selected: sourceInput.imageSizePreset === '2k' }" @click="sourceInput.imageSizePreset = '2k'">2K</button>
                  <button :class="{ selected: sourceInput.imageSizePreset === 'custom' }" @click="sourceInput.imageSizePreset = 'custom'">自定义</button>
                </div>
                <div v-if="sourceInput.imageSizePreset === 'custom'" class="custom-size-inputs">
                  <label><span>宽</span><input v-model.number="sourceInput.imageWidth" type="number" min="16" max="3840" step="16" /></label>
                  <X :size="14" />
                  <label><span>高</span><input v-model.number="sourceInput.imageHeight" type="number" min="16" max="3840" step="16" /></label>
                </div>
                <div class="submitted-image-size" :class="{ invalid: imageSizeError }">
                  <span>实际请求</span><b>{{ imageSize.replace('x', ' × ') }}</b>
                </div>
                <small v-if="imageSizeError" class="field-error">{{ imageSizeError }}</small>
              </div>

              <div class="gateway-summary" :class="{ ready: gatewayReady }">
                <span><i></i>{{ gatewayReady ? gateway.imageModel : "尚未配置中转站" }}</span>
                <button @click="settingsOpen = true">{{ gatewayReady ? "修改" : "配置" }}</button>
              </div>
              <div v-if="sourceInput.sourceType === 'novel'" class="rag-summary" :class="{ ready: contextIndex?.status === 'ready' }">
                <div>
                  <span>上下文索引</span>
                  <b>{{ indexingContext ? "索引中" : contextIndex?.message || (embedding.enabled ? "待建立" : "已关闭") }}</b>
                  <small v-if="contextIndex?.totalChunks">{{ contextIndex.indexedChunks }}/{{ contextIndex.totalChunks }} 个切片<span v-if="contextIndex.dimensions"> · {{ contextIndex.dimensions }} 维</span></small>
                </div>
                <button v-if="indexingContext" class="icon-button" title="停止索引" @click="stopContextIndex"><CircleStop :size="16" /></button>
                <button v-else class="icon-button" title="重新建立索引" :disabled="!embedding.enabled" @click="startContextIndex(true)"><RefreshCw :size="16" /></button>
              </div>
            </aside>
          </div>
        </section>

        <section v-else-if="currentView === 'characters' && storyboard" class="characters-view">
          <div class="workspace-toolbar character-toolbar">
            <div>
              <button class="back-button" @click="currentView = 'source'"><ArrowLeft :size="15" />原始内容</button>
              <span class="section-kicker">角色资产</span>
              <h1>角色设定</h1>
            </div>
            <div class="toolbar-actions">
              <button class="secondary-button" @click="addCharacter"><UserPlus :size="17" />添加角色</button>
              <button class="primary-button" @click="currentView = 'storyboard'">进入分镜<ChevronRight :size="17" /></button>
            </div>
          </div>

          <div class="character-layout">
            <aside class="character-browser">
              <div class="character-browser-heading">
                <span>项目角色</span><b>{{ storyboard.characters.length }}/8</b>
              </div>
              <div class="character-list">
                <button
                  v-for="character in storyboard.characters"
                  :key="character.id"
                  :class="{ selected: character.id === selectedCharacterId }"
                  @click="selectedCharacterId = character.id"
                >
                  <span class="character-avatar">
                    <img v-if="character.referenceImages[0]?.imageUrl" :src="character.referenceImages[0].imageUrl" :alt="character.name" />
                    <b v-else>{{ character.name.slice(0, 1) }}</b>
                  </span>
                  <span class="character-list-copy">
                    <strong>{{ character.name }}</strong>
                    <small>{{ character.role === "main" ? "主角" : "配角" }} · {{ character.referenceImages.length }} 张参考</small>
                  </span>
                  <Lock v-if="character.locked" :size="14" />
                  <ChevronRight v-else :size="15" />
                </button>
              </div>
            </aside>

            <section v-if="selectedCharacter" class="character-editor">
              <div class="character-editor-heading">
                <div>
                  <span>{{ selectedCharacter.role === "main" ? "主要角色" : "次要角色" }}</span>
                  <h2>{{ selectedCharacter.name }}</h2>
                </div>
                <div class="inspector-actions">
                  <button :title="selectedCharacter.locked ? '解除锁定' : '锁定角色'" @click="selectedCharacter.locked = !selectedCharacter.locked">
                    <LockOpen v-if="selectedCharacter.locked" :size="16" /><Lock v-else :size="16" />
                  </button>
                  <button title="删除角色" @click="deleteCharacter(selectedCharacter)"><Trash2 :size="16" /></button>
                </div>
              </div>

              <div class="character-fields">
                <label class="field"><span>角色名称</span><input v-model="selectedCharacter.name" /></label>
                <div class="field">
                  <span>角色类型</span>
                  <div class="segmented-control character-role-control">
                    <button :class="{ selected: selectedCharacter.role === 'main' }" @click="selectedCharacter.role = 'main'">主角</button>
                    <button :class="{ selected: selectedCharacter.role === 'supporting' }" @click="selectedCharacter.role = 'supporting'">配角</button>
                  </div>
                </div>
                <label class="field character-description-field">
                  <span>固定外观</span>
                  <textarea v-model="selectedCharacter.description" rows="7"></textarea>
                </label>
              </div>

              <div class="reference-section">
                <div class="reference-heading">
                  <div><span>角色参考图</span><b>{{ selectedCharacter.referenceImages.length }}/4</b></div>
                  <div>
                    <button class="secondary-button" :disabled="selectedCharacter.referenceImages.length >= 4" @click="openReferenceUpload">
                      <Upload :size="16" />上传图片
                    </button>
                    <button
                      class="primary-button"
                      :disabled="selectedCharacter.referenceImages.length >= 4 || selectedCharacter.referenceStatus === 'generating'"
                      @click="generateCharacterReference(selectedCharacter)"
                    >
                      <LoaderCircle v-if="selectedCharacter.referenceStatus === 'generating'" class="spin" :size="16" />
                      <Sparkles v-else :size="16" />
                      {{ selectedCharacter.referenceStatus === "generating" ? "生成中" : "生成多视图" }}
                    </button>
                    <input ref="characterFileInput" class="hidden-file-input" type="file" accept="image/png,image/jpeg,image/webp" multiple @change="handleReferenceUpload" />
                  </div>
                </div>

                <div class="reference-grid">
                  <figure v-for="reference in selectedCharacter.referenceImages" :key="reference.id" class="reference-card">
                    <img :src="reference.imageUrl" :alt="reference.label" />
                    <figcaption>
                      <input v-model="reference.label" />
                      <button title="删除参考图" @click="removeReferenceImage(selectedCharacter, reference.id)"><Trash2 :size="15" /></button>
                    </figcaption>
                  </figure>
                  <button v-if="selectedCharacter.referenceImages.length < 4" class="reference-add" title="上传参考图" @click="openReferenceUpload">
                    <Plus :size="22" /><span>添加参考图</span>
                  </button>
                </div>
                <div v-if="selectedCharacter.referenceError" class="inline-error"><AlertCircle :size="15" />{{ selectedCharacter.referenceError }}</div>
              </div>
            </section>

            <div v-else class="character-empty"><UserPlus :size="24" /><span>添加角色</span></div>
          </div>
        </section>

        <section v-else-if="currentView === 'storyboard' && storyboard" class="storyboard-view">
          <div class="workspace-toolbar storyboard-toolbar">
            <div>
              <button class="back-button" @click="currentView = 'characters'"><ArrowLeft :size="15" />角色设定</button>
              <h1>{{ storyboard.title }}</h1>
              <p>{{ storyboard.logline }}</p>
            </div>
            <div class="toolbar-actions">
              <label class="quality-control">
                <span>质量</span>
                <select v-model="artQuality">
                  <option value="low">低</option>
                  <option value="medium">中</option>
                  <option value="high">高</option>
                </select>
              </label>
              <button class="icon-button bordered" title="导出项目 JSON" @click="exportProject"><Download :size="17" /></button>
              <button v-if="retrievedContext" class="secondary-button" @click="contextDrawerOpen = true"><Search :size="16" />引用上下文 {{ retrievedContext.items.length }}</button>
              <button class="secondary-button" @click="currentView = 'layout'">进入排版<ChevronRight :size="17" /></button>
              <button v-if="generatingAll" class="danger-button" @click="stopGenerateAll"><CircleStop :size="17" />停止排队</button>
              <button v-else class="primary-button" @click="handleGenerateAll"><Sparkles :size="17" />生成全部画面</button>
            </div>
          </div>

          <div v-if="storyboard.characters.length" class="character-strip">
            <span class="strip-label">角色</span>
            <button v-for="character in storyboard.characters" :key="character.id" class="character-item" @click="selectedCharacterId = character.id; currentView = 'characters'">
              <span>
                <img v-if="character.referenceImages[0]?.imageUrl" :src="character.referenceImages[0].imageUrl" :alt="character.name" />
                <template v-else>{{ character.name.slice(0, 1) }}</template>
              </span>
              <div><b>{{ character.name }}</b><small>{{ character.description }}</small></div>
            </button>
          </div>

          <div class="storyboard-layout">
            <div class="scene-board">
              <section
                v-for="scene in storyboard.scenes"
                :key="scene.id"
                class="scene-row"
                :class="{ selected: selectedScene?.id === scene.id }"
                @dragover.prevent
                @drop="draggedSceneId ? moveSceneTo(draggedSceneId, scene.id) : movePanelToSceneEnd(draggedPanelId, scene.id)"
              >
                <article
                  class="scene-lead"
                  @click="selectedSceneId = scene.id"
                  @dragover.prevent
                  @drop.stop="draggedSceneId ? moveSceneTo(draggedSceneId, scene.id) : movePanelToSceneEnd(draggedPanelId, scene.id)"
                >
                  <button class="scene-drag" title="拖动场景排序" draggable="true" @dragstart.stop="draggedSceneId = scene.id" @dragend="draggedSceneId = ''"><GripVertical :size="16" /></button>
                  <button class="scene-thumbnail" title="上传场景参考图" @click.stop="openSceneUpload(scene)">
                    <img v-if="scene.referenceImages[0]?.imageUrl" :src="scene.referenceImages[0].imageUrl" :alt="scene.name" />
                    <Upload v-else :size="18" />
                    <small v-if="scene.referenceImages.length">{{ scene.referenceImages.length }}</small>
                  </button>
                  <div>
                    <input v-model="scene.name" aria-label="场景名称" @input="renameScene(scene)" />
                    <span>{{ storyboard.panels.filter((panel) => panel.sceneId === scene.id).length }} 个分镜</span>
                  </div>
                  <button class="scene-delete" title="删除场景" @click.stop="deleteScene(scene)"><Trash2 :size="14" /></button>
                </article>

                <div class="scene-panel-list">
                  <article
                    v-for="panel in storyboard.panels.filter((panel) => panel.sceneId === scene.id)"
                    :key="panel.id"
                    class="panel-card"
                    :class="{ selected: panel.id === selectedPanelId }"
                    draggable="true"
                    @click="selectedPanelId = panel.id; selectedSceneId = scene.id"
                    @dragstart.stop="draggedPanelId = panel.id"
                    @dragend="draggedPanelId = ''"
                    @dragover.prevent
                    @drop.stop="dropPanelOnPanel(draggedPanelId, panel.id, scene.id)"
                  >
                    <div class="panel-image" :class="sourceInput.aspectRatio">
                      <img v-if="panel.imageUrl" :src="panel.imageUrl" :alt="panel.visual" />
                      <div v-else-if="panel.imageStatus === 'generating'" class="image-state generating"><LoaderCircle class="spin" :size="25" /><span>生成中</span></div>
                      <div v-else-if="panel.imageStatus === 'queued'" class="image-state"><span>等待生成</span></div>
                      <div v-else-if="panel.imageStatus === 'error'" class="image-state error"><AlertCircle :size="22" /><span>生成失败</span></div>
                      <div v-else class="image-state"><ImageIcon :size="23" /><span>尚未出图</span></div>
                      <span class="panel-number">{{ String(panel.order).padStart(2, "0") }}</span>
                      <button v-if="panel.imageUrl" class="regenerate-overlay" title="重新生成" @click.stop="generatePanel(panel)"><RefreshCw :size="16" /></button>
                    </div>
                    <div class="panel-card-body">
                      <div><span><GripVertical :size="12" />{{ panel.scene }}</span><b>{{ panel.shotType }}</b></div>
                      <p>{{ panel.visual || "等待补充画面描述" }}</p>
                      <blockquote v-if="panel.dialogue">“{{ panel.dialogue }}”</blockquote>
                    </div>
                  </article>
                  <button class="add-panel-card" @click="addPanel(scene.id)"><Plus :size="20" /><span>添加分镜</span></button>
                </div>
              </section>
              <button class="add-scene-row" @click="addScene"><Plus :size="18" /><span>添加场景</span></button>
              <input ref="sceneFileInput" class="hidden-file-input" type="file" accept="image/png,image/jpeg,image/webp" multiple @change="handleSceneUpload" />
            </div>

            <aside v-if="selectedPanel" class="inspector">
              <div class="inspector-heading">
                <div><span>镜头 {{ String(selectedPanel.order).padStart(2, "0") }}</span><b>{{ selectedPanel.shotType }}</b></div>
                <div class="inspector-actions">
                  <button title="上移" :disabled="selectedPanel.order === 1" @click="movePanel(selectedPanel, -1)"><ArrowUp :size="15" /></button>
                  <button title="下移" :disabled="selectedPanel.order === storyboard.panels.length" @click="movePanel(selectedPanel, 1)"><ArrowDown :size="15" /></button>
                  <button title="删除" @click="deletePanel(selectedPanel)"><Trash2 :size="15" /></button>
                </div>
              </div>

              <label class="field"><span>所属场景</span><select v-model="selectedPanel.sceneId" @change="syncPanelScene(selectedPanel)"><option v-for="scene in storyboard.scenes" :key="scene.id" :value="scene.id">{{ scene.name }}</option></select></label>
              <label class="field"><span>景别 / 机位</span><input v-model="selectedPanel.shotType" /></label>
              <div v-if="storyboard.characters.length" class="field panel-character-field">
                <span>出场角色</span>
                <div class="panel-character-options">
                  <label v-for="character in storyboard.characters" :key="character.id" :class="{ selected: selectedPanel.characterIds.includes(character.id) }">
                    <input
                      type="checkbox"
                      :checked="selectedPanel.characterIds.includes(character.id)"
                      @change="togglePanelCharacter(selectedPanel, character.id)"
                    />
                    <span>{{ character.name.slice(0, 1) }}</span><b>{{ character.name }}</b>
                  </label>
                </div>
              </div>
              <label class="field"><span>画面</span><textarea v-model="selectedPanel.visual" rows="4"></textarea></label>
              <div class="two-fields">
                <label class="field"><span>旁白</span><textarea v-model="selectedPanel.narration" rows="3"></textarea></label>
                <label class="field"><span>对白</span><textarea v-model="selectedPanel.dialogue" rows="3"></textarea></label>
              </div>
              <label class="field prompt-field"><span>生图提示词</span><textarea v-model="selectedPanel.imagePrompt" rows="10"></textarea></label>

              <div v-if="selectedPanel.imageError" class="inline-error"><AlertCircle :size="15" />{{ selectedPanel.imageError }}</div>
              <button
                class="primary-button inspector-generate"
                :disabled="selectedPanel.imageStatus === 'generating'"
                @click="generatePanel(selectedPanel)"
              >
                <LoaderCircle v-if="selectedPanel.imageStatus === 'generating'" class="spin" :size="17" />
                <RefreshCw v-else-if="selectedPanel.imageUrl" :size="17" />
                <Sparkles v-else :size="17" />
                {{ selectedPanel.imageStatus === "generating" ? "生成中" : selectedPanel.imageUrl ? "重新生成此格" : "生成此格画面" }}
              </button>
            </aside>
          </div>
        </section>
        <ComicLayoutEditor
          v-else-if="currentView === 'layout' && storyboard"
          :storyboard="storyboard"
          @back="currentView = 'storyboard'"
          @notice="showNotice"
        />
      </main>
    </div>

    <div v-if="projectsOpen" class="modal-backdrop" @mousedown.self="projectsOpen = false">
      <section class="settings-modal projects-modal" role="dialog" aria-modal="true" aria-labelledby="projects-title">
        <div class="modal-heading">
          <div><span>SQLite 项目库</span><h2 id="projects-title">所有项目</h2></div>
          <button class="icon-button" title="关闭" @click="projectsOpen = false"><X :size="18" /></button>
        </div>

        <div class="projects-toolbar">
          <span>{{ projectSummaries.length }} 个项目</span>
          <button class="primary-button" :disabled="loadingProject" @click="createNewProject()"><Plus :size="17" />新建项目</button>
        </div>

        <div class="projects-list">
          <article v-for="project in projectSummaries" :key="project.id" :class="{ current: project.id === currentProjectId }">
            <button class="project-open-button" :disabled="loadingProject" @click="openStoredProject(project.id)">
              <span class="project-type-mark">{{ project.sourceType === "novel" ? "文" : "剧" }}</span>
              <span class="project-list-copy">
                <strong>{{ project.title }}</strong>
                <small>{{ project.sourceType === "novel" ? "小说" : "剧情" }} · {{ project.panelCount }} 格 · {{ project.characterCount }} 位角色 · {{ project.completedCount }} 张画面</small>
              </span>
              <time>{{ formatProjectTime(project.updatedAt) }}</time>
            </button>
            <button class="project-delete-button" title="删除项目" @click="removeStoredProject(project)"><Trash2 :size="16" /></button>
          </article>
          <div v-if="!projectSummaries.length" class="projects-empty"><FolderOpen :size="24" /><span>暂无项目</span></div>
        </div>

        <div class="modal-footer projects-footer">
          <span>项目内容与图片自动保存在本机 SQLite</span>
          <button class="secondary-button" @click="projectsOpen = false">关闭</button>
        </div>
      </section>
    </div>

    <div v-if="settingsOpen" class="modal-backdrop" @mousedown.self="settingsOpen = false">
      <section class="settings-modal" role="dialog" aria-modal="true" aria-labelledby="settings-title">
        <div class="modal-heading">
          <div><span>模型连接</span><h2 id="settings-title">模型与上下文检索</h2></div>
          <button class="icon-button" title="关闭" @click="settingsOpen = false"><X :size="18" /></button>
        </div>

        <div class="settings-form">
          <div class="settings-section-heading"><span>生成模型</span><small>文字拆解与画面生成</small></div>
          <label class="field"><span>Base URL</span><input v-model.trim="gateway.baseUrl" placeholder="https://your-gateway.example/v1" /></label>
          <label class="field">
            <span>API Key</span>
            <div class="secret-input">
              <input v-model="gateway.apiKey" :type="showApiKey ? 'text' : 'password'" placeholder="sk-..." autocomplete="off" />
              <button :title="showApiKey ? '隐藏密钥' : '显示密钥'" @click="showApiKey = !showApiKey">
                <EyeOff v-if="showApiKey" :size="17" /><Eye v-else :size="17" />
              </button>
            </div>
          </label>
          <div class="two-fields">
            <label class="field"><span>文字模型</span><input v-model.trim="gateway.textModel" /></label>
            <label class="field"><span>生图模型</span><input v-model.trim="gateway.imageModel" /></label>
          </div>
          <label class="field">
            <span>批量出图并发数</span>
            <select v-model.number="generationConcurrency">
              <option v-for="count in 8" :key="count" :value="count">{{ count }} 个请求</option>
            </select>
            <small>设置会在下一次“生成全部画面”时生效</small>
          </label>
          <div class="settings-section-heading"><span>上下文检索</span><small>小说章节使用本地 RAG</small></div>
          <label class="toggle-field"><input v-model="embedding.enabled" type="checkbox" /><span><b>启用检索式上下文</b><small>后台增量索引，生成失败时自动降级</small></span></label>
          <template v-if="embedding.enabled">
            <div class="two-fields">
              <label class="field"><span>服务类型</span><select v-model="embedding.provider"><option value="nvidia">NVIDIA NIM</option><option value="custom">兼容接口</option></select></label>
              <label class="field"><span>向量模型</span><input v-model.trim="embedding.model" /></label>
            </div>
            <label class="field"><span>Embedding Base URL</span><input v-model.trim="embedding.baseUrl" placeholder="https://integrate.api.nvidia.com/v1" /></label>
            <label class="field">
              <span>Embedding API Key</span>
              <div class="secret-input">
                <input v-model="embedding.apiKey" :type="showEmbeddingApiKey ? 'text' : 'password'" placeholder="nvapi-..." autocomplete="off" />
                <button :title="showEmbeddingApiKey ? '隐藏密钥' : '显示密钥'" @click="showEmbeddingApiKey = !showEmbeddingApiKey"><EyeOff v-if="showEmbeddingApiKey" :size="17" /><Eye v-else :size="17" /></button>
              </div>
            </label>
          </template>
        </div>

        <div v-if="gatewayMessage" class="connection-result" :class="gatewayStatus">
          <Check v-if="gatewayStatus === 'success'" :size="16" />
          <AlertCircle v-else :size="16" />
          {{ gatewayMessage }}
        </div>
        <div v-if="embeddingMessage" class="connection-result" :class="embeddingStatus">
          <Check v-if="embeddingStatus === 'success'" :size="16" />
          <AlertCircle v-else :size="16" />
          {{ embeddingMessage }}
        </div>

        <div class="modal-footer">
          <span>两个 API Key 分别保存在 Windows 凭据管理器</span>
          <div>
            <button class="secondary-button" :disabled="testingGateway" @click="handleGatewayTest">
              <LoaderCircle v-if="testingGateway" class="spin" :size="16" />
              <RefreshCw v-else :size="16" />测试连接
            </button>
            <button class="secondary-button" :disabled="testingEmbedding || !embedding.enabled" @click="handleEmbeddingTest">
              <LoaderCircle v-if="testingEmbedding" class="spin" :size="16" />
              <Search v-else :size="16" />测试向量
            </button>
            <button class="primary-button" @click="saveSettings">保存配置</button>
          </div>
        </div>
      </section>
    </div>

    <div v-if="contextDrawerOpen && retrievedContext" class="modal-backdrop" @mousedown.self="contextDrawerOpen = false">
      <section class="settings-modal context-modal" role="dialog" aria-modal="true" aria-labelledby="context-title">
        <div class="modal-heading">
          <div><span>{{ retrievedContext.fallback ? "连续性降级" : "本地语义检索" }}</span><h2 id="context-title">本次引用上下文</h2></div>
          <button class="icon-button" title="关闭" @click="contextDrawerOpen = false"><X :size="18" /></button>
        </div>
        <div class="context-result-summary" :class="{ fallback: retrievedContext.fallback }"><AlertCircle v-if="retrievedContext.fallback" :size="16" /><Check v-else :size="16" />{{ retrievedContext.message }}</div>
        <div class="context-result-list">
          <article v-for="item in retrievedContext.items" :key="item.id">
            <div><b>第 {{ item.chapterOrder }} 章 · {{ item.chapterTitle }}</b><span>{{ item.contentType }}<template v-if="!retrievedContext.fallback"> · {{ Math.round(item.score * 100) }}%</template></span></div>
            <p>{{ item.text }}</p>
          </article>
          <div v-if="!retrievedContext.items.length" class="projects-empty"><Search :size="22" /><span>本章没有可引用的历史上下文</span></div>
        </div>
        <div class="modal-footer"><span>当前正文始终优先于历史上下文</span><button class="primary-button" @click="contextDrawerOpen = false">关闭</button></div>
      </section>
    </div>

    <Transition name="toast">
      <div v-if="notice" class="toast" :class="notice.type">
        <Check v-if="notice.type === 'success'" :size="17" />
        <AlertCircle v-else :size="17" />
        {{ notice.message }}
      </div>
    </Transition>
  </div>
</template>
