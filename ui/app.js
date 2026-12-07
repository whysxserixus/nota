"use strict";

const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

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
  heart: '<path d="M12 20s-7-4.4-7-10a4 4 0 0 1 7-2.5A4 4 0 0 1 19 10c0 5.600-7 10-7 10z"/>',
  phone: '<rect x="7" y="2.5" width="10" height="19" rx="2.5"/><path d="M11 18.5h2"/>',
  party: '<circle cx="9" cy="8" r="3.2"/><path d="M3.5 19.5a5.5 5.5 0 0 1 11 0"/><circle cx="17" cy="9" r="2.4"/><path d="M15.2 14.6a4.5 4.5 0 0 1 5.8 4.9"/>',
  image: '<rect x="3.5" y="3.5" width="17" height="17" rx="3"/><circle cx="9" cy="9" r="1.8"/><path d="M20.5 15.5l-4.5-4.5-9 9.5"/>',
  chart: '<path d="M5 20V11M10 20V5M15 20v-7M20 20V9"/>',
  settings: '<circle cx="12" cy="12" r="3"/><path d="M12 2.5v3M12 18.5v3M4.2 6.2l2.1 2.1M17.7 15.7l2.1 2.1M2.5 12h3M18.5 12h3M4.2 17.8l2.1-2.1M17.7 8.3l2.1-2.1"/>',
  thumbUp: '<path d="M7 10v10H4V10zM7 10l4-7a2 2 0 0 1 2.6 2.4L12.5 9H19a2 2 0 0 1 2 2.3l-1.2 7A2 2 0 0 1 17.8 20H7z"/>',
  thumbDown: '<path d="M17 14V4h3v10zM17 14l-4 7a2 2 0 0 1-2.6-2.4L11.5 15H5a2 2 0 0 1-2-2.3l1.2-7A2 2 0 0 1 6.2 4H17z"/>',
  history: '<path d="M4 12a8 8 0 1 0 2.4-5.7M4 4v4.5h4.5M12 8v4l2.8 1.8"/>',
  sparkle: '<path d="M11 4l1.8 4.7L17.5 10.5l-4.7 1.8L11 17l-1.8-4.7L4.5 10.5l4.7-1.8zM18 15l.8 2.2 2.2.8-2.2.8-.8 2.2-.8-2.2-2.2-.8 2.2-.8z"/>',
  radio: '<circle cx="12" cy="12" r="2"/><path d="M8.5 15.5a5 5 0 0 1 0-7M15.5 8.5a5 5 0 0 1 0 7M5.6 18.4a9 9 0 0 1 0-12.8M18.4 5.6a9 9 0 0 1 0 12.8"/>',
  playlistAdd: '<rect x="7" y="3" width="14" height="14" rx="2"/><path d="M3 7v12a2 2 0 0 0 2 2h12M14 6.5v7M10.5 10h7"/>',
  libraryDone: '<rect x="7" y="3" width="14" height="14" rx="2"/><path d="M3 7v12a2 2 0 0 0 2 2h12M10.5 10l2.5 2.5 4.5-5"/>',
  check: '<path d="M5 12.5l4.5 4.5L19 7.5"/>',
  plus: '<path d="M12 5v14M5 12h14"/>',
};
const SOLID = {
  play: '<path d="M8 4.8v14.4a.6.6 0 0 0 .92.5l11.2-7.2a.6.6 0 0 0 0-1L8.920 4.300A.6.6 0 0 0 8 4.800z"/>',
  pause: '<path d="M7 4.500h3.500v15H7zM13.500 4.500H17v15h-3.500z"/>',
  prev: '<path d="M6 5h2v14H6zM20 5.500v13a.5.5 0 0 1-.78.42L9.500 12.400a.5.5 0 0 1 0-.82l9.720-6.500A.5.5 0 0 1 20 5.500z"/>',
  next: '<path d="M16 5h2v14h-2zM4 5.500v13a.5.5 0 0 0 .78.42l9.720-6.500a.5.5 0 0 0 0-.82L4.780 5.080A.5.5 0 0 0 4 5.500z"/>',
};

function icon(name) {
  const solid = Boolean(SOLID[name]);
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 24 24");
  svg.setAttribute("aria-hidden", "true");
  if (solid) svg.classList.add("solid");
  svg.innerHTML = solid ? SOLID[name] : ICONS[name] || "";
  return svg;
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

function replay(el, cls) {
  el.classList.remove(cls);
  void el.offsetWidth;
  el.classList.add(cls);
}

let toastTimer = 0;
function toast(message) {
  const box = $("toast");
  box.textContent = message;
  showAnimated(box);
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => hideAnimated(box), 3200);
}

const yt = (method, ...args) => invoke("yt", { method, args });

let player = { track: null, paused: true, position: 0, duration: 0, status: "idle", volume: 100, repeat: "off" };
let receivedAt = performance.now();
let queue = { tracks: [], index: null };
let lyrics = { key: "", status: "idle", lines: [], plain: "", source: "" };
let loggedIn = null;

const currentId = () => (player.track ? player.track.videoId : "");

const position = () => {
  let p = player.position || 0;
  if (!player.paused && player.status === "playing") p += (performance.now() - receivedAt) / 1000;
  return player.duration ? Math.min(p, player.duration) : p;
};

const playTracks = (tracks, start = 0) => {
  const playable = tracks.filter((t) => (t.type || "track") === "track" && !t.unavailable);
  if (!playable.length) return toast(t("Тут немає треків, які можна ввімкнути"));
  const wanted = tracks[start];
  const index = Math.max(0, playable.indexOf(wanted));
  return invoke("play_tracks", { tracks: playable, start: index }).catch(() => {});
};
const control = (action, value) => invoke("control", { action, value: value ?? null }).catch(() => {});
const addToQueue = (tracks, next) =>
  invoke("queue_add", { tracks, next })
    .then(({ added, full }) => {
      if (!added) toast(t("Черга заповнена – більше не влізе"));
      else if (full && added < tracks.length) toast(t("Черга заповнена – додано {n} з {total}", { n: added, total: tracks.length }));
      else toast(next ? t("Зіграє наступним") : t("Додано в чергу"));
    })
    .catch(() => {});
async function playRadio(track) {
  if (currentId() === track.videoId) await invoke("queue_clear");
  else await playTracks([track], 0);
  try {
    const data = await yt("radio", track.videoId);
    const similar = await withoutRecent((data.tracks || []).filter((t) => t.videoId !== track.videoId));
    if (similar.length && currentId() === track.videoId) await invoke("queue_add", { tracks: similar, next: false });
  } catch (_) {}
}

async function withoutRecent(tracks) {
  try {
    const recent = new Set(await invoke("recent_ids", { hours: 3 }));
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
  const status = current === wanted ? "INDIFFERENT" : wanted;
  try {
    await invoke("rate", { videoId, status });
    if (status === "LIKE") toast(t("Додано в «Улюблені треки»"));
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
    const result = await yt("playlistAdd", playlistId, track.videoId, playlistId ? "" : title);
    toast(t(result.created ? "Створено плейлист «{title}»" : result.added ? "Додано в «{title}»" : "Уже є в «{title}»", { title }));
    closePlaylists();
  } catch (error) {
    toast(String(error));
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
  if (!track || !track.videoId) return;
  const token = showPlaylistDialog(t("Додати в плейлист"), [track.title, track.artist].filter(Boolean).join(" – "));
  const list = $("playlist-list");
  if (!loggedIn) {
    list.replaceChildren(loginPrompt(t("Плейлисти зберігаються в акаунті YouTube Music – щоб додавати в них треки, увійди.")));
    return;
  }
  list.replaceChildren(loadingBox());
  try {
    const items = await yt("playlists", track.videoId);
    if (token !== playlistToken) return;
    list.replaceChildren(
      playlistOption({ iconName: "plus", title: t("Новий плейлист"), sub: t("Приватний, з цим треком"), onclick: (event) => newPlaylistForm(track, event.currentTarget) }),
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

async function playCollection(item, shuffle = false) {
  try {
    const data = await yt("page", item.browseId, { all: item.type === "playlist" });
    let tracks = data.sections.flatMap((s) => s.items).filter((t) => t.type === "track" && !t.unavailable);
    if (!tracks.length) return toast(t("Тут немає треків, які можна ввімкнути"));
    if (shuffle) tracks = shuffled(tracks);
    await invoke("play_tracks", { tracks, start: 0 });
  } catch (error) {
    toast(String(error));
  }
}

const openSong = (track) => navigate({ name: "song", track });

function artistLinks(track) {
  const nodes = [];
  const artists = track.artists && track.artists.length ? track.artists : [{ name: track.artist, id: "" }];
  artists.forEach((artist, i) => {
    if (i) nodes.push(", ");
    nodes.push(
      artist.id
        ? h("span", {
            class: "link",
            text: artist.name,
            onclick: (event) => {
              event.stopPropagation();
              navigate({ name: "page", id: artist.id, kind: "artist" });
            },
          })
        : artist.name,
    );
  });
  return nodes;
}

function trackRow(track, list, index, { numbered = false } = {}) {
  const artistNodes = artistLinks(track);

  const row = h(
    "div",
    {
      class: "track" + (track.unavailable ? " unavailable" : ""),
      "data-video": track.videoId,
      role: "button",
      tabindex: "0",
      ondblclick: () => playTracks(list, index),
      onclick: (event) => {
        if (event.detail === 1 && event.target.closest(".track-num, .track-art")) playTracks(list, index);
      },
      onkeydown: (event) => {
        if (event.key === "Enter") playTracks(list, index);
      },
    },
    h("div", { class: "track-num", text: numbered ? String(index + 1) : "" }),
    h("div", { class: "track-art" }, image(track.cover, 96)),
    h(
      "div",
      { class: "track-main" },
      h(
        "div",
        { class: "track-title" },
        h("span", {
          class: "link",
          text: track.title,
          title: t("Сторінка пісні"),
          onclick: (event) => {
            event.stopPropagation();
            openSong(track);
          },
        }),
        track.explicit ? h("span", { class: "badge", text: "E" }) : null,
      ),
      h("div", { class: "track-artist" }, artistNodes, track.plays ? h("span", { class: "track-plays", text: ` · ${track.plays}` }) : null),
    ),
    h(
      "div",
      { class: "track-album" },
      track.album && track.album.id
        ? h("span", {
            class: "link",
            text: track.album.name,
            onclick: (event) => {
              event.stopPropagation();
              navigate({ name: "page", id: track.album.id, kind: "album" });
            },
          })
        : (track.album && track.album.name) || "",
    ),
    h(
      "div",
      { class: "track-actions" },
      h(
        "button",
        {
          class: "icon-btn",
          title: t("Грати наступним"),
          "aria-label": t("Грати наступним"),
          onclick: (event) => {
            event.stopPropagation();
            addToQueue([track], true);
          },
        },
        icon("addNext"),
      ),
      h(
        "button",
        {
          class: "icon-btn",
          title: t("Додати в чергу"),
          "aria-label": t("Додати в чергу"),
          onclick: (event) => {
            event.stopPropagation();
            addToQueue([track], false);
          },
        },
        icon("queue"),
      ),
      h(
        "button",
        {
          class: "icon-btn track-playlist",
          title: t("Додати в плейлист"),
          "aria-label": t("Додати в плейлист"),
          onclick: (event) => {
            event.stopPropagation();
            openPlaylists(track);
          },
        },
        icon("playlistAdd"),
      ),
    ),
    h("div", { class: "track-time", text: track.duration ? formatTime(track.duration) : "" }),
  );
  if (track.videoId === currentId()) row.classList.add("current");
  return row;
}

function trackList(tracks, options) {
  return h("div", { class: "tracks" }, tracks.map((track, index) => trackRow(track, tracks, index, options)));
}

function card(item, siblings) {
  const isTrack = item.type === "track";
  const open = () => {
    if (isTrack) playRadio(item);
    else navigate({ name: "page", id: item.browseId, kind: item.type });
  };
  const playButton = h(
    "span",
    {
      class: "card-play",
      title: t("Увімкнути"),
      onclick: (event) => {
        event.stopPropagation();
        if (isTrack) open();
        else playCollection(item);
      },
    },
    icon("play"),
  );
  const subtitle = isTrack
    ? item.subtitle || [t("Пісня"), item.artist, item.plays].filter(Boolean).join(" • ")
    : item.subtitle || "";
  const node = h(
    "div",
    {
      class: `card card-${item.type}`,
      role: "button",
      tabindex: "0",
      "data-video": isTrack ? item.videoId : null,
      onclick: open,
      onkeydown: (event) => {
        if (event.key === "Enter") open();
      },
    },
    h("span", { class: "card-art" }, image(item.cover, 360), item.type === "artist" ? null : playButton),
    h("span", {
      class: "card-title" + (isTrack ? " link" : ""),
      text: item.title,
      title: isTrack ? t("Сторінка пісні") : item.title,
      onclick: isTrack
        ? (event) => {
            event.stopPropagation();
            openSong(item);
          }
        : null,
    }),
    h("span", { class: "card-sub", text: subtitle }),
  );
  if (isTrack && item.videoId === currentId()) node.classList.add("current");
  return node;
}

function section(title, body, extra) {
  return h(
    "section",
    { class: "section" },
    title || extra ? h("div", { class: "section-head" }, h("h2", { text: title || "" }), extra || null) : null,
    body,
  );
}

function renderSection(data, { asGrid = false, numbered = false } = {}) {
  const tracks = data.items.filter((item) => item.type === "track");
  if (tracks.length && tracks.length >= data.items.length / 2 && tracks.some((t) => t.duration || t.album)) {
    return section(data.title, trackList(tracks, { numbered }));
  }
  const cards = data.items.map((item) => card(item, data.items));
  return section(data.title, h("div", { class: asGrid ? "grid" : "shelf" }, cards));
}

function stateBox(title, text, action) {
  return h("div", { class: "state" }, h("div", null, title ? h("strong", { text: title }) : null, text || null, action || null));
}
const loadingBox = () => h("div", { class: "state" }, h("div", null, h("div", { class: "spinner" }), t("Завантажую…")));

function loginPrompt(text) {
  return stateBox(
    t("Потрібен вхід у Google"),
    text,
    h("div", { class: "hero-actions", style: "justify-content:center" }, h("button", { class: "primary", text: t("Увійти"), onclick: () => invoke("open_login") })),
  );
}

function chips(options, active, onPick) {
  return h(
    "div",
    { class: "chips", role: "tablist" },
    options.map(([value, label]) =>
      h("button", { class: "chip", role: "tab", "aria-selected": String(value === active), onclick: () => value !== active && onPick(value) }, label),
    ),
  );
}

const LIBRARY_TABS = () => [
  ["playlists", t("Плейлисти")],
  ["songs", t("Улюблені пісні")],
  ["albums", t("Альбоми")],
  ["artists", t("Виконавці")],
  ["subscriptions", t("Підписки")],
  ["history", t("Історія")],
];
const LIBRARY_EMPTY = {
  playlists: () => t("Створи або збережи плейлист у YouTube Music."),
  albums: () => t("Збережи альбом у бібліотеку в YouTube Music."),
  artists: () => t("Тут з'являться виконавці треків з твоєї бібліотеки."),
  subscriptions: () => t("Підпишись на виконавця в YouTube Music."),
};
const STAT_PERIODS = () => [
  [7, t("7 днів")],
  [30, t("30 днів")],
  [365, t("Рік")],
  [0, t("Весь час")],
];

const bigStat = (value, label) => h("div", { class: "big-stat" }, h("span", { class: "big-value", text: value }), h("span", { class: "big-label", text: label }));

const WRAPPED_PERIODS = () => [
  ["month", t("Цей місяць")],
  ["year", t("Цей рік")],
];

function wrappedBounds(period) {
  const now = new Date();
  const y = now.getFullYear();
  if (period === "year") {
    return { from: new Date(y, 0, 1) / 1000, to: new Date(y + 1, 0, 1) / 1000, label: t("{y} рік", { y }) };
  }
  const m = now.getMonth();
  const month = new Date(y, m, 1).toLocaleDateString(i18n.locale, { month: "long" });
  return { from: new Date(y, m, 1) / 1000, to: new Date(y, m + 1, 1) / 1000, label: `${month.charAt(0).toUpperCase()}${month.slice(1)} ${y}` };
}

async function shareWrapped(button, { label, period, data, compare }) {
  button.disabled = true;
  try {
    const css = getComputedStyle(document.documentElement);
    const color = (name, fallback) => css.getPropertyValue(name).trim() || fallback;
    const W = 1080;
    const H = 1920;
    const canvas = document.createElement("canvas");
    canvas.width = W;
    canvas.height = H;
    const ctx = canvas.getContext("2d");
    await document.fonts.ready;
    const loadImage = async (url, px) => {
      if (!url) return null;
      try {
        const bytes = await invoke("image_bytes", { url: sized(url, px) });
        const img = new Image();
        img.src = URL.createObjectURL(new Blob([bytes]));
        await img.decode();
        return img;
      } catch (_) {
        return null;
      }
    };
    const artist = data.topArtists[0];
    const top = data.topTracks.slice(0, 5);
    const [artistImg, ...covers] = await Promise.all([loadImage(artist && artist.cover, 480), ...top.map((t) => loadImage(t.track.cover, 160))]);

    const bg = ctx.createLinearGradient(0, 0, W * 0.4, H);
    bg.addColorStop(0, color("--primary-container", "#4f378b"));
    bg.addColorStop(0.55, color("--surface-container", "#211f26"));
    bg.addColorStop(1, color("--surface-lowest", "#0f0d13"));
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, W, H);
    const font = (weight, size) => `${weight} ${size}px "Roboto Flex", "Segoe UI", sans-serif`;
    const text = (value, x, y, style, fill, maxWidth) => {
      ctx.font = style;
      ctx.fillStyle = fill;
      let shown = value;
      if (maxWidth) while (shown.length > 1 && ctx.measureText(shown).width > maxWidth) shown = shown.slice(0, -2) + "…";
      ctx.fillText(shown, x, y);
    };
    const rounded = (img, x, y, size, radius) => {
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(x, y, size, size, radius);
      ctx.clip();
      if (img) {
        const side = Math.min(img.naturalWidth, img.naturalHeight);
        ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, x, y, size, size);
      } else {
        ctx.fillStyle = color("--surface-highest", "#36343b");
        ctx.fill();
      }
      ctx.restore();
    };
    const primary = color("--primary", "#d0bcff");
    const on = color("--on-surface", "#e6e0e9");
    const muted = color("--on-surface-variant", "#cac4d0");
    const pad = 84;

    text(t("МІЙ ПІДСУМОК У NOTA"), pad, 170, font(700, 38), primary);
    text(label, pad, 260, font(850, 76), on, W - pad * 2);
    text(exact.format(data.minutes), pad, 500, font(900, 230), on);
    text(`${plural(data.minutes, "хвилина музики", "хвилини музики", "хвилин музики")} · ${exact.format(data.plays)} ${plural(data.plays, "прослуховування", "прослуховування", "прослуховувань")}`, pad, 572, font(600, 40), muted, W - pad * 2);
    if (compare) text(compare, pad, 632, font(700, 38), primary, W - pad * 2);

    let y = 730;
    if (artist) {
      rounded(artistImg, pad, y, 230, 115);
      text(t("ГОЛОВНИЙ ВИКОНАВЕЦЬ"), pad + 270, y + 70, font(700, 32), primary);
      text(artist.name, pad + 270, y + 140, font(850, 64), on, W - pad * 2 - 270);
      text(`${exact.format(artist.minutes)} ${t("хв")} · ${artist.plays} ${plural(artist.plays, "раз", "рази", "разів")}`, pad + 270, y + 196, font(600, 36), muted);
      y += 320;
    }
    if (top.length) {
      text(t("ТОП-5 ТРЕКІВ"), pad, y, font(700, 32), primary);
      y += 36;
      top.forEach((t, i) => {
        const rowY = y + i * 132;
        text(String(i + 1), pad, rowY + 78, font(900, 52), primary);
        rounded(covers[i], pad + 70, rowY + 12, 104, 24);
        text(t.track.title, pad + 200, rowY + 58, font(750, 42), on, W - pad * 2 - 200);
        text(`${t.track.artist} · ${t.plays} ${plural(t.plays, "раз", "рази", "разів")}`, pad + 200, rowY + 106, font(500, 32), muted, W - pad * 2 - 200);
      });
      y += top.length * 132 + 50;
    }
    if (y < H - 230) {
      text(t("ХТО Я ЯК СЛУХАЧ"), pad, y + 20, font(700, 32), primary);
      text(listenerPersona(data.byHour).title, pad, y + 90, font(850, 56), on, W - pad * 2);
    }
    ctx.textAlign = "right";
    text("Nota", W - pad, H - 90, font(900, 52), primary);

    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    const bytes = new Uint8Array(await blob.arrayBuffer());
    await invoke("save_image", bytes, { headers: { name: `nota-wrapped-${period}-${new Date().toISOString().slice(0, 10)}` } });
    try {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      toast(t("Картинку збережено в «Зображення\\Nota» і скопійовано"));
    } catch (_) {
      toast(t("Картинку збережено в «Зображення\\Nota»"));
    }
  } catch (error) {
    toast(t("Не вдалося зробити картинку: {error}", { error }));
  } finally {
    button.disabled = false;
  }
}

function listenerPersona(byHour) {
  const peak = byHour.indexOf(Math.max(...byHour));
  const at = t("Найбільше музики – о {hour}:00.", { hour: peak });
  if (peak >= 5 && peak < 11) return { title: t("Ранкова пташка"), text: `${at} ${t("День починається з музики.")}` };
  if (peak >= 11 && peak < 17) return { title: t("Денний слухач"), text: `${at} ${t("Музика – фон для справ і дороги.")}` };
  if (peak >= 17 && peak < 23) return { title: t("Вечірній слухач"), text: `${at} ${t("Музика – щоб видихнути після дня.")}` };
  return { title: t("Нічна сова"), text: `${at} ${t("Найкраща музика – коли всі сплять.")}` };
}

function statArtist(artist, index) {
  const open = artist.id ? () => navigate({ name: "page", id: artist.id, kind: "artist" }) : null;
  const minutes = `${exact.format(artist.minutes)} ${t("хв")}`;
  return h(
    "div",
    { class: "card card-artist" + (open ? "" : " static"), role: open ? "button" : null, tabindex: open ? "0" : null, onclick: open },
    h("span", { class: "card-art" }, image(artist.cover, 360), h("span", { class: "rank", text: String(index + 1) })),
    h("span", { class: "card-title", text: artist.name }),
    h("span", { class: "card-sub", text: `${artist.plays} ${plural(artist.plays, "прослуховування", "прослуховування", "прослуховувань")} · ${minutes}` }),
  );
}

function hoursChart(byHour) {
  const max = Math.max(...byHour, 1);
  const peak = byHour.indexOf(Math.max(...byHour));
  return h(
    "div",
    { class: "hours-card" },
    h("div", { class: "hours-peak", text: t("Найбільше – о {hour}:00", { hour: peak }) }),
    h(
      "div",
      { class: "hours" },
      byHour.map((minutes, hour) =>
        h(
          "div",
          { class: "hour" + (hour === peak ? " peak" : ""), title: t("{hour}:00 – {minutes} хв", { hour, minutes }) },
          h("span", { class: "hour-bar", style: `--v:${(minutes / max).toFixed(3)}` }),
          h("span", { class: "hour-label", text: hour % 6 === 0 ? String(hour) : "" }),
        ),
      ),
    ),
  );
}

const view = $("view");
const historyStack = [];
let historyIndex = -1;
let renderToken = 0;

function navigate(route, { push = true, replace = false } = {}) {
  if (replace && historyIndex >= 0) {
    historyStack[historyIndex] = route;
  } else if (push) {
    historyStack.splice(historyIndex + 1);
    historyStack.push(route);
    historyIndex = historyStack.length - 1;
  }
  $("go-back").disabled = historyIndex <= 0;
  $("go-forward").disabled = historyIndex >= historyStack.length - 1;
  for (const item of document.querySelectorAll(".nav-item")) {
    item.classList.toggle("active", item.dataset.route === route.name || (item.dataset.route === "stats" && route.name === "wrapped"));
  }
  markQuick(route);
  closeNow();
  render(route);
}

async function render(route) {
  const token = ++renderToken;
  view.scrollTop = 0;
  view.replaceChildren(loadingBox());
  try {
    const nodes = await VIEWS[route.name](route);
    if (token !== renderToken) return;
    view.replaceChildren(...nodes);
    replay(view, "entering");
    markCurrent();
  } catch (error) {
    if (token !== renderToken) return;
    view.replaceChildren(
      stateBox(
        t("Не вдалося завантажити"),
        String(error),
        h("div", { class: "hero-actions", style: "justify-content:center" }, h("button", { class: "secondary", text: t("Спробувати ще раз"), onclick: () => render(route) })),
      ),
    );
  }
}

const refresh = () => historyStack[historyIndex] && render(historyStack[historyIndex]);

const PERSONAL_SEEDS = 3;
async function personalRadios() {
  let recent;
  try {
    recent = await invoke("recent_tracks", { limit: 50 });
  } catch (_) {
    return [];
  }
  const seeds = shuffled(recent).slice(0, PERSONAL_SEEDS);
  const radios = await Promise.all(
    seeds.map(async (seed) => {
      try {
        const { tracks } = await yt("radio", seed.videoId);
        const items = shuffled(tracks.filter((t) => t.videoId !== seed.videoId && !t.unavailable));
        return items.length >= 4 ? { seed, tracks: items } : null;
      } catch (_) {
        return null;
      }
    }),
  );
  return radios.filter(Boolean);
}

const PICKS_PAGE = 9;
const PICKS_PAGES = 3;
async function quickPicks(siteTracks, radios) {
  const seen = new Set();
  const pool = [...siteTracks, ...radios.flatMap((r) => r.tracks.slice(0, 15))].filter((t) => !t.unavailable && !seen.has(t.videoId) && seen.add(t.videoId));
  const tracks = shuffled(await withoutRecent(pool)).slice(0, PICKS_PAGE * PICKS_PAGES);
  if (tracks.length < 6) return null;
  const pages = [];
  for (let i = 0; i < tracks.length; i += PICKS_PAGE) {
    pages.push(
      h(
        "div",
        { class: "picks-page" },
        tracks.slice(i, i + PICKS_PAGE).map((track) =>
          h(
            "button",
            { class: `pick${track.videoId === currentId() ? " current" : ""}`, type: "button", title: `${track.title} – ${track.artist}`, onclick: () => playRadio(track) },
            h("span", { class: "pick-art" }, image(track.cover, 120)),
            h("span", { class: "pick-text" }, h("span", { class: "pick-title", text: track.title }), h("span", { class: "pick-artist", text: track.artist })),
          ),
        ),
      ),
    );
  }
  const shuffle = h("button", { class: "secondary", title: t("Усі треки звідси вперемішку"), onclick: () => playTracks(shuffled(tracks), 0) }, icon("shuffle"), t("Перемішати"));
  return section(t("Швидкий вибір"), h("div", { class: "picks" }, pages), shuffle);
}

async function fanReleases() {
  const KEY = "fanReleases";
  let items;
  try {
    const cached = JSON.parse(localStorage.getItem(KEY) || "null");
    if (cached && Date.now() - cached.at < 6 * 3600 * 1000) items = cached.items;
  } catch (_) {}
  if (!items) {
    try {
      const stats = await invoke("listening_stats", { days: 30, offsetMinutes: new Date().getTimezoneOffset() });
      const ids = stats.topArtists.map((a) => a.id).filter(Boolean).slice(0, 8);
      if (!ids.length) return null;
      items = await yt("artistReleases", ids);
      localStorage.setItem(KEY, JSON.stringify({ at: Date.now(), items }));
    } catch (_) {
      return null;
    }
  }
  if (!items.length) return null;
  return section(t("Нове від твоїх виконавців"), h("div", { class: "shelf" }, items.map((item) => card(item, items))));
}

async function mixShelf() {
  let seeds;
  try {
    seeds = await invoke("mix_seeds");
  } catch (_) {
    return null;
  }
  const favorites = seeds.favorites;
  if (favorites.length < 5) return null;
  const known = new Set(seeds.known);
  const radioOf = async (pool, count) => {
    const lists = await Promise.all(
      shuffled(pool)
        .slice(0, count)
        .map((seed) => yt("radio", seed.videoId).then((data) => data.tracks).catch(() => [])),
    );
    return withoutRecent(lists.flat());
  };
  const unique = (tracks) => {
    const seen = new Set();
    return tracks.filter((t) => t.videoId && !seen.has(t.videoId) && seen.add(t.videoId));
  };
  const mixes = [
    {
      title: t("Мікс дня"),
      sub: t("Улюблене впереміш зі схожим"),
      covers: favorites.slice(0, 4),
      build: async () => unique(shuffled([...shuffled(favorites).slice(0, 15), ...(await radioOf(favorites, 2)).slice(0, 40)])).slice(0, 40),
    },
    {
      title: t("Відкриття"),
      sub: t("Нове, схоже на те, що ти слухаєш"),
      covers: favorites.slice(4, 8),
      build: async () => shuffled(unique((await radioOf(favorites, 4)).filter((t) => !known.has(t.videoId)))).slice(0, 40),
    },
  ];
  if (seeds.forgotten.length >= 5) {
    mixes.push({ title: t("Давно не слухав"), sub: t("Колись крутив часто, а тепер забув"), covers: seeds.forgotten.slice(0, 4), build: async () => shuffled(seeds.forgotten) });
  }
  return section(t("Твої мікси"), h("div", { class: "shelf" }, mixes.map(mixCard)));
}
function mixCard(mix) {
  let busy = false;
  const open = async () => {
    if (busy) return;
    busy = true;
    toast(t("Збираю «{title}»…", { title: mix.title }));
    try {
      const tracks = await mix.build();
      if (tracks.length) playTracks(tracks, 0);
      else toast(t("Поки нічого не знайшлося – послухай ще трохи"));
    } finally {
      busy = false;
    }
  };
  const covers = mix.covers.length >= 4 ? mix.covers : [mix.covers[0]];
  return h(
    "div",
    { class: "card card-mix", role: "button", tabindex: "0", onclick: open, onkeydown: (event) => event.key === "Enter" && open() },
    h(
      "span",
      { class: "card-art mix-art" + (covers.length === 4 ? " mix-grid" : "") },
      ...covers.map((t) => image(t && t.cover, 200)),
      h("span", { class: "mix-label", text: mix.title }),
      h("span", { class: "card-play", title: t("Увімкнути") }, icon("play")),
    ),
    h("span", { class: "card-title", text: mix.title }),
    h("span", { class: "card-sub", text: mix.sub }),
  );
}

function moodChips(row) {
  row.classList.add("chips-scroll");
  return row;
}

const VIEWS = {
  async home(route) {
    const mood = route.mood || "";
    const [data, fresh, radios, mixes, fans] = await Promise.all([
      yt("home", mood),
      mood ? null : yt("releases").catch(() => null),
      mood ? [] : personalRadios(),
      mood ? null : mixShelf(),
      mood ? null : fanReleases(),
    ]);
    let siteSections = data.sections;
    let picks = null;
    if (!mood) {
      const at = siteSections.findIndex((s) => s.items.filter((i) => i.type === "track").length >= s.items.length / 2);
      const siteTracks = at >= 0 ? siteSections[at].items.filter((i) => i.type === "track") : [];
      if (at >= 0) siteSections = siteSections.filter((_, i) => i !== at);
      picks = await quickPicks(siteTracks, radios);
    }
    siteSections = siteSections.map((s) => (s.items.every((i) => i.type !== "track") ? { ...s, items: shuffled(s.items) } : s));
    siteSections = [...siteSections.slice(0, 2), ...shuffled(siteSections.slice(2))];
    const sections = siteSections.map((s) => renderSection(s));
    const extra = radios.slice(0, 2).map(({ seed, tracks }) => {
      const items = tracks.slice(0, 12);
      return section(t("Бо ти слухав «{title}»", { title: seed.title }), h("div", { class: "shelf" }, items.map((item) => card(item, items))));
    });
    if (fresh && fresh.albums.length) {
      extra.push(section(t("Нові релізи"), h("div", { class: "shelf" }, fresh.albums.map((item) => card(item, fresh.albums)))));
    }
    sections.splice(Math.min(1, sections.length), 0, ...extra);
    if (fans) sections.unshift(fans);
    if (mixes) sections.unshift(mixes);
    if (picks) sections.unshift(picks);
    const moods = [["", t("Для тебе")], ...data.moods.map((m) => [m.params, m.title])];
    const head = [
      h(
        "div",
        { class: "home-head" },
        h("h1", { text: t("Головна") }),
        h("button", { class: "secondary home-refresh", title: t("Інші рекомендації"), onclick: () => render(route) }, icon("refresh"), t("Оновити")),
      ),
      moodChips(chips(moods, mood, (value) => navigate({ name: "home", mood: value }, { replace: true }))),
    ];
    if (!sections.length) return [...head, stateBox(t("Порожньо"), t("YouTube Music не повернув рекомендацій."))];
    return [...head, ...sections];
  },

  async search(route) {
    const query = (route.query || "").trim();
    if (!query) {
      return [stateBox(t("Пошук"), t("Введи назву треку, виконавця чи альбому вгорі – або натисни Ctrl+K."))];
    }
    const data = await yt("search", query);
    const nodes = [h("h1", { text: `«${query}»` })];
    if (data.tracks.length) nodes.push(section(t("Треки"), trackList(data.tracks.slice(0, 30))));
    if (data.artists.length) nodes.push(section(t("Виконавці"), h("div", { class: "shelf" }, data.artists.map((item) => card(item, data.artists)))));
    if (data.albums.length) nodes.push(section(t("Альбоми"), h("div", { class: "shelf" }, data.albums.map((item) => card(item, data.albums)))));
    if (data.playlists.length) nodes.push(section(t("Плейлисти"), h("div", { class: "shelf" }, data.playlists.map((item) => card(item, data.playlists)))));
    if (nodes.length === 1) nodes.push(stateBox(t("Нічого не знайшлося"), t("Спробуй інший запит.")));
    return nodes;
  },

  async library(route) {
    if (!loggedIn) return [loginPrompt(t("Тут будуть твої плейлисти, улюблені пісні, альбоми, виконавці й історія з YouTube Music."))];
    const tab = route.tab || "playlists";
    const head = [h("h1", { text: t("Бібліотека") }), chips(LIBRARY_TABS(), tab, (value) => navigate({ name: "library", tab: value }, { replace: true }))];

    if (tab === "songs") {
      const data = await yt("page", "VLLM", { all: true });
      const tracks = data.sections.flatMap((s) => s.items).filter((t) => t.type === "track");
      if (!tracks.length) return [...head, stateBox(t("Тут порожньо"), t("Лайкни трек – і він з'явиться тут."))];
      const playable = tracks.filter((t) => !t.unavailable);
      return [
        ...head,
        h(
          "div",
          { class: "hero-actions library-actions" },
          h("button", { class: "primary", onclick: () => playTracks(playable, 0) }, icon("play"), t("Слухати")),
          h("button", { class: "secondary", onclick: () => playTracks(shuffled(playable), 0) }, icon("shuffle"), t("Перемішати")),
          h("span", { class: "library-count", text: `${tracks.length} ${plural(tracks.length, "трек", "треки", "треків")}` }),
        ),
        trackList(tracks),
      ];
    }

    const data = await yt("library", tab);
    if (tab === "history") {
      const days = data.sections.map((s) => ({ title: s.title, items: s.items.filter((i) => i.type === "track") })).filter((s) => s.items.length);
      if (!days.length) return [...head, stateBox(t("Історія порожня"), t("Тут з'являться треки, які ти слухав у YouTube Music."))];
      return [...head, ...days.map((day) => section(day.title, trackList(day.items)))];
    }

    const wanted = { playlists: "playlist", albums: "album", artists: "artist", subscriptions: "artist" }[tab];
    let items = data.sections.flatMap((s) => s.items).filter((item) => item.type === wanted);
    if (tab === "playlists") {
      const liked = { type: "playlist", browseId: "VLLM", title: t("Улюблені треки"), subtitle: t("Автоплейлист"), cover: "" };
      items = [liked, ...items.filter((p) => p.browseId !== "VLLM")];
    }
    if (!items.length) return [...head, stateBox(t("Тут порожньо"), LIBRARY_EMPTY[tab]())];
    return [...head, h("div", { class: "grid" }, items.map((item) => card(item, items)))];
  },

  async releases() {
    const data = await yt("releases");
    const nodes = [h("h1", { text: t("Нові релізи") })];
    if (data.albums.length) nodes.push(section(t("Альбоми й сингли"), h("div", { class: "grid" }, data.albums.map((item) => card(item, data.albums)))));
    if (nodes.length === 1) nodes.push(stateBox(t("Порожньо"), t("YouTube Music не повернув нових релізів.")));
    return nodes;
  },

  async stats(route) {
    const days = route.days ?? 30;
    const data = await invoke("listening_stats", { days, offsetMinutes: new Date().getTimezoneOffset() });
    const head = [
      h("h1", { text: t("Статистика") }),
      h(
        "div",
        { class: "hero-actions library-actions" },
        h("button", { class: "primary", onclick: () => navigate({ name: "wrapped", period: "month" }) }, icon("sparkle"), t("Підсумок місяця")),
        h("button", { class: "secondary", onclick: () => navigate({ name: "wrapped", period: "year" }) }, t("Підсумок року")),
      ),
      chips(STAT_PERIODS(), days, (value) => navigate({ name: "stats", days: value }, { replace: true })),
    ];
    if (!data.plays) {
      return [...head, stateBox(t("Ще нічого не пораховано"), t("Трек зараховується, коли пограв 30 секунд або половину. Статистика зберігається лише на цьому ПК."))];
    }
    const nodes = [
      ...head,
      h(
        "div",
        { class: "big-stats" },
        bigStat(exact.format(data.minutes), plural(data.minutes, "хвилина музики", "хвилини музики", "хвилин музики")),
        bigStat(exact.format(data.plays), plural(data.plays, "прослуховування", "прослуховування", "прослуховувань")),
        bigStat(exact.format(data.tracks), plural(data.tracks, "різний трек", "різні треки", "різних треків")),
        bigStat(exact.format(data.artists), plural(data.artists, "виконавець", "виконавці", "виконавців")),
      ),
    ];
    if (data.topArtists.length) {
      nodes.push(section(t("Топ виконавців"), h("div", { class: "shelf" }, data.topArtists.map((artist, index) => statArtist(artist, index)))));
    }
    if (data.topTracks.length) {
      const tracks = data.topTracks.map((top) => ({ ...top.track, plays: `${top.plays} ${plural(top.plays, "раз", "рази", "разів")}` }));
      nodes.push(section(t("Топ треків"), trackList(tracks, { numbered: true })));
    }
    nodes.push(section(t("Коли ти слухаєш"), hoursChart(data.byHour)));
    if (data.since) {
      const since = new Date(data.since * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
      nodes.push(h("p", { class: "stats-note", text: t("Рахуємо з {date}. Статистика зберігається лише на цьому ПК.", { date: since }) }));
    }
    return nodes;
  },

  async wrapped(route) {
    const period = route.period || "month";
    const { from, to, label } = wrappedBounds(period);
    const data = await invoke("wrapped", { from, to, offsetMinutes: new Date().getTimezoneOffset() });
    const head = [
      chips(WRAPPED_PERIODS(), period, (value) => navigate({ name: "wrapped", period: value }, { replace: true })),
    ];
    if (!data.plays) return [...head, stateBox(label, t("У цьому періоді ще нічого не слухали. Трек зараховується після 30 секунд або половини."))];

    const minutes = data.minutes;
    let compare = "";
    if (data.previousMinutes > 0) {
      const change = Math.round(((minutes - data.previousMinutes) / data.previousMinutes) * 100);
      const year = period === "year";
      if (change === 0) compare = t(year ? "стільки ж, як минулим роком" : "стільки ж, як минулим місяцем");
      else compare = t(year ? "{change} % порівняно з минулим роком" : "{change} % порівняно з минулим місяцем", { change: `${change > 0 ? "+" : "−"}${Math.abs(change)}` });
    }
    const nodes = [
      ...head,
      h(
        "div",
        { class: "wrapped-hero" },
        h("span", { class: "hero-kicker", text: t("Твій підсумок") }),
        h("div", { class: "wrapped-title", text: label }),
        h("div", { class: "wrapped-big", text: exact.format(minutes) }),
        h("div", { class: "wrapped-sub", text: `${plural(minutes, "хвилина музики", "хвилини музики", "хвилин музики")} · ${exact.format(data.plays)} ${plural(data.plays, "прослуховування", "прослуховування", "прослуховувань")}` }),
        compare ? h("div", { class: "wrapped-compare", text: compare }) : null,
      ),
    ];

    const artist = data.topArtists[0];
    if (artist) {
      const open = artist.id ? () => navigate({ name: "page", id: artist.id, kind: "artist" }) : null;
      nodes.push(
        h(
          "div",
          { class: "wrapped-artist" + (open ? "" : " static"), role: open ? "button" : null, onclick: open },
          h("span", { class: "wrapped-artist-art" }, image(artist.cover, 480)),
          h(
            "div",
            null,
            h("span", { class: "hero-kicker", text: t("Твій виконавець") }),
            h("div", { class: "wrapped-artist-name", text: artist.name }),
            h("div", { class: "wrapped-sub", text: `${exact.format(artist.minutes)} ${t("хв")} · ${artist.plays} ${plural(artist.plays, "прослуховування", "прослуховування", "прослуховувань")}` }),
          ),
        ),
      );
    }

    const top = data.topTracks.slice(0, 5).map((t) => ({ ...t.track, plays: `${t.plays} ${plural(t.plays, "раз", "рази", "разів")}` }));
    if (top.length) {
      nodes.push(
        section(
          t("Твій топ-5"),
          h(
            "div",
            null,
            trackList(top, { numbered: true }),
            h(
              "div",
              { class: "hero-actions" },
              h("button", { class: "primary", onclick: () => playTracks(data.topTracks.map((top) => top.track), 0) }, icon("play"), t("Слухати топ періоду")),
              h("button", { class: "secondary", onclick: (event) => shareWrapped(event.currentTarget, { label, period, data, compare }) }, icon("image"), t("Картинка для сторіз")),
            ),
          ),
        ),
      );
    }

    const facts = [];
    if (data.bestDay) {
      const day = new Date(data.bestDay.date * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long" });
      facts.push(bigStat(exact.format(data.bestDay.minutes), t("хвилин {day} – найактивніший день", { day })));
    }
    facts.push(bigStat(String(data.streak), plural(data.streak, "день поспіль з музикою", "дні поспіль з музикою", "днів поспіль з музикою")));
    facts.push(bigStat(exact.format(data.newArtists), plural(data.newArtists, "новий виконавець", "нові виконавці", "нових виконавців")));
    facts.push(bigStat(exact.format(data.tracks), plural(data.tracks, "різний трек", "різні треки", "різних треків")));
    nodes.push(section(t("Факти"), h("div", { class: "big-stats" }, facts)));

    const persona = listenerPersona(data.byHour);
    nodes.push(
      h(
        "div",
        { class: "wrapped-persona" },
        h("span", { class: "hero-kicker", text: t("Хто ти як слухач") }),
        h("div", { class: "wrapped-artist-name", text: persona.title }),
        h("div", { class: "wrapped-sub", text: persona.text }),
      ),
    );
    return nodes;
  },

  async song(route) {
    const track = route.track;
    const [stats, radio] = await Promise.all([statsOf(track.videoId).catch(() => null), yt("radio", track.videoId).catch(() => null)]);
    const similar = ((radio && radio.tracks) || []).filter((t) => t.videoId !== track.videoId);
    const album = track.album && track.album.id ? track.album : null;
    const hero = h(
      "div",
      { class: "hero song", "data-video": track.videoId },
      h("div", { class: "hero-art" }, image(track.cover, 720)),
      h(
        "div",
        { class: "hero-text" },
        h("div", { class: "hero-kicker", text: track.explicit ? `${t("Пісня")} · E` : t("Пісня") }),
        h("div", { class: "hero-title", text: track.title }),
        h(
          "div",
          { class: "hero-sub" },
          artistLinks(track),
          album ? " · " : null,
          album ? h("span", { class: "link", text: album.name, onclick: () => navigate({ name: "page", id: album.id, kind: "album" }) }) : null,
          track.duration ? ` · ${formatTime(track.duration)}` : null,
        ),
        h("div", { class: "song-stats" }, statRows(stats)),
        h(
          "div",
          { class: "hero-actions" },
          h("button", { class: "primary", onclick: () => playRadio(track) }, icon("play"), t("Слухати")),
          h("button", { class: "secondary", onclick: () => addToQueue([track], true) }, icon("addNext"), t("Наступним")),
          h("button", { class: "secondary", onclick: () => addToQueue([track], false) }, icon("queue"), t("В чергу")),
          h("button", { class: "secondary", onclick: () => openPlaylists(track) }, icon("playlistAdd"), t("У плейлист")),
          loggedIn ? rateBox(track) : null,
        ),
      ),
    );
    const nodes = [hero];
    if (similar.length) nodes.push(section(t("Схожі треки"), trackList(similar.slice(0, 30))));
    return nodes;
  },

  async page(route) {
    const isPlaylist = route.kind === "playlist";
    const data = await yt("page", route.id, { all: isPlaylist });
    const item = { type: route.kind, browseId: route.id };
    const allTracks = data.sections.flatMap((s) => s.items).filter((t) => t.type === "track" && !t.unavailable);
    const nodes = [];
    const header = data.header;
    if (header) {
      const library = header.library && !header.library.own && (route.kind === "album" || isPlaylist) ? header.library : null;
      const kicker = { album: t("Альбом"), playlist: t("Плейлист"), artist: t("Виконавець") }[route.kind] || "";
      nodes.push(
        h(
          "div",
          { class: `hero ${route.kind}` },
          h("div", { class: "hero-art" }, image(header.cover, 480)),
          h(
            "div",
            { class: "hero-text" },
            h("div", { class: "hero-kicker", text: kicker }),
            h("div", { class: "hero-title", text: header.title }),
            releaseDated(h("div", { class: "hero-sub", text: [header.artist, header.subtitle, header.secondSubtitle].filter(Boolean).join(" · ") }), route.kind === "album" ? allTracks[0] : null),
            header.description ? h("div", { class: "hero-desc", text: header.description }) : null,
            allTracks.length || library
              ? h(
                  "div",
                  { class: "hero-actions" },
                  allTracks.length
                    ? [
                        h("button", { class: "primary", onclick: () => (isPlaylist || route.kind === "album" ? playTracks(allTracks, 0) : playCollection(item)) }, icon("play"), t("Слухати")),
                        h("button", { class: "secondary", onclick: () => playCollection(item, true) }, icon("shuffle"), t("Перемішати")),
                      ]
                    : null,
                  library ? libraryButton(route.kind, library) : null,
                )
              : null,
          ),
        ),
      );
    }
    if (!data.sections.length) nodes.push(stateBox(t("Тут порожньо"), loggedIn ? "" : t("Можливо, цей список видно лише після входу в акаунт.")));
    data.sections.forEach((s, index) => {
      nodes.push(renderSection(s, { numbered: route.kind === "album" && index === 0 }));
    });
    return nodes;
  },
};

const RECENT_LIMIT = 10;
const QUICK_ROUTES = {
  songs: { name: "library", tab: "songs" },
  history: { name: "library", tab: "history" },
  releases: { name: "releases" },
};
for (const button of document.querySelectorAll("[data-quick]")) {
  button.addEventListener("click", () => {
    const route = QUICK_ROUTES[button.dataset.quick];
    if (route) navigate(route);
    else if (player.track) playRadio({ ...player.track, type: "track" });
  });
}

function markQuick(route) {
  for (const button of document.querySelectorAll("[data-quick]")) {
    const target = QUICK_ROUTES[button.dataset.quick];
    button.classList.toggle("active", Boolean(target) && target.name === route.name && (target.tab || "") === (route.tab || ""));
  }
}

async function loadRecent() {
  let tracks;
  try {
    tracks = await invoke("recent_tracks", { limit: RECENT_LIMIT });
  } catch (_) {
    return;
  }
  const box = $("side-recent");
  if (!tracks.length) {
    box.replaceChildren(h("div", { class: "side-empty", text: t("Тут з'являться треки, які ти слухав у Nota.") }));
    return;
  }
  box.replaceChildren(
    ...tracks.map((raw) => {
      const track = { ...raw, type: "track" };
      return h(
        "button",
        { class: "side-recent-item", title: `${track.title} – ${track.artist}`, onclick: () => playRadio(track) },
        h("span", { class: "side-recent-cover" }, image(track.cover, 96)),
        h("span", { class: "side-recent-meta" }, h("span", { class: "side-recent-title", text: track.title }), h("span", { class: "side-recent-artist", text: track.artist })),
      );
    }),
  );
}

function applyAccount(next) {
  if (next === loggedIn) return;
  const first = loggedIn === null;
  loggedIn = next;
  $("account").replaceChildren(
    ...(next
      ? []
      : [
          t("Увійди в Google, щоб слухати зі своїм Premium і бачити бібліотеку."),
          h("button", { class: "primary", text: t("Увійти"), onclick: () => invoke("open_login") }),
        ]),
  );
  if (!first && next) refresh();
}

let shownOnce = false;

function applyPlayer(next) {
  const trackChanged = ((next.track && next.track.videoId) || "") !== currentId() || !shownOnce;
  shownOnce = true;
  player = next;
  receivedAt = performance.now();
  if (next.ready) applyAccount(Boolean(next.loggedIn));
  $("offline").hidden = !next.offline;
  if ((next.index ?? null) !== queue.index) {
    queue.index = next.index ?? null;
    markQueue();
  }

  const track = next.track;
  $("pb-title").textContent = track ? track.title : t("Нічого не грає");
  $("pb-artist").textContent = next.status === "ad" ? t("Реклама YouTube") : track ? track.artist : t("Обери трек");
  setIcon($("pb-play").firstElementChild, next.paused ? "play" : "pause");
  $("pb-shuffle").setAttribute("aria-pressed", String(Boolean(next.shuffle)));
  $("pb-repeat").setAttribute("aria-pressed", String(next.repeat !== "off"));
  setIcon($("pb-repeat").firstElementChild, next.repeat === "one" ? "repeatOne" : "repeat");
  $("pb-repeat").title = { off: t("Повтор вимкнено"), all: t("Повтор черги"), one: t("Повтор треку") }[next.repeat] || t("Повтор");

  for (const slider of volumeSliders()) {
    if (document.activeElement !== slider) slider.value = String(next.volume);
    slider.style.setProperty("--fill", `${slider.value}%`);
  }
  const showRate = Boolean(track) && Boolean(next.loggedIn) && next.status !== "ad";
  for (const box of document.querySelectorAll(".pb-left [data-rate], .now-rate")) {
    box.hidden = !showRate;
    paintRate(box, next.rating);
  }
  const showPlaylist = Boolean(track) && next.status !== "ad";
  for (const id of ["pb-playlist", "now-playlist"]) $(id).hidden = !showPlaylist;
  $("side-radio").disabled = !track || next.status === "ad";

  if (trackChanged) {
    const cover = track ? track.cover : "";
    for (const [img, px] of [[$("pb-cover"), 120], [$("now-cover"), 720]]) {
      if (cover) {
        img.src = sized(cover, px);
        img.hidden = false;
        replay(img, "cover-swap");
      } else {
        img.hidden = true;
        img.removeAttribute("src");
      }
    }
    for (const id of ["pb-title", "pb-artist", "now-title", "now-artist"]) replay($(id), "text-swap");
    const ambient = $("ambient");
    NotaTheme.apply(cover ? sized(cover, 120) : "");
    if (cover) {
      ambient.style.backgroundImage = cssUrl(sized(cover, 240));
      $("now-bg").style.backgroundImage = cssUrl(sized(cover, 240));
      ambient.classList.add("on");
    } else {
      ambient.classList.remove("on");
    }
    $("now-title").textContent = track ? track.title : "";
    $("now-title").title = track ? track.title : "";
    $("now-artist").textContent = track ? track.artist : "";
    document.title = track ? `${track.title} – ${track.artist}` : "Nota";
    markCurrent();
    loadStats();
  }
  frame();
}

function markCurrent() {
  const id = currentId();
  for (const row of document.querySelectorAll(".track[data-video], .card[data-video], .hero[data-video]")) {
    row.classList.toggle("current", Boolean(id) && row.dataset.video === id);
  }
}

let scrubRatio = null;
function ratioFromEvent(event, bar) {
  const rect = bar.getBoundingClientRect();
  return Math.min(1, Math.max(0, (event.clientX - rect.left) / rect.width));
}
function seekFromEvent(event, bar) {
  if (!player.duration) return;
  const ratio = ratioFromEvent(event, bar);
  player.position = ratio * player.duration;
  receivedAt = performance.now();
  activeLine = -2;
  control("seek", player.position);
  frame();
}

function queueItems() {
  return queue.tracks.map((track, index) =>
    h(
      "div",
      {
        class: "q-item" + (index === queue.index ? " current" : "") + (queue.index !== null && index < queue.index ? " played" : ""),
        role: "button",
        tabindex: "0",
        "data-index": String(index),
        title: t("Перетягни, щоб змінити порядок"),
        onclick: () => !queueDragged && invoke("queue_play", { index, videoId: track.videoId }).catch(() => {}),
        onkeydown: (event) => event.key === "Enter" && invoke("queue_play", { index, videoId: track.videoId }).catch(() => {}),
      },
      h("div", { class: "q-art" }, image(track.cover, 96)),
      h("div", null, h("div", { class: "q-title", text: track.title }), h("div", { class: "q-artist", text: track.artist })),
      h(
        "button",
        {
          class: "icon-btn q-remove",
          title: t("Прибрати з черги"),
          "aria-label": t("Прибрати з черги"),
          onclick: (event) => {
            event.stopPropagation();
            invoke("queue_remove", { index, videoId: track.videoId }).catch(() => {});
          },
        },
        icon("close"),
      ),
    ),
  );
}

let queueDragged = false;
function enableQueueDrag(list) {
  let drag = null;
  const clear = () => list.querySelectorAll(".drop-above, .drop-below").forEach((n) => n.classList.remove("drop-above", "drop-below"));
  list.addEventListener("pointerdown", (event) => {
    const item = event.target.closest(".q-item");
    if (!item || event.button !== 0 || event.target.closest(".q-remove")) return;
    drag = { item, from: Number(item.dataset.index), to: null, startY: event.clientY, pointer: event.pointerId, active: false };
  });
  list.addEventListener("pointermove", (event) => {
    if (!drag) return;
    if (!drag.active) {
      if (Math.abs(event.clientY - drag.startY) < 6) return;
      drag.active = true;
      list.setPointerCapture(drag.pointer);
      drag.item.classList.add("dragging");
    }
    drag.item.style.transform = `translateY(${event.clientY - drag.startY}px)`;
    clear();
    drag.to = null;
    for (const node of list.querySelectorAll(".q-item")) {
      if (node === drag.item) continue;
      const rect = node.getBoundingClientRect();
      if (event.clientY < rect.top || event.clientY > rect.bottom) continue;
      drag.to = Number(node.dataset.index);
      node.classList.add(drag.to < drag.from ? "drop-above" : "drop-below");
    }
  });
  const finish = () => {
    if (!drag) return;
    const done = drag;
    drag = null;
    if (!done.active) return;
    done.item.style.transform = "";
    done.item.classList.remove("dragging");
    clear();
    queueDragged = true;
    setTimeout(() => (queueDragged = false), 0);
    if (done.to !== null && done.to !== done.from) invoke("queue_move", { from: done.from, to: done.to });
  };
  list.addEventListener("pointerup", finish);
  list.addEventListener("pointercancel", finish);
}
enableQueueDrag($("queue-list"));
enableQueueDrag($("now-queue-list"));

async function saveQueue() {
  const ids = queue.tracks.map((t) => t.videoId).filter(Boolean);
  if (!ids.length) return toast(t("Черга порожня"));
  const title = t("Черга Nota – {date}", { date: new Date().toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" }) });
  try {
    const result = await yt("playlistCreate", title, ids);
    toast(t("Збережено плейлист «{title}» ({count})", { title: result.title, count: `${result.count} ${plural(result.count, "трек", "треки", "треків")}` }));
  } catch (error) {
    toast(String((error && error.message) || error));
  }
}
$("queue-save").addEventListener("click", saveQueue);
$("now-queue-save").addEventListener("click", saveQueue);

function renderQueue() {
  const targets = [];
  if (!$("queue-panel").hidden) targets.push($("queue-list"));
  if (!$("now").hidden) targets.push($("now-queue-list"));
  for (const list of targets) {
    if (!queue.tracks.length) {
      list.replaceChildren(h("div", { class: "side-empty", text: t("Черга порожня. Увімкни трек або додай його кнопкою в списку.") }));
      continue;
    }
    list.replaceChildren(...queueItems());
    const current = list.querySelector(".q-item.current");
    if (current) list.scrollTop = Math.max(0, current.offsetTop - list.clientHeight / 3);
  }
}

// Зміна поточного треку не перебудовує список – лише переставляє позначки.
function markQueue() {
  for (const list of [$("queue-list"), $("now-queue-list")]) {
    for (const item of list.querySelectorAll(".q-item")) {
      const index = Number(item.dataset.index);
      item.classList.toggle("current", index === queue.index);
      item.classList.toggle("played", queue.index !== null && index < queue.index);
    }
    const current = list.querySelector(".q-item.current");
    if (current) list.scrollTop = Math.max(0, current.offsetTop - list.clientHeight / 3);
  }
}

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
  for (const item of lineModels[index].words) {
    const span = item.to - item.from;
    const progress = span > 0 ? Math.min(1, Math.max(0, (time - item.from) / span)) : 1;
    item.node.style.setProperty("--p", `${(progress * 100).toFixed(1)}%`);
  }
}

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
  requestAnimationFrame(loop);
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
  if (on) requestAnimationFrame(drawVisualizer);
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
function drawVisualizer() {
  if (!fullscreen) return;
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
  $("now-bg").style.setProperty("--pulse", (1 + bass * 0.08).toFixed(3));
  requestAnimationFrame(drawVisualizer);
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

function frame() {
  const ratio = scrubRatio != null ? scrubRatio : player.duration ? Math.min(1, position() / player.duration) : 0;
  const time = ratio * player.duration;
  $("pb-fill").style.width = `${(ratio * 100).toFixed(2)}%`;
  $("pb-progress").style.setProperty("--ratio", ratio.toFixed(4));
  $("pb-now").textContent = formatTime(time);
  $("pb-total").textContent = formatTime(player.duration);
  if (!$("now").hidden) paintLyrics(time + lyricOffset());
}

function loop() {
  if ($("now").hidden) return;
  frame();
  requestAnimationFrame(loop);
}
setInterval(frame, 250);

for (const item of document.querySelectorAll(".nav-item")) {
  item.addEventListener("click", () => {
    if (item.dataset.route === "search") {
      $("search-input").focus();
      navigate({ name: "search", query: $("search-input").value });
    } else {
      navigate({ name: item.dataset.route });
    }
  });
}
$("brand").addEventListener("click", () => navigate({ name: "home" }));
function goBack() {
  if (historyIndex > 0) navigate(historyStack[--historyIndex], { push: false });
}
function goForward() {
  if (historyIndex < historyStack.length - 1) navigate(historyStack[++historyIndex], { push: false });
}
$("go-back").addEventListener("click", goBack);
$("go-forward").addEventListener("click", goForward);
for (const type of ["mousedown", "auxclick"]) {
  window.addEventListener(type, (event) => event.button >= 3 && event.preventDefault());
}
window.addEventListener("mouseup", (event) => {
  if (event.button !== 3 && event.button !== 4) return;
  event.preventDefault();
  if (event.button === 4) goForward();
  else if (isOpen($("now"))) closeNow();
  else goBack();
});

const searchInput = $("search-input");
const suggestionBox = $("suggestions");
let suggestTimer = 0;
let suggestToken = 0;
let suggestIndex = -1;

function hideSuggestions() {
  suggestionBox.hidden = true;
  suggestIndex = -1;
}

const SEARCH_HISTORY = "searchHistory";
const searchHistory = () => {
  try {
    return JSON.parse(localStorage.getItem(SEARCH_HISTORY)) || [];
  } catch (_) {
    return [];
  }
};
function rememberSearch(query) {
  const list = searchHistory().filter((q) => q.toLowerCase() !== query.toLowerCase());
  localStorage.setItem(SEARCH_HISTORY, JSON.stringify([query, ...list].slice(0, 15)));
}
function forgetSearch(query) {
  localStorage.setItem(SEARCH_HISTORY, JSON.stringify(searchHistory().filter((q) => q !== query)));
}
function showSuggestions(past, queries, entities = []) {
  const rows = [
    ...past.map((label) =>
      h(
        "button",
        { class: "suggestion suggestion-past", type: "button", onmousedown: (event) => event.preventDefault(), onclick: () => runSearch(label) },
        icon("history"),
        h("span", { class: "suggestion-text", text: label }),
        h(
          "span",
          {
            class: "suggestion-forget",
            title: t("Прибрати з історії"),
            onclick: (event) => {
              event.stopPropagation();
              forgetSearch(label);
              refreshSuggestions();
            },
          },
          icon("close"),
        ),
      ),
    ),
    ...queries.filter((label) => !past.some((q) => q.toLowerCase() === label.toLowerCase())).map((label) => h("button", { class: "suggestion", type: "button", text: label, onmousedown: (event) => event.preventDefault(), onclick: () => runSearch(label) })),
    ...entities.map((item) =>
      h(
        "button",
        {
          class: "suggestion suggestion-item",
          type: "button",
          onmousedown: (event) => event.preventDefault(),
          onclick: () => {
            hideSuggestions();
            suggestToken += 1;
            searchInput.blur();
            if (item.type === "track") playRadio(item);
            else navigate({ name: "page", id: item.browseId, kind: item.type });
          },
        },
        h("span", { class: `suggestion-art${item.type === "artist" ? " round" : ""}` }, image(item.cover, 120)),
        h(
          "span",
          { class: "suggestion-text" },
          item.title,
          h("span", { class: "suggestion-sub", text: item.type === "track" ? `${t("Пісня")} • ${item.artist}` : item.type === "artist" ? `${t("Виконавець")} • ${item.subtitle || ""}`.replace(/ • $/, "") : item.subtitle || "" }),
        ),
      ),
    ),
  ];
  suggestionBox.replaceChildren(...rows);
  suggestionBox.hidden = !rows.length;
  suggestIndex = -1;
}
function refreshSuggestions() {
  clearTimeout(suggestTimer);
  const text = searchInput.value.trim();
  if (text.length < 2) {
    suggestToken += 1;
    if (document.activeElement === searchInput) showSuggestions(searchHistory().slice(0, 8), []);
    return;
  }
  const past = searchHistory().filter((q) => q.toLowerCase().startsWith(text.toLowerCase()) && q.toLowerCase() !== text.toLowerCase()).slice(0, 3);
  suggestTimer = setTimeout(async () => {
    const token = ++suggestToken;
    let found = { queries: [], items: [] };
    try {
      found = await yt("suggestions", text);
    } catch (_) {}
    if (token !== suggestToken || document.activeElement !== searchInput) return;
    showSuggestions(past, found.queries || [], found.items || []);
  }, 220);
}
function runSearch(query) {
  hideSuggestions();
  suggestToken += 1;
  clearTimeout(suggestTimer);
  if (!query.trim()) return;
  searchInput.value = query;
  rememberSearch(query.trim());
  navigate({ name: "search", query });
  view.focus();
}
searchInput.addEventListener("input", refreshSuggestions);
searchInput.addEventListener("focus", refreshSuggestions);
searchInput.addEventListener("keydown", (event) => {
  const items = [...suggestionBox.children];
  if ((event.key === "ArrowDown" || event.key === "ArrowUp") && items.length && !suggestionBox.hidden) {
    event.preventDefault();
    suggestIndex = (suggestIndex + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items.forEach((node, i) => node.classList.toggle("active", i === suggestIndex));
    const row = items[suggestIndex];
    if (!row.classList.contains("suggestion-item")) searchInput.value = row.querySelector(".suggestion-text")?.textContent ?? row.textContent;
  } else if (event.key === "Enter" && !suggestionBox.hidden && items[suggestIndex]?.classList.contains("suggestion-item")) {
    event.preventDefault();
    items[suggestIndex].click();
  } else if (event.key === "Escape") {
    hideSuggestions();
  }
});
searchInput.addEventListener("blur", () => setTimeout(hideSuggestions, 120));
$("search-form").addEventListener("submit", (event) => {
  event.preventDefault();
  runSearch(searchInput.value);
});

$("pb-play").addEventListener("click", () => control("toggle"));
$("pb-prev").addEventListener("click", () => control("previous"));
$("pb-next").addEventListener("click", () => control("next"));
$("pb-shuffle").addEventListener("click", () => control("shuffle"));
$("pb-repeat").addEventListener("click", () => control("repeat"));
$("pb-mini").addEventListener("click", () => invoke("toggle_mini_player"));
$("pb-open").addEventListener("click", () => (isOpen($("now")) ? closeNow() : openNow()));
$("pb-lyrics").addEventListener("click", () => (isOpen($("now")) ? closeNow() : openNow("off")));
$("now-close").addEventListener("click", closeNow);
$("pb-queue").addEventListener("click", () => {
  if (isOpen($("now"))) {
    $("now").dataset.queue = nowQueueShown() ? "off" : "on";
  } else {
    const panel = $("queue-panel");
    if (isOpen(panel)) hideAnimated(panel);
    else showAnimated(panel);
  }
  syncQueueButton();
  renderQueue();
});
$("queue-clear").addEventListener("click", () => invoke("queue_clear"));

let remoteAddress = null;
async function openRemote(address = remoteAddress) {
  const dialog = $("remote-dialog");
  if (!isOpen(dialog)) showAnimated(dialog);
  remoteAddress = address;
  try {
    const info = await invoke("remote_info", { address });
    $("remote-qr").hidden = !info.enabled;
    if (info.enabled) {
      $("remote-qr").src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qrSvg)}`;
      $("remote-text").textContent = t("Наведи камеру телефона на код. Телефон має бути в тій самій Wi-Fi мережі, що й ПК.");
    } else {
      $("remote-text").textContent = t("Пульт вимкнено (remote_port = 0 у config.json) або ПК не в мережі.");
    }
    $("remote-url").textContent = info.url;
    const addresses = $("remote-addresses");
    addresses.hidden = info.addresses.length < 2;
    addresses.replaceChildren(
      ...info.addresses.map((option) => {
        const chip = document.createElement("button");
        chip.className = "chip";
        chip.textContent = option;
        chip.title = t("Адреса ПК у мережі – вибери ту, що в одній мережі з телефоном");
        chip.setAttribute("aria-selected", String(info.url.includes(`//${option}:`)));
        chip.addEventListener("click", () => openRemote(option));
        return chip;
      }),
    );
  } catch (error) {
    $("remote-text").textContent = String(error);
  }
  renderRemoteDevices();
}
async function renderRemoteDevices() {
  const devices = await invoke("remote_devices").catch(() => []);
  $("remote-devices-title").hidden = !devices.length;
  $("remote-forget-all").hidden = devices.length < 2;
  $("remote-devices").replaceChildren(
    ...devices.map((device) => {
      const name = document.createElement("div");
      name.className = "remote-device-name";
      name.textContent = device.name || t("Спарений раніше");
      const added = document.createElement("div");
      added.className = "remote-device-added";
      const date = new Date(device.added * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
      added.textContent = t("Спарено {date}", { date });
      const text = document.createElement("div");
      text.append(name, added);
      const forget = document.createElement("button");
      forget.className = "text-btn";
      forget.textContent = t("Відключити");
      forget.addEventListener("click", () => invoke("remote_forget", { id: device.id }));
      const row = document.createElement("div");
      row.className = "remote-device";
      row.append(text, forget);
      return row;
    }),
  );
}
listen("remote-devices", () => {
  if (isOpen($("remote-dialog"))) openRemote();
});
$("remote-forget-all").addEventListener("click", () => invoke("remote_forget", { id: null }));
let pairId = 0;
const answerPair = (allow) => {
  if (pairId) invoke("pair_answer", { id: pairId, allow });
  pairId = 0;
  hideAnimated($("pair-dialog"));
};
listen("pair-request", (event) => {
  pairId = event.payload.id;
  $("pair-text").textContent = t("«{name}» хоче грати й керувати музикою Nota на цьому ПК і взяти вхід у Google для відтворення на телефоні. Дозволяй лише своєму телефону.", { name: event.payload.name });
  $("pair-code").textContent = event.payload.code;
  showAnimated($("pair-dialog"));
});
listen("pair-done", (event) => {
  if (event.payload.id === pairId) answerPair(false);
});
$("pair-allow").addEventListener("click", () => answerPair(true));
$("pair-deny").addEventListener("click", () => answerPair(false));

const closeRemote = () => hideAnimated($("remote-dialog"));
$("remote-open").addEventListener("click", () => openRemote(null));
$("remote-close").addEventListener("click", closeRemote);
$("remote-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeRemote();
});

$("now-translate").addEventListener("click", () => {
  translation.on = !translation.on;
  $("now-translate").setAttribute("aria-pressed", String(translation.on));
  renderedLyrics = "";
  renderLyrics();
});

for (const id of ["pb-playlist", "now-playlist"]) {
  $(id).addEventListener("click", (event) => {
    event.stopPropagation();
    openPlaylists(player.track);
  });
}
$("playlist-close").addEventListener("click", closePlaylists);
$("playlist-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closePlaylists();
});

for (const box of document.querySelectorAll(".pb-left [data-rate], .now-rate")) {
  box.addEventListener("click", (event) => {
    const button = event.target.closest("[data-rate-value]");
    if (!button || !player.track) return;
    event.stopPropagation();
    rateTrack(player.track.videoId, player.rating, button.dataset.rateValue);
  });
}

const RESUME_MODES = () => [
  ["paused", t("На паузі")],
  ["play", t("Одразу грати")],
  ["off", t("Ні")],
];
function renderResume(mode) {
  $("resume-mode").replaceChildren(chips(RESUME_MODES(), mode, pickResume));
}
async function pickResume(mode) {
  try {
    await invoke("resume_set", { mode });
    renderResume(mode);
    toast(t("Діятиме з наступного запуску"));
  } catch (error) {
    toast(String(error));
  }
}
async function openParty() {
  showAnimated($("party-dialog"));
  try {
    const info = await invoke("party_start");
    $("party-qr").src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qrSvg)}`;
    $("party-qr").hidden = false;
    $("party-url").textContent = info.url;
    $("party-open").setAttribute("aria-pressed", "true");
  } catch (error) {
    $("party-qr").hidden = true;
    $("party-url").textContent = String(error);
  }
}
const closeParty = () => hideAnimated($("party-dialog"));
$("party-open").addEventListener("click", openParty);
$("party-close").addEventListener("click", closeParty);
$("party-stop").addEventListener("click", () => {
  invoke("party_stop").catch(() => {});
  $("party-open").setAttribute("aria-pressed", "false");
  closeParty();
  toast(t("Вечірку завершено"));
});
$("party-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeParty();
});
listen("party-added", (event) => toast(t("Гість додав: {title}", { title: event.payload })));
const EQ_PRESETS = () => [
  ["off", t("Вимкнено")],
  ["bass", t("Більше басів")],
  ["vocal", t("Голос")],
];
function renderEq(preset) {
  const known = EQ_PRESETS().some(([value]) => value === preset);
  $("eq-choice").replaceChildren(chips(EQ_PRESETS(), known ? preset : "off", pickEq));
}
async function pickEq(preset) {
  try {
    await invoke("eq_set", { preset });
    renderEq(preset);
  } catch (error) {
    toast(String(error));
  }
}
const CROSSFADE = () => [[0, t("Вимкнено")], ...[2, 3, 5, 8].map((n) => [n, t("{n} с", { n })])];
function renderCrossfade(seconds) {
  $("crossfade-choice").replaceChildren(chips(CROSSFADE(), seconds, pickCrossfade));
}
async function pickCrossfade(seconds) {
  try {
    await invoke("crossfade_set", { seconds });
    renderCrossfade(seconds);
  } catch (error) {
    toast(String(error));
  }
}
function renderMonitors(view) {
  $("monitor-choice").closest(".monitor-setting").hidden = view.monitors.length < 2;
  const options = [["", t("Де закрив")], ...view.monitors.map((m) => [m.id, m.primary ? t("{label} (основний)", { label: m.label }) : m.label])];
  $("monitor-choice").replaceChildren(chips(options, view.selected, (id) => pickMonitor(id, view)));
}
async function pickMonitor(id, view) {
  try {
    await invoke("monitor_set", { id });
    renderMonitors({ ...view, selected: id });
  } catch (error) {
    toast(String(error));
  }
}
const LANGUAGES = () => [
  ["", t("Як у системі")],
  ["uk", "Українська"],
  ["en", "English"],
  ["ru", "Русский"],
];
function renderLanguage(selected) {
  $("language-choice").replaceChildren(chips(LANGUAGES(), selected, pickLanguage));
}
async function pickLanguage(lang) {
  try {
    await invoke("language_set", { lang });
    renderLanguage(lang);
  } catch (error) {
    toast(String(error));
  }
}
function openSettings() {
  showAnimated($("settings-dialog"));
  loadSettings();
}
async function loadSettings() {
  try {
    renderLanguage((await invoke("language_get")).selected);
  } catch (_) {
    $("language-choice").closest(".setting-choice").hidden = true;
  }
  try {
    $("autostart").checked = await invoke("autostart_get");
  } catch (_) {}
  try {
    const sound = await invoke("sound_get");
    $("compressor").checked = sound.compressor;
    renderEq(sound.eq);
    renderCrossfade(sound.crossfade ?? 0);
    renderPrivacy(await invoke("privacy_get"));
    renderLastfm(await invoke("lastfm_get"));
  } catch (_) {
    $("compressor").closest(".switch-row").hidden = true;
    $("discord-enabled").closest(".switch-row").hidden = true;
    $("discord-lyrics").closest(".switch-row").hidden = true;
    $("eq-choice").closest(".setting-choice").hidden = true;
  }
  try {
    renderResume(await invoke("resume_get"));
  } catch (_) {}
  try {
    renderMonitors(await invoke("monitors_get"));
  } catch (_) {
    $("monitor-choice").closest(".monitor-setting").hidden = true;
  }
}
const closeSettings = () => hideAnimated($("settings-dialog"));
$("settings-open").addEventListener("click", openSettings);
$("settings-close").addEventListener("click", closeSettings);
$("settings-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeSettings();
});
$("autostart").addEventListener("change", async (event) => {
  const wanted = event.target.checked;
  try {
    event.target.checked = await invoke("autostart_set", { enabled: wanted });
    toast(wanted ? t("Nota запускатиметься разом з Windows") : t("Автозапуск вимкнено"));
  } catch (error) {
    event.target.checked = !wanted;
    toast(String(error));
  }
});
let privacyState = null;
function renderPrivacy(state) {
  privacyState = state;
  $("discord-enabled").checked = state.discord;
  $("discord-lyrics").checked = state.lyrics;
  $("discord-lyrics").closest(".switch-row").hidden = !state.discord || $("discord-enabled").closest(".switch-row").hidden;
  $("private-open").setAttribute("aria-pressed", String(state.private));
  $("private-open").title = state.private ? t("Приватний режим увімкнено – Discord і Last.fm не бачать, що грає") : t("Приватний режим");
}
async function setPrivacy(key, on) {
  try {
    renderPrivacy(await invoke("privacy_set", { key, on }));
  } catch (error) {
    toast(String(error));
  }
}
$("discord-enabled").addEventListener("change", (event) => setPrivacy("discord", event.target.checked));
$("discord-lyrics").addEventListener("change", (event) => setPrivacy("lyrics", event.target.checked));
$("private-open").addEventListener("click", async () => {
  const on = $("private-open").getAttribute("aria-pressed") !== "true";
  await setPrivacy("private", on);
  toast(on ? t("Приватний режим: Discord і Last.fm не бачать, що ти слухаєш") : t("Приватний режим вимкнено"));
});
listen("privacy", (event) => renderPrivacy(event.payload));
invoke("privacy_get").then(renderPrivacy).catch(() => {});
function renderLastfm(user) {
  $("lastfm-status").textContent = user ? t("Підключено: {user} – скробли й «Зараз слухає»", { user }) : t("Скроблінг і «Зараз слухає»");
  $("lastfm-button").textContent = user ? t("Відключити") : t("Підключити");
  $("lastfm-button").dataset.user = user || "";
}
renderLastfm("");
$("lastfm-button").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  if (button.dataset.user) {
    await invoke("lastfm_disconnect").catch(() => {});
    renderLastfm("");
    return;
  }
  button.disabled = true;
  $("lastfm-status").textContent = t("У браузері відкрилась сторінка Last.fm – натисни «Allow access»…");
  try {
    renderLastfm(await invoke("lastfm_connect"));
    toast(t("Last.fm підключено"));
  } catch (error) {
    renderLastfm("");
    toast(String(error));
  } finally {
    button.disabled = false;
  }
});
$("compressor").addEventListener("change", (event) => {
  invoke("compressor_set", { on: event.target.checked }).catch(() => {});
  toast(event.target.checked ? t("Гучність вирівнюється") : t("Вирівнювання гучності вимкнено"));
});
(() => {
  const bar = $("pb-progress");
  let active = false;
  const preview = (event) => {
    if (!player.duration) return;
    scrubRatio = ratioFromEvent(event, bar);
    frame();
  };
  bar.addEventListener("pointerdown", (event) => {
    if (!player.duration) return;
    active = true;
    bar.setPointerCapture(event.pointerId);
    preview(event);
  });
  bar.addEventListener("pointermove", (event) => active && preview(event));
  const finish = () => {
    if (!active) return;
    active = false;
    const ratio = scrubRatio;
    scrubRatio = null;
    if (ratio != null) {
      player.position = ratio * player.duration;
      receivedAt = performance.now();
      activeLine = -2;
      control("seek", player.position);
      frame();
    }
  };
  bar.addEventListener("pointerup", finish);
  bar.addEventListener("pointercancel", finish);
})();
$("pb-progress").addEventListener("keydown", (event) => {
  if (!player.duration) return;
  if (event.key === "ArrowRight") control("seek", Math.min(player.duration, position() + 5));
  if (event.key === "ArrowLeft") control("seek", Math.max(0, position() - 5));
});
function setVolume(value) {
  const next = Math.min(100, Math.max(0, Math.round(value)));
  for (const slider of volumeSliders()) {
    slider.value = String(next);
    slider.style.setProperty("--fill", `${next}%`);
  }
  control("volume", next);
}
for (const slider of volumeSliders()) {
  slider.addEventListener("input", () => setVolume(Number(slider.value)));
}
for (const target of [...volumeSliders(), ...document.querySelectorAll(".vol-icon, .now-volume")]) {
  target.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      event.stopPropagation();
      const current = Number($("pb-volume").value);
      const next = Math.min(100, Math.max(0, current + (event.deltaY < 0 ? 5 : -5)));
      if (next !== current) setVolume(next);
    },
    { passive: false },
  );
}
for (const id of ["pb-title", "now-title"]) {
  $(id).addEventListener("click", (event) => {
    if (!player.track) return;
    event.stopPropagation();
    openSong(player.track);
  });
}
for (const id of ["pb-artist", "now-artist"]) {
  $(id).addEventListener("click", (event) => {
    const artist = player.track && (player.track.artists || []).find((a) => a.id);
    if (!artist) return;
    event.stopPropagation();
    closeNow();
    navigate({ name: "page", id: artist.id, kind: "artist" });
  });
}

document.addEventListener("keydown", (event) => {
  const typing = event.target instanceof HTMLInputElement;
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    searchInput.focus();
    searchInput.select();
    return;
  }
  if (typing) return;
  if (event.code === "Space" && !(event.target instanceof HTMLElement && event.target.closest("button, [role=button]"))) {
    event.preventDefault();
    control("toggle");
  } else if (event.key === "F11") {
    event.preventDefault();
    setFullscreen(!fullscreen);
  } else if (event.key === "Escape" && fullscreen) {
    setFullscreen(false);
  } else if (event.key === "Escape" && !$("now").hidden) {
    closeNow();
  }
});
document.addEventListener("contextmenu", (event) => {
  if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
});

let playerLive = false;
let lyricsLive = false;
let queueLive = false;

listen("player-state", (event) => {
  playerLive = true;
  applyPlayer(event.payload);
});
listen("lyrics", (event) => {
  lyricsLive = true;
  applyLyrics(event.payload);
});
listen("queue", (event) => {
  queueLive = true;
  queue = event.payload;
  renderQueue();
});
listen("account", () => applyAccount(true));
listen("playback-error", (event) =>
  toast(event.payload === "skip" ? t("Трек недоступний – пропускаю") : t("Не вдалося відтворити – перевір мережу")),
);
listen("lastfm-expired", () => {
  renderLastfm("");
  toast(t("Сесія Last.fm більше не дійсна – підключи Last.fm знову"));
});
listen("history", loadRecent);
loadRecent();

invoke("get_snapshot")
  .then((snapshot) => {
    if (!queueLive) queue = snapshot.queue;
    if (!playerLive) applyPlayer(snapshot.player);
    if (!lyricsLive) applyLyrics(snapshot.lyrics);
  })
  .catch(() => {});

let update = null;
function renderUpdate() {
  const box = $("update");
  box.hidden = !update;
  if (!update) return;
  const install = h("button", { class: "primary", type: "button", text: t("Оновити зараз") });
  install.addEventListener("click", async () => {
    install.disabled = true;
    install.textContent = t("Завантажую оновлення…");
    try {
      await invoke("update_install");
    } catch (error) {
      toast(String(error));
      renderUpdate();
    }
  });
  box.replaceChildren(
    h("strong", { text: t("Вийшла Nota {version}", { version: update.version }) }),
    h("div", { text: t("Оновлення завантажиться, і Nota перезапуститься") }),
    h(
      "div",
      { class: "update-actions" },
      install,
      h("button", { class: "text-btn", type: "button", text: t("Що нового"), onclick: () => invoke("update_open").catch(() => {}) }),
      h("button", { class: "text-btn", type: "button", text: t("Пізніше"), onclick: () => ((update = null), renderUpdate()) }),
    ),
  );
}
function showUpdate(found) {
  if (!found) return;
  update = found;
  renderUpdate();
  toast(t("Вийшла Nota {version}", { version: found.version }));
}
invoke("update_get").then(showUpdate).catch(() => {});
listen("update", (event) => showUpdate(event.payload));

i18n.onChange(() => {
  const at = receivedAt;
  applyPlayer(player);
  renderUpdate();
  receivedAt = at;
  const account = loggedIn;
  loggedIn = null;
  applyAccount(account);
  renderQueue();
  loadRecent();
  statsFor = "";
  loadStats();
  translation.key = "";
  renderedLyrics = "";
  renderLyrics();
  paintOffset();
  $("now-fullscreen").title = fullscreen ? t("Вийти з повного екрана (F11)") : t("Текст на весь екран (F11)");
  if (privacyState) renderPrivacy(privacyState);
  renderLastfm($("lastfm-button").dataset.user || "");
  if (isOpen($("settings-dialog"))) loadSettings();
  refresh();
});

navigate({ name: "home" });
