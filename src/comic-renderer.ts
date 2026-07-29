import { readingOrder } from "./comic-layout";
import type { ComicLayout, ComicPage, ComicTextBox, PanelPlacement, Storyboard } from "./types";

type AssetResolver = (source: string) => Promise<string>;

export type ExportIssue = { level: "error" | "warning"; message: string };

function loadImage(source: string): Promise<HTMLImageElement> {
  return new Promise((resolve, reject) => {
    const image = new Image();
    image.onload = () => resolve(image);
    image.onerror = () => reject(new Error("图片无法加载"));
    image.src = source;
  });
}

function roundedRect(ctx: CanvasRenderingContext2D, x: number, y: number, width: number, height: number, radius: number) {
  ctx.beginPath();
  ctx.roundRect(x, y, width, height, radius);
}

export function wrapText(ctx: CanvasRenderingContext2D, text: string, maxWidth: number): string[] {
  const lines: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (const character of paragraph) {
      const candidate = line + character;
      if (line && ctx.measureText(candidate).width > maxWidth) {
        lines.push(line);
        line = character;
      } else {
        line = candidate;
      }
    }
    lines.push(line);
  }
  return lines.length ? lines : [""];
}

export function wrapTextWithLimit(
  ctx: CanvasRenderingContext2D,
  text: string,
  maxWidth: number,
  charactersPerLine = 0,
): string[] {
  const limit = Math.max(0, Math.floor(charactersPerLine));
  if (!limit) return wrapText(ctx, text, maxWidth);
  const lines: string[] = [];
  for (const paragraph of text.split("\n")) {
    let line = "";
    for (const character of paragraph) {
      const candidate = line + character;
      if (line && (line.length >= limit || ctx.measureText(candidate).width > maxWidth)) {
        lines.push(line);
        line = character;
      } else {
        line = candidate;
      }
    }
    lines.push(line);
  }
  return lines.length ? lines : [""];
}

export function verticalTextColumns(text: string, charactersPerColumn: number, requestedColumns = 0): string[] {
  const columnCount = Math.max(0, Math.floor(requestedColumns));
  if (columnCount) {
    const characters = [...text.replace(/\n/g, "")];
    if (!characters.length) return [""];
    const capacity = Math.max(1, Math.ceil(characters.length / columnCount));
    const columns: string[] = [];
    for (let index = 0; index < characters.length; index += capacity) {
      columns.push(characters.slice(index, index + capacity).join(""));
    }
    return columns;
  }
  const capacity = Math.max(1, Math.floor(charactersPerColumn));
  const columns: string[] = [];
  for (const paragraph of text.split("\n")) {
    const characters = [...paragraph];
    if (!characters.length) {
      columns.push("");
      continue;
    }
    for (let index = 0; index < characters.length; index += capacity) {
      columns.push(characters.slice(index, index + capacity).join(""));
    }
  }
  return columns.length ? columns : [""];
}

function drawTextBox(
  ctx: CanvasRenderingContext2D,
  box: ComicTextBox,
  frame: { x: number; y: number; width: number; height: number },
) {
  const x = frame.x + box.x * frame.width;
  const y = frame.y + box.y * frame.height;
  const width = box.width * frame.width;
  const height = box.height * frame.height;
  const fontSize = Math.max(12, box.fontSize * (frame.width / 1000));
  const backgroundColor = box.backgroundColor || "#ffffff";
  const borderColor = box.borderColor || (box.type === "sfx" ? "#ffffff" : "#111111");
  const textColor = box.textColor || "#111111";
  ctx.save();
  ctx.lineWidth = Math.max(2, frame.width / 350);
  ctx.strokeStyle = borderColor;
  ctx.fillStyle = backgroundColor;

  if (box.type === "narration") {
    ctx.beginPath();
    ctx.rect(x, y, width, height);
    ctx.fill();
    ctx.stroke();
  } else if (box.type !== "sfx") {
    roundedRect(ctx, x, y, width, height, box.type === "thought" ? height / 2 : Math.min(28, height / 3));
    ctx.fill();
    ctx.stroke();
    if (box.tailDirection !== "none") {
      const tailSize = Math.min(width, height) * 0.2;
      ctx.beginPath();
      if (box.tailDirection === "left") {
        ctx.moveTo(x + 2, y + height * 0.38);
        ctx.lineTo(x - tailSize, y + height * 0.56);
        ctx.lineTo(x + 2, y + height * 0.68);
      } else if (box.tailDirection === "right") {
        ctx.moveTo(x + width - 2, y + height * 0.38);
        ctx.lineTo(x + width + tailSize, y + height * 0.56);
        ctx.lineTo(x + width - 2, y + height * 0.68);
      } else if (box.tailDirection === "up") {
        ctx.moveTo(x + width * 0.38, y + 2);
        ctx.lineTo(x + width * 0.55, y - tailSize);
        ctx.lineTo(x + width * 0.68, y + 2);
      } else {
        ctx.moveTo(x + width * 0.38, y + height - 2);
        ctx.lineTo(x + width * 0.55, y + height + tailSize);
        ctx.lineTo(x + width * 0.68, y + height - 2);
      }
      ctx.closePath();
      ctx.fill();
      ctx.stroke();
    }
  }

  ctx.font = `${box.type === "sfx" ? "700" : "500"} ${fontSize}px "Microsoft YaHei", "Noto Sans CJK SC", sans-serif`;
  ctx.fillStyle = textColor;
  ctx.textBaseline = "top";
  ctx.textAlign = box.align;
  const padding = Math.max(8, width * 0.08);
  const lines = wrapTextWithLimit(ctx, box.text, Math.max(10, width - padding * 2), box.charactersPerLine);
  const lineHeight = fontSize * 1.35;
  if (box.writingMode === "vertical") {
    const columns = verticalTextColumns(box.text, Math.floor((height - padding * 2) / lineHeight), box.verticalColumns);
    ctx.textAlign = "center";
    ctx.textBaseline = "middle";
    let columnX = x + width - padding - fontSize / 2;
    for (const column of columns) {
      let characterY = y + padding + lineHeight / 2;
      for (const character of column) {
        if (box.type === "sfx") {
          ctx.strokeStyle = borderColor;
          ctx.lineWidth = Math.max(2, fontSize * 0.12);
          ctx.lineJoin = "round";
          ctx.strokeText(character, columnX, characterY, fontSize * 1.4);
        }
        ctx.fillText(character, columnX, characterY, fontSize * 1.4);
        characterY += lineHeight;
      }
      columnX -= lineHeight;
    }
    ctx.restore();
    return;
  }
  const startX = box.align === "left" ? x + padding : box.align === "right" ? x + width - padding : x + width / 2;
  const textHeight = lines.length * lineHeight;
  let lineY = y + Math.max(padding, (height - textHeight) / 2);
  for (const line of lines) {
    if (box.type === "sfx") {
      ctx.strokeStyle = borderColor;
      ctx.lineWidth = Math.max(2, fontSize * 0.12);
      ctx.lineJoin = "round";
      ctx.strokeText(line, startX, lineY, width - padding * 2);
    }
    ctx.fillText(line, startX, lineY, width - padding * 2);
    lineY += lineHeight;
  }
  ctx.restore();
}

function drawPlacement(
  ctx: CanvasRenderingContext2D,
  placement: PanelPlacement,
  image: HTMLImageElement,
  pageWidth: number,
  pageHeight: number,
  originX = 0,
  originY = 0,
) {
  const frame = {
    x: originX + placement.x * pageWidth,
    y: originY + placement.y * pageHeight,
    width: placement.width * pageWidth,
    height: placement.height * pageHeight,
  };
  const cover = Math.max(frame.width / image.naturalWidth, frame.height / image.naturalHeight) * placement.crop.zoom;
  const drawWidth = image.naturalWidth * cover;
  const drawHeight = image.naturalHeight * cover;
  const overflowX = Math.max(0, drawWidth - frame.width);
  const overflowY = Math.max(0, drawHeight - frame.height);
  const drawX = frame.x + (frame.width - drawWidth) / 2 + placement.crop.focusX * overflowX / 2;
  const drawY = frame.y + (frame.height - drawHeight) / 2 + placement.crop.focusY * overflowY / 2;
  ctx.save();
  ctx.beginPath();
  ctx.rect(frame.x, frame.y, frame.width, frame.height);
  ctx.clip();
  ctx.drawImage(image, drawX, drawY, drawWidth, drawHeight);
  ctx.restore();
  ctx.strokeStyle = "#111111";
  ctx.lineWidth = Math.max(3, pageWidth / 600);
  ctx.strokeRect(frame.x, frame.y, frame.width, frame.height);
  [...placement.textBoxes].sort((a, b) => a.order - b.order).forEach((box) => drawTextBox(ctx, box, frame));
}

function pagePixels(layout: ComicLayout, previewScale?: number) {
  if (previewScale) {
    const bleed = layout.bleedMm * previewScale;
    const trimWidth = layout.widthMm * previewScale;
    const trimHeight = layout.heightMm * previewScale;
    return { width: Math.round(trimWidth + bleed * 2), height: Math.round(trimHeight + bleed * 2), trimWidth, trimHeight, bleed };
  }
  if (layout.preset === "digital") return { width: 1600, height: 2400, trimWidth: 1600, trimHeight: 2400, bleed: 0 };
  const pixelsPerMm = layout.dpi / 25.4;
  const bleed = layout.bleedMm * pixelsPerMm;
  const trimWidth = layout.widthMm * pixelsPerMm;
  const trimHeight = layout.heightMm * pixelsPerMm;
  return { width: Math.round(trimWidth + bleed * 2), height: Math.round(trimHeight + bleed * 2), trimWidth, trimHeight, bleed };
}

export async function renderComicPage(
  storyboard: Storyboard,
  page: ComicPage,
  resolver: AssetResolver,
  previewScale?: number,
) {
  const layout = storyboard.comicLayout;
  if (!layout) throw new Error("漫画排版尚未创建");
  const size = pagePixels(layout, previewScale);
  const canvas = document.createElement("canvas");
  canvas.width = size.width;
  canvas.height = size.height;
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("当前环境不支持 Canvas");
  ctx.fillStyle = "#ffffff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  const panelMap = new Map(storyboard.panels.map((panel) => [panel.id, panel]));
  for (const item of readingOrder(page.placements, layout.readingDirection)) {
    const panel = panelMap.get(item.panelId);
    if (!panel?.imageUrl) continue;
    const source = await resolver(panel.imageUrl);
    drawPlacement(ctx, item, await loadImage(source), size.trimWidth, size.trimHeight, size.bleed, size.bleed);
  }
  return canvas;
}

function canvasBlob(canvas: HTMLCanvasElement, type = "image/png", quality?: number): Promise<Blob> {
  return new Promise((resolve, reject) => canvas.toBlob((blob) => blob ? resolve(blob) : reject(new Error("图片编码失败")), type, quality));
}

function download(blob: Blob, filename: string) {
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = filename;
  link.click();
  window.setTimeout(() => URL.revokeObjectURL(url), 1000);
}

function safeName(value: string) {
  return (value || "comic").replace(/[\\/:*?"<>|]/g, "-");
}

export function inspectExport(storyboard: Storyboard): ExportIssue[] {
  const layout = storyboard.comicLayout;
  if (!layout?.pages.length) return [{ level: "error", message: "没有可导出的漫画页面" }];
  const panelMap = new Map(storyboard.panels.map((panel) => [panel.id, panel]));
  const issues: ExportIssue[] = [];
  const assigned = new Set<string>();
  layout.pages.forEach((page) => {
    if (!page.placements.some((item) => item.panelId)) issues.push({ level: "error", message: `第 ${page.order} 页为空` });
    page.placements.forEach((item, index) => {
      if (!item.panelId) return;
      if (assigned.has(item.panelId)) issues.push({ level: "error", message: `分镜 ${panelMap.get(item.panelId)?.order || item.panelId} 被重复排版` });
      assigned.add(item.panelId);
      const panel = panelMap.get(item.panelId);
      if (!panel?.imageUrl) issues.push({ level: "error", message: `第 ${page.order} 页第 ${index + 1} 格尚未生成图片` });
      item.textBoxes.forEach((box) => {
        if (box.x < 0 || box.y < 0 || box.x + box.width > 1 || box.y + box.height > 1) {
          issues.push({ level: "error", message: `第 ${page.order} 页有文字框超出画格` });
        }
      });
    });
  });
  return issues;
}

export async function exportPagePngZip(storyboard: Storyboard, resolver: AssetResolver) {
  const { default: JSZip } = await import("jszip");
  const zip = new JSZip();
  for (const page of storyboard.comicLayout?.pages || []) {
    const blob = await canvasBlob(await renderComicPage(storyboard, page, resolver));
    zip.file(`page-${String(page.order).padStart(3, "0")}.png`, blob);
  }
  download(await zip.generateAsync({ type: "blob" }), `${safeName(storyboard.title)}-pages.zip`);
}

export async function exportPdf(storyboard: Storyboard, resolver: AssetResolver) {
  const { jsPDF } = await import("jspdf");
  const layout = storyboard.comicLayout;
  if (!layout) throw new Error("漫画排版尚未创建");
  const pdfBleed = layout.preset === "digital" ? 0 : layout.bleedMm;
  const pdfWidth = layout.widthMm + pdfBleed * 2;
  const pdfHeight = layout.heightMm + pdfBleed * 2;
  const pdf = new jsPDF({ orientation: "portrait", unit: "mm", format: [pdfWidth, pdfHeight], compress: true });
  const pages = layout.pages;
  for (let index = 0; index < pages.length; index += 1) {
    if (index) pdf.addPage([pdfWidth, pdfHeight], "portrait");
    const canvas = await renderComicPage(storyboard, pages[index], resolver);
    pdf.addImage(canvas.toDataURL("image/jpeg", 0.92), "JPEG", 0, 0, pdfWidth, pdfHeight, undefined, "FAST");
  }
  pdf.save(`${safeName(storyboard.title)}.pdf`);
}

export async function exportWebtoon(storyboard: Storyboard, resolver: AssetResolver) {
  const { default: JSZip } = await import("jszip");
  const layout = storyboard.comicLayout;
  if (!layout) throw new Error("漫画排版尚未创建");
  const ordered = layout.pages.flatMap((page) => readingOrder(page.placements, layout.readingDirection)).filter((item) => item.panelId);
  const panelMap = new Map(storyboard.panels.map((panel) => [panel.id, panel]));
  const width = layout.webtoonWidth;
  const margin = 48;
  const maxHeight = 16000;
  const segments: HTMLCanvasElement[] = [];
  let current: { canvas: HTMLCanvasElement; ctx: CanvasRenderingContext2D; y: number } | null = null;
  const startSegment = () => {
    const canvas = document.createElement("canvas");
    canvas.width = width;
    canvas.height = maxHeight;
    const ctx = canvas.getContext("2d");
    if (!ctx) throw new Error("当前环境不支持 Canvas");
    ctx.fillStyle = "#ffffff";
    ctx.fillRect(0, 0, width, maxHeight);
    current = { canvas, ctx, y: margin };
    segments.push(canvas);
  };
  startSegment();
  for (const item of ordered) {
    const panel = panelMap.get(item.panelId);
    if (!panel?.imageUrl) continue;
    const frameWidth = width - margin * 2;
    const frameHeight = Math.round(frameWidth * item.height / item.width);
    if (current!.y + frameHeight + layout.webtoonGap > maxHeight) startSegment();
    const localItem = { ...item, x: margin / width, y: current!.y / maxHeight, width: frameWidth / width, height: frameHeight / maxHeight };
    drawPlacement(current!.ctx, localItem, await loadImage(await resolver(panel.imageUrl)), width, maxHeight);
    current!.y += frameHeight + layout.webtoonGap;
  }
  const zip = new JSZip();
  for (let index = 0; index < segments.length; index += 1) {
    const usedHeight = index === segments.length - 1 ? Math.max(margin, current!.y - layout.webtoonGap + margin) : maxHeight;
    const output = document.createElement("canvas");
    output.width = width;
    output.height = usedHeight;
    output.getContext("2d")?.drawImage(segments[index], 0, 0, width, usedHeight, 0, 0, width, usedHeight);
    const blob = await canvasBlob(output);
    if (segments.length === 1) {
      download(blob, `${safeName(storyboard.title)}-webtoon.png`);
      return;
    }
    zip.file(`webtoon-${String(index + 1).padStart(2, "0")}.png`, blob);
  }
  download(await zip.generateAsync({ type: "blob" }), `${safeName(storyboard.title)}-webtoon.zip`);
}
