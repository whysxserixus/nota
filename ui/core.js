"use strict";

const { invoke } = window.__TAURI__.core;
const subscriptions = [i18n.subscription];
const listen = (event, handler) => {
  const done = window.__TAURI__.event.listen(event, handler);
  subscriptions.push(done);
  return done;
};

const $ = (id) => document.getElementById(id);
const volumeSliders = () => [$("pb-volume"), $("now-volume")];

const ICONS = {
  home: '<path d="M4 11l8-7 8 7v8a1 1 0 0 1-1 1h-4v-6h-6v6H5a1 1 0 0 1-1-1z"/>',
  search: '<circle cx="11" cy="11" r="7"/><path d="M20 20l-3.6-3.6"/>',
  library: '<path d="M5 4v16M10 4v16M15 5l4 14"/>',
  back: '<path d="M15 5l-7 7 7 7"/>',
  forward: '<path d="M9 5l7 7-7 7"/>',
  down: '<path d="M5 9l7 7 7-7"/>',
  fullscreen: '<path d="M4 9V4h5M20 9V4h-5M4 15v5h5M20 15v5h-5"/>',
  fullscreenExit: '<path d="M9 4v5H4M15 4v5h5M9 20v-5H4M15 20v-5h5"/>',
  shuffle: '<path d="M4 7h3c4 0 6 10 10 10h3M4 17h3c1.4 0 2.6-1.2 3.6-2.8M20 7h-3c-1.4 0-2.6 1.2-3.6 2.8M17 4l3 3-3 3M17 14l3 3-3 3"/>',
  refresh: '<path d="M20 11a8 8 0 1 0-2.3 5.7M20 4v7h-7"/>',
  repeat: '<path d="M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4"/>',
  private: '<path d="M3 3l18 18M10.6 6.1A9.8 9.8 0 0 1 12 6c5 0 8.5 4.5 9.5 6a17 17 0 0 1-3 3.4M6.6 7.6A16 16 0 0 0 2.5 12c1 1.5 4.5 6 9.5 6 1.7 0 3.2-.5 4.5-1.2M9.9 9.9a3 3 0 0 0 4.2 4.2"/>',
  repeatOne: '<path d="M17 3l3 3-3 3M4 11V9a3 3 0 0 1 3-3h13M7 21l-3-3 3-3M20 13v2a3 3 0 0 1-3 3H4M11.5 10.5l1.3-1v5"/>',
  lyrics: '<path d="M4 6h16M4 11h16M4 16h10"/>',
  translate: '<path d="M4 5h9M8.5 3v2M11 5c-.5 4-3.5 7-7 8.5M6.5 8.5c1.2 2.2 3.3 4 5.5 5M12.5 21l4.5-10 4.5 10M14 17.5h6"/>',
  queue: '<path d="M4 6h12M4 11h12M4 16h7M17 13v6l4-3z"/>',
  mini: '<rect x="3" y="5" width="18" height="14" rx="2"/><rect x="12" y="11" width="6" height="5" rx="1"/>',
  volume: '<path d="M4 10v4h3l5 4V6L7 10zM16 9a4 4 0 0 1 0 6M18.5 6.5a8 8 0 0 1 0 11"/>',
  close: '<path d="M6 6l12 12M18 6L6 18"/>',
  addNext: '<path d="M4 6h10M4 11h10M4 16h6M17 9v8M13 13h8"/>',
  calendar: '<rect x="4" y="5" width="16" height="15" rx="2"/><path d="M4 10h16M9 3v4M15 3v4"/>',
  headphones: '<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="4" height="6" rx="1.5"/><rect x="17" y="14" width="4" height="6" rx="1.5"/>',
  sleep: '<path d="M20 14.2A8 8 0 1 1 9.8 4a6.5 6.5 0 0 0 10.2 10.2z"/>',
  heart: '<path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.600-7 10-7 10z"/>',
  phone: '<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/>',
  party: '<circle cx="9" cy="8" r="3.2"/><path d="M3.5 19.5a5.5 5.5 0 0 1 11 0"/><circle cx="17" cy="9" r="2.4"/><path d="M15.2 14.6a4.5 4.5 0 0 1 5.8 4.9"/>',
  listen: '<path d="M4 15v-3a8 8 0 0 1 16 0v3"/><rect x="3" y="14" width="5" height="7" rx="2"/><rect x="16" y="14" width="5" height="7" rx="2"/>',
  image: '<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><circle cx="9" cy="9" r="1.8"/><path d="M20.5 15.5l-4.5-4.5-9 9.5"/>',
  bars: '<path d="M6 20v-7M12 20V5M18 20v-10"/>',
  chart: '<path d="M5 20V11M10 20V5M15 20v-7M20 20V9"/>',
  settings: '<path d="M9.6 5.4L9.8 2.5A9.8 9.8 0 0 1 14.2 2.5L14.4 5.4A7 7 0 0 1 16.5 6.6L19.2 5.3A9.8 9.8 0 0 1 21.4 9.1L18.9 10.8A7 7 0 0 1 18.9 13.2L21.4 14.9A9.8 9.8 0 0 1 19.2 18.7L16.5 17.4A7 7 0 0 1 14.4 18.6L14.2 21.5A9.8 9.8 0 0 1 9.8 21.5L9.6 18.6A7 7 0 0 1 7.5 17.4L4.8 18.7A9.8 9.8 0 0 1 2.6 14.9L5.1 13.2A7 7 0 0 1 5.1 10.8L2.6 9.1A9.8 9.8 0 0 1 4.8 5.3L7.5 6.6A7 7 0 0 1 9.6 5.4z"/><circle cx="12" cy="12" r="2.8"/>',
  thumbUp: '<path d="M7 10v10H4V10zM7 10l4-7a2 2 0 0 1 2.6 2.4L12.5 9H19a2 2 0 0 1 2 2.3l-1.2 7A2 2 0 0 1 17.8 20H7z"/>',
  thumbDown: '<path d="M17 14V4h3v10zM17 14l-4 7a2 2 0 0 1-2.6-2.4L11.5 15H5a2 2 0 0 1-2-2.3l1.2-7A2 2 0 0 1 6.2 4H17z"/>',
  history: '<path d="M4 12a8 8 0 1 0 2.4-5.7M4 4v4.5h4.5M12 8v4l2.8 1.8"/>',
  sparkle: '<path d="M11 4l1.8 4.7L17.5 10.5l-4.7 1.8L11 17l-1.8-4.7L4.5 10.5l4.7-1.8zM18 15l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8z"/>',
  radio: '<circle cx="12" cy="12" r="2"/><path d="M8.5 15.5a5 5 0 0 1 0-7M15.5 8.5a5 5 0 0 1 0 7M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8"/>',
  playlistAdd: '<rect x="7" y="3" width="14" height="14" rx="2"/><path d="M3 7v12a2 2 0 0 0 2 2h12M14 6.5v7M10.5 10h7"/>',
  libraryDone: '<rect x="7" y="3" width="14" height="14" rx="2"/><path d="M3 7v12a2 2 0 0 0 2 2h12M10.5 10l2.5 2.5 4.5-5"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  folder: '<path d="M3.5 7a2 2 0 0 1 2-2h4l2 2.5h7a2 2 0 0 1 2 2V17a2 2 0 0 1-2 2h-13a2 2 0 0 1-2-2z"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
  link: '<path d="M10 14a4 4 0 0 0 5.700 0l3.500-3.500a4 4 0 0 0-5.700-5.700L12 6.300M14 10a4 4 0 0 0-5.700 0l-3.500 3.500a4 4 0 0 0 5.700 5.700L12 17.700"/>',
  album: '<circle cx="12" cy="12" r="9"/><circle cx="12" cy="12" r="2.500"/>',
  artist: '<circle cx="12" cy="8" r="4"/><path d="M4.500 20.500a7.500 7.500 0 0 1 15 0"/>',
  playlist: '<path d="M5 4v16M10 4v16M15 5l4 14"/>',
  chevron: '<path d="M9 6l6 6-6 6"/>',
};
const SOLID = {
  play: '<path d="M8 4.8v14.4a.6.6 0 0 0 .92.5l11.2-7.2a.6.6 0 0 0 0-1L8.920 4.300A.6.6 0 0 0 8 4.800z"/>',
  pause: '<path d="M7 4.500h3.500v15H7zM13.500 4.500H17v15h-3.500z"/>',
  prev: '<path d="M6 5h2v14H6zM20 5.500v13a.5.5 0 0 1-.78.42L9.500 12.400a.5.5 0 0 1 0-.82l9.720-6.500A.5.5 0 0 1 20 5.500z"/>',
  next: '<path d="M16 5h2v14h-2zM4 5.500v13a.5.5 0 0 0 .78.42l9.720-6.500a.5.5 0 0 0 0-.82L4.780 5.080A.5.5 0 0 0 4 5.500z"/>',
};

// Markup is parsed once per icon: a list of 500 songs has several thousand of them.
const iconShapes = new Map();
function icon(name) {
  let shape = iconShapes.get(name);
  if (!shape) {
    const solid = Boolean(SOLID[name]);
    shape = document.createElementNS("http://www.w3.org/2000/svg", "svg");
    shape.setAttribute("viewBox", "0 0 24 24");
    shape.setAttribute("aria-hidden", "true");
    if (solid) shape.classList.add("solid");
    shape.innerHTML = solid ? SOLID[name] : ICONS[name] || "";
    iconShapes.set(name, shape);
  }
  return shape.cloneNode(true);
}

function setIcon(holder, name) {
  if (holder.dataset.shown === name) return;
  holder.dataset.shown = name;
  holder.replaceChildren(icon(name));
}

for (const holder of document.querySelectorAll("[data-icon]")) setIcon(holder, holder.dataset.icon);

function h(tag, props, ...children) {
  const node = document.createElement(tag);
  for (const [key, value] of Object.entries(props || {})) {
    if (value === null || value === undefined || value === false) continue;
    if (key === "class") node.className = value;
    else if (key === "text") node.textContent = value;
    else if (key.startsWith("on")) node.addEventListener(key.slice(2), value);
    else node.setAttribute(key, value === true ? "" : value);
  }
  for (const child of children.flat()) {
    if (child === null || child === undefined || child === false) continue;
    node.append(child);
  }
  return node;
}

const formatTime = (seconds) => {
  const total = Math.max(0, Math.floor(seconds || 0));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const rest = String(total % 60).padStart(2, "0");
  return hours ? `${hours}:${String(minutes).padStart(2, "0")}:${rest}` : `${minutes}:${rest}`;
};

const sized = (url, px) => {
  if (!url) return "";
  return /googleusercontent\.com\//.test(url) ? url.replace(/=w\d+-h\d+[^/]*$/, `=w${px}-h${px}-l90-rj`) : url;
};

const cssUrl = (url) => `url("${String(url).replace(/["\\\n]/g, "")}")`;

function image(url, px) {
  if (!url) return null;
  const img = h("img", { alt: "", loading: "lazy", draggable: "false", referrerpolicy: "no-referrer" });
  img.src = sized(url, px);
  img.addEventListener("error", () => img.remove(), { once: true });
  return img;
}

// A long list stands in chunks: the browser computes styles, layout and transitions only for those near the
// screen (`.rows` in app.css), and the rows of the rest appear in idle time or as soon as the chunk is
// scrolled to.
const ROWS_PART = 20;
const ROWS_READY = 40;
const whenIdle = window.requestIdleCallback ? (run) => requestIdleCallback(run) : (run) => setTimeout(run, 50);
/** `row(i)` gives a row; `near` – the number of the row that will be first on screen. */
function rowParts(count, row, near = 0) {
  const parts = [];
  const later = [];
  for (let from = 0; from < count; from += ROWS_PART) {
    const size = Math.min(ROWS_PART, count - from);
    const part = h("div", { class: "rows", style: `--rows:${size}` });
    part.fill = () => {
      part.fill = null;
      part.append(...Array.from({ length: size }, (_, i) => row(from + i)));
    };
    parts.push(part);
    if (from + size > near - ROWS_PART && from < near + ROWS_READY) part.fill();
    else {
      part.addEventListener("contentvisibilityautostatechange", (event) => !event.skipped && part.fill?.());
      later.push(part);
    }
  }
  const next = () => {
    const part = later.shift();
    if (!part || !part.isConnected) return;
    part.fill?.();
    whenIdle(next);
  };
  if (later.length) whenIdle(next);
  return parts;
}

const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");

function hideAnimated(el) {
  if (el.hidden || el.classList.contains("closing")) return;
  if (reducedMotion.matches) {
    el.hidden = true;
    return;
  }
  el.classList.add("closing");
  const finish = (event) => {
    if (event.target !== el) return;
    el.removeEventListener("animationend", finish);
    if (el.classList.contains("closing")) {
      el.classList.remove("closing");
      el.hidden = true;
    }
  };
  el.addEventListener("animationend", finish);
}

function showAnimated(el) {
  el.classList.remove("closing");
  el.hidden = false;
}

function isOpen(el) {
  return !el.hidden && !el.classList.contains("closing");
}

// Together for all: each size read between changes means one more layout of the page.
function replay(nodes, cls) {
  for (const node of nodes) node.classList.remove(cls);
  void document.body.offsetWidth;
  for (const node of nodes) node.classList.add(cls);
}

let toastTimer = 0;
function toast(message) {
  const box = $("toast");
  box.textContent = message;
  showAnimated(box);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => hideAnimated(box), 3200);
}

// "The page must not be unloaded" checks (`rest.js`): work or typed text that could not be restored later.
const pageHolds = [];

// The answers the open page was built from. After unloading (`rest.js`) it is built from them, not from the
// network.
const pageData = new Map();
let savedData = null;
const pageKey = (command, args) => JSON.stringify([command, args]);
async function ask(command, args) {
  const key = pageKey(command, args);
  const data = savedData?.has(key) ? savedData.get(key) : await invoke(command, args);
  pageData.set(key, data);
  return data;
}
const PAGE_METHODS = new Set(["home", "releases", "artistReleases", "artistTracks", "similarArtists", "mixSeeds", "radio", "search", "moods", "library", "page", "stats"]);
const yt = (method, ...args) => (PAGE_METHODS.has(method) ? ask : invoke)("yt", { method, args });

let player = { track: null, paused: true, position: 0, duration: 0, status: "idle", volume: 100, repeat: "off" };
let receivedAt = performance.now();
let queue = { tracks: [], index: null };
let lyrics = { key: "", status: "idle", lines: [], plain: "", source: "" };
let loggedIn = null;

const currentId = () => (player.track ? player.track.videoId : "");
// A file from this PC: YouTube Music has no ratings, radio, playlists or song page for it.
const isLocal = (track) => Boolean(track) && track.source === "local";

const position = () => {
  let p = player.position || 0;
  if (!player.paused && player.status === "playing") p += (performance.now() - receivedAt) / 1000;
  return player.duration ? Math.min(p, player.duration) : p;
};

// radio: only the chosen track plays, followed by a mix based on it (like clicking a song in
// YouTube Music search).
const playTracks = (tracks, start = 0, { radio = false } = {}) => {
  const playable = tracks.filter((t) => (t.type || "track") === "track" && !t.unavailable);
  if (!playable.length) return toast(t("Тут немає треків, які можна ввімкнути"));
  const wanted = tracks[start];
  const index = Math.max(0, playable.indexOf(wanted));
  return invoke("play_tracks", { tracks: playable, start: index, radio }).catch(() => {});
};
const playRadio = (track) => playTracks([track], 0, { radio: true });
const control = (action, value) => invoke("control", { action, value: value ?? null }).catch(() => {});
const addToQueue = (tracks, next) =>
  invoke("queue_add", { tracks, next })
    .then(({ added, full }) => {
      if (!added) toast(t("Черга заповнена – більше не влізе"));
      else if (full && added < tracks.length) toast(t("Черга заповнена – додано {n} з {total}", { n: added, total: tracks.length }));
      else toast(next ? t("Зіграє наступним") : t("Додано в чергу"));
    })
    .catch(() => {});

async function withoutRecent(tracks) {
  try {
    const recent = new Set(await ask("recent_ids", { hours: 3 }));
    const fresh = tracks.filter((t) => !recent.has(t.videoId));
    return fresh.length >= 5 ? fresh : tracks;
  } catch (_) {
    return tracks;
  }
}

function releaseDated(node, track) {
  if (!track) return node;
  yt("stats", track.videoId)
    .then((data) => {
      if (!data || !data.released) return;
      const date = new Date(`${data.released}T00:00:00`);
      if (Number.isNaN(date.getTime())) return;
      const full = date.toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" }).replace(/\s*р\.$/, "");
      const year = data.released.slice(0, 4);
      if (node.textContent.includes(year)) node.textContent = node.textContent.replace(new RegExp(`\\b${year}\\b`), full);
    })
    .catch(() => {});
  return node;
}

const shuffled = (items) => items.map((item) => [Math.random(), item]).sort((a, b) => a[0] - b[0]).map((pair) => pair[1]);

function paintRate(box, status) {
  for (const button of box.querySelectorAll("[data-rate-value]")) {
    button.setAttribute("aria-pressed", String(button.dataset.rateValue === status));
  }
}

async function rateTrack(videoId, current, wanted) {
  // Nota itself keeps the dislikes for Spotify, no permission is needed for that.
  if (wanted === "LIKE" && needsSpotifyEdit()) return current;
  const status = current === wanted ? "INDIFFERENT" : wanted;
  try {
    await invoke("rate", { videoId, status });
    if (onSpotify()) spChanged();
    if (status === "LIKE") toast(t("Додано в «Улюблені треки»"));
    else if (status === "DISLIKE" && onSpotify()) toast(t("Дизлайк запам'ятала Nota: у самому Spotify його нема"));
    return status;
  } catch (error) {
    toast(String(error));
    return current;
  }
}

function rateBox(track) {
  let status = "";
  const box = h(
    "div",
    { class: "rate rate-tonal", "data-rate": "" },
    ["LIKE", "DISLIKE"].map((value) =>
      h(
        "button",
        {
          class: "icon-btn",
          "data-rate-value": value,
          title: value === "LIKE" ? t("Подобається") : t("Не подобається"),
          "aria-label": value === "LIKE" ? t("Подобається") : t("Не подобається"),
          "aria-pressed": "false",
          onclick: async () => {
            status = await rateTrack(track.videoId, status, value);
            paintRate(box, status);
          },
        },
        icon(value === "LIKE" ? "thumbUp" : "thumbDown"),
      ),
    ),
  );
  yt("rating", track.videoId)
    .then((data) => {
      status = data.status;
      paintRate(box, status);
    })
    .catch(() => {});
  return box;
}

let playlistToken = 0;

function showPlaylistDialog(title, subtitle) {
  playlistToken += 1;
  $("playlist-title").textContent = title;
  $("playlist-track").textContent = subtitle || "";
  $("playlist-track").hidden = !subtitle;
  $("playlist-list").classList.remove("busy");
  showAnimated($("playlist-dialog"));
  return playlistToken;
}
const closePlaylists = () => {
  playlistToken += 1;
  hideAnimated($("playlist-dialog"));
};

function playlistOption({ cover, iconName, title, sub, done, onclick }) {
  return h(
    "button",
    { class: "pl-item", type: "button", onclick },
    h("span", { class: "pl-art" }, cover ? image(cover, 96) : icon(iconName || "library")),
    h("span", { class: "pl-text" }, h("span", { class: "pl-title", text: title }), sub ? h("span", { class: "pl-sub", text: sub }) : null),
    done ? h("span", { class: "pl-done", title: t("Уже в цьому плейлисті") }, icon("check")) : null,
  );
}

async function saveToPlaylist(track, playlistId, title) {
  const list = $("playlist-list");
  if (list.classList.contains("busy")) return;
  list.classList.add("busy");
  try {
    const result = onSpotify()
      ? { created: !playlistId, added: true, ...(await saveToSpotify(playlistId, title, [track.videoId])) }
      : await yt("playlistAdd", playlistId, track.videoId, playlistId ? "" : title);
    toast(t(result.created ? "Створено плейлист «{title}»" : result.added ? "Додано в «{title}»" : "Уже є в «{title}»", { title }));
    closePlaylists();
  } catch (error) {
    toast(String(error));
  } finally {
    list.classList.remove("busy");
  }
}

// seed_save: build a radio from the track and save up to 40 tracks to a new private YouTube Music
// playlist.
async function saveRadioPlaylist(track) {
  const list = $("playlist-list");
  if (list.classList.contains("busy")) return;
  list.classList.add("busy");
  toast(t("Збираю радіо…"));
  try {
    const { tracks } = await yt("radio", track.videoId);
    const seen = new Set();
    const ids = [track.videoId, ...tracks.map((x) => x.videoId)].filter(
      (id) => id && !seen.has(id) && seen.add(id),
    );
    const unavailable = new Set(tracks.filter((x) => x.unavailable).map((x) => x.videoId));
    const ordered = ids.filter((id) => !unavailable.has(id)).slice(0, 40);
    if (ordered.length < 2) {
      toast(t("Поки нічого не знайшлося – послухай ще трохи"));
      return;
    }
    const result = await yt("playlistCreate", t("Радіо: {title}", { title: track.title }), ordered);
    toast(t("Збережено плейлист «{title}» ({count})", { title: result.title, count: `${result.count} ${plural(result.count, "трек", "треки", "треків")}` }));
    closePlaylists();
  } catch (error) {
    toast(String((error && error.message) || error));
  } finally {
    list.classList.remove("busy");
  }
}

function newPlaylistForm(track, row) {
  const input = h("input", { class: "pl-input", type: "text", maxlength: "150", placeholder: t("Назва плейлиста"), "aria-label": t("Назва нового плейлиста") });
  const form = h(
    "form",
    {
      class: "pl-new",
      onsubmit: (event) => {
        event.preventDefault();
        const name = input.value.trim();
        if (name) saveToPlaylist(track, "", name);
      },
    },
    input,
    h("button", { class: "primary", type: "submit", text: t("Створити") }),
  );
  row.replaceWith(form);
  input.focus();
}

async function openPlaylists(track) {
  if (!track || !track.videoId || needsSpotifyEdit()) return;
  const token = showPlaylistDialog(t("Додати в плейлист"), [track.title, track.artist].filter(Boolean).join(" – "));
  const list = $("playlist-list");
  if (!onSpotify() && !loggedIn) {
    list.replaceChildren(loginPrompt(t("Плейлисти зберігаються в акаунті YouTube Music – щоб додавати в них треки, увійди.")));
    return;
  }
  list.replaceChildren(loadingBox());
  try {
    const items = onSpotify()
      ? (await invoke("spotify_playlists")).map((p) => ({ title: p.title, playlistId: p.id, cover: "", subtitle: spCount({ count: p.count ?? null }) }))
      : await yt("playlists", track.videoId);
    if (token !== playlistToken) return;
    list.replaceChildren(
      playlistOption({ iconName: "plus", title: t("Новий плейлист"), sub: t("Приватний, з цим треком"), onclick: (event) => newPlaylistForm(track, event.currentTarget) }),
      playlistOption({ iconName: "radio", title: t("Радіо як плейлист"), sub: t("40 схожих треків у новий приватний плейлист"), onclick: () => saveRadioPlaylist(track) }),
      ...items.map((p) =>
        playlistOption({ cover: p.cover, title: p.title, sub: p.contains ? t("Уже є тут") : p.subtitle, done: p.contains, onclick: () => saveToPlaylist(track, p.playlistId, p.title) }),
      ),
    );
    if (!items.length) list.append(h("div", { class: "side-empty", text: t("Своїх плейлистів ще немає – створи перший.") }));
  } catch (error) {
    if (token !== playlistToken) return;
    list.replaceChildren(stateBox(t("Не вдалося завантажити плейлисти"), String(error)));
  }
}

function libraryButton(kind, library) {
  let saved = Boolean(library.saved);
  const button = h("button", { class: "secondary" });
  const paint = () => {
    button.replaceChildren(icon(saved ? "libraryDone" : "playlistAdd"), saved ? t("Прибрати з бібліотеки") : t("Додати в бібліотеку"));
    button.setAttribute("aria-pressed", String(saved));
  };
  button.addEventListener("click", async () => {
    if (!loggedIn) {
      showPlaylistDialog(t("Додати в бібліотеку"));
      $("playlist-list").replaceChildren(loginPrompt(t("Бібліотека зберігається в акаунті YouTube Music – щоб додавати в неї альбоми й плейлисти, увійди.")));
      return;
    }
    button.disabled = true;
    try {
      await yt("librarySave", kind, library.playlistId, !saved);
      saved = !saved;
      paint();
      toast(saved ? (kind === "album" ? t("Альбом додано в бібліотеку") : t("Плейлист додано в бібліотеку")) : t("Прибрано з бібліотеки"));
    } catch (error) {
      toast(String(error));
    } finally {
      button.disabled = false;
    }
  });
  paint();
  return button;
}

async function collectionTracks(item) {
  const items = onSpotify() ? await spTracks(item) : (await yt("page", item.browseId, { all: item.type === "playlist" })).sections.flatMap((s) => s.items);
  return items.filter((t) => t.type === "track" && !t.unavailable);
}

async function playCollection(item, shuffle = false) {
  try {
    let tracks = await collectionTracks(item);
    if (!tracks.length) return toast(t("Тут немає треків, які можна ввімкнути"));
    if (shuffle) tracks = shuffled(tracks);
    await invoke("play_tracks", { tracks, start: 0, radio: false });
  } catch (error) {
    toast(String(error));
  }
}
