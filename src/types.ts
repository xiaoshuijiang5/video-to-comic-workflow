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
export type WorkspaceView = "source" | "characters" | "storyboard";

export type StoryboardInput = {
  title: string;
  sourceText: string;
  sourceType: SourceType;
  panelCount: number;
  artStyle: string;
  aspectRatio: AspectRatio;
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

export type StoryboardPanel = {
  id: string;
  order: number;
  scene: string;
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

export type Storyboard = {
  title: string;
  logline: string;
  characters: Character[];
  panels: StoryboardPanel[];
};

export type NovelChapter = {
  id: string;
  order: number;
  title: string;
  sourceText: string;
  summary: string;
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
