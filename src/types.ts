export type GatewayConfig = {
  baseUrl: string;
  apiKey: string;
  textModel: string;
  imageModel: string;
};

export type SourceType = "plot" | "novel";
export type AspectRatio = "square" | "landscape" | "portrait";
export type ImageQuality = "low" | "medium" | "high";
export type ImageStatus = "idle" | "queued" | "generating" | "done" | "error";
export type CharacterRole = "main" | "supporting";
export type WorkspaceView = "source" | "characters" | "storyboard" | "layout";
export type ReadingDirection = "rtl" | "ltr";
export type PagePreset = "b5" | "a4" | "digital";
export type ComicTextType = "dialogue" | "thought" | "narration" | "sfx";
export type TextAlign = "left" | "center" | "right";

export type StoryboardInput = {
  title: string;
  sourceText: string;
  sourceType: SourceType;
  panelCount: number;
  panelCountMode?: "fixed" | "auto";
  artStyle: string;
  aspectRatio: AspectRatio;
  imageSizePreset?: "1k" | "2k" | "custom";
  imageWidth?: number;
  imageHeight?: number;
};

export type Character = {
  id: string;
  name: string;
  description: string;
  role: CharacterRole;
  locked: boolean;
  referenceImages: CharacterReferenceImage[];
  referenceStatus: "idle" | "generating" | "error";
  referenceError: string;
};

export type CharacterReferenceImage = {
  id: string;
  label: string;
  imageUrl: string;
};

export type EmbeddingConfig = {
  enabled: boolean;
  provider: "nvidia" | "custom";
  baseUrl: string;
  apiKey: string;
  model: string;
};

export type ContextEvent = {
  summary: string;
  characterIds: string[];
  sceneIds: string[];
};

export type CharacterState = {
  characterId: string;
  name: string;
  state: string;
};

export type SceneState = {
  sceneId: string;
  name: string;
  state: string;
};

export type StoryThread = {
  id: string;
  text: string;
  status: "open" | "resolved";
};

export type ChapterContext = {
  summary: string;
  events: ContextEvent[];
  characterStates: CharacterState[];
  sceneStates: SceneState[];
  storyThreads: StoryThread[];
  endingPanelIds: string[];
};

export type RetrievedContextItem = {
  id: string;
  chapterId: string;
  chapterOrder: number;
  chapterTitle: string;
  contentType: string;
  text: string;
  score: number;
  characterIds: string[];
  sceneIds: string[];
};

export type RetrievalResult = {
  items: RetrievedContextItem[];
  fallback: boolean;
  message: string;
};

export type ChapterIndexStatus = {
  chapterId: string;
  status: "indexed" | "pending";
  indexedChunks: number;
  totalChunks: number;
};

export type ContextIndexStatus = {
  status: "disabled" | "idle" | "indexing" | "ready" | "pending" | "error";
  indexedChunks: number;
  totalChunks: number;
  dimensions: number | null;
  message: string;
  chapters: ChapterIndexStatus[];
};

export type Scene = {
  id: string;
  name: string;
  description: string;
  referenceImages: CharacterReferenceImage[];
};

export type StoryboardPanel = {
  id: string;
  order: number;
  scene: string;
  sceneId: string;
  shotType: string;
  visual: string;
  narration: string;
  dialogue: string;
  characterIds: string[];
  imagePrompt: string;
  imageUrl: string;
  imageStatus: ImageStatus;
  imageError: string;
};

export type ComicTextBox = {
  id: string;
  type: ComicTextType;
  text: string;
  speakerCharacterId: string;
  x: number;
  y: number;
  width: number;
  height: number;
  fontSize: number;
  align: TextAlign;
  tailDirection: "none" | "left" | "right" | "up" | "down";
  order: number;
  backgroundColor?: string;
  borderColor?: string;
  textColor?: string;
  writingMode?: "horizontal" | "vertical";
  charactersPerLine?: number;
  verticalColumns?: number;
};

export type PanelPlacement = {
  id: string;
  panelId: string;
  x: number;
  y: number;
  width: number;
  height: number;
  crop: {
    zoom: number;
    focusX: number;
    focusY: number;
  };
  textBoxes: ComicTextBox[];
};

export type ComicPage = {
  id: string;
  order: number;
  templateId: string;
  placements: PanelPlacement[];
};

export type ComicLayout = {
  version: 1;
  preset: PagePreset;
  widthMm: number;
  heightMm: number;
  dpi: number;
  readingDirection: ReadingDirection;
  bleedMm: number;
  safeMarginMm: number;
  webtoonWidth: number;
  webtoonGap: number;
  pages: ComicPage[];
};

export type Storyboard = {
  title: string;
  logline: string;
  characters: Character[];
  scenes: Scene[];
  panels: StoryboardPanel[];
  comicLayout?: ComicLayout;
};

export type NovelChapter = {
  id: string;
  order: number;
  title: string;
  sourceText: string;
  summary: string;
  context?: ChapterContext;
  storyboard: Storyboard | null;
};

export type ProjectDraft = {
  input: StoryboardInput;
  storyboard: Storyboard | null;
  artQuality: ImageQuality;
  chapters?: NovelChapter[];
  activeChapterId?: string;
};

export type ProjectDocument = ProjectDraft & {
  id: string;
  currentView: WorkspaceView;
  chapters: NovelChapter[];
  activeChapterId: string;
};

export type ProjectSummary = {
  id: string;
  title: string;
  sourceType: SourceType;
  panelCount: number;
  characterCount: number;
  completedCount: number;
  createdAt: number;
  updatedAt: number;
};
