"use strict";

window.NotaTheme = (() => {
  const DEFAULT = { h: 300, c: 1 };
  const SIZE = 40;
  let last = "";

  const linear = (v) => {
    v /= 255;
    return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4;
  };

  function oklch(r, g, b) {
    const lr = linear(r);
    const lg = linear(g);
    const lb = linear(b);
    const l = Math.cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb);
    const m = Math.cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb);
    const s = Math.cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb);
    const L = 0.2104542553 * l + 0.793617785 * m - 0.0040720468 * s;
    const A = 1.9779984951 * l - 2.428592205 * m + 0.4505937099 * s;
    const B = 0.0259040371 * l + 0.7827717662 * m - 0.808675766 * s;
    const C = Math.hypot(A, B);
    const H = (Math.atan2(B, A) * 180) / Math.PI;
    return { L, C, H: H < 0 ? H + 360 : H };
  }

  function seed(data) {
    const bins = new Float64Array(36);
    const chroma = new Float64Array(36);
    for (let i = 0; i < data.length; i += 4) {
      if (data[i + 3] < 128) continue;
      const { L, C, H } = oklch(data[i], data[i + 1], data[i + 2]);
      if (C < 0.03 || L < 0.15 || L > 0.95) continue;
      const bin = Math.floor(H / 10) % 36;
      const weight = C * C;
      bins[bin] += weight;
      chroma[bin] += C * weight;
    }
    let best = -1;
    let score = 0;
    for (let i = 0; i < 36; i++) {
      const s = bins[i] * 2 + bins[(i + 35) % 36] + bins[(i + 1) % 36];
      if (s > score) {
        score = s;
        best = i;
      }
    }
    if (best < 0 || bins[best] === 0) return { h: DEFAULT.h, c: 0.25 };
    const lo = (best + 35) % 36;
    const hi = (best + 1) % 36;
    const total = bins[lo] + bins[best] + bins[hi];
    const angle = (i) => (i * 10 + 5) * (Math.PI / 180);
    let x = 0;
    let y = 0;
    for (const i of [lo, best, hi]) {
      x += Math.cos(angle(i)) * bins[i];
      y += Math.sin(angle(i)) * bins[i];
    }
    let h = (Math.atan2(y, x) * 180) / Math.PI;
    if (h < 0) h += 360;
    const avgChroma = (chroma[lo] + chroma[best] + chroma[hi]) / total;
    const c = Math.min(1, Math.max(0.25, avgChroma / 0.16));
    return { h, c };
  }

  // A new theme recolours everything at once. Only large surfaces change smoothly (transitions longer than a
  // second), not the highlight of every row and button: hundreds of such transitions would hold the main
  // thread for several dozen frames.
  function set(target, { h, c }) {
    target.style.setProperty("--seed-h", h.toFixed(1));
    target.style.setProperty("--seed-c", c.toFixed(3));
    for (const change of document.getAnimations()) {
      if (/color$/.test(change.transitionProperty) && change.effect.getTiming().duration < 1000) change.finish();
    }
  }

  function apply(url, target = document.documentElement) {
    if (url === last) return;
    last = url;
    if (!url) {
      set(target, DEFAULT);
      return;
    }
    const img = new Image();
    img.crossOrigin = "anonymous";
    img.decoding = "async";
    img.onload = () => {
      if (url !== last) return;
      try {
        const canvas = document.createElement("canvas");
        canvas.width = SIZE;
        canvas.height = SIZE;
        const ctx = canvas.getContext("2d", { willReadFrequently: true });
        ctx.drawImage(img, 0, 0, SIZE, SIZE);
        set(target, seed(ctx.getImageData(0, 0, SIZE, SIZE).data));
      } catch (_) {
        set(target, DEFAULT);
      }
    };
    img.onerror = () => {
      if (url === last) set(target, DEFAULT);
    };
    img.src = url;
  }

  set(document.documentElement, DEFAULT);
  return { apply };
})();
