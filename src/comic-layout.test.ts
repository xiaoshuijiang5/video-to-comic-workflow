import { describe, expect, it } from "vitest";
import {
  PAGE_TEMPLATES,
  applyPageTemplate,
  createDefaultComicLayout,
  ensureComicLayout,
  readingOrder,
  rectsOverlap,
} from "./comic-layout";
import { inspectExport, verticalTextColumns } from "./comic-renderer";
import type { Storyboard, StoryboardPanel } from "./types";

function panel(order: number): StoryboardPanel {
  return {
    id: `panel-${order}`,
    order,
    scene: `场景 ${order}`,
    sceneId: `scene-${order}`,
    shotType: "中景",
    visual: "画面",
    narration: order === 1 ? "第一天" : "",
    dialogue: order === 1 ? "你好\n欢迎" : "",
    characterIds: [],
    imagePrompt: "提示词",
    imageUrl: "data:image/png;base64,aW1hZ2U=",
    imageStatus: "done",
    imageError: "",
  };
}

function storyboard(count: number): Storyboard {
  return {
    title: "测试",
    logline: "",
    characters: [],
    scenes: Array.from({ length: count }, (_, index) => ({ id: `scene-${index + 1}`, name: `场景 ${index + 1}`, description: "", referenceImages: [] })),
    panels: Array.from({ length: count }, (_, index) => panel(index + 1)),
  };
}

describe("comic layout", () => {
  it("paginates one, four, six and sixteen panels without loss", () => {
    for (const count of [1, 4, 6, 16]) {
      const layout = createDefaultComicLayout(storyboard(count));
      const ids = layout.pages.flatMap((page) => page.placements.map((item) => item.panelId)).filter(Boolean);
      expect(ids).toHaveLength(count);
      expect(new Set(ids).size).toBe(count);
      expect(layout.pages).toHaveLength(Math.ceil(count / 4));
    }
  });

  it("sorts frames by the configured reading direction", () => {
    const frames = [{ x: 0.1, y: 0.1, width: 0.3, height: 0.3 }, { x: 0.6, y: 0.1, width: 0.3, height: 0.3 }];
    expect(readingOrder(frames, "rtl")[0].x).toBe(0.6);
    expect(readingOrder(frames, "ltr")[0].x).toBe(0.1);
  });

  it("reflows a page into a new template while preserving assigned panels", () => {
    const page = createDefaultComicLayout(storyboard(4)).pages[0];
    applyPageTemplate(page, "six-grid", "rtl");
    expect(page.placements).toHaveLength(PAGE_TEMPLATES["six-grid"].slots.length);
    expect(page.placements.filter((item) => item.panelId)).toHaveLength(4);
  });

  it("hydrates runtime defaults for legacy layout data", () => {
    const value = storyboard(1);
    value.comicLayout = createDefaultComicLayout(value);
    const placement = value.comicLayout.pages[0].placements[0];
    delete (placement as Partial<typeof placement>).crop;
    delete (placement as Partial<typeof placement>).textBoxes;
    expect(ensureComicLayout(value).pages[0].placements[0].crop.zoom).toBe(1);
    expect(ensureComicLayout(value).pages[0].placements[0].textBoxes).toEqual([]);
  });

  it("adds default colors to legacy text boxes", () => {
    const value = storyboard(1);
    value.comicLayout = createDefaultComicLayout(value);
    const textBox = value.comicLayout.pages[0].placements[0].textBoxes[0];
    delete textBox.backgroundColor;
    delete textBox.borderColor;
    delete textBox.textColor;
    delete textBox.writingMode;
    delete textBox.charactersPerLine;
    delete textBox.verticalColumns;

    ensureComicLayout(value);
    expect(textBox.backgroundColor).toBe("#ffffff");
    expect(textBox.borderColor).toBe("#111111");
    expect(textBox.textColor).toBe("#111111");
    expect(textBox.writingMode).toBe("horizontal");
    expect(textBox.charactersPerLine).toBe(0);
    expect(textBox.verticalColumns).toBe(0);
  });

  it("lays vertical text out in right-to-left columns", () => {
    expect(verticalTextColumns("天地玄黄宇宙洪荒", 4)).toEqual(["天地玄黄", "宇宙洪荒"]);
    expect(verticalTextColumns("甲乙\n丙丁", 4)).toEqual(["甲乙", "丙丁"]);
  });

  it("limits vertical text to the selected number of columns", () => {
    expect(verticalTextColumns("天地玄黄宇宙洪荒", 20, 2)).toEqual(["天地玄黄", "宇宙洪荒"]);
    expect(verticalTextColumns("天地玄黄宇宙洪荒", 20, 3)).toEqual(["天地玄", "黄宇宙", "洪荒"]);
  });

  it("detects overlapping frames", () => {
    expect(rectsOverlap(
      { x: 0.1, y: 0.1, width: 0.4, height: 0.4 },
      { x: 0.3, y: 0.3, width: 0.4, height: 0.4 },
    )).toBe(true);
  });

  it("blocks duplicate panel assignments during export preflight", () => {
    const value = storyboard(4);
    value.comicLayout = createDefaultComicLayout(value);
    value.comicLayout.pages[0].placements[1].panelId = value.comicLayout.pages[0].placements[0].panelId;
    expect(inspectExport(value).some((issue) => issue.level === "error" && issue.message.includes("重复"))).toBe(true);
  });
});
