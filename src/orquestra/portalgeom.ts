// Portal geometry (pure, tested).

/** Where the page image actually sits inside its box (object-fit: contain leaves bars). */
export function contentRect(boxW: number, boxH: number, natW: number, natH: number): { x: number; y: number; w: number; h: number } {
  if (!natW || !natH || !boxW || !boxH) return { x: 0, y: 0, w: boxW, h: boxH };
  const s = Math.min(boxW / natW, boxH / natH);
  const w = natW * s;
  const h = natH * s;
  return { x: (boxW - w) / 2, y: (boxH - h) / 2, w, h };
}
