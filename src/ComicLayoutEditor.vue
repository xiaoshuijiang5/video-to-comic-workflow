<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";
import {
  ArrowLeft,
  ChevronRight,
  Download,
  FileImage,
  Grip,
  LoaderCircle,
  Move,
  Plus,
  RefreshCw,
  Redo2,
  Trash2,
  Type,
  Undo2,
  X,
} from "@lucide/vue";
import {
  PAGE_PRESETS,
  PAGE_TEMPLATES,
  applyPageTemplate,
  clampPlacement,
  createPage,
  defaultTextBoxColors,
  ensureComicLayout,
  rectsOverlap,
  setPagePreset,
  syncPageText,
} from "./comic-layout";
import { exportPagePngZip, exportPdf, exportWebtoon, inspectExport, verticalTextColumns } from "./comic-renderer";
import { resolveImageAsset } from "./api";
import type { ComicTextBox, PagePreset, PanelPlacement, Storyboard } from "./types";

const props = defineProps<{ storyboard: Storyboard }>();
const emit = defineEmits<{
  back: [];
  notice: [type: "success" | "error", message: string];
}>();

const selectedPageId = ref("");
const selectedPlacementId = ref("");
const selectedTextId = ref("");
const cropMode = ref(false);
const exporting = ref(false);
const exportOpen = ref(false);
const pageCanvas = ref<HTMLElement | null>(null);
const layoutHistory = ref<string[]>([]);
const historyIndex = ref(-1);
const historyPending = ref(false);
let historyTimer: number | undefined;
let restoringHistory = false;

const layout = computed(() => ensureComicLayout(props.storyboard));
const selectedPage = computed(() => layout.value.pages.find((page) => page.id === selectedPageId.value) || layout.value.pages[0]);
const selectedPlacement = computed(() => selectedPage.value?.placements.find((item) => item.id === selectedPlacementId.value) || null);
const selectedText = computed(() => selectedPlacement.value?.textBoxes.find((item) => item.id === selectedTextId.value) || null);
const panelMap = computed(() => new Map(props.storyboard.panels.map((panel) => [panel.id, panel])));
const templateOptions = Object.entries(PAGE_TEMPLATES);
const presetOptions = Object.entries(PAGE_PRESETS);
const canUndo = computed(() => historyIndex.value > 0 || historyPending.value);
const canRedo = computed(() => !historyPending.value && historyIndex.value < layoutHistory.value.length - 1);

function serializeLayout() {
  return JSON.stringify(layout.value);
}

function commitLayoutHistory() {
  window.clearTimeout(historyTimer);
  historyPending.value = false;
  if (restoringHistory) return;
  const snapshot = serializeLayout();
  if (layoutHistory.value[historyIndex.value] === snapshot) return;
  layoutHistory.value = layoutHistory.value.slice(0, historyIndex.value + 1);
  layoutHistory.value.push(snapshot);
  if (layoutHistory.value.length > 60) layoutHistory.value.shift();
  historyIndex.value = layoutHistory.value.length - 1;
}

function resetLayoutHistory() {
  window.clearTimeout(historyTimer);
  historyPending.value = false;
  layoutHistory.value = [serializeLayout()];
  historyIndex.value = 0;
}

function scheduleLayoutHistory() {
  if (restoringHistory) return;
  historyPending.value = true;
  window.clearTimeout(historyTimer);
  historyTimer = window.setTimeout(commitLayoutHistory, 220);
}

async function restoreLayoutHistory(index: number) {
  const snapshot = layoutHistory.value[index];
  if (!snapshot) return;
  window.clearTimeout(historyTimer);
  historyPending.value = false;
  restoringHistory = true;
  props.storyboard.comicLayout = JSON.parse(snapshot);
  historyIndex.value = index;
  await nextTick();
  restoringHistory = false;
  repairSelection();
}

function undoLayout() {
  commitLayoutHistory();
  if (historyIndex.value > 0) void restoreLayoutHistory(historyIndex.value - 1);
}

function redoLayout() {
  if (canRedo.value) void restoreLayoutHistory(historyIndex.value + 1);
}

function handleHistoryShortcut(event: KeyboardEvent) {
  if (!(event.ctrlKey || event.metaKey) || event.altKey) return;
  const target = event.target as HTMLElement | null;
  const editingText = target?.isContentEditable
    || target?.tagName === "TEXTAREA"
    || (target?.tagName === "INPUT" && !["range", "color"].includes((target as HTMLInputElement).type));
  if (editingText) return;
  const key = event.key.toLowerCase();
  if (key === "z" && event.shiftKey) {
    event.preventDefault();
    redoLayout();
  } else if (key === "z") {
    event.preventDefault();
    undoLayout();
  } else if (key === "y") {
    event.preventDefault();
    redoLayout();
  }
}

function selectFirst() {
  const firstPage = layout.value.pages[0];
  selectedPageId.value = firstPage?.id || "";
  selectedPlacementId.value = firstPage?.placements[0]?.id || "";
  selectedTextId.value = "";
}

function repairSelection() {
  const page = layout.value.pages.find((item) => item.id === selectedPageId.value) || layout.value.pages[0];
  selectedPageId.value = page?.id || "";
  const placement = page?.placements.find((item) => item.id === selectedPlacementId.value) || page?.placements[0];
  selectedPlacementId.value = placement?.id || "";
  if (!placement?.textBoxes.some((box) => box.id === selectedTextId.value)) selectedTextId.value = "";
}

watch(() => props.storyboard, () => {
  selectFirst();
  void nextTick(resetLayoutHistory);
}, { immediate: true });
watch(() => props.storyboard.comicLayout, scheduleLayoutHistory, { deep: true });

onMounted(() => window.addEventListener("keydown", handleHistoryShortcut));
onBeforeUnmount(() => {
  window.clearTimeout(historyTimer);
  window.removeEventListener("keydown", handleHistoryShortcut);
});

function panelFor(item: PanelPlacement) {
  return panelMap.value.get(item.panelId);
}

function selectPage(pageId: string) {
  selectedPageId.value = pageId;
  selectedPlacementId.value = selectedPage.value?.placements[0]?.id || "";
  selectedTextId.value = "";
}

function changePreset(event: Event) {
  setPagePreset(layout.value, (event.target as HTMLSelectElement).value as PagePreset);
}

function changeTemplate(event: Event) {
  const page = selectedPage.value;
  if (!page) return;
  const nextTemplate = (event.target as HTMLSelectElement).value;
  const nextSlots = PAGE_TEMPLATES[nextTemplate]?.slots.length || 0;
  const assigned = page.placements.filter((item) => item.panelId).length;
  if (assigned > nextSlots && !window.confirm("新模板格数更少，多出的分镜会从本页移除，但不会删除原分镜。确定继续吗？")) return;
  applyPageTemplate(page, nextTemplate, layout.value.readingDirection);
  selectedPlacementId.value = page.placements[0]?.id || "";
}

function addPage() {
  const assigned = new Set(layout.value.pages.flatMap((page) => page.placements.map((item) => item.panelId)));
  const available = props.storyboard.panels.filter((panel) => !assigned.has(panel.id)).slice(0, 4);
  const page = createPage(available, layout.value.pages.length + 1, "four-grid");
  layout.value.pages.push(page);
  selectPage(page.id);
}

function deletePage() {
  const page = selectedPage.value;
  if (!page || layout.value.pages.length <= 1) return;
  if (page.placements.some((item) => item.panelId) && !window.confirm("删除页面会移除本页排版，但不会删除原分镜。确定继续吗？")) return;
  layout.value.pages = layout.value.pages.filter((item) => item.id !== page.id);
  layout.value.pages.forEach((item, index) => (item.order = index + 1));
  selectFirst();
}

function rebuildLayout() {
  if (!window.confirm("重新分页会覆盖当前页面布局和文字框位置，确定继续吗？")) return;
  props.storyboard.comicLayout = undefined;
  ensureComicLayout(props.storyboard);
  selectFirst();
}

function rebuildText() {
  const page = selectedPage.value;
  if (!page) return;
  if (page.placements.some((item) => item.textBoxes.length) && !window.confirm("重新同步会覆盖本页已有文字框位置，确定继续吗？")) return;
  syncPageText(page, props.storyboard.panels);
}

function addText() {
  const item = selectedPlacement.value;
  if (!item) return;
  const box: ComicTextBox = {
    id: `text-${crypto.randomUUID()}`,
    type: "dialogue",
    text: "新对白",
    speakerCharacterId: "",
    x: 0.08,
    y: 0.08,
    width: 0.42,
    height: 0.26,
    fontSize: 28,
    align: "center",
    tailDirection: "left",
    order: item.textBoxes.length + 1,
    ...defaultTextBoxColors("dialogue"),
    writingMode: "horizontal",
    charactersPerLine: 0,
    verticalColumns: 0,
  };
  item.textBoxes.push(box);
  selectedTextId.value = box.id;
}

function removeText() {
  const item = selectedPlacement.value;
  if (!item || !selectedText.value) return;
  item.textBoxes = item.textBoxes.filter((box) => box.id !== selectedText.value?.id);
  selectedTextId.value = "";
}

function clampSelectedTextSize() {
  const box = selectedText.value;
  if (!box) return;
  box.width = Math.max(0.15, Math.min(0.95, Number(box.width) || 0.15));
  box.height = Math.max(0.1, Math.min(0.9, Number(box.height) || 0.1));
  box.x = Math.max(0, Math.min(1 - box.width, box.x));
  box.y = Math.max(0, Math.min(1 - box.height, box.y));
}

function setTextBoxPercent(axis: "width" | "height", event: Event) {
  const box = selectedText.value;
  if (!box) return;
  box[axis] = Number((event.target as HTMLInputElement).value) / 100;
  clampSelectedTextSize();
}

function previewText(box: ComicTextBox) {
  if (box.writingMode === "vertical" && box.verticalColumns) {
    return verticalTextColumns(box.text, Number.MAX_SAFE_INTEGER, box.verticalColumns).join("\n");
  }
  const limit = Math.max(0, Math.floor(box.charactersPerLine || 0));
  if (!limit) return box.text;
  return box.text.split("\n").flatMap((paragraph) => {
    const characters = [...paragraph];
    if (!characters.length) return [""];
    const lines: string[] = [];
    for (let index = 0; index < characters.length; index += limit) lines.push(characters.slice(index, index + limit).join(""));
    return lines;
  }).join("\n");
}

function dragStart(event: DragEvent, item: PanelPlacement) {
  event.dataTransfer?.setData("text/plain", item.id);
  if (event.dataTransfer) event.dataTransfer.effectAllowed = "move";
}

function dropOn(event: DragEvent, target: PanelPlacement) {
  const sourceId = event.dataTransfer?.getData("text/plain");
  const source = selectedPage.value?.placements.find((item) => item.id === sourceId);
  if (!source || source === target) return;
  [source.panelId, target.panelId] = [target.panelId, source.panelId];
  [source.crop, target.crop] = [target.crop, source.crop];
  [source.textBoxes, target.textBoxes] = [target.textBoxes, source.textBoxes];
}

function startResize(event: PointerEvent, item: PanelPlacement) {
  event.preventDefault();
  event.stopPropagation();
  const page = pageCanvas.value;
  if (!page || !selectedPage.value) return;
  const startX = event.clientX;
  const startY = event.clientY;
  const original = { width: item.width, height: item.height };
  const bounds = page.getBoundingClientRect();
  const move = (next: PointerEvent) => {
    item.width = original.width + (next.clientX - startX) / bounds.width;
    item.height = original.height + (next.clientY - startY) / bounds.height;
    clampPlacement(item);
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", stop);
    const overlaps = selectedPage.value?.placements.some((other) => other !== item && rectsOverlap(item, other));
    if (overlaps) {
      item.width = original.width;
      item.height = original.height;
      emit("notice", "error", "画格不能与其他画格重叠");
    }
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
}

function startCrop(event: PointerEvent, item: PanelPlacement) {
  if (!cropMode.value || !item.panelId) return;
  event.preventDefault();
  const startX = event.clientX;
  const startY = event.clientY;
  const original = { ...item.crop };
  const target = event.currentTarget as HTMLElement;
  const bounds = target.getBoundingClientRect();
  const move = (next: PointerEvent) => {
    item.crop.focusX = Math.max(-1, Math.min(1, original.focusX + (next.clientX - startX) / bounds.width * 2));
    item.crop.focusY = Math.max(-1, Math.min(1, original.focusY + (next.clientY - startY) / bounds.height * 2));
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", stop);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
}

function startTextDrag(event: PointerEvent, box: ComicTextBox, placement: PanelPlacement) {
  event.preventDefault();
  event.stopPropagation();
  selectedPlacementId.value = placement.id;
  selectedTextId.value = box.id;
  const startX = event.clientX;
  const startY = event.clientY;
  const original = { x: box.x, y: box.y };
  const frame = (event.currentTarget as HTMLElement).parentElement;
  if (!frame) return;
  const bounds = frame.getBoundingClientRect();
  const move = (next: PointerEvent) => {
    box.x = Math.max(0, Math.min(1 - box.width, original.x + (next.clientX - startX) / bounds.width));
    box.y = Math.max(0, Math.min(1 - box.height, original.y + (next.clientY - startY) / bounds.height));
  };
  const stop = () => {
    window.removeEventListener("pointermove", move);
    window.removeEventListener("pointerup", stop);
  };
  window.addEventListener("pointermove", move);
  window.addEventListener("pointerup", stop);
}

async function runExport(kind: "png" | "pdf" | "webtoon") {
  const issues = inspectExport(props.storyboard);
  const errors = issues.filter((issue) => issue.level === "error");
  if (errors.length) {
    emit("notice", "error", errors.slice(0, 3).map((issue) => issue.message).join("；"));
    return;
  }
  exporting.value = true;
  try {
    const resolver = (source: string) => resolveImageAsset(source);
    if (kind === "png") await exportPagePngZip(props.storyboard, resolver);
    else if (kind === "pdf") await exportPdf(props.storyboard, resolver);
    else await exportWebtoon(props.storyboard, resolver);
    emit("notice", "success", "漫画成品已导出");
  } catch (error) {
    emit("notice", "error", error instanceof Error ? error.message : "导出失败");
  } finally {
    exporting.value = false;
  }
}

function exportFromDialog(kind: "png" | "pdf" | "webtoon") {
  exportOpen.value = false;
  void runExport(kind);
}

nextTick(selectFirst);
</script>

<template>
  <section class="layout-view">
    <div class="workspace-toolbar layout-toolbar">
      <div>
        <button class="back-button" @click="emit('back')"><ArrowLeft :size="15" />分镜与画面</button>
        <h1>排版与导出</h1>
        <p>{{ layout.pages.length }} 页 · {{ layout.readingDirection === "rtl" ? "右到左" : "左到右" }} · {{ layout.dpi }} DPI</p>
      </div>
      <div class="toolbar-actions">
        <button class="icon-button bordered" title="撤回 (Ctrl+Z)" :disabled="!canUndo" @click="undoLayout"><Undo2 :size="16" /></button>
        <button class="icon-button bordered" title="前进 (Ctrl+Shift+Z / Ctrl+Y)" :disabled="!canRedo" @click="redoLayout"><Redo2 :size="16" /></button>
        <button class="icon-button bordered" title="重新分页" @click="rebuildLayout"><RefreshCw :size="16" /></button>
        <button class="primary-button" :disabled="exporting" @click="exportOpen = true">
          <LoaderCircle v-if="exporting" class="spin" :size="16" /><Download v-else :size="16" />导出成品
        </button>
      </div>
    </div>

    <div class="layout-workbench">
      <aside class="page-browser">
        <div class="page-browser-heading"><span>页面</span><b>{{ layout.pages.length }}</b></div>
        <button v-for="page in layout.pages" :key="page.id" class="page-thumb" :class="{ selected: page.id === selectedPage?.id }" @click="selectPage(page.id)">
          <span class="page-thumb-sheet">
            <i v-for="slot in page.placements" :key="slot.id" :style="{ left: `${slot.x * 100}%`, top: `${slot.y * 100}%`, width: `${slot.width * 100}%`, height: `${slot.height * 100}%` }"></i>
          </span>
          <b>第 {{ page.order }} 页</b>
        </button>
        <button class="page-add" @click="addPage"><Plus :size="17" />添加页</button>
      </aside>

      <div class="layout-stage">
        <div class="layout-controls">
          <label><span>页面</span><select :value="layout.preset" @change="changePreset"><option v-for="([id, preset]) in presetOptions" :key="id" :value="id">{{ preset.label }}</option></select></label>
          <label><span>模板</span><select :value="selectedPage?.templateId" @change="changeTemplate"><option v-for="([id, template]) in templateOptions" :key="id" :value="id">{{ template.label }}</option></select></label>
          <label><span>阅读</span><select v-model="layout.readingDirection"><option value="rtl">右到左</option><option value="ltr">左到右</option></select></label>
          <button class="icon-button bordered" :class="{ active: cropMode }" title="拖动画面焦点" @click="cropMode = !cropMode"><Move :size="16" /></button>
          <button class="icon-button bordered" title="删除当前页" :disabled="layout.pages.length <= 1" @click="deletePage"><Trash2 :size="16" /></button>
        </div>

        <div class="page-scroll">
          <div ref="pageCanvas" class="comic-page" :style="{ aspectRatio: `${layout.widthMm} / ${layout.heightMm}` }">
            <article
              v-for="item in selectedPage?.placements"
              :key="item.id"
              class="comic-frame"
              :class="{ selected: item.id === selectedPlacementId, empty: !item.panelId, cropping: cropMode }"
              :style="{ left: `${item.x * 100}%`, top: `${item.y * 100}%`, width: `${item.width * 100}%`, height: `${item.height * 100}%` }"
              draggable="true"
              @dragstart="dragStart($event, item)"
              @dragover.prevent
              @drop.prevent="dropOn($event, item)"
              @pointerdown="selectedPlacementId = item.id; selectedTextId = ''; startCrop($event, item)"
            >
              <img v-if="panelFor(item)?.imageUrl" :src="panelFor(item)?.imageUrl" :alt="panelFor(item)?.visual" :style="{ transform: `scale(${item.crop.zoom}) translate(${item.crop.focusX * 12}%, ${item.crop.focusY * 12}%)` }" />
              <span v-else class="empty-frame">{{ item.panelId ? "尚未出图" : "空画格" }}</span>
              <button
                v-for="box in item.textBoxes"
                :key="box.id"
                class="comic-text-box"
                :class="[box.type, `tail-${box.tailDirection}`, { selected: box.id === selectedTextId }]"
                :style="{ '--bubble-background': box.backgroundColor || '#ffffff', '--bubble-border': box.borderColor || '#111111', left: `${box.x * 100}%`, top: `${box.y * 100}%`, width: `${box.width * 100}%`, height: `${box.height * 100}%`, fontSize: `${Math.max(9, box.fontSize / 2.5)}px`, textAlign: box.align, color: box.textColor || '#111111', backgroundColor: box.type === 'sfx' ? 'transparent' : box.backgroundColor || '#ffffff', borderColor: box.type === 'sfx' ? 'transparent' : box.borderColor || '#111111', textShadow: box.type === 'sfx' ? `1px 1px 0 ${box.borderColor || '#ffffff'}, -1px -1px 0 ${box.borderColor || '#ffffff'}` : 'none', writingMode: box.writingMode === 'vertical' ? 'vertical-rl' : 'horizontal-tb', textOrientation: box.writingMode === 'vertical' ? 'upright' : 'mixed' }"
                @pointerdown="startTextDrag($event, box, item)"
              >{{ previewText(box) }}</button>
              <span class="frame-grip" title="拖动调整画格大小" @pointerdown="startResize($event, item)"><Grip :size="13" /></span>
            </article>
          </div>
        </div>
      </div>

      <aside class="layout-inspector">
        <template v-if="selectedPlacement">
          <div class="inspector-heading"><div><span>当前画格</span><b>{{ panelFor(selectedPlacement) ? `${panelFor(selectedPlacement)?.order} · ${panelFor(selectedPlacement)?.scene}` : "空画格" }}</b></div></div>
          <label class="field"><span>分镜</span><select v-model="selectedPlacement.panelId"><option value="">空画格</option><option v-for="panel in storyboard.panels" :key="panel.id" :value="panel.id">{{ panel.order }} · {{ panel.scene }}</option></select></label>
          <label class="field"><span>缩放 {{ selectedPlacement.crop.zoom.toFixed(2) }}x</span><input v-model.number="selectedPlacement.crop.zoom" type="range" min="1" max="3" step="0.05" /></label>
          <div class="two-fields">
            <label class="field"><span>水平焦点</span><input v-model.number="selectedPlacement.crop.focusX" type="range" min="-1" max="1" step="0.05" /></label>
            <label class="field"><span>垂直焦点</span><input v-model.number="selectedPlacement.crop.focusY" type="range" min="-1" max="1" step="0.05" /></label>
          </div>
          <div class="layout-text-heading"><span>文字元素</span><div><button title="从分镜重新同步" @click="rebuildText"><RefreshCw :size="14" /></button><button title="新增文字" @click="addText"><Plus :size="14" /></button></div></div>
          <div class="layout-text-list">
            <button v-for="box in selectedPlacement.textBoxes" :key="box.id" :class="{ selected: box.id === selectedTextId }" @click="selectedTextId = box.id"><Type :size="14" /><span>{{ box.text }}</span></button>
          </div>
          <template v-if="selectedText">
            <label class="field"><span>内容</span><textarea v-model="selectedText.text" rows="4"></textarea></label>
            <div class="two-fields">
              <label class="field"><span>类型</span><select v-model="selectedText.type"><option value="dialogue">对白</option><option value="thought">内心</option><option value="narration">旁白</option><option value="sfx">拟声词</option></select></label>
              <label class="field"><span>说话角色</span><select v-model="selectedText.speakerCharacterId"><option value="">未指定</option><option v-for="character in storyboard.characters" :key="character.id" :value="character.id">{{ character.name }}</option></select></label>
            </div>
            <div class="two-fields">
              <label class="field"><span>字号</span><input v-model.number="selectedText.fontSize" type="number" min="16" max="72" /></label>
              <label class="field"><span>对齐</span><select v-model="selectedText.align"><option value="left">左</option><option value="center">居中</option><option value="right">右</option></select></label>
            </div>
            <div class="two-fields bubble-size-fields">
              <label class="field"><span>气泡宽度</span><span class="range-with-value"><input v-model.number="selectedText.width" type="range" min="0.15" max="0.95" step="0.01" @input="clampSelectedTextSize" /><input :value="Math.round(selectedText.width * 100)" type="number" min="15" max="95" step="1" aria-label="气泡宽度百分比" @input="setTextBoxPercent('width', $event)" /><i>%</i></span></label>
              <label class="field"><span>气泡高度</span><span class="range-with-value"><input v-model.number="selectedText.height" type="range" min="0.1" max="0.9" step="0.01" @input="clampSelectedTextSize" /><input :value="Math.round(selectedText.height * 100)" type="number" min="10" max="90" step="1" aria-label="气泡高度百分比" @input="setTextBoxPercent('height', $event)" /><i>%</i></span></label>
            </div>
            <div class="text-color-fields">
              <label :class="{ disabled: selectedText.type === 'sfx' }"><span>背景色</span><input v-model="selectedText.backgroundColor" type="color" :disabled="selectedText.type === 'sfx'" title="气泡背景色" /></label>
              <label><span>边框色</span><input v-model="selectedText.borderColor" type="color" title="气泡边框或拟声词描边色" /></label>
              <label><span>文字色</span><input v-model="selectedText.textColor" type="color" title="文字颜色" /></label>
            </div>
            <div class="two-fields">
              <label class="field"><span>文字方向</span><select v-model="selectedText.writingMode"><option value="horizontal">横排</option><option value="vertical">竖排</option></select></label>
              <label class="field"><span>气泡方向</span><select v-model="selectedText.tailDirection" :disabled="selectedText.type === 'sfx' || selectedText.type === 'narration'"><option value="none">无尾巴</option><option value="left">朝左</option><option value="right">朝右</option><option value="up">朝上</option><option value="down">朝下</option></select></label>
            </div>
            <div class="two-fields">
              <label v-if="selectedText.writingMode !== 'vertical'" class="field"><span>每行字数</span><select v-model.number="selectedText.charactersPerLine"><option :value="0">自动换行</option><option v-for="count in 16" :key="count" :value="count + 1">每行 {{ count + 1 }} 字</option></select></label>
              <label v-else class="field"><span>竖排列数</span><select v-model.number="selectedText.verticalColumns"><option :value="0">自动列数</option><option v-for="count in 10" :key="count" :value="count">{{ count }} 列</option></select></label>
            </div>
            <button class="danger-button inspector-delete-text" @click="removeText"><Trash2 :size="15" />删除文字元素</button>
          </template>
        </template>
      </aside>
    </div>

    <div v-if="exportOpen" class="modal-backdrop" @mousedown.self="exportOpen = false">
      <section class="settings-modal export-modal" role="dialog" aria-modal="true" aria-labelledby="export-title">
        <div class="modal-heading">
          <div><span>发布设置</span><h2 id="export-title">导出漫画成品</h2></div>
          <button class="icon-button" title="关闭" @click="exportOpen = false"><X :size="18" /></button>
        </div>

        <div class="export-modal-body">
          <div class="export-settings-grid">
            <label class="field"><span>DPI</span><select v-model.number="layout.dpi" :disabled="layout.preset === 'digital'"><option :value="150">150</option><option :value="300">300</option><option :value="600">600</option></select></label>
            <label class="field"><span>出血 mm</span><input v-model.number="layout.bleedMm" type="number" min="0" max="10" step="0.5" :disabled="layout.preset === 'digital'" /></label>
            <label class="field"><span>安全区 mm</span><input v-model.number="layout.safeMarginMm" type="number" min="0" max="30" step="0.5" /></label>
            <label class="field"><span>长图宽度</span><input v-model.number="layout.webtoonWidth" type="number" min="720" max="2160" step="10" /></label>
            <label class="field"><span>长图格间距</span><input v-model.number="layout.webtoonGap" type="number" min="0" max="400" step="10" /></label>
          </div>

          <div class="export-format-heading"><span>选择格式</span><small>文件保存到系统下载目录</small></div>
          <div class="export-format-list">
            <button @click="exportFromDialog('png')"><FileImage :size="20" /><span><b>分页 PNG</b><small>每页一张高清图片，打包为 ZIP</small></span><ChevronRight :size="17" /></button>
            <button @click="exportFromDialog('pdf')"><Download :size="20" /><span><b>印刷 PDF</b><small>按页面尺寸、DPI 和出血设置生成</small></span><ChevronRight :size="17" /></button>
            <button @click="exportFromDialog('webtoon')"><Download :size="20" /><span><b>Webtoon 长图</b><small>超过 16000 px 时自动切片打包</small></span><ChevronRight :size="17" /></button>
          </div>
        </div>
      </section>
    </div>
  </section>
</template>
