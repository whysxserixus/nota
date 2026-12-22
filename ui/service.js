"use strict";

// Один увімкнений сервіс: YouTube Music або Spotify. Назви сторінок спільні (home, search, library, page), а звідки
// їх брати, вирішує `render` (views.js): `VIEWS` чи `SPOTIFY_VIEWS`. Навігація в кожного сервісу своя.
let service = "youtube";
const onSpotify = () => service === "spotify";
const SERVICE_NAMES = { youtube: "YouTube Music", spotify: "Spotify" };
const savedNavigation = { youtube: null, spotify: null };

// Туди, де в увімкненому сервісі були востаннє, або на головну.
function openSavedNavigation() {
  const back = savedNavigation[service];
  historyStack.splice(0, historyStack.length, ...(back ? back.stack : []));
  historyIndex = back ? back.index : -1;
  if (historyIndex >= 0) navigate(historyStack[historyIndex], { push: false });
  else navigate({ name: "home" });
}

// `start` – перше відкриття сторінки: навігацію далі веде `openPage`.
function applyService(next, { start = false } = {}) {
  if (next === service && document.documentElement.dataset.service) return;
  if (!start) savedNavigation[service] = { stack: historyStack.slice(), index: historyIndex };
  const changed = next !== service;
  service = next;
  document.documentElement.dataset.service = next;
  paintServiceSwitch();
  searchInput.value = "";
  searchInput.placeholder = onSpotify() ? t("Треки, виконавці, альбоми у Spotify") : t("Треки, виконавці, альбоми");
  if (!changed || start) return;
  closeNow();
  hideSuggestions();
  for (const dialog of ["listen-dialog", "party-dialog", "playlist-dialog"]) hideAnimated($(dialog));
  loggedIn = null;
  $("account").replaceChildren();
  $("offline").hidden = true;
  openSavedNavigation();
  toast(t("Увімкнено {name}", { name: SERVICE_NAMES[next] }));
}

let switching = false;
async function chooseService(next) {
  if (switching || next === service) return;
  switching = true;
  paintServiceSwitch();
  try {
    await invoke("service_set", { service: next });
  } catch (error) {
    toast(String(error));
  } finally {
    switching = false;
    paintServiceSwitch();
  }
}

// Перемикач стоїть у бічній панелі та в налаштуваннях.
function paintServiceSwitch() {
  for (const box of document.querySelectorAll("[data-service-switch]")) {
    box.replaceChildren(
      ...Object.entries(SERVICE_NAMES).map(([key, name]) =>
        h("button", { class: "service-option", type: "button", role: "radio", "aria-checked": String(key === service), disabled: switching, onclick: () => chooseService(key) }, name),
      ),
    );
  }
}
if (!onPhone) $("spotify-account").append(spotifySetup(true));
listen("service", (event) => applyService(event.payload));
paintServiceSwitch();

// Сторінки Spotify

const SP_CACHE_MS = 5 * 60 * 1000;
const spCache = new Map();
// Квота Spotify невелика: те саме за кілька хвилин удруге не питаємо.
async function sp(command, args) {
  const key = pageKey(command, args);
  const hit = spCache.get(key);
  if (hit && Date.now() - hit.at < SP_CACHE_MS) {
    pageData.set(key, hit.data);
    return hit.data;
  }
  const data = await ask(command, args);
  if (spCache.size > 200) spCache.clear();
  spCache.set(key, { at: Date.now(), data });
  return data;
}
window.addEventListener("spotify", () => {
  const account = spotify.signedIn ? spotify.name + spotify.full : "";
  if (account === sp.account) return;
  const first = sp.account === undefined;
  sp.account = account;
  spCache.clear();
  if (!first && onSpotify()) refresh();
});

const spLink = (kind, id) => h("button", { class: "secondary", type: "button", onclick: () => openSpotify(`spotify:${kind}:${id}`) }, icon("forward"), t("Відкрити в Spotify"));
const spHead = (title, ...extra) => h("div", { class: "home-head" }, h("h1", { text: title }), spotifyLogo(), ...extra);

// Без входу (або без дозволу на відтворення) замість сторінки – кроки під'єднання. На телефоні ввійти не можна.
function spGate() {
  if (onPhone || (spotify.signedIn && spotify.full)) return null;
  return [
    spHead("Spotify"),
    h("div", { class: "im-card" }, spotifySetup(true)),
  ];
}

// Список, що довантажується кнопкою: `more(next)` повертає { items, next }.
function spList(first, more, draw) {
  const items = [...first.items];
  const box = h("div", { "data-grows": "" });
  let next = first.next;
  const grow = async (enough) => {
    while (next !== null && !enough()) {
      const page = await more(next);
      items.push(...page.items);
      next = page.next;
    }
    paint();
    markCurrent();
  };
  const paint = () => {
    const button = h("button", { class: "secondary im-more", type: "button", text: t("Показати ще") });
    button.addEventListener("click", async () => {
      button.disabled = true;
      const before = items.length;
      try {
        await grow(() => items.length > before);
      } catch (error) {
        toast(String(error));
        button.disabled = false;
      }
    });
    box.replaceChildren(draw(items), next === null ? "" : button);
  };
  paint();
  box.size = () => items.length;
  box.grow = (size) => grow(() => items.length >= size);
  box.rest = async () => {
    // Для «Слухати» й «Перемішати» потрібен увесь список, але не безмежний: 10 сторінок – це 500 треків.
    let pages = 0;
    await grow(() => pages++ >= 10);
    return items;
  };
  return box;
}

function spPlayButtons(list) {
  const play = (mix) => async (event) => {
    const button = event.currentTarget;
    button.disabled = true;
    try {
      const items = (await list.rest()).filter((track) => !track.unavailable);
      playTracks(mix ? shuffled(items) : items, 0);
    } catch (error) {
      toast(String(error));
    } finally {
      button.disabled = false;
    }
  };
  return [
    h("button", { class: "primary", onclick: play(false) }, icon("play"), t("Слухати")),
    h("button", { class: "secondary", onclick: play(true) }, icon("shuffle"), t("Перемішати")),
  ];
}
const spGrid = (items) => h("div", { class: "grid" }, items.map((item) => card(item, items)));
const spCount = (item) => (item.count === null ? "" : `${item.count} ${plural(item.count, "трек", "треки", "треків")}`);

const SPOTIFY_TABS = () => LIBRARY_TABS().filter(([key]) => ["playlists", "songs", "albums", "artists"].includes(key));

const SPOTIFY_VIEWS = {
  async home(route) {
    const gate = spGate();
    if (gate) return gate;
    const shelves = [
      ["recent", t("Нещодавно слухали")],
      ["tracks", t("Твої топ-треки")],
      ["artists", t("Твої артисти")],
      ["playlists", t("Плейлисти")],
      ["albums", t("Збережені альбоми")],
    ];
    const pages = await Promise.all(shelves.map(([shelf]) => sp("spotify_home", { shelf }).catch((error) => ({ error: String(error), items: [] }))));
    if (pages.every((page) => page.error)) throw pages[0].error;
    const sections = pages.flatMap((page, i) => {
      if (page.error) return [section(shelves[i][1], h("p", { class: "sp-note", text: page.error }))];
      return page.items.length ? [section(shelves[i][1], h("div", { class: "shelf" }, page.items.map((item) => card(item, page.items))))] : [];
    });
    const again = h("button", { class: "secondary home-refresh", onclick: () => (spCache.clear(), render(route)) }, icon("refresh"), t("Оновити"));
    if (!sections.length) sections.push(stateBox(t("Порожньо"), t("Послухай щось у Spotify або збережи плейлист – і воно з'явиться тут.")));
    return [spHead(t("Головна"), again), ...sections];
  },

  async search(route) {
    const gate = spGate();
    if (gate) return gate;
    const query = (route.query || "").trim();
    if (!query) return [spHead(t("Пошук")), stateBox("", t("Введи назву треку, виконавця чи альбому вгорі – або натисни Ctrl+K."))];
    const data = await sp("spotify_search", { query, kind: null, offset: 0 });
    const part = (kind, key, title, draw) =>
      data[key].items.length ? section(title, spList(data[key], async (offset) => (await sp("spotify_search", { query, kind, offset }))[key], draw)) : null;
    const nodes = [
      part("track", "tracks", t("Треки"), (items) => trackList(items)),
      part("artist", "artists", t("Виконавці"), spGrid),
      part("album", "albums", t("Альбоми"), spGrid),
      part("playlist", "playlists", t("Плейлисти"), spGrid),
    ].filter(Boolean);
    return [spHead(`«${query}»`), ...(nodes.length ? nodes : [stateBox(t("Нічого не знайшлося"), t("Спробуй інший запит."))])];
  },

  async library(route) {
    const gate = spGate();
    if (gate) return gate;
    const tab = SPOTIFY_TABS().some(([key]) => key === route.tab) ? route.tab : "playlists";
    const head = [spHead(t("Бібліотека")), chips(SPOTIFY_TABS(), tab, (value) => navigate({ name: "library", tab: value }, { replace: true }))];
    const load = (from) => sp("spotify_library", { kind: tab, from });
    const first = await load(0);
    if (!first.items.length && first.next === null) return [...head, stateBox(t("Тут порожньо"), t("Збережи щось у Spotify – і воно з'явиться тут."))];
    if (tab !== "songs") return [...head, spList(first, load, spGrid)];
    const list = spList(first, load, (items) => trackList(items));
    return [...head, h("div", { class: "hero-actions library-actions" }, spPlayButtons(list)), list];
  },

  async page(route) {
    const gate = spGate();
    if (gate) return gate;
    const { kind, id } = route;
    const load = (offset) => sp("spotify_page", { kind, id, offset });
    const first = await load(0);
    const header = first.header || { title: "", subtitle: "", cover: "", count: null };
    // Дальші сторінки альбому приходять без назви й обкладинки самого альбому.
    const whole = (page) => (kind === "album" ? { ...page, items: page.items.map((track) => ({ ...track, cover: track.cover || header.cover, album: track.album || { name: header.title, id } })) } : page);
    const tracks = kind !== "artist";
    const list = spList(whole(first), async (offset) => whole(await load(offset)), tracks ? (items) => trackList(items, { numbered: kind === "album" }) : spGrid);
    const kicker = { album: t("Альбом"), playlist: t("Плейлист"), artist: t("Виконавець") }[kind] || "";
    const hero = h(
      "div",
      { class: `hero ${kind}` },
      h("div", { class: "hero-art" }, image(header.cover, 480)),
      h(
        "div",
        { class: "hero-text" },
        spotifyLogo(),
        h("div", { class: "hero-kicker", text: kicker }),
        h("div", { class: "hero-title", text: header.title }),
        h("div", { class: "hero-sub", text: [header.subtitle, tracks ? spCount(header) : ""].filter(Boolean).join(" · ") }),
        h("div", { class: "hero-actions" }, tracks && first.items.length ? spPlayButtons(list) : null, spLink(kind, id)),
      ),
    );
    if (!first.items.length) return [hero, stateBox(t("Тут порожньо"), kind === "playlist" ? t("Або Spotify не показує вміст цього плейлиста іншим застосункам.") : "")];
    return [hero, tracks ? list : section(t("Альбоми й сингли"), list)];
  },
};

function paintSpotifyMark(track) {
  for (const id of ["pb-spotify", "now-spotify"]) {
    const node = $(id);
    const hidden = !(onSpotify() && track);
    if (node.hidden !== hidden) node.hidden = hidden;
  }
}
for (const id of ["pb-spotify", "now-spotify"]) {
  $(id).addEventListener("click", (event) => {
    event.stopPropagation();
    if (player.track) openSpotify(`spotify:track:${player.track.videoId}`);
  });
}
listen("spotify-error", (event) => toast(event.payload));
