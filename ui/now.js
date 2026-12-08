"use strict";

const statsCache = new Map();
let statsFor = "";

const compact = { format: (n) => new Intl.NumberFormat(i18n.locale, { notation: "compact", maximumFractionDigits: 1 }).format(n) };
const exact = { format: (n) => new Intl.NumberFormat(i18n.locale).format(n) };

function statRow(iconName, value, label, title) {
  return h("div", { class: "stat", title: title || null }, icon(iconName), h("span", null, h("b", { text: value }), label ? ` ${label}` : ""));
}

function statRows(data) {
  const rows = [];
  if (!data) return rows;
  if (data.views) {
    rows.push(statRow("headphones", compact.format(data.views), plural(data.views, "прослуховування", "прослуховування", "прослуховувань"), t("{n} прослуховувань", { n: exact.format(data.views) })));
  }
  if (data.likes) {
    rows.push(statRow("heart", compact.format(data.likes), plural(data.likes, "вподобання", "вподобання", "вподобань"), t("{n} вподобань", { n: exact.format(data.likes) })));
  }
  if (data.released) {
    const date = new Date(`${data.released}T00:00:00`);
    const label = Number.isNaN(date.getTime()) ? data.released : date.toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
    rows.push(statRow("calendar", label, t("– реліз")));
  } else if (data.published) {
    rows.push(statRow("calendar", data.published, t("– опубліковано")));
  }
  return rows;
}

function paintStats(data) {
  const box = $("now-stats");
  if (data === "loading") {
    box.replaceChildren(h("div", { class: "stat-loading", text: t("Завантажую статистику…") }));
    return;
  }
  box.replaceChildren(...statRows(data));
}

async function statsOf(id) {
  if (statsCache.has(id)) return statsCache.get(id);
  const data = await yt("stats", id);
  statsCache.set(id, data);
  return data;
}

async function loadStats() {
  const id = currentId();
  if ($("now").hidden || id === statsFor) return;
  statsFor = id;
  if (!id) return paintStats(null);
  if (!statsCache.has(id)) paintStats("loading");
  try {
    const data = await statsOf(id);
    if (currentId() === id) paintStats(data);
  } catch (_) {
    if (currentId() === id) paintStats(null);
    statsFor = "";
  }
}

const lyricMessage = (status) =>
  ({
    idle: t("Увімкни трек – і тут з'явиться текст"),
    loading: t("Шукаю текст…"),
    none: t("Тексту для цього треку не знайшлося"),
    instrumental: t("Інструментал – без слів"),
    error: t("Не вдалося завантажити текст"),
  })[status] || "";

let lineModels = [];
let activeLine = -2;
let renderedLyrics = "";
const translation = { on: false, key: "", lines: null, same: false, loading: false };

function buildLineModels(lines, duration) {
  return lines.map((line, index) => {
    const start = line.t;
    if (line.words && line.words.length) {
      const timed = line.words.map((w) => ({ word: w.text, from: w.t, to: w.t + w.d, space: Boolean(w.space) }));
      return { start, words: timed, text: line.text };
    }
    const nextStart = index + 1 < lines.length ? lines[index + 1].t : Math.max(start + 4, duration || start + 4);
    const words = line.text.split(/\s+/).filter(Boolean);
    const letters = words.reduce((sum, word) => sum + word.length, 0);
    const gap = Math.max(0.4, nextStart - start);
    const natural = words.length * 0.32 + letters * 0.05 + 0.3;
    const sung = gap <= natural * 1.8 ? gap * 0.94 : natural * 1.25;
    const weights = words.map((word) => word.length + 2);
    const total = weights.reduce((a, b) => a + b, 0) || 1;
    let cursor = start;
    const timed = words.map((word, i) => {
      const length = (sung * weights[i]) / total;
      const item = { word, from: cursor, to: cursor + length, space: true };
      cursor += length;
      return item;
    });
    return { start, words: timed, text: line.text };
  });
}

const lyricTexts = () => (lyrics.status === "synced" ? lyrics.lines.map((l) => l.text) : lyrics.plain.split("\n"));

async function loadTranslation() {
  if (!translation.on || translation.key === lyrics.key || translation.loading) return;
  if (lyrics.status !== "synced" && lyrics.status !== "plain") return;
  const key = lyrics.key;
  translation.loading = true;
  try {
    const data = await invoke("translate_lyrics", { lines: lyricTexts() });
    if (lyrics.key !== key) return;
    Object.assign(translation, { key, lines: data.lines, same: data.same });
    if (data.same) toast(t("Пісня вже твоєю мовою"));
  } catch (error) {
    toast(String(error));
  } finally {
    translation.loading = false;
  }
  renderedLyrics = "";
  renderLyrics();
}

function translated(i, original) {
  if (!translation.on || translation.key !== lyrics.key || translation.same || !translation.lines) return "";
  const text = translation.lines[i] || "";
  return text && text.toLowerCase() !== original.trim().toLowerCase() ? text : "";
}

function renderLyrics() {
  const box = $("now-lyrics");
  if ($("now").hidden) return;
  const signature = `${lyrics.key}|${lyrics.status}|${lyrics.lines.length}|${lyrics.source}|${translation.on && translation.key === lyrics.key}`;
  if (signature === renderedLyrics) return;
  renderedLyrics = signature;
  activeLine = -2;
  $("now").classList.toggle("no-lyrics", !(lyrics.status === "synced" && lyrics.lines.length) && !(lyrics.status === "plain" && lyrics.plain));
  paintOffset();
  box.replaceChildren();
  box.className = "now-lyrics";
  box.scrollTop = 0;

  if (lyrics.status === "synced" && lyrics.lines.length) {
    lineModels = buildLineModels(lyrics.lines, player.duration);
    lineModels.forEach((model, index) => {
      const row = h("div", { class: "ly-line", role: "button", onclick: () => control("seek", model.start) });
      if (!model.words.length) row.textContent = "♪";
      model.words.forEach((item, i) => {
        if (i && model.words[i - 1].space) row.append(" ");
        const span = h("span", { class: "ly-word", text: item.word });
        item.node = span;
        row.append(span);
      });
      const trans = translated(index, model.text);
      if (trans) row.append(h("span", { class: "ly-trans", text: trans }));
      model.node = row;
      box.append(row);
    });
    appendLyricsSource(box);
    loadTranslation();
    return;
  }
  lineModels = [];
  if (lyrics.status === "plain" && lyrics.plain) {
    box.classList.add("plain");
    box.append(h("div", { class: "ly-note", text: t("Для цього треку є лише текст без синхронізації.") }));
    if (translation.on && translation.key === lyrics.key && !translation.same) {
      lyrics.plain.split("\n").forEach((line, i) => {
        box.append(h("div", { text: line }));
        const trans = translated(i, line);
        if (trans) box.append(h("div", { class: "ly-trans", text: trans }));
      });
    } else {
      box.append(lyrics.plain);
    }
    appendLyricsSource(box);
    loadTranslation();
    return;
  }
  box.classList.add("message");
  box.textContent = lyricMessage(player.track ? lyrics.status : "idle");
}

function appendLyricsSource(box) {
  if (lyrics.source) box.append(h("div", { class: "ly-source", text: t("Джерело тексту: {source}", { source: lyrics.source }) }));
}

function findLine(time) {
  let lo = 0;
  let hi = lineModels.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lineModels[mid].start <= time + 0.12) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

function paintLyrics(time) {
  if (!lineModels.length) return;
  const index = findLine(time);
  if (index !== activeLine) {
    activeLine = index;
    lineModels.forEach((model, i) => {
      model.node.classList.toggle("active", i === index);
      model.node.classList.toggle("past", i < index);
    });
    const target = lineModels[Math.max(index, 0)].node;
    const box = $("now-lyrics");
    const rect = box.getBoundingClientRect();
    const top = target.getBoundingClientRect().top - rect.top + box.scrollTop;
    const visible = fullscreen
      ? rect.height
      : Math.max(0, Math.min(rect.bottom, $("pb-open").closest(".playerbar").getBoundingClientRect().top) - rect.top);
    if (fullscreen) {
      box.scrollTo({ top: Math.max(0, top - (visible - target.offsetHeight) / 2), behavior: "smooth" });
    } else {
      const share = window.innerWidth < 600 ? 0.22 : 0.34;
      box.scrollTo({ top: Math.max(0, top - visible * share), behavior: "smooth" });
    }
  }
  if (index < 0) return;
  // Прогрес слів – не частіше ~30 к/с і лише там, де значення змінилось (тобто фактично на активному слові).
  const now = performance.now();
  if (index === wordsLine && now - wordsPaintedAt < 33) return;
  wordsLine = index;
  wordsPaintedAt = now;
  for (const item of lineModels[index].words) {
    const span = item.to - item.from;
    const progress = span > 0 ? Math.min(1, Math.max(0, (time - item.from) / span)) : 1;
    const value = `${(progress * 100).toFixed(1)}%`;
    if (item.p === value) continue;
    item.p = value;
    item.node.style.setProperty("--p", value);
  }
}
let wordsLine = -1;
let wordsPaintedAt = 0;

function applyLyrics(next) {
  if (lyrics && next && lyrics.key === next.key && lyrics.status === next.status && JSON.stringify(lyrics.lines) === JSON.stringify(next.lines)) return;
  lyrics = next;
  renderedLyrics = "";
  renderLyrics();
  frame();
}

function openNow(queue) {
  if (queue) $("now").dataset.queue = queue;
  else delete $("now").dataset.queue;
  showAnimated($("now"));
  $("pb-lyrics").setAttribute("aria-pressed", "true");
  syncQueueButton();
  renderedLyrics = "";
  renderLyrics();
  renderQueue();
  loadStats();
  activeLine = -2;
  startLoop();
}
function closeNow() {
  setFullscreen(false);
  hideAnimated($("now"));
  $("pb-lyrics").setAttribute("aria-pressed", "false");
  syncQueueButton();
}

let fullscreen = false;
let idleTimer = 0;
const appWindow = window.__TAURI__.window && window.__TAURI__.window.getCurrentWindow ? window.__TAURI__.window.getCurrentWindow() : null;

function setFullscreen(on) {
  if (on === fullscreen) return;
  fullscreen = on;
  if (on && !isOpen($("now"))) openNow("off");
  if (on) $("now").dataset.queue = "off";
  document.body.classList.toggle("fullscreen", on);
  const center = document.querySelector(".pb-center");
  if (on) $("now-controls").append(center);
  else document.querySelector(".playerbar .pb-right").before(center);
  document.body.classList.remove("idle");
  clearTimeout(idleTimer);
  if (on) idleTimer = setTimeout(() => document.body.classList.add("idle"), 2500);
  const button = $("now-fullscreen");
  button.replaceChildren(icon(on ? "fullscreenExit" : "fullscreen"));
  button.title = on ? t("Вийти з повного екрана (F11)") : t("Текст на весь екран (F11)");
  if (appWindow) appWindow.setFullscreen(on).catch(() => {});
  invoke("visualizer_set", { on }).catch(() => {});
  levels = null;
  if (on) startVisualizer();
  activeLine = -2;
}
$("now-fullscreen").addEventListener("click", () => setFullscreen(!fullscreen));
document.addEventListener("mousemove", () => {
  if (!fullscreen) return;
  document.body.classList.remove("idle");
  clearTimeout(idleTimer);
  idleTimer = setTimeout(() => document.body.classList.add("idle"), 2500);
});

let levels = null;
let shownLevels = new Array(24).fill(0);
listen("levels", (event) => {
  levels = event.payload;
});
// Колір смуг читаємо зі стилів лише після зміни теми, а не в кожному кадрі.
let visualizerColor = "";
new MutationObserver(() => (visualizerColor = "")).observe(document.documentElement, { attributes: true, attributeFilter: ["style", "class"] });
let visualizerFrame = 0;
let shownPulse = "";
function startVisualizer() {
  if (!visualizerFrame && fullscreen && !document.hidden) visualizerFrame = requestAnimationFrame(drawVisualizer);
}
function drawVisualizer() {
  visualizerFrame = 0;
  if (!fullscreen || document.hidden) return;
  const canvas = $("now-visualizer");
  const ratio = window.devicePixelRatio || 1;
  const width = canvas.clientWidth * ratio;
  const height = canvas.clientHeight * ratio;
  if (canvas.width !== width || canvas.height !== height) {
    canvas.width = width;
    canvas.height = height;
  }
  const ctx = canvas.getContext("2d");
  ctx.clearRect(0, 0, width, height);
  const target = levels && !player.paused ? levels : null;
  shownLevels = shownLevels.map((v, i) => {
    const want = target ? target[i] || 0 : 0;
    return want > v ? v + (want - v) * 0.5 : v + (want - v) * 0.12;
  });
  if (!visualizerColor) visualizerColor = getComputedStyle(document.documentElement).getPropertyValue("--primary").trim() || "#d0bcff";
  const color = visualizerColor;
  const count = shownLevels.length;
  const gap = width / count;
  const bar = gap * 0.55;
  ctx.fillStyle = color;
  ctx.globalAlpha = 0.22;
  shownLevels.forEach((v, i) => {
    const h = Math.max(4 * ratio, v * height);
    const x = i * gap + (gap - bar) / 2;
    ctx.beginPath();
    ctx.roundRect(x, height - h, bar, h + bar, bar / 2);
    ctx.fill();
  });
  const bass = (shownLevels[0] + shownLevels[1] + shownLevels[2] + shownLevels[3]) / 4;
  const pulse = (1 + bass * 0.08).toFixed(3);
  if (pulse !== shownPulse) {
    shownPulse = pulse;
    $("now-bg").style.setProperty("--pulse", pulse);
  }
  // На паузі смуги згасають до нуля, і далі малювати нічого; frame() запустить знову, коли заграє.
  if (player.paused && shownLevels.every((v) => v < 0.002)) return;
  visualizerFrame = requestAnimationFrame(drawVisualizer);
}

const offsetKey = () => `lyricOffset:${currentId()}`;
function lyricOffset() {
  const value = Number(localStorage.getItem(offsetKey()));
  return Number.isFinite(value) ? value : 0;
}
function shiftLyrics(delta) {
  const next = Math.round((lyricOffset() + delta) * 10) / 10;
  if (next) localStorage.setItem(offsetKey(), String(next));
  else localStorage.removeItem(offsetKey());
  paintOffset();
  activeLine = -2;
  frame();
}
function paintOffset() {
  const value = lyricOffset();
  $("lyric-offset-value").textContent = t("{n} с", { n: value ? `${value > 0 ? "+" : "−"}${Math.abs(value).toFixed(1)}` : "0" });
  $("lyric-offset").hidden = lyrics.status !== "synced";
}
$("lyric-earlier").addEventListener("click", () => shiftLyrics(-0.5));
$("lyric-later").addEventListener("click", () => shiftLyrics(0.5));
$("lyric-offset-value").addEventListener("click", () => shiftLyrics(-lyricOffset()));
function nowQueueShown() {
  return getComputedStyle(document.querySelector(".now-queue")).display !== "none";
}
function syncQueueButton() {
  const shown = isOpen($("now")) ? nowQueueShown() : isOpen($("queue-panel"));
  $("pb-queue").setAttribute("aria-pressed", String(shown));
}

// DOM чіпаємо лише тоді, коли значення справді змінилось: смуга – через --ratio (лише transform у CSS),
// час – раз на секунду.
const shown = { ratio: "", now: "", total: "" };
function frame() {
  const ratio = scrubRatio != null ? scrubRatio : player.duration ? Math.min(1, position() / player.duration) : 0;
  const time = ratio * player.duration;
  const ratioText = ratio.toFixed(4);
  if (ratioText !== shown.ratio) $("pb-progress").style.setProperty("--ratio", (shown.ratio = ratioText));
  const nowText = formatTime(time);
  if (nowText !== shown.now) $("pb-now").textContent = shown.now = nowText;
  const totalText = formatTime(player.duration);
  if (totalText !== shown.total) $("pb-total").textContent = shown.total = totalText;
  if (!$("now").hidden) paintLyrics(time + lyricOffset());
  startLoop();
  if (!player.paused) startVisualizer();
}

// rAF-цикл тексту пісні крутиться лише тоді, коли текст відкрито, трек грає і вікно видно.
let loopFrame = 0;
const loopWanted = () => !$("now").hidden && !player.paused && !document.hidden;
function startLoop() {
  if (!loopFrame && loopWanted()) loopFrame = requestAnimationFrame(loop);
}
function loop() {
  loopFrame = 0;
  if (!loopWanted()) return;
  frame();
}
setInterval(() => {
  if (!document.hidden && !player.paused) frame();
}, 250);

document.addEventListener("visibilitychange", () => {
  document.documentElement.classList.toggle("page-hidden", document.hidden);
  if (document.hidden) {
    cancelAnimationFrame(loopFrame);
    cancelAnimationFrame(visualizerFrame);
    loopFrame = visualizerFrame = 0;
    if (fullscreen) invoke("visualizer_set", { on: false }).catch(() => {});
    return;
  }
  if (fullscreen) {
    invoke("visualizer_set", { on: true }).catch(() => {});
    levels = null;
    startVisualizer();
  }
  frame();
});
