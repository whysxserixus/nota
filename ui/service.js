"use strict";

// One enabled service: YouTube Music or Spotify. Page names are shared (home, search, library, page), and
// `render` (views.js) decides where to take them from: `VIEWS` or `SPOTIFY_VIEWS`. Each service has its own
// navigation.
let service = "youtube";
const onSpotify = () => service === "spotify";
const SERVICE_NAMES = { youtube: "YouTube Music", spotify: "Spotify" };
const savedNavigation = { youtube: null, spotify: null };

// To where the user last was in the enabled service, or to the home page.
function openSavedNavigation() {
  const back = savedNavigation[service];
  historyStack.splice(0, historyStack.length, ...(back ? back.stack : []));
  historyIndex = back ? back.index : -1;
  if (historyIndex >= 0) navigate(historyStack[historyIndex], { push: false });
  else navigate({ name: "home" });
}

// `start` – the first opening of the page: from there `openPage` handles the navigation.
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
  $("party-open").setAttribute("aria-pressed", "false");
  $("offline").hidden = true;
  if (privacyState) renderPrivacy(privacyState);
  loadRecent();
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

// The switch is in the side bar and in the settings.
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

// Spotify pages

const SP_CACHE_MS = 5 * 60 * 1000;
const HOURS = 6 * 3600 * 1000;
const spCache = new Map();
// The Spotify quota is small: the same thing is not asked for twice within a few minutes.
async function sp(command, args, keep = SP_CACHE_MS) {
  const key = pageKey(command, args);
  const hit = spCache.get(key);
  if (hit && Date.now() - hit.at < keep) {
    pageData.set(key, hit.data);
    return hit.data;
  }
  const data = await ask(command, args);
  if (spCache.size > 200) spCache.clear();
  spCache.set(key, { at: Date.now(), data });
  return data;
}
// The library changed: forget its pages, while the search, tops and collections (or with `all` only the
// search) are still good.
function spChanged(all = false) {
  const kept = all ? /^\["spotify_search"/ : /^\["(spotify_search|yt)"|"shelf":"(tracks|artists)"/;
  for (const key of [...spCache.keys()]) if (!kept.test(key)) spCache.delete(key);
}
// Tops change once a day, the other shelves with the user's actions.
const spShelf = (shelf) => sp("spotify_home", { shelf }, ["tracks", "artists"].includes(shelf) ? HOURS : SP_CACHE_MS);
const spSearch = (query, kind = null, offset = 0) => sp("spotify_search", { query, kind, offset }, HOURS);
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

// Without a sign-in (or permission for playback) the steps to connect are shown instead of the page. Signing
// in is not possible on the phone.
function spGate() {
  if (onPhone || (spotify.signedIn && spotify.full)) return null;
  return [
    spHead("Spotify"),
    h("div", { class: "im-card" }, spotifySetup(true)),
  ];
}

// A list loaded further by a button: `more(next)` returns { items, next }, `draw(items, from)` – the list
// starting at `from`.
function spList(first, more, draw) {
  const items = [...first.items];
  const box = h("div", { "data-grows": "" });
  let next = first.next;
  let list = null;
  let drawn = 0;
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
    // What is drawn stays in place: new items go to the end.
    const fresh = draw(items, drawn);
    drawn = items.length;
    if (list) list.append(...fresh.childNodes);
    else box.append((list = fresh));
    while (list.nextSibling) list.nextSibling.remove();
    if (next !== null) box.append(button);
  };
  paint();
  box.size = () => items.length;
  box.grow = (size) => grow(() => items.length >= size);
  box.rest = async () => {
    // "Play" and "Shuffle" need the whole list, but not an endless one: 10 pages are 500 tracks.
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
const spGrid = (items, from = 0) => h("div", { class: "grid" }, items.slice(from).map((item) => card(item, items)));
// All tracks of an album or playlist (up to 500), to play them straight from the card.
async function spTracks({ type, browseId, cover, title }) {
  // An artist page in Spotify is their albums, and popular tracks come from a separate
  // request.
  if (type === "artist") return (await sp("yt", { method: "artistTracks", args: [browseId, title] }, HOURS)).tracks;
  const items = [];
  let offset = 0;
  for (let pages = 0; offset !== null && pages < 10; pages++) {
    const page = await sp("spotify_page", { kind: type, id: browseId, offset });
    items.push(...(type === "album" ? albumTracks(page, { cover, title }, browseId) : page.items));
    offset = page.next;
  }
  return items;
}
// Further pages of an album come without the title and cover of the album itself.
const albumTracks = (page, header, id) => page.items.map((track) => ({ ...track, cover: track.cover || header.cover, album: track.album || { name: header.title, id } }));

async function saveToSpotify(playlist, title, ids) {
  const result = await invoke("spotify_playlist_add", { playlist, title, ids });
  spChanged();
  if (result.count < ids.length) throw t("Spotify записав лише {n} з {total} треків у «{title}»", { n: result.count, total: ids.length, title });
  return result;
}

function spLibraryButton(kind, id, saved) {
  const button = h("button", { class: "secondary", type: "button" });
  const paint = () => {
    button.replaceChildren(icon(saved ? "libraryDone" : "playlistAdd"), saved ? t("Прибрати з бібліотеки") : t("Додати в бібліотеку"));
    button.setAttribute("aria-pressed", String(saved));
  };
  button.addEventListener("click", async () => {
    if (needsSpotifyEdit()) return;
    button.disabled = true;
    try {
      await invoke("spotify_save", { kind, id, on: !saved });
      saved = !saved;
      spChanged();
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
const spCount = (item) => (item.count === null ? "" : `${item.count} ${plural(item.count, "трек", "треки", "треків")}`);

const SPOTIFY_TABS = () => LIBRARY_TABS().filter(([key]) => ["playlists", "songs", "albums", "artists", "history"].includes(key));

// Finding similar music takes several requests, so only on demand: the button turns into a
// list.
function spMore(label, title, load, draw) {
  const button = h("button", { class: "secondary sp-more", type: "button" }, icon("radio"), label);
  button.addEventListener("click", async () => {
    button.disabled = true;
    try {
      const items = await load();
      button.replaceWith(items.length ? section(title, draw(items)) : h("p", { class: "sp-note", text: t("Поки нічого не знайшлося") }));
      markCurrent();
    } catch (error) {
      toast(String(error));
      button.disabled = false;
    }
  });
  return button;
}

// An account without Premium: this is said on the home page too, not only when "play" is
// pressed.
const spSilent = () =>
  spotify.premium === false
    ? h(
        "div",
        { class: "im-card" },
        h("p", { class: "sp-note", text: t("Spotify дає звук іншим програмам лише з Premium. Треки звідси відкриваються у Spotify.") }),
        h(
          "div",
          { class: "hero-actions" },
          h("button", { class: "secondary", type: "button", onclick: importFromSpotify }, icon("playlistAdd"), t("Перенести плейлист у YouTube Music")),
          h("button", { class: "secondary", type: "button", onclick: () => chooseService("youtube") }, t("Перейти на YouTube Music")),
        ),
      )
    : null;
function importFromSpotify() {
  savedNavigation.youtube = { stack: [{ name: "home" }, { name: "import" }], index: 1 };
  return chooseService("youtube");
}

const SPOTIFY_VIEWS = {
  stats: VIEWS.stats,
  wrapped: VIEWS.wrapped,
  mood: VIEWS.mood,
  import: async (route) => spGate() || VIEWS.import(route),

  async home(route) {
    const gate = spGate();
    if (gate) return gate;
    const mood = route.mood || "";
    const groups = await cachedMoods().catch(() => []);
    const moods = [["", t("Для тебе")], ...(groups[0] ? groups[0].items.map((m) => [m.params, m.title]) : [])];
    const again = h("button", { class: "secondary home-refresh", title: t("Інші рекомендації"), onclick: () => (spChanged(true), render(route)) }, icon("refresh"), t("Оновити"));
    const head = [spHead(t("Головна"), again), moodChips(chips(moods, mood, (value) => navigate({ name: "home", mood: value }, { replace: true }))), spSilent()].filter(Boolean);
    if (mood) {
      const { sections } = await sp("yt", { method: "moods", args: [mood] }, HOURS);
      return [...head, ...(sections.length ? sections.map((s) => renderSection(s)) : [stateBox(t("Порожньо"), t("Spotify нічого не повернув."))])];
    }
    const shelves = [
      ["recent", t("Нещодавно слухали")],
      ["tracks", t("Твої топ-треки")],
      ["artists", t("Твої артисти")],
      ["playlists", t("Плейлисти")],
      ["albums", t("Збережені альбоми")],
    ];
    const pages = await Promise.all(shelves.map(([shelf]) => spShelf(shelf).catch((error) => ({ error: String(error), items: [] }))));
    if (pages.every((page) => page.error)) throw pages[0].error;
    const sections = pages.flatMap((page, i) => {
      if (page.error) return [section(shelves[i][1], h("p", { class: "sp-note", text: page.error }))];
      return page.items.length ? [section(shelves[i][1], h("div", { class: "shelf" }, page.items.map((item) => card(item, page.items))))] : [];
    });
    const [mixes, fans, radios] = await Promise.all([mixShelf(), fanReleases(), personalRadios()]);
    const because = radios.map(({ seed, tracks }) => section(t("Бо ти слухав «{title}»", { title: seed.title }), h("div", { class: "shelf" }, tracks.slice(0, 12).map((item) => card(item, tracks)))));
    sections.splice(1, 0, ...because);
    sections.unshift(...[await quickPicks([...pages[1].items, ...pages[0].items], radios), mixes, fans].filter(Boolean));
    if (!sections.length) sections.push(stateBox(t("Порожньо"), t("Послухай щось у Spotify або збережи плейлист – і воно з'явиться тут.")));
    return [...head, ...sections];
  },

  async search(route) {
    const gate = spGate();
    if (gate) return gate;
    const query = (route.query || "").trim();
    if (!query) return searchHome();
    const data = await spSearch(query);
    const part = (kind, key, title, draw) =>
      data[key].items.length ? section(title, spList(data[key], async (offset) => (await spSearch(query, kind, offset))[key], draw)) : null;
    const nodes = [
      part("track", "tracks", t("Треки"), (items, from) => trackList(items, { radio: true }, from)),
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
    const head = [spHead(t("Бібліотека"), importButton() || ""), chips(SPOTIFY_TABS(), tab, (value) => navigate({ name: "library", tab: value }, { replace: true }))];
    const load = (from) => sp("spotify_library", { kind: tab, from });
    const first = await load(0);
    if (!first.items.length && first.next === null) return [...head, stateBox(t("Тут порожньо"), t("Збережи щось у Spotify – і воно з'явиться тут."))];
    if (tab !== "songs" && tab !== "history") return [...head, spList(first, load, spGrid)];
    const list = spList(first, load, (items, from) => trackList(items, { numbered: tab === "songs" }, from));
    return [...head, h("div", { class: "hero-actions library-actions" }, spPlayButtons(list)), list];
  },

  async page(route) {
    const gate = spGate();
    if (gate) return gate;
    const { kind, id } = route;
    const load = (offset) => sp("spotify_page", { kind, id, offset });
    const first = await load(0);
    const header = first.header || { title: "", subtitle: "", cover: "", count: null };
    const whole = (page) => (kind === "album" ? { ...page, items: albumTracks(page, header, id) } : page);
    const tracks = kind !== "artist";
    const about = kind === "artist" ? await sp("yt", { method: "artistTracks", args: [id, header.title] }, HOURS).catch(() => null) : null;
    const saved = tracks && !first.own ? await invoke("spotify_saved", { kind, id }).catch(() => null) : null;
    const list = spList(whole(first), async (offset) => whole(await load(offset)), tracks ? (items, from) => trackList(items, { numbered: true }, from) : spGrid);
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
        h("div", { class: "hero-actions" }, tracks && first.items.length ? spPlayButtons(list) : null, about && about.tracks.length ? spPlayButtons({ rest: async () => about.tracks }) : null, saved === null ? null : spLibraryButton(kind, id, saved), spLink(kind, id)),
      ),
    );
    withMenu(hero, { item: { type: kind, browseId: id, title: header.title, cover: header.cover }, here: true });
    if (!first.items.length && !(about && about.tracks.length)) return [hero, stateBox(t("Тут порожньо"), kind === "playlist" ? t("Або Spotify не показує вміст цього плейлиста іншим застосункам.") : "")];
    if (tracks) return [hero, list];
    return [
      hero,
      about && about.tracks.length ? section(t("Популярне"), trackList(about.tracks)) : "",
      first.items.length ? section(t("Альбоми й сингли"), list) : "",
spMore(t("Показати схожих виконавців"), t("Схожі виконавці"), () => sp("yt", { method: "similarArtists", args: [header.title] }, HOURS), (artists) =>
        h("div", { class: "chips" }, artists.map((artist) => h("button", { class: "chip", type: "button", text: artist.name, onclick: () => navigate({ name: "page", kind: "artist", id: artist.id }) }))),
      ),
    ];
  },

  async song({ track }) {
    const gate = spGate();
    if (gate) return gate;
    const album = track.album && track.album.id ? track.album : null;
    const [stats, page] = await Promise.all([statsOf(track.videoId).catch(() => null), album ? sp("spotify_page", { kind: "album", id: album.id, offset: 0 }).catch(() => null) : null]);
    const others = page ? albumTracks(page, page.header || {}, album.id) : [];
    const hero = h(
      "div",
      { class: "hero song", "data-video": track.videoId },
      h("div", { class: "hero-art" }, image(track.cover, 720)),
      h(
        "div",
        { class: "hero-text" },
        spotifyLogo(),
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
          rateBox(track),
          spLink("track", track.videoId),
        ),
      ),
    );
    withMenu(hero, { item: track });
    const more = spMore(t("Показати схожі треки"), t("Схожі треки"), () => cachedRadio(track.videoId), (tracks) => trackList(tracks));
    return [hero, others.length > 1 ? section(t("З цього ж альбому"), trackList(others, { numbered: true })) : "", more];
  },

  async releases() {
    const gate = spGate();
    if (gate) return gate;
    const load = async (offset) => (await spSearch("tag:new", "album", offset)).albums;
    const [fans, first] = await Promise.all([fanReleases(), load(0)]);
    return [spHead(t("Нові релізи")), fans || "", section(t("Вийшло за останні два тижні"), spList(first, load, spGrid))];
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

// "Play" without Premium: the explanation with a choice is shown once, after that tracks open in
// Spotify at once.
const closePremium = () => hideAnimated($("premium-dialog"));
let premiumTrack = "";
listen("spotify-premium", ({ payload }) => {
  premiumTrack = payload.id;
  const inApp = payload.app && !onPhone;
  $("premium-open").textContent = inApp ? t("Відкрити «{title}» у Spotify", { title: payload.title }) : t("Відкрити «{title}» на open.spotify.com", { title: payload.title });
  $("premium-next").textContent = inApp
    ? t("Там натисни відтворення. Далі кожен трек, увімкнений тут, одразу відкриватиметься у Spotify.")
    : t("Застосунку Spotify на цьому пристрої нема, тож трек відкриється у браузері: увійди там і натисни відтворення. Далі кожен трек, увімкнений тут, відкриватиметься там само.");
  $("premium-import").hidden = onPhone;
  showAnimated($("premium-dialog"));
});
$("premium-open").addEventListener("click", () => {
  closePremium();
  openSpotify(`spotify:track:${premiumTrack}`);
});
$("premium-import").addEventListener("click", () => {
  closePremium();
  importFromSpotify();
});
$("premium-switch").addEventListener("click", () => {
  closePremium();
  chooseService("youtube");
});
$("premium-close").addEventListener("click", closePremium);
$("premium-dialog").addEventListener("click", (event) => event.target === event.currentTarget && closePremium());
