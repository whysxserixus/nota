"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const $ = (id) => document.getElementById(id);
const el = {
  backdrop: $("backdrop"),
  cover: $("cover"),
  coverEmpty: $("cover-empty"),
  title: $("title"),
  artist: $("artist"),
  play: $("icon-play"),
  pause: $("icon-pause"),
  fill: $("fill"),
  progress: $("progress"),
  now: $("time-now"),
  total: $("time-total"),
  line: $("line"),
  lyrics: $("lyrics"),
  lyricsButton: $("btn-lyrics"),
  like: $("btn-like"),
  spotify: $("btn-spotify"),
  volume: $("volume"),
  volumeValue: $("volume-value"),
};

const message = (status) =>
  ({
    loading: t("Шукаю текст…"),
    none: t("Тексту для цього треку не знайшлося"),
    instrumental: t("Інструментал – без слів"),
    error: t("Не вдалося завантажити текст"),
    plain: t("Є лише текст без синхронізації – розгорни, щоб прочитати"),
  })[status] || "";

let player = { hasTrack: false, paused: true, ticking: false, position: 0, duration: 0 };
let receivedAt = performance.now();
let lyrics = { key: "", status: "idle", lines: [], plain: "" };
let activeIndex = -2;
let expanded = false;
let shownCover = null;
let renderedKey = null;

const control = (action, value) => invoke("control", { action, value: value ?? null }).catch(() => {});

const format = (seconds) => {
  const total = Math.max(0, Math.floor(seconds || 0));
  const m = Math.floor(total / 60);
  const s = String(total % 60).padStart(2, "0");
  return `${m}:${s}`;
};

const position = () => {
  let p = player.position || 0;
  if (player.ticking) p += (performance.now() - receivedAt) / 1000;
  return player.duration ? Math.min(p, player.duration) : p;
};

function applyPlayer(next) {
  player = next.hasTrack ? next : { ...next, paused: true, position: 0, duration: 0 };
  next = player;
  receivedAt = performance.now();

  // Стан приходить щосекунди: у DOM пишемо лише змінене.
  const title = next.hasTrack ? next.title : t("Нічого не грає");
  if (el.title.textContent !== title) el.title.textContent = title;
  if (el.like.hidden !== !next.canRate) el.like.hidden = !next.canRate;
  const liked = String(next.rating === "LIKE");
  if (el.like.getAttribute("aria-pressed") !== liked) el.like.setAttribute("aria-pressed", liked);
  const spotify = next.service === "spotify";
  if (el.spotify.hidden !== !(spotify && next.hasTrack)) el.spotify.hidden = !(spotify && next.hasTrack);
  // Текстів зі Spotify нема, тож і кнопка зайва.
  if (el.lyricsButton.hidden !== spotify) {
    el.lyricsButton.hidden = spotify;
    if (spotify && expanded) setExpanded(false);
  }
  if (!volumeHeld) showVolume(next.volume);
  const artist = next.hasTrack ? next.artist : t("Увімкни трек у Nota");
  if (el.artist.textContent !== artist) el.artist.textContent = artist;
  const hint = next.hasTrack ? next.title : "";
  if (el.title.title !== hint) el.title.title = hint;
  el.play.toggleAttribute("hidden", !next.paused);
  el.pause.toggleAttribute("hidden", next.paused);

  const cover = next.hasTrack ? next.cover : "";
  if (cover !== shownCover) {
    shownCover = cover;
    NotaTheme.apply(cover);
    if (cover) {
      el.cover.src = cover;
      el.cover.hidden = false;
      el.coverEmpty.hidden = true;
      // Обкладинки Spotify не можна розмивати чи перекривати.
      if (!spotify) el.backdrop.style.backgroundImage = `url("${cover.replace(/["\\\n]/g, "")}")`;
      el.backdrop.classList.toggle("on", !spotify);
    } else {
      el.cover.hidden = true;
      el.cover.removeAttribute("src");
      el.coverEmpty.hidden = false;
      el.backdrop.classList.remove("on");
    }
  }
  frame();
}

function applyLyrics(next) {
  lyrics = next;
  activeIndex = -2;
  renderedKey = null;
  renderLyrics();
  frame();
}

function renderLyrics() {
  if (!expanded) return;
  const signature = `${lyrics.key}|${lyrics.status}`;
  if (renderedKey === signature) return;
  renderedKey = signature;

  const box = el.lyrics;
  box.replaceChildren();
  box.className = "lyrics";
  box.scrollTop = 0;

  if (lyrics.status === "synced" && lyrics.lines.length) {
    lyrics.lines.forEach((line, index) => {
      const row = document.createElement("button");
      row.type = "button";
      row.className = "lrc";
      row.dataset.index = String(index);
      row.textContent = line.text || "♪";
      row.addEventListener("click", () => control("seek", line.t));
      box.appendChild(row);
    });
  } else if (lyrics.status === "plain" && lyrics.plain) {
    box.classList.add("plain");
    box.textContent = lyrics.plain;
  } else {
    box.classList.add("message");
    box.textContent = player.hasTrack ? (player.service === "spotify" ? "" : message(lyrics.status)) : t("Увімкни трек – і тут з'явиться текст");
  }
}

function findActive(time) {
  const lines = lyrics.lines;
  let lo = 0;
  let hi = lines.length - 1;
  let found = -1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    if (lines[mid].t <= time + 0.15) {
      found = mid;
      lo = mid + 1;
    } else {
      hi = mid - 1;
    }
  }
  return found;
}

// DOM оновлюємо лише при зміні значень; смуга рухається через --ratio (у CSS це лише transform).
const shown = { ratio: "", now: "", total: "", percent: "" };
function frame() {
  const time = position();
  const ratio = player.duration ? Math.min(1, time / player.duration) : 0;
  const ratioText = ratio.toFixed(4);
  if (ratioText !== shown.ratio) el.progress.style.setProperty("--ratio", (shown.ratio = ratioText));
  const nowText = format(time);
  if (nowText !== shown.now) el.now.textContent = shown.now = nowText;
  const totalText = format(player.duration);
  if (totalText !== shown.total) el.total.textContent = shown.total = totalText;
  const percent = String(Math.round(ratio * 100));
  if (percent !== shown.percent) el.progress.setAttribute("aria-valuenow", (shown.percent = percent));

  if (lyrics.status !== "synced") {
    const text = player.hasTrack ? (player.service === "spotify" ? "" : message(lyrics.status)) : "";
    if (el.line.textContent !== text) el.line.textContent = text;
    el.line.classList.add("muted");
    return;
  }

  const index = findActive(time);
  if (index === activeIndex) return;
  activeIndex = index;

  const current = index >= 0 ? lyrics.lines[index].text : "";
  el.line.textContent = current || "♪";
  el.line.classList.toggle("muted", !current);

  if (!expanded) return;
  const rows = el.lyrics.children;
  for (let i = 0; i < rows.length; i += 1) {
    rows[i].classList.toggle("active", i === index);
    rows[i].classList.toggle("past", i < index);
  }
  const target = rows[Math.max(index, 0)];
  if (target) {
    const box = el.lyrics;
    const top = target.offsetTop - box.clientHeight / 2 + target.offsetHeight / 2;
    box.scrollTo({ top: Math.max(0, top), behavior: "smooth" });
  }
}

async function setExpanded(value) {
  expanded = value;
  document.body.classList.toggle("expanded", expanded);
  el.lyrics.hidden = !expanded;
  el.lyricsButton.setAttribute("aria-pressed", String(expanded));
  await invoke("mini_set_expanded", { expanded }).catch(() => {});
  renderedKey = null;
  activeIndex = -2;
  renderLyrics();
  frame();
}

$("btn-prev").addEventListener("click", () => control("previous"));
$("btn-next").addEventListener("click", () => control("next"));
$("btn-play").addEventListener("click", () => control("toggle"));
$("btn-lyrics").addEventListener("click", () => setExpanded(!expanded));
$("btn-main").addEventListener("click", () => invoke("show_main").catch(() => {}));
$("btn-hide").addEventListener("click", () => invoke("mini_hide").catch(() => {}));
el.like.addEventListener("click", () => {
  if (!player.videoId) return;
  invoke("rate", { videoId: player.videoId, status: player.rating === "LIKE" ? "INDIFFERENT" : "LIKE" }).catch(() => {});
});

el.progress.addEventListener("click", (event) => {
  if (!player.duration) return;
  const rect = el.progress.getBoundingClientRect();
  const ratio = Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
  control("seek", ratio * player.duration);
});
el.progress.addEventListener("keydown", (event) => {
  if (!player.duration) return;
  if (event.key === "ArrowRight") control("seek", Math.min(player.duration, position() + 5));
  if (event.key === "ArrowLeft") control("seek", Math.max(0, position() - 5));
});

document.addEventListener("keydown", (event) => {
  if (event.target instanceof HTMLElement && event.target.closest("button, input, [role=slider]")) return;
  if (event.code === "Space") {
    event.preventDefault();
    control("toggle");
  }
});
document.addEventListener("contextmenu", (event) => event.preventDefault());

let volumeHeld = false;
// Відсоток поруч і підказка; DOM чіпаємо лише при зміні значення чи мови.
function showVolume(value) {
  if (el.volume.value !== String(value)) el.volume.value = String(value);
  const label = t("Гучність: {value}\u00a0%", { value });
  if (el.volume.title === label) return;
  el.volume.title = label;
  el.volume.setAttribute("aria-valuetext", label);
  el.volume.style.setProperty("--fill", `${value}%`);
  el.volumeValue.textContent = t("{value}\u00a0%", { value });
}
function setVolume(value) {
  showVolume(value);
  control("volume", value);
}
el.volume.addEventListener("input", () => setVolume(Number(el.volume.value)));
el.volume.addEventListener("pointerdown", () => (volumeHeld = true));
el.volume.addEventListener("pointerup", () => (volumeHeld = false));
el.volume.addEventListener("lostpointercapture", () => (volumeHeld = false));
el.volume.addEventListener(
  "wheel",
  (event) => {
    event.preventDefault();
    const current = Number(el.volume.value);
    const next = Math.min(100, Math.max(0, current + (event.deltaY < 0 ? 5 : -5)));
    if (next !== current) setVolume(next);
  },
  { passive: false },
);

let playerLive = false;
let lyricsLive = false;

let lastState = null;
const adapt = (np) => ({
  hasTrack: Boolean(np.track),
  title: np.track ? np.track.title : "",
  artist: np.status === "ad" ? t("Реклама YouTube") : np.track ? np.track.artist : "",
  cover: np.track ? np.track.cover : "",
  paused: np.paused,
  ticking: np.status === "playing",
  position: np.position,
  duration: np.duration,
  videoId: np.track ? np.track.videoId : "",
  rating: np.rating || "",
  canRate: Boolean(np.track) && np.track.source !== "local" && Boolean(np.loggedIn) && np.status !== "ad",
  volume: np.volume ?? 100,
  service: np.service || "youtube",
});

el.spotify.addEventListener("click", () => player.videoId && invoke("spotify_open", { uri: `spotify:track:${player.videoId}` }).catch(() => {}));

listen("player-state", (event) => {
  playerLive = true;
  applyPlayer(adapt((lastState = event.payload)));
});
listen("lyrics", (event) => {
  lyricsLive = true;
  applyLyrics(event.payload);
});

invoke("get_snapshot")
  .then((snapshot) => {
    if (!playerLive) applyPlayer(adapt((lastState = snapshot.player)));
    if (!lyricsLive) applyLyrics(snapshot.lyrics);
  })
  .catch(() => {});

i18n.onChange(() => {
  const at = receivedAt;
  if (lastState) applyPlayer(adapt(lastState));
  receivedAt = at;
  showVolume(Number(el.volume.value));
  renderedKey = null;
  renderLyrics();
});

setInterval(() => {
  if (!document.hidden && !player.paused) frame();
}, 200);
document.addEventListener("visibilitychange", () => {
  document.documentElement.classList.toggle("page-hidden", document.hidden);
  if (!document.hidden) {
    frame();
    requestAnimationFrame(syncMiniSize);
  }
});

const card = $("card");
const controls = document.querySelector(".controls");
function syncMiniSize() {
  if (expanded || document.hidden) return;
  const padBottom = parseFloat(getComputedStyle(card).paddingBottom) || 0;
  const neededH = Math.ceil(el.line.getBoundingClientRect().bottom - card.getBoundingClientRect().top + padBottom);
  const controlsOverflow = controls ? Math.max(0, controls.scrollWidth - controls.clientWidth) : 0;
  const neededW = controlsOverflow > 0 ? Math.ceil(window.innerWidth + controlsOverflow) : 0;
  invoke("mini_sync_size", { width: neededW, height: neededH, dpr: window.devicePixelRatio || 1 }).catch(() => {});
}
function watchDpr() {
  matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`).addEventListener(
    "change",
    () => {
      requestAnimationFrame(syncMiniSize);
      watchDpr();
    },
    { once: true },
  );
}
watchDpr();
document.fonts?.ready.then(() => requestAnimationFrame(syncMiniSize));
window.addEventListener("load", () => requestAnimationFrame(syncMiniSize));
