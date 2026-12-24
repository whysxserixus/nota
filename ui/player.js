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

// Заливка, відсоток поруч (.vol-value) і підказка повзунка; DOM чіпаємо лише при зміні значення чи мови.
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

  // player-state приходить щосекунди: пишемо в DOM лише змінені значення.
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
  // У Spotify кнопка є й без дозволу на зміни: вона й каже, як його дати.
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
function queueItems() {
  return queue.tracks.map((track, index) => {
    const play = () => invoke("queue_play", { index, videoId: track.videoId }).catch(() => {});
    const node = h(
      "div",
      {
        class: "q-item" + (index === queue.index ? " current" : "") + (queue.index !== null && index < queue.index ? " played" : ""),
        role: "button",
        tabindex: "0",
        "data-index": String(index),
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
            removeFromQueue(index, track);
          },
        },
        icon("close"),
      ),
    );
    return withMenu(node, { item: track, play, queueIndex: index, playing: index === queue.index });
  });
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
  // Довгий дотик на телефоні відкрив меню – це вже не перетягування.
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
