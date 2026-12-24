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
    // Про старі альбоми Spotify знає лише рік, а «1979» розібралося б як 1 січня.
    const date = new Date(data.released.length === 10 ? `${data.released}T00:00:00` : NaN);
    const label = Number.isNaN(date.getTime()) ? data.released : date.toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
    rows.push(statRow("calendar", label, t("– реліз")));
  } else if (data.published) {
    rows.push(statRow("calendar", data.published, t("– опубліковано")));
  }
  if (data.own) rows.push(statRow("headphones", exact.format(data.own), plural(data.own, "твоє прослуховування", "твої прослуховування", "твоїх прослуховувань")));
  if (data.number) rows.push(statRow("queue", data.total ? t("{n} з {total}", { n: data.number, total: data.total }) : String(data.number), t("– номер в альбомі")));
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
  const data = await (onSpotify() ? invoke("spotify_song", { id }) : yt("stats", id));
  statsCache.set(id, data);
  return data;
}

async function loadStats() {
  const id = currentId();
  if ($("now").hidden || id === statsFor) return;
  statsFor = id;
  if (!id || isLocal(player.track)) return paintStats(null);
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

// Тексту нема – як на телефоні показуємо велику обкладинку (клас `no-lyrics`). Поки текст шукається,
// режим не міняємо секунду: зазвичай текст встигає, і екран не блимає обкладинкою.
let coverTimer = 0;
function syncCoverMode() {
  const now = $("now");
  const found = (lyrics.status === "synced" && lyrics.lines.length) || (lyrics.status === "plain" && lyrics.plain);
  clearTimeout(coverTimer);
  if (found || !player.track) now.classList.remove("no-lyrics");
  else if (lyrics.status === "loading") coverTimer = setTimeout(() => now.classList.add("no-lyrics"), 1000);
  else now.classList.add("no-lyrics");
}

function renderLyrics() {
  const box = $("now-lyrics");
  if ($("now").hidden) return;
  const signature = `${lyrics.key}|${lyrics.status}|${lyrics.lines.length}|${lyrics.source}|${translation.on && translation.key === lyrics.key}`;
  if (signature === renderedLyrics) return;
  renderedLyrics = signature;
  activeLine = -2;
  syncCoverMode();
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

// Рядок загоряється трохи раніше за перше слово.
const LINE_LEAD = 0.12;
function findLine(time) {
  let lo = 0;
  let hi = lineModels.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lineModels[mid].start <= time + LINE_LEAD) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

// Активний рядок ширший (`font-stretch`). Ширина літер міняється одразу, а плавність дає масштаб:
// анімована `font-stretch` верстала б текст наново щокадру.
function stretchLines(models) {
  if (reducedMotion.matches) return () => {};
  const size = ({ node, words }) => [words.reduce((sum, word) => sum + word.node.offsetWidth, 0), node.offsetHeight];
  const lines = models.filter((model) => model?.words.length).map((model) => [model, ...size(model)]);
  return () => {
    const now = lines.map(([model]) => size(model));
    lines.forEach(([{ node }, width, height], i) => {
      // Слова перейшли на інший рядок – масштаб тут не допоможе.
      if (now[i][1] !== height || now[i][0] === width) return;
      const root = getComputedStyle(node);
      node.animate([{ scale: `${width / now[i][0]} 1`, offset: 0 }], { duration: parseFloat(root.getPropertyValue("--t")), easing: root.getPropertyValue("--spring").trim() });
    });
  };
}

// Повертає, за скільки секунд на екрані знову щось зміниться: 0 – слово саме заливається.
function paintLyrics(time) {
  const index = findLine(time);
  if (index !== activeLine) {
    const settle = stretchLines([lineModels[activeLine], lineModels[index]]);
    activeLine = index;
    lineModels.forEach((model, i) => {
      model.node.classList.toggle("active", i === index);
      model.node.classList.toggle("past", i < index);
    });
    settle();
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
  let wait = index + 1 < lineModels.length ? lineModels[index + 1].start - LINE_LEAD - time : Infinity;
  if (index < 0) return wait;
  // Заливка слів – кожен крок циклу, але DOM пишемо лише там, де значення змінилось (фактично активне слово).
  // Нова позиція з двигуна буває трохи позаду інтерполяції – такий крок назад не показуємо, щоб заливка не смикалась.
  if (time < wordsTime && wordsTime - time < 0.4) time = wordsTime;
  wordsTime = time;
  for (const item of lineModels[index].words) {
    const span = item.to - item.from;
    const progress = span > 0 ? Math.min(1, Math.max(0, (time - item.from) / span)) : 1;
    if (progress < 1) wait = Math.min(wait, Math.max(0, item.from - time));
    const value = `${(progress * 100).toFixed(1)}%`;
    if (item.p === value) continue;
    item.p = value;
    item.node.style.setProperty("--p", value);
  }
  return wait;
}
let wordsTime = 0;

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
  if (!player.paused) frame();
  syncMotion();
}
function closeNow() {
  setFullscreen(false);
  hideAnimated($("now"));
  syncMotion();
  $("pb-lyrics").setAttribute("aria-pressed", "false");
  syncQueueButton();
}

// Вікно, яке цілком закрили інші, Chromium вважає видимим (див. `window_covered`), тож поки щось грає, питаємо самі:
// у закритому вікні хвиля, обкладинка й заливка слів стоять. На телефоні питати нема про що.
const sight = { watched: false, covered: false, timer: 0 };
const unseen = () => document.hidden || sight.covered;
function watchCover() {
  const watched = !player.paused && !document.hidden && !document.documentElement.classList.contains("remote");
  if (watched === sight.watched) return;
  sight.watched = watched;
  if (watched) return checkCovered();
  clearTimeout(sight.timer);
  setCovered(false);
}
async function checkCovered() {
  const covered = await invoke("window_covered").catch(() => false);
  if (!sight.watched) return;
  clearTimeout(sight.timer);
  sight.timer = setTimeout(checkCovered, covered ? 500 : 2000);
  setCovered(covered);
}
function setCovered(covered) {
  if (covered === sight.covered) return;
  sight.covered = covered;
  syncSeen();
}
function syncSeen() {
  document.documentElement.classList.toggle("page-hidden", unseen());
  syncMotion();
  frame();
}
// Вікно, на яке навели мишу чи перейшли, вже видно – не чекаємо наступного опитування.
for (const type of ["focus", "pointerover"]) window.addEventListener(type, () => sight.covered && checkCovered());

// Жива обкладинка: рухається сам малюнок (`cover-*` в app.css), кадри робить композитор без JS.
// Рух іде, лише поки його видно; без малюнка чи з вимкненою у Windows анімацією лишається звичайна обкладинка.
let coverMotion = false;
function syncMotion() {
  const cover = $("now-cover");
  const stage = $("now-stage");
  // Поки вантажиться обкладинка наступного треку, рух не скидаємо.
  const drawn = cover.complete ? cover.naturalWidth > 0 : stage.classList.contains("alive");
  const alive = coverMotion && !reducedMotion.matches && !cover.hidden && drawn;
  stage.classList.toggle("alive", alive);
  stage.classList.toggle("moving", alive && isOpen($("now")) && !player.paused && !unseen());
}
function setCoverMotion(on) {
  coverMotion = on;
  syncMotion();
}
for (const type of ["load", "error"]) $("now-cover").addEventListener(type, syncMotion);
reducedMotion.addEventListener("change", syncMotion);
invoke("cover_motion_get").then(setCoverMotion, () => {});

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
  activeLine = -2;
}
$("now-fullscreen").addEventListener("click", () => setFullscreen(!fullscreen));
document.addEventListener("mousemove", () => {
  if (!fullscreen) return;
  document.body.classList.remove("idle");
  clearTimeout(idleTimer);
  idleTimer = setTimeout(() => document.body.classList.add("idle"), 2500);
});

// Офсети тексту (с) per-videoId живуть у застосунку (їх бачить Rust → Discord, і вони синхронізуються
// на телефон). Тут тримаємо кеш, бо lyricOffset() кличе синхронний rAF-цикл frame().
const offsetCache = {};
const offsetLoaded = new Set();
function lyricOffset() {
  return offsetCache[currentId()] || 0;
}
async function loadOffset(id) {
  if (!id || offsetLoaded.has(id)) return;
  offsetLoaded.add(id);
  let value = 0;
  try {
    value = await invoke("lyric_offset_get", { videoId: id });
  } catch (_) {
    offsetLoaded.delete(id);
    return;
  }
  // Не затираємо значення, яке користувач щойно змінив, поки летів запит.
  if (!(id in offsetCache)) offsetCache[id] = Number.isFinite(value) ? value : 0;
  if (currentId() === id) {
    activeLine = -2;
    paintOffset();
    frame();
  }
}
function shiftLyrics(delta) {
  const id = currentId();
  if (!id) return;
  offsetLoaded.add(id);
  const next = Math.round(((offsetCache[id] || 0) + delta) * 10) / 10;
  offsetCache[id] = next;
  invoke("lyric_offset_set", { videoId: id, offset: next }).catch(() => {});
  paintOffset();
  activeLine = -2;
  frame();
}
function paintOffset() {
  loadOffset(currentId());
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
function playedRatio() {
  if (scrubRatio != null) return scrubRatio;
  return player.duration ? Math.min(1, position() / player.duration) : 0;
}
function paintProgress() {
  const ratio = playedRatio();
  const ratioText = ratio.toFixed(4);
  if (ratioText !== shown.ratio) $("pb-progress").style.setProperty("--ratio", (shown.ratio = ratioText));
  const nowText = formatTime(ratio * player.duration);
  if (nowText !== shown.now) $("pb-now").textContent = shown.now = nowText;
  const totalText = formatTime(player.duration);
  if (totalText !== shown.total) $("pb-total").textContent = shown.total = totalText;
}
function frame() {
  paintProgress();
  clearTimeout(loopTimer);
  loopFrame ||= requestAnimationFrame(stepLyrics);
}

// Цикл тексту крутиться, лише коли текст видно, трек грає і є що заливати: між словами й у програшах він спить.
// Пауза між кроками тримає близько 60 кроків за секунду: на моніторі 180 Гц кожен кадр коштував цілого ядра.
// 12 мс менші за кадр 60 Гц, тож там крок припадає на кожен кадр.
const STEP_PAUSE = 12;
let loopTimer = 0;
let loopFrame = 0;
function stepLyrics() {
  loopFrame = 0;
  if ($("now").hidden || !lineModels.length || unseen()) return;
  const wait = paintLyrics(playedRatio() * player.duration + lyricOffset());
  if (player.paused || player.status !== "playing") return;
  loopTimer = setTimeout(() => (loopFrame = requestAnimationFrame(stepLyrics)), Math.max(STEP_PAUSE, Math.min(1, wait) * 1000));
}
setInterval(() => {
  if (!document.hidden && !player.paused) paintProgress();
}, 250);

document.addEventListener("visibilitychange", () => {
  watchCover();
  syncSeen();
});
