import type {
  ComicLayout,
  ComicPage,
  ComicTextBox,
  PagePreset,
  PanelPlacement,
  ReadingDirection,
  Storyboard,
  StoryboardPanel,
} from "./types";

export type Rect = Pick<PanelPlacement, "x" | "y" | "width" | "height">;

export const PAGE_PRESETS: Record<PagePreset, { label: string; widthMm: number; heightMm: number }> = {
  b5: { label: "B5 176 x 250 mm", widthMm: 176, heightMm: 250 },
  a4: { label: "A4 210 x 297 mm", widthMm: 210, heightMm: 297 },
  digital: { label: "数字 1600 x 2400 px", widthMm: 160, heightMm: 240 },
};

const GUTTER = 0.018;
const MARGIN = 0.035;

function rect(x: number, y: number, width: number, height: number): Rect {
  return { x, y, width, height };
}

export const PAGE_TEMPLATES: Record<string, { label: string; slots: Rect[] }> = {
  "one-hero": { label: "1 格 · 满页", slots: [rect(MARGIN, MARGIN, 1 - MARGIN * 2, 1 - MARGIN * 2)] },
  "two-horizontal": {
    label: "2 格 · 上下",
    slots: [rect(MARGIN, MARGIN, 1 - MARGIN * 2, 0.455), rect(MARGIN, 0.51, 1 - MARGIN * 2, 0.455)],
  },
  "three-feature": {
    label: "3 格 · 主画面",
    slots: [
      rect(MARGIN, MARGIN, 1 - MARGIN * 2, 0.54),
      rect(MARGIN, 0.595, 0.456, 0.37),
      rect(0.509, 0.595, 0.456, 0.37),
    ],
  },
  "four-grid": {
    label: "4 格 · 标准",
    slots: [
      rect(MARGIN, MARGIN, 0.456, 0.456), rect(0.509, MARGIN, 0.456, 0.456),
      rect(MARGIN, 0.509, 0.456, 0.456), rect(0.509, 0.509, 0.456, 0.456),
    ],
  },
  "five-rhythm": {
    label: "5 格 · 节奏",
    slots: [
      rect(MARGIN, MARGIN, 0.456, 0.30), rect(0.509, MARGIN, 0.456, 0.30),
      rect(MARGIN, 0.353, 1 - MARGIN * 2, 0.30),
      rect(MARGIN, 0.706, 0.456, 0.259), rect(0.509, 0.706, 0.456, 0.259),
    ],
  },
  "six-grid": {
    label: "6 格 · 密集",
    slots: [0, 1, 2].flatMap((row) => [
      rect(MARGIN, MARGIN + row * 0.31, 0.456, 0.292),
      rect(0.509, MARGIN + row * 0.31, 0.456, 0.292),
    ]),
  },
};

function uid(prefix: string) {
  return `${prefix}-${crypto.randomUUID()}`;
}

export function defaultTextBoxColors(type: ComicTextBox["type"]) {
  return type === "sfx"
    ? { backgroundColor: "#ffffff", borderColor: "#ffffff", textColor: "#111111" }
    : { backgroundColor: "#ffffff", borderColor: "#111111", textColor: "#111111" };
}

export function readingOrder<T extends Rect>(items: T[], direction: ReadingDirection): T[] {
  return [...items].sort((a, b) => {
    const rowDelta = a.y - b.y;
    if (Math.abs(rowDelta) > 0.08) return rowDelta;
    return direction === "rtl" ? b.x - a.x : a.x - b.x;
  });
}

function textBox(type: ComicTextBox["type"], text: string, index: number): ComicTextBox {
  const narration = type === "narration";
  return {
    id: uid("text"),
    type,
    text,
    speakerCharacterId: "",
    x: narration ? 0.06 : index % 2 ? 0.52 : 0.06,
    y: narration ? 0.05 : 0.08 + Math.floor(index / 2) * 0.24,
    width: narration ? 0.88 : 0.42,
    height: narration ? 0.18 : 0.28,
    fontSize: narration ? 30 : 28,
    align: narration ? "left" : "center",
    tailDirection: narration ? "none" : index % 2 ? "right" : "left",
    order: index + 1,
    ...defaultTextBoxColors(type),
    writingMode: "horizontal",
    charactersPerLine: 0,
    verticalColumns: 0,
  };
}

export function automaticTextBoxes(panel: StoryboardPanel): ComicTextBox[] {
  const boxes: ComicTextBox[] = [];
  if (panel.narration.trim()) boxes.push(textBox("narration", panel.narration.trim(), boxes.length));
  if (panel.dialogue.trim()) {
    const lines = panel.dialogue.split(/\n+/).map((line) => line.trim()).filter(Boolean);
    lines.forEach((line) => boxes.push(textBox("dialogue", line, boxes.length)));
  }
  return boxes;
}

function placement(panel: StoryboardPanel, bounds: Rect): PanelPlacement {
  return {
    id: uid("placement"),
    panelId: panel.id,
    ...bounds,
    crop: { zoom: 1, focusX: 0, focusY: 0 },
    textBoxes: automaticTextBoxes(panel),
  };
}

export function createPage(panels: StoryboardPanel[], order: number, templateId?: string): ComicPage {
  const resolvedTemplate = templateId || (panels.length === 4 ? "four-grid" : Object.keys(PAGE_TEMPLATES)[Math.max(0, panels.length - 1)]);
  const template = PAGE_TEMPLATES[resolvedTemplate] || PAGE_TEMPLATES["four-grid"];
  return {
    id: uid("page"),
    order,
    templateId: resolvedTemplate,
    placements: template.slots.map((slot, index) => {
      const panel = panels[index];
      return panel ? placement(panel, slot) : {
        id: uid("placement"), panelId: "", ...slot,
        crop: { zoom: 1, focusX: 0, focusY: 0 }, textBoxes: [],
      };
    }),
  };
}

export function createDefaultComicLayout(storyboard: Storyboard): ComicLayout {
  const pages: ComicPage[] = [];
  for (let index = 0; index < storyboard.panels.length; index += 4) {
    pages.push(createPage(storyboard.panels.slice(index, index + 4), pages.length + 1, "four-grid"));
  }
  return {
    version: 1,
    preset: "b5",
    widthMm: PAGE_PRESETS.b5.widthMm,
    heightMm: PAGE_PRESETS.b5.heightMm,
    dpi: 300,
    readingDirection: "rtl",
    bleedMm: 3,
    safeMarginMm: 5,
    webtoonWidth: 1280,
    webtoonGap: 80,
    pages,
  };
}

export function ensureComicLayout(storyboard: Storyboard): ComicLayout {
  if (!storyboard.comicLayout?.pages?.length && storyboard.panels.length) {
    storyboard.comicLayout = createDefaultComicLayout(storyboard);
  }
  if (!storyboard.comicLayout) storyboard.comicLayout = createDefaultComicLayout(storyboard);
  const layout = storyboard.comicLayout;
  layout.version = 1;
  layout.preset ||= "b5";
  layout.widthMm ||= PAGE_PRESETS[layout.preset].widthMm;
  layout.heightMm ||= PAGE_PRESETS[layout.preset].heightMm;
  layout.dpi ||= 300;
  layout.readingDirection ||= "rtl";
  layout.bleedMm ??= 3;
  layout.safeMarginMm ??= 5;
  layout.webtoonWidth ||= 1280;
  layout.webtoonGap ??= 80;
  layout.pages.forEach((page, pageIndex) => {
    page.order = pageIndex + 1;
    page.placements ||= [];
    page.placements.forEach((item) => {
      item.crop ||= { zoom: 1, focusX: 0, focusY: 0 };
      item.crop.zoom ||= 1;
      item.crop.focusX ??= 0;
      item.crop.focusY ??= 0;
      item.textBoxes ||= [];
      item.textBoxes.forEach((box) => {
        const colors = defaultTextBoxColors(box.type);
        box.backgroundColor ||= colors.backgroundColor;
        box.borderColor ||= colors.borderColor;
        box.textColor ||= colors.textColor;
        box.writingMode ||= "horizontal";
        box.charactersPerLine ??= 0;
        box.verticalColumns ??= 0;
      });
    });
  });
  return layout;
}

export function applyPageTemplate(page: ComicPage, templateId: string, direction: ReadingDirection) {
  const template = PAGE_TEMPLATES[templateId];
  if (!template) return;
  const existing = readingOrder(page.placements, direction);
  page.templateId = templateId;
  page.placements = template.slots.map((slot, index) => {
    const current = existing[index];
    return current ? { ...current, ...slot } : {
      id: uid("placement"), panelId: "", ...slot,
      crop: { zoom: 1, focusX: 0, focusY: 0 }, textBoxes: [],
    };
  });
}

export function syncPageText(page: ComicPage, panels: StoryboardPanel[]) {
  const byId = new Map(panels.map((panel) => [panel.id, panel]));
  page.placements.forEach((item) => {
    const panel = byId.get(item.panelId);
    item.textBoxes = panel ? automaticTextBoxes(panel) : [];
  });
}

export function setPagePreset(layout: ComicLayout, preset: PagePreset) {
  layout.preset = preset;
  layout.widthMm = PAGE_PRESETS[preset].widthMm;
  layout.heightMm = PAGE_PRESETS[preset].heightMm;
  if (preset === "digital") layout.bleedMm = 0;
}

export function rectsOverlap(a: Rect, b: Rect) {
  return a.x < b.x + b.width - GUTTER && a.x + a.width > b.x + GUTTER
    && a.y < b.y + b.height - GUTTER && a.y + a.height > b.y + GUTTER;
}

export function clampPlacement(item: PanelPlacement) {
  item.width = Math.min(1 - item.x - MARGIN, Math.max(0.18, item.width));
  item.height = Math.min(1 - item.y - MARGIN, Math.max(0.16, item.height));
}
