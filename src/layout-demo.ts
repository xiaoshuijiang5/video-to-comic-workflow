import { createDefaultComicLayout } from "./comic-layout";
import type { Storyboard } from "./types";

export function layoutDemoStoryboard(): Storyboard {
  const images = [
    "/tauri.svg",
    "/vite.svg",
    "/tauri.svg",
    "/vite.svg",
  ];
  const storyboard: Storyboard = {
    title: "雨夜来客",
    logline: "一张旧照片将记者林夏引向失踪十年的真相。",
    characters: [{
      id: "character-demo",
      name: "林夏",
      description: "黑色短发，灰色风衣，神情警觉",
      role: "main",
      locked: true,
      referenceImages: [],
      referenceStatus: "idle",
      referenceError: "",
    }],
    scenes: ["旧城公寓", "昏暗走廊", "窗边", "雨巷"].map((name, index) => ({
      id: `scene-demo-${index + 1}`,
      name,
      description: "",
      referenceImages: [],
    })),
    panels: images.map((imageUrl, index) => ({
      id: `panel-demo-${index + 1}`,
      order: index + 1,
      scene: ["旧城公寓", "昏暗走廊", "窗边", "雨巷"][index],
      sceneId: `scene-demo-${index + 1}`,
      shotType: ["远景", "手部特写", "中景", "俯拍"][index],
      visual: ["林夏冒雨回到旧公寓", "她拾起门缝下的泛黄照片", "陌生人站在走廊尽头", "林夏握紧照片追入雨幕"][index],
      narration: index === 0 ? "深夜十一点，旧城区。" : "",
      dialogue: index === 2 ? "你哥哥还活着。" : index === 3 ? "等等！" : "",
      characterIds: index === 2 ? [] : ["character-demo"],
      imagePrompt: "开发预览画面",
      imageUrl,
      imageStatus: "done",
      imageError: "",
    })),
  };
  storyboard.comicLayout = createDefaultComicLayout(storyboard);
  return storyboard;
}
