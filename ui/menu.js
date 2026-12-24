"use strict";

// Context menu (also the Menu key and Shift+F10) for songs, albums, playlists and artists. A node that
// shows one of these only tells through `withMenu` what it is; the items are put together here.
const menuTargets = new WeakMap();
/**
 * `target` – `{ item, play, queueIndex, playing, here }` or a function returning it (null – no menu).
 * Without `play`, "Play now" starts the song itself: where a click starts it together with a mix, the mix
 * has "Song radio".
 */
const withMenu = (node, target) => (menuTargets.set(node, target), node);

// A rating costs a request, so the same song is not asked about again within a few minutes.
const RATING_MS = 5 * 60 * 1000;
const ratings = new Map();
const knownRating = (id) => {
  if (id === currentId() && player.rating) return player.rating;
  const hit = ratings.get(id);
  return hit && Date.now() - hit.at < RATING_MS ? hit.status : "";
};
const keepRating = (id, status) => ratings.set(id, { at: Date.now(), status });

function shareLink(item) {
  const id = item.type === "track" ? item.videoId : item.browseId;
  if (onSpotify()) return `https://open.spotify.com/${item.type}/${id}`;
  const path = { track: `watch?v=${id}`, album: `browse/${id}`, playlist: `playlist?list=${id.replace(/^VL/, "")}`, artist: `channel/${id.replace(/^MPLA/, "")}` }[item.type];
  return `https://music.youtube.com/${path}`;
}
// On the remote the page is opened without HTTPS, and the browser does not give it the
// clipboard.
const copyLinkItem = (item) => navigator.clipboard && { icon: "link", text: t("Копіювати посилання"), run: () => copyText(shareLink(item), t("Посилання скопійовано")) };

function artistItem(track) {
  const artists = (track.artists || []).filter((artist) => artist.id);
  const open = (artist) => () => navigate({ name: "page", id: artist.id, kind: "artist" });
  const base = { icon: "artist", text: t("До виконавця") };
  if (artists.length > 1) return { ...base, items: artists.map((artist) => ({ text: artist.name, run: open(artist) })) };
  if (artists.length) return { ...base, run: open(artists[0]) };
  return track.artist ? { ...base, run: () => openTrackArtist(track) } : null;
}

function rateItem(track, value) {
  const id = track.videoId;
  return {
    icon: value === "LIKE" ? "thumbUp" : "thumbDown",
    text: value === "LIKE" ? t("Подобається") : t("Не подобається"),
    value,
    checked: knownRating(id) === value,
    run: async () => keepRating(id, await rateTrack(id, knownRating(id), value)),
  };
}

function trackItems({ item: track, play = () => playTracks([track], 0), queueIndex = null, playing = false }) {
  const local = isLocal(track);
  const playable = !track.unavailable;
  const rated = !local && (onSpotify() || loggedIn);
  return [
    [
      playable && !playing && { icon: "play", text: t("Грати зараз"), run: play },
      playable && { icon: "addNext", text: t("Грати наступною"), run: () => addToQueue([track], true) },
      playable && { icon: "queue", text: t("Додати в чергу"), run: () => addToQueue([track], false) },
      playable && !local && { icon: "radio", text: t("Радіо від пісні"), run: () => playRadio(track) },
    ],
    [rated && rateItem(track, "LIKE"), rated && rateItem(track, "DISLIKE"), !local && { icon: "playlistAdd", text: t("Додати в плейлист"), run: () => openPlaylists(track) }],
    [
      !local && track.album && track.album.id && { icon: "album", text: t("До альбому"), run: () => navigate({ name: "page", id: track.album.id, kind: "album" }) },
      !local && artistItem(track),
      !local && copyLinkItem(track),
      onSpotify() && !local && { icon: "forward", text: t("Відкрити в Spotify"), run: () => openSpotify(`spotify:track:${track.videoId}`) },
      local && !onPhone && { icon: "folder", text: t("Показати в теці"), run: () => invoke("local_reveal", { id: track.videoId }).catch((error) => toast(String(error))) },
    ],
    [queueIndex !== null && { icon: "close", text: t("Прибрати з черги"), run: () => removeFromQueue(queueIndex, track) }],
  ];
}

function collectionItems({ item, here = false }) {
  const queueAll = async () => {
    try {
      const tracks = await collectionTracks(item);
      if (tracks.length) addToQueue(tracks, false);
      else toast(t("Тут немає треків, які можна ввімкнути"));
    } catch (error) {
      toast(String(error));
    }
  };
  return [
    [
      { icon: "play", text: t("Слухати"), run: () => playCollection(item) },
      { icon: "shuffle", text: t("Перемішати"), run: () => playCollection(item, true) },
      { icon: "queue", text: t("Додати в чергу"), run: queueAll },
    ],
    [!here && { icon: item.type, text: t("Відкрити"), run: () => navigate({ name: "page", id: item.browseId, kind: item.type }) }, copyLinkItem(item)],
  ];
}

let openMenu = null;
function closeMenu({ refocus = true } = {}) {
  if (!openMenu) return;
  const { scrim, back } = openMenu;
  openMenu = null;
  scrim.remove();
  if (refocus && back && back.isConnected) back.focus({ preventScroll: true });
}

const MENU_EDGE = 8;
/** Puts the menu at a point; where it does not fit, opens it to the other side of the point. */
function placeMenu(menu, x, y, flipX = x, flipY = y) {
  const { offsetWidth: w, offsetHeight: h } = menu;
  const fit = (at, flip, size, room) => Math.max(MENU_EDGE, Math.min(at + size > room - MENU_EDGE ? flip - size : at, room - MENU_EDGE - size));
  menu.style.left = `${fit(x, flipX, w, window.innerWidth)}px`;
  menu.style.top = `${fit(y, flipY, h, window.innerHeight)}px`;
}

function buildMenu(groups, label) {
  const menu = h("div", { class: "menu", role: "menu", tabindex: "-1", "aria-label": label });
  for (const group of groups.map((items) => items.filter(Boolean)).filter((items) => items.length)) {
    if (menu.childElementCount) menu.append(h("div", { class: "menu-line", role: "separator" }));
    for (const entry of group) menu.append(menuItem(entry));
  }
  menu.addEventListener("keydown", menuKey);
  return menu;
}

function menuItem(entry) {
  const toggle = "checked" in entry;
  const node = h(
    "button",
    {
      class: "menu-item",
      type: "button",
      role: toggle ? "menuitemcheckbox" : "menuitem",
      tabindex: "-1",
      "aria-checked": toggle ? String(entry.checked) : null,
      "aria-haspopup": entry.items ? "menu" : null,
      "aria-expanded": entry.items ? "false" : null,
      "data-rate-value": entry.value || null,
      onclick: () => {
        if (entry.items) return openSubmenu(node, entry, true);
        closeMenu();
        entry.run();
      },
      onpointermove: (event) => {
        if (event.pointerType !== "mouse" || document.activeElement === node) return;
        node.focus({ preventScroll: true });
        if (entry.items) openSubmenu(node, entry, false);
        else if (!node.closest(".submenu")) closeSubmenu();
      },
    },
    entry.icon ? icon(entry.icon) : null,
    h("span", { class: "menu-text", text: entry.text }),
    entry.items ? icon("chevron") : null,
  );
  node.entry = entry;
  return node;
}

function openSubmenu(owner, entry, focusFirst) {
  if (openMenu.sub?.owner !== owner) {
    closeSubmenu();
    const menu = buildMenu([entry.items], entry.text);
    menu.classList.add("submenu");
    openMenu.scrim.append(menu);
    owner.setAttribute("aria-expanded", "true");
    openMenu.sub = { owner, menu };
    const box = owner.getBoundingClientRect();
    placeMenu(menu, box.right, box.top - 8, box.left, box.bottom + 8);
  }
  if (focusFirst) openMenu.sub.menu.querySelector(".menu-item").focus();
}
function closeSubmenu(refocus = false) {
  const sub = openMenu && openMenu.sub;
  if (!sub) return;
  openMenu.sub = null;
  sub.owner.setAttribute("aria-expanded", "false");
  if (refocus) sub.owner.focus();
  sub.menu.remove();
}

function menuKey(event) {
  const menu = event.currentTarget;
  const items = [...menu.querySelectorAll(".menu-item")];
  const at = items.indexOf(document.activeElement);
  const inSub = menu.classList.contains("submenu");
  const entry = at < 0 ? null : items[at].entry;
  const go = { ArrowDown: at + 1, ArrowUp: at < 0 ? -1 : at - 1, Home: 0, End: -1 }[event.key];
  if (go !== undefined) items[(go + items.length) % items.length].focus();
  else if (event.key === "ArrowRight" && entry && entry.items) openSubmenu(items[at], entry, true);
  else if (inSub && (event.key === "ArrowLeft" || event.key === "Escape")) closeSubmenu(true);
  else if (event.key === "Escape" || event.key === "Tab") closeMenu();
  else if (event.key === "Enter" || event.key === " ") {
    // The browser presses the button itself; the space bar and Enter must not reach the player's
    // hotkeys.
    event.stopPropagation();
    return;
  } else if (!["ArrowLeft", "ArrowRight", "ContextMenu", "F10"].includes(event.key)) return;
  event.preventDefault();
  event.stopPropagation();
}

function menuTarget(node) {
  for (let el = node instanceof Element ? node : null; el; el = el.parentElement) {
    if (!menuTargets.has(el)) continue;
    const found = menuTargets.get(el);
    const target = typeof found === "function" ? found() : found;
    return target ? { ...target, node: el } : null;
  }
  return null;
}

function showMenu(target, x, y, byKey) {
  closeMenu();
  const { item } = target;
  const isTrack = item.type === undefined || item.type === "track";
  const menu = buildMenu(isTrack ? trackItems({ ...target, item: { ...item, type: "track" } }) : collectionItems(target), item.title);
  if (!menu.childElementCount) return;
  const scrim = h("div", { class: "menu-scrim" }, menu);
  const outside = (event) => !event.target.closest(".menu");
  // A left click outside the menu only closes it; a right click is let through, so that it opens the
  // menu underneath.
  scrim.addEventListener("click", (event) => outside(event) && closeMenu());
  scrim.addEventListener("pointerdown", (event) => outside(event) && event.button === 2 && closeMenu({ refocus: false }));
  // Scrolling by a person only: the lyrics scroll by themselves, and the menu does not
  // disappear because of that.
  for (const type of ["wheel", "touchmove"]) scrim.addEventListener(type, (event) => outside(event) && closeMenu(), { passive: true });
  scrim.addEventListener("focusout", (event) => event.relatedTarget && !scrim.contains(event.relatedTarget) && closeMenu({ refocus: false }));
  const focused = document.activeElement;
  const back = focused && focused !== document.body ? focused : target.node.tabIndex >= 0 ? target.node : null;
  document.body.append(scrim);
  openMenu = { scrim, back, sub: null };
  placeMenu(menu, x, y);
  (byKey ? menu.querySelector(".menu-item") : menu).focus({ preventScroll: true });

  const id = item.videoId;
  if (!menu.querySelector("[data-rate-value]") || knownRating(id)) return;
  yt("rating", id)
    .then(({ status }) => {
      keepRating(id, status);
      for (const node of menu.querySelectorAll("[data-rate-value]")) node.setAttribute("aria-checked", String(node.dataset.rateValue === status));
    })
    .catch(() => {});
}

document.addEventListener("contextmenu", (event) => {
  // The Menu key sends this event to our menu already.
  if (event.target instanceof Element && event.target.closest(".menu-scrim")) return event.preventDefault();
  if (event.target instanceof HTMLInputElement) return;
  event.preventDefault();
  const target = menuTarget(event.target);
  if (target) showMenu(target, event.clientX, event.clientY, false);
});
document.addEventListener("keydown", (event) => {
  if (event.key !== "ContextMenu" && !(event.key === "F10" && event.shiftKey)) return;
  if (event.target instanceof HTMLInputElement) return;
  const target = menuTarget(event.target);
  if (!target) return;
  event.preventDefault();
  const box = event.target.getBoundingClientRect();
  showMenu(target, box.left + 24, Math.max(MENU_EDGE, box.top) + Math.min(box.height, 40), true);
});
window.addEventListener("resize", () => closeMenu());
window.addEventListener("blur", () => closeMenu());

// The song that is playing: the bottom bar and "Now playing".
const playingTarget = () => player.track && { item: player.track, playing: true };
withMenu(document.querySelector(".pb-left"), playingTarget);
withMenu(document.querySelector(".now-left"), playingTarget);
