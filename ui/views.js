"use strict";

const view = $("view");
const historyStack = [];
let historyIndex = -1;
let renderToken = 0;

// Radio cache by videoId for the session: mixes and shelves of the home page do not bother the engine again
// for the same seed.
const radioCache = new Map();
function cachedRadio(videoId) {
  if (!radioCache.has(videoId)) {
    radioCache.set(
      videoId,
      yt("radio", videoId)
        .then((data) => data.tracks || [])
        .catch((error) => {
          radioCache.delete(videoId);
          throw error;
        }),
    );
  } else {
    radioCache.get(videoId).then((tracks) => pageData.set(pageKey("yt", { method: "radio", args: [videoId] }), { tracks }), () => {});
  }
  return radioCache.get(videoId);
}

// A random order that can be repeated: with the same `pageSeed` a restored page is put together the same
// way.
let pageSeed = 0;
function arranged(items) {
  const weight = (item, i) => {
    let hash = pageSeed;
    for (const char of item.videoId || item.browseId || item.title || String(i)) hash = Math.imul(hash ^ char.codePointAt(0), 16777619);
    hash = Math.imul(hash ^ (hash >>> 16), 0x85ebca6b);
    hash = Math.imul(hash ^ (hash >>> 13), 0xc2b2ae35);
    return (hash ^ (hash >>> 16)) >>> 0;
  };
  return items.map((item, i) => [weight(item, i), item]).sort((a, b) => a[0] - b[0]).map((pair) => pair[1]);
}

function navigate(route, { push = true, replace = false, saved } = {}) {
  closeMenu({ refocus: false });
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
  return render(route, saved);
}

// Page appearance: only what is on screen moves – blocks one after another, and in them the first cards
// or rows.
function enterPage() {
  if (reducedMotion.matches) return;
  const root = getComputedStyle(document.documentElement);
  const timing = { duration: parseFloat(root.getPropertyValue("--t")), easing: root.getPropertyValue("--spring").trim(), fill: "backwards" };
  const edge = view.getBoundingClientRect();
  const seen = (node) => {
    const box = node.getBoundingClientRect();
    return box.top < edge.bottom && box.left < edge.right;
  };
  const steps = [];
  for (const [i, block] of [...view.children].entries()) {
    if (!seen(block)) break;
    steps.push([block, Math.min(i, 3) * 60]);
    for (const list of block.querySelectorAll(".shelf, .grid, .rows:first-child")) {
      for (const [k, item] of [...list.children].slice(0, 8).entries()) if (seen(item)) steps.push([item, k * 30]);
    }
  }
  for (const [node, delay] of steps) node.animate([{ opacity: 0, transform: "translateY(16px)", offset: 0 }], { ...timing, delay });
}

/** `saved` – the place from `rest.js`. Returns true if the page was shown (and not superseded by
    the next one). */
async function render(route, saved) {
  const token = ++renderToken;
  pageData.clear();
  savedData = saved ? new Map(saved.data) : null;
  pageSeed = saved ? saved.seed : (Math.random() * 2 ** 32) | 0;
  view.scrollTop = 0;
  view.replaceChildren(loadingBox());
  try {
    const nodes = await (onSpotify() ? SPOTIFY_VIEWS : VIEWS)[route.name](route);
    if (token !== renderToken) return;
    // A narrow window and the phone have no side bar: the service switch is at the top of the
    // home page.
    if (route.name === "home") nodes.unshift(h("div", { class: "service-switch home-switch", role: "radiogroup", "aria-label": t("Сервіс"), "data-service-switch": "" }));
    view.replaceChildren(...nodes);
    if (route.name === "home") paintServiceSwitch();
    markCurrent();
    enterPage();
    return true;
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

// In Spotify each radio costs several requests, and the quota is small.
const personalSeeds = () => (onSpotify() ? 1 : 3);
async function personalRadios() {
  let recent;
  try {
    recent = await ask("recent_tracks", { limit: 50 });
  } catch (_) {
    return [];
  }
  const seeds = arranged(recent.filter((track) => !isLocal(track))).slice(0, personalSeeds());
  const radios = await Promise.all(
    seeds.map(async (seed) => {
      try {
        const tracks = await cachedRadio(seed.videoId);
        const items = arranged(tracks.filter((t) => t.videoId !== seed.videoId && !t.unavailable));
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
  const tracks = arranged(await withoutRecent(pool)).slice(0, PICKS_PAGE * PICKS_PAGES);
  if (tracks.length < 6) return null;
  const pages = [];
  for (let i = 0; i < tracks.length; i += PICKS_PAGE) {
    pages.push(
      h(
        "div",
        { class: "picks-page" },
        tracks.slice(i, i + PICKS_PAGE).map((track) =>
          withMenu(h(
            "button",
            { class: `pick${track.videoId === currentId() ? " current" : ""}`, type: "button", title: `${track.title} – ${track.artist}`, onclick: () => playRadio(track) },
            h("span", { class: "pick-art" }, image(track.cover, 120)),
            h("span", { class: "pick-text" }, h("span", { class: "pick-title", text: track.title }), h("span", { class: "pick-artist", text: track.artist })),
          ), { item: track }),
        ),
      ),
    );
  }
  const shuffle = h("button", { class: "secondary", title: t("Усі треки звідси вперемішку"), onclick: () => playTracks(shuffled(tracks), 0) }, icon("shuffle"), t("Перемішати"));
  return section(t("Швидкий вибір"), h("div", { class: "picks" }, pages), shuffle);
}

async function fanReleases() {
  const KEY = onSpotify() ? "fanReleasesSpotify" : "fanReleases";
  let items;
  try {
    const cached = JSON.parse(localStorage.getItem(KEY) || "null");
    if (cached && Date.now() - cached.at < 6 * 3600 * 1000) items = cached.items;
  } catch (_) {}
  if (!items) {
    try {
      const stats = await ask("listening_stats", { days: 30, offsetMinutes: new Date().getTimezoneOffset() });
      let ids = stats.topArtists.map((a) => a.id).filter(Boolean).slice(0, 8);
      if (onSpotify() && ids.length < 4) ids = [...new Set([...ids, ...(await spShelf("artists")).items.map((a) => a.browseId)])].slice(0, 8);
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
    seeds = await ask("mix_seeds");
  } catch (_) {
    return null;
  }
  // The history in Nota is still short – Spotify itself knows what was played this month
  // and earlier.
  if (onSpotify() && seeds.favorites.length < 5) seeds = await sp("yt", { method: "mixSeeds", args: [] }, HOURS).catch(() => seeds);
  const few = onSpotify();
  const favorites = seeds.favorites;
  if (favorites.length < 5) return null;
  const known = new Set(seeds.known);
  const radioOf = async (pool, count) => {
    const lists = await Promise.all(
      shuffled(pool)
        .slice(0, count)
        .map((seed) => cachedRadio(seed.videoId).catch(() => [])),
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
      build: async () => unique(shuffled([...shuffled(favorites).slice(0, 15), ...(await radioOf(favorites, few ? 1 : 2)).slice(0, 40)])).slice(0, 40),
    },
    {
      title: t("Відкриття"),
      sub: t("Нове, схоже на те, що ти слухаєш"),
      covers: favorites.slice(4, 8),
      build: async () => shuffled(unique((await radioOf(favorites, few ? 2 : 4)).filter((t) => !known.has(t.videoId)))).slice(0, 40),
    },
  ];
  if (seeds.forgotten.length >= 5) {
    mixes.push({ title: t("Давно не слухав"), sub: t("Колись крутив часто, а тепер забув"), covers: seeds.forgotten.slice(0, 4), build: async () => shuffled(seeds.forgotten) });
  }
  // Mixes are put together in the background right after the home page is rendered – clicking a card becomes
  // instant (the radio cache does not repeat engine calls). The Spotify quota is small, so there a mix is put
  // together only when opened.
  if (!few) setTimeout(() => {
    for (const mix of mixes) {
      if (!mix.pending) mix.pending = mix.build().catch(() => []);
    }
  }, 0);
  return section(t("Твої мікси"), h("div", { class: "shelf" }, mixes.map(mixCard)));
}
function mixCard(mix) {
  let busy = false;
  const open = async () => {
    if (busy) return;
    busy = true;
    toast(t("Збираю «{title}»…", { title: mix.title }));
    try {
      const tracks = await (mix.pending || mix.build());
      mix.pending = null;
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
    siteSections = siteSections.map((s) => (s.items.every((i) => i.type !== "track") ? { ...s, items: arranged(s.items) } : s));
    siteSections = [...siteSections.slice(0, 2), ...arranged(siteSections.slice(2))];
    const sections = siteSections.map((s) => renderSection(s, { radio: true }));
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
    if (!query) return searchHome();
    const data = await yt("search", query);
    const nodes = [h("h1", { text: `«${query}»` })];
    if (data.tracks.length) nodes.push(section(t("Треки"), trackList(data.tracks.slice(0, 30), { radio: true })));
    if (data.artists.length) nodes.push(section(t("Виконавці"), h("div", { class: "shelf" }, data.artists.map((item) => card(item, data.artists)))));
    if (data.albums.length) nodes.push(section(t("Альбоми"), h("div", { class: "shelf" }, data.albums.map((item) => card(item, data.albums)))));
    if (data.playlists.length) nodes.push(section(t("Плейлисти"), h("div", { class: "shelf" }, data.playlists.map((item) => card(item, data.playlists)))));
    if (nodes.length === 1) nodes.push(stateBox(t("Нічого не знайшлося"), t("Спробуй інший запит.")));
    return nodes;
  },

  async library(route) {
    if (!loggedIn) return [loginPrompt(t("Тут будуть твої плейлисти, улюблені пісні, альбоми, виконавці й історія з YouTube Music."))];
    const tab = route.tab || "playlists";
    const head = [h("div", { class: "home-head" }, h("h1", { text: t("Бібліотека") }), importButton()), chips(LIBRARY_TABS(), tab, (value) => navigate({ name: "library", tab: value }, { replace: true }))];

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
        trackList(tracks, { numbered: true }),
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
    const data = await ask("listening_stats", { days, offsetMinutes: new Date().getTimezoneOffset() });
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
    const data = await ask("wrapped", { from, to, offsetMinutes: new Date().getTimezoneOffset() });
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
    withMenu(hero, { item: track });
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
        withMenu(h(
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
        ), { item: { ...item, title: header.title }, here: true }),
      );
    }
    if (!data.sections.length) nodes.push(stateBox(t("Тут порожньо"), loggedIn ? "" : t("Можливо, цей список видно лише після входу в акаунт.")));
    data.sections.forEach((s, index) => {
      nodes.push(renderSection(s, { numbered: (route.kind === "album" || isPlaylist) && index === 0 }));
    });
    return nodes;
  },
};
