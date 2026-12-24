// One source-normalized coordinate space, shared by draw, drag and overlay.
export interface Rect { x: number; y: number; w: number; h: number }
const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, n));
export function containRect(stageW: number, stageH: number, imageW: number, imageH: number): Rect | null {
  if (![stageW, stageH, imageW, imageH].every(n => Number.isFinite(n) && n > 0)) return null;
  const scale = Math.min(stageW / imageW, stageH / imageH);
  const w = imageW * scale, h = imageH * scale;
  return { x: (stageW - w) / 2, y: (stageH - h) / 2, w, h };
}
export function imagePoint(x: number, y: number, frame: Rect, allowClamp = false) {
  if (!Number.isFinite(x) || !Number.isFinite(y) || frame.w <= 0 || frame.h <= 0) return null;
  const u = (x - frame.x) / frame.w, v = (y - frame.y) / frame.h;
  if (!allowClamp && (u < 0 || u > 1 || v < 0 || v > 1)) return null;
  return { x: clamp(u, 0, 1), y: clamp(v, 0, 1) };
}
export function boundedAnnotation(rect: Rect): Rect {
  const finite = (n: number, fallback: number) => Number.isFinite(n) ? n : fallback;
  // Four-decimal precision (< 0.2px on a standard 1920 frame). Clamp size
  // first so even edge/keyboard tweaks never produce x+w > 1 or y+h > 1.
  const quantize = (n: number) => Math.round(n * 10000) / 10000;
  const w = quantize(clamp(finite(rect.w, .05), .025, 1));
  const h = quantize(clamp(finite(rect.h, .04), .025, 1));
  return { x: quantize(clamp(finite(rect.x, 0), 0, 1 - w)),
    y: quantize(clamp(finite(rect.y, 0), 0, 1 - h)), w, h };
}
export function annotationStyle(rect: Rect, frame: Rect, stageW: number, stageH: number) {
  return {
    left: `${(frame.x + frame.w * rect.x) / stageW * 100}%`,
    top: `${(frame.y + frame.h * rect.y) / stageH * 100}%`,
    width: `${frame.w * rect.w / stageW * 100}%`,
    height: `${frame.h * rect.h / stageH * 100}%`,
  };
}
