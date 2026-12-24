"use strict";

const RECENT_LIMIT = 10;
const QUICK_ROUTES = {
  songs: { name: "library", tab: "songs" },
  history: { name: "library", tab: "history" },
  releases: { name: "releases" },
  local: { name: "local" },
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

// The fill, the percentage alongside (.vol-value) and the slider tooltip; the DOM is touched only when
// the value or language changes.
function paintVolume(slider) {
  const value = slider.value;
  const label = t("Гучність: {value}\u00a0%", { value });
  if (slider.title === label) return;
  slider.title = label;
  slider.setAttribute("aria-valuetext", label);
  slider.style.setProperty("--fill", `${value}%`);
  const output = slider.nextElementSibling;
  if (output && output.classList.contains("vol-value")) output.textContent = t("{value}\u00a0%", { value });
}

function applyPlayer(next) {
  const trackChanged = ((next.track && next.track.videoId) || "") !== currentId() || !shownOnce;
  shownOnce = true;
  player = next;
  receivedAt = performance.now();
  if (next.ready && next.service !== "spotify") applyAccount(Boolean(next.loggedIn));
  if ($("offline").hidden !== !next.offline) $("offline").hidden = !next.offline;
  if ((next.index ?? null) !== queue.index) {
    queue.index = next.index ?? null;
    markQueue();
  }

  // player-state arrives every second: only changed values are written to the DOM.
  const text = (node, value) => node.textContent !== value && (node.textContent = value);
  const attr = (node, name, value) => node.getAttribute(name) !== value && node.setAttribute(name, value);
  const hide = (node, value) => node.hidden !== value && (node.hidden = value);
  const track = next.track;
  text($("pb-title"), track ? track.title : t("Нічого не грає"));
  text($("pb-artist"), next.status === "ad" ? t("Реклама YouTube") : track ? track.artist : t("Обери трек"));
  setIcon($("pb-play").firstElementChild, next.paused ? "play" : "pause");
  attr($("pb-shuffle"), "aria-pressed", String(Boolean(next.shuffle)));
  attr($("pb-repeat"), "aria-pressed", String(next.repeat !== "off"));
  setIcon($("pb-repeat").firstElementChild, next.repeat === "one" ? "repeatOne" : "repeat");
  const repeatTitle = { off: t("Повтор вимкнено"), all: t("Повтор черги"), one: t("Повтор треку") }[next.repeat] || t("Повтор");
  if ($("pb-repeat").title !== repeatTitle) $("pb-repeat").title = repeatTitle;

  for (const slider of volumeSliders()) {
    const volume = String(next.volume);
    if (document.activeElement !== slider && slider.value !== volume) slider.value = volume;
    paintVolume(slider);
  }
  const online = Boolean(track) && !isLocal(track) && next.status !== "ad";
  const spotify = next.service === "spotify";
  // For Spotify the button is there even without permission to make changes: it tells how
  // to give it.
  const showRate = online && (spotify || Boolean(next.loggedIn));
  for (const box of document.querySelectorAll(".pb-left [data-rate], .now-rate")) {
    hide(box, !showRate);
    for (const button of box.querySelectorAll("[data-rate-value]")) attr(button, "aria-pressed", String(button.dataset.rateValue === next.rating));
  }
  for (const id of ["pb-playlist", "now-playlist"]) hide($(id), !online);
  const radioOff = !online;
  if ($("side-radio").disabled !== radioOff) $("side-radio").disabled = radioOff;

  paintSpotifyMark(track);

  if (trackChanged) {
    const cover = track ? track.cover : "";
    for (const [img, px] of [[$("pb-cover"), 120], [$("now-cover"), 720]]) {
      if (cover) {
        img.src = sized(cover, px);
        img.hidden = false;
      } else {
        img.hidden = true;
        img.removeAttribute("src");
      }
    }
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
    if (cover) replay([$("pb-cover"), $("now-cover")], "cover-swap");
    replay(["pb-title", "pb-artist", "now-title", "now-artist"].map($), "text-swap");
    markCurrent();
    loadStats();
  }
  watchCover();
  syncMotion();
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

const removeFromQueue = (index, track) => invoke("queue_remove", { index, videoId: track.videoId }).catch(() => {});
// A queue row survives changes of the queue, so it learns its place from here rather than
// keeping it.
const queuePlaces = new WeakMap();
const queueKey = (track) => [i18n.lang, track.videoId, track.title, track.artist, track.cover].join("\n");
function queueRow(track) {
  const play = () => invoke("queue_play", { index: queuePlaces.get(node), videoId: track.videoId }).catch(() => {});
  const node = h(
    "div",
    {
      class: "q-item",
      role: "button",
      tabindex: "0",
      title: t("Перетягни, щоб змінити порядок"),
      onclick: () => !queueDragged && play(),
      onkeydown: (event) => event.key === "Enter" && play(),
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
          removeFromQueue(queuePlaces.get(node), track);
        },
      },
      icon("close"),
    ),
  );
  node.key = queueKey(track);
  return withMenu(node, () => ({ item: track, play, queueIndex: queuePlaces.get(node), playing: queuePlaces.get(node) === queue.index }));
}

let queueDragged = false;
function enableQueueDrag(list) {
  let drag = null;
  const clear = () => list.querySelectorAll(".drop-above, .drop-below").forEach((n) => n.classList.remove("drop-above", "drop-below"));
  list.addEventListener("pointerdown", (event) => {
    const item = event.target.closest(".q-item");
    if (!item || event.button !== 0 || event.target.closest(".q-remove")) return;
    drag = { item, from: queuePlaces.get(item), to: null, startY: event.clientY, pointer: event.pointerId, active: false };
  });
  list.addEventListener("pointermove", (event) => {
    if (!drag) return;
    if (!drag.active) {
      if (Math.abs(event.clientY - drag.startY) < 6) return;
      drag.active = true;
      list.setPointerCapture(drag.pointer);
      drag.item.classList.add("dragging");
      drag.item.parentElement.classList.add("lifted");
    }
    drag.item.style.transform = `translateY(${event.clientY - drag.startY}px)`;
    clear();
    drag.to = null;
    const under = (node) => {
      const rect = node.getBoundingClientRect();
      return event.clientY >= rect.top && event.clientY <= rect.bottom;
    };
    for (const part of [...list.children].filter(under)) {
      for (const node of part.children) {
        if (node === drag.item || !under(node)) continue;
        drag.to = queuePlaces.get(node);
        node.classList.add(drag.to < drag.from ? "drop-above" : "drop-below");
      }
    }
  });
  const finish = () => {
    if (!drag) return;
    const done = drag;
    drag = null;
    if (!done.active) return;
    done.item.style.transform = "";
    done.item.classList.remove("dragging");
    done.item.parentElement?.classList.remove("lifted");
    clear();
    queueDragged = true;
    setTimeout(() => (queueDragged = false), 0);
    if (done.to !== null && done.to !== done.from) invoke("queue_move", { from: done.from, to: done.to });
  };
  // A long touch on the phone opened the menu – this is no longer dragging.
  list.addEventListener("contextmenu", () => drag && !drag.active && (drag = null));
  list.addEventListener("pointerup", finish);
  list.addEventListener("pointercancel", finish);
}
enableQueueDrag($("queue-list"));
enableQueueDrag($("now-queue-list"));

async function saveQueue() {
  const ids = queue.tracks.filter((track) => !isLocal(track)).map((track) => track.videoId).filter(Boolean);
  if (!ids.length) return toast(t("Черга порожня"));
  if (needsSpotifyEdit()) return;
  const title = t("Черга Nota – {date}", { date: new Date().toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" }) });
  try {
    const result = onSpotify() ? await saveToSpotify("", title, ids) : await yt("playlistCreate", title, ids);
    toast(t("Збережено плейлист «{title}» ({count})", { title: result.title, count: `${result.count} ${plural(result.count, "трек", "треки", "треків")}` }));
  } catch (error) {
    toast(String((error && error.message) || error));
  }
}
$("queue-save").addEventListener("click", saveQueue);
$("now-queue-save").addEventListener("click", saveQueue);

for (const button of document.querySelectorAll(".queue-undo")) {
  button.addEventListener("click", () => invoke("queue_undo", { id: queue.undo }).catch((error) => toast(String(error))));
}

function renderQueue() {
  for (const button of document.querySelectorAll(".queue-undo")) button.hidden = (queue.undo ?? null) === null;
  const targets = [];
  if (!$("queue-panel").hidden) targets.push($("queue-list"));
  if (!$("now").hidden) targets.push($("now-queue-list"));
  for (const list of targets) {
    if (queue.tracks.length) fillQueue(list, queue.tracks);
    else list.replaceChildren(h("div", { class: "side-empty", text: t("Черга порожня. Увімкни трек або додай його кнопкою в списку.") }));
    showCurrent(list);
  }
}

// Rows of the same songs are moved, not created: their covers are already drawn.
function fillQueue(list, tracks) {
  const spare = new Map();
  for (const node of list.querySelectorAll(".q-item")) {
    if (!spare.has(node.key)) spare.set(node.key, []);
    spare.get(node.key).push(node);
  }
  const row = (index) => {
    const node = spare.get(queueKey(tracks[index]))?.shift() || queueRow(tracks[index]);
    queuePlaces.set(node, index);
    markQueued(node);
    return node;
  };
  list.replaceChildren(...rowParts(tracks.length, row, queue.index ?? 0));
}

function markQueued(node) {
  const index = queuePlaces.get(node);
  node.classList.toggle("current", index === queue.index);
  node.classList.toggle("played", queue.index !== null && index < queue.index);
}

function showCurrent(list) {
  const part = queue.index === null ? null : list.children[Math.floor(queue.index / ROWS_PART)];
  if (!part || !queue.tracks.length || list.closest("[hidden]")) return;
  part.fill?.();
  const current = part.children[queue.index % ROWS_PART];
  if (!current) return;
  // A chunk the browser may skip is itself the reference point for its rows.
  const top = current.offsetTop + (current.offsetParent === part ? part.offsetTop : 0);
  list.scrollTop = Math.max(0, top - list.clientHeight / 3);
}

// A change of the current track does not rebuild the list – it only moves the marks.
function markQueue() {
  for (const list of [$("queue-list"), $("now-queue-list")]) {
    for (const node of list.querySelectorAll(".q-item")) markQueued(node);
    showCurrent(list);
  }
}
