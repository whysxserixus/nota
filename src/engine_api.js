const notaApi = (() => {
  "use strict";

  const cfg = (name) => {
    try {
      return window.ytcfg && window.ytcfg.get ? window.ytcfg.get(name) : undefined;
    } catch (_) {
      return undefined;
    }
  };

  const LANGS = ["uk", "en", "ru"];
  let lang = "";
  try {
    lang = LANGS.includes(localStorage.getItem("nota.lang")) ? localStorage.getItem("nota.lang") : "";
  } catch (_) {}
  const setLang = (code) => {
    if (!LANGS.includes(code)) return;
    lang = code;
    try {
      localStorage.setItem("nota.lang", code);
    } catch (_) {}
  };
  const MESSAGES = {
    "YouTube Music ще не завантажився": ["YouTube Music has not loaded yet", "YouTube Music ещё не загрузился"],
    "YouTube Music відповів {status}": ["YouTube Music replied {status}", "YouTube Music ответил {status}"],
    "невідомий запит": ["unknown request", "неизвестный запрос"],
    "невідомий розділ бібліотеки": ["unknown library section", "неизвестный раздел библиотеки"],
    "невідома оцінка": ["unknown rating", "неизвестная оценка"],
    "Щоб оцінювати треки, увійди в Google": ["Sign in with Google to rate songs", "Чтобы оценивать треки, войди в Google"],
    "Щоб додавати в плейлисти, увійди в Google": ["Sign in with Google to add to playlists", "Чтобы добавлять в плейлисты, войди в Google"],
    "Немає треку": ["No track", "Нет трека"],
    "Вкажи назву плейлиста": ["Enter a playlist name", "Укажи название плейлиста"],
    "YouTube Music не створив плейлист": ["YouTube Music did not create the playlist", "YouTube Music не создал плейлист"],
    "YouTube Music не додав трек у плейлист": ["YouTube Music did not add the track to the playlist", "YouTube Music не добавил трек в плейлист"],
    "Щоб створювати плейлисти, увійди в Google": ["Sign in with Google to create playlists", "Чтобы создавать плейлисты, войди в Google"],
    "Черга порожня": ["The queue is empty", "Очередь пуста"],
    "Щоб зберігати в бібліотеку, увійди в Google": ["Sign in with Google to save to your library", "Чтобы сохранять в библиотеку, войди в Google"],
    "Не вдалося знайти, як зберегти цей альбом": ["Could not find a way to save this album", "Не удалось найти, как сохранить этот альбом"],
    "Не вдалося знайти, як зберегти цей плейлист": ["Could not find a way to save this playlist", "Не удалось найти, как сохранить этот плейлист"],
  };
  const say = (text, params = {}) => {
    const row = MESSAGES[text];
    const index = LANGS.indexOf(lang) - 1;
    const out = row && index >= 0 ? row[index] : text;
    return out.replace(/\{(\w+)\}/g, (all, name) => (name in params ? String(params[name]) : all));
  };
  const pageContext = () => {
    const context = cfg("INNERTUBE_CONTEXT");
    if (!lang || !context || !context.client) return context;
    return { ...context, client: { ...context.client, hl: lang } };
  };
  const pageClient = () => (cfg("INNERTUBE_CONTEXT") || {}).client || {};
  const hl = () => lang || pageClient().hl || "en";
  const gl = () => pageClient().gl || "US";

  const cookie = (name) => {
    const hit = document.cookie.split("; ").find((row) => row.startsWith(name + "="));
    return hit ? hit.slice(name.length + 1) : "";
  };

  const sha1 = async (text) => {
    const bytes = await crypto.subtle.digest("SHA-1", new TextEncoder().encode(text));
    return Array.from(new Uint8Array(bytes), (b) => b.toString(16).padStart(2, "0")).join("");
  };

  const authHeader = async () => {
    const sid = cookie("SAPISID") || cookie("__Secure-3PAPISID");
    if (!sid) return null;
    const stamp = Math.floor(Date.now() / 1000);
    return `SAPISIDHASH ${stamp}_${await sha1(`${stamp} ${sid} ${location.origin}`)}`;
  };

  const waitForConfig = async () => {
    for (let i = 0; i < 60; i += 1) {
      if (cfg("INNERTUBE_API_KEY") && cfg("INNERTUBE_CONTEXT")) return;
      await new Promise((done) => setTimeout(done, 250));
    }
    throw new Error(say("YouTube Music ще не завантажився"));
  };

  // `titles` – the language of titles in this one answer: the interface and the account
  // stay as they are.
  const call = async (endpoint, body, web = null, titles = "") => {
    await waitForConfig();
    const headers = {
      "content-type": "application/json",
      "x-origin": location.origin,
      "x-youtube-client-name": web ? "1" : String(cfg("INNERTUBE_CONTEXT_CLIENT_NAME") || 67),
      "x-youtube-client-version": web ? web.client.clientVersion : String(cfg("INNERTUBE_CLIENT_VERSION") || ""),
    };
    const auth = await authHeader();
    if (auth) {
      headers.authorization = auth;
      headers["x-goog-authuser"] = String(cfg("SESSION_INDEX") || 0);
    }
    const visitor = cfg("VISITOR_DATA");
    if (visitor) headers["x-goog-visitor-id"] = visitor;

    const response = await fetch(`/youtubei/v1/${endpoint}?prettyPrint=false`, {
      method: "POST",
      credentials: "include",
      headers,
      body: JSON.stringify({ context: web || (titles ? { ...pageContext(), client: { ...pageContext().client, hl: titles } } : pageContext()), ...body }),
    });
    if (!response.ok) throw new Error(say("YouTube Music відповів {status}", { status: response.status }));
    return response.json();
  };

  const textOf = (node) => {
    if (!node) return "";
    if (typeof node === "string") return node;
    if (node.simpleText) return node.simpleText;
    if (Array.isArray(node.runs)) return node.runs.map((run) => run.text || "").join("");
    return "";
  };

  const DURATION = /^(\d+:)?\d{1,2}:\d{2}$/;
  const toSeconds = (label) => {
    if (!DURATION.test(String(label || "").trim())) return 0;
    return String(label)
      .trim()
      .split(":")
      .reduce((total, part) => total * 60 + Number(part), 0);
  };

  const findThumbs = (node, depth = 0) => {
    if (!node || typeof node !== "object" || depth > 7) return null;
    if (Array.isArray(node.thumbnails) && node.thumbnails.length && node.thumbnails[0].url) {
      return node.thumbnails;
    }
    for (const key of Object.keys(node)) {
      const value = node[key];
      if (value && typeof value === "object") {
        const hit = findThumbs(value, depth + 1);
        if (hit) return hit;
      }
    }
    return null;
  };

  const coverOf = (node) => {
    const thumbs = findThumbs(node);
    if (!thumbs) return "";
    let best = thumbs[0];
    for (const item of thumbs) if ((item.width || 0) >= (best.width || 0)) best = item;
    let url = String(best.url || "");
    if (url.startsWith("//")) url = "https:" + url;
    if (/googleusercontent\.com\//.test(url) && /=w\d+-h\d+/.test(url)) {
      url = url.replace(/=w\d+-h\d+.*$/, "=w544-h544-l90-rj");
    }
    return url;
  };

  const pageTypeOf = (endpoint) =>
    (endpoint &&
      endpoint.browseEndpoint &&
      endpoint.browseEndpoint.browseEndpointContextSupportedConfigs &&
      endpoint.browseEndpoint.browseEndpointContextSupportedConfigs.browseEndpointContextMusicConfig &&
      endpoint.browseEndpoint.browseEndpointContextSupportedConfigs.browseEndpointContextMusicConfig.pageType) ||
    "";

  const kindOfPage = (pageType) => {
    if (/ALBUM|AUDIOBOOK/.test(pageType)) return "album";
    if (/PLAYLIST/.test(pageType)) return "playlist";
    if (/ARTIST|USER_CHANNEL/.test(pageType)) return "artist";
    return "";
  };

  const isExplicit = (node) => JSON.stringify(node.badges || node.subtitleBadges || "").includes("EXPLICIT");

  // In mixed results a row starts with the kind of the entry, and an artist without a page of their own
  // follows it: "Song • ReoNa".
  const ROW_KIND = /^(Пісня|Песня|Song|Відео|Видео|Video|Серія|Епізод|Эпизод|Серия|Episode)$/i;
  const looseArtist = (loose) => loose.filter((label) => !ROW_KIND.test(label)).slice(0, 1).map((name) => ({ name, id: "" }));

  const PLAYS = /plays|views|прослух|відтвор|перегляд|просмотр|воспроизв/i;
  const readByline = (runs) => {
    const out = { artists: [], album: null, duration: 0, plays: "", loose: [] };
    for (const run of runs || []) {
      const label = String(run.text || "").trim();
      if (!label || label === "•" || label === "&" || label === "," || label === "·") continue;
      const kind = kindOfPage(pageTypeOf(run.navigationEndpoint));
      const id = run.navigationEndpoint && run.navigationEndpoint.browseEndpoint && run.navigationEndpoint.browseEndpoint.browseId;
      if (kind === "artist") out.artists.push({ name: label, id: id || "" });
      else if (kind === "album") out.album = { name: label, id: id || "" };
      else if (DURATION.test(label)) out.duration = toSeconds(label);
      else if (PLAYS.test(label) && /\d/.test(label)) out.plays = label;
      else out.loose.push(label);
    }
    return out;
  };

  const fixedPlays = (r) => {
    for (const col of r.flexColumns || []) {
      const label = textOf(col.musicResponsiveListItemFlexColumnRenderer && col.musicResponsiveListItemFlexColumnRenderer.text);
      if (PLAYS.test(label) && /\d/.test(label)) return label;
    }
    return "";
  };

  const fromListItem = (r) => {
    const columns = (r.flexColumns || []).map(
      (col) => (col.musicResponsiveListItemFlexColumnRenderer && col.musicResponsiveListItemFlexColumnRenderer.text) || {},
    );
    const title = textOf(columns[0]);
    if (!title) return null;
    const titleRun = (columns[0].runs || [])[0] || {};
    const overlayEndpoint =
      r.overlay &&
      r.overlay.musicItemThumbnailOverlayRenderer &&
      r.overlay.musicItemThumbnailOverlayRenderer.content &&
      r.overlay.musicItemThumbnailOverlayRenderer.content.musicPlayButtonRenderer &&
      r.overlay.musicItemThumbnailOverlayRenderer.content.musicPlayButtonRenderer.playNavigationEndpoint;
    const watch =
      (titleRun.navigationEndpoint && titleRun.navigationEndpoint.watchEndpoint) ||
      (overlayEndpoint && overlayEndpoint.watchEndpoint) ||
      null;
    const opensPage = !(titleRun.navigationEndpoint && titleRun.navigationEndpoint.watchEndpoint) && Boolean(kindOfPage(pageTypeOf(r.navigationEndpoint)));
    const videoId = opensPage ? "" : (r.playlistItemData && r.playlistItemData.videoId) || (watch && watch.videoId) || "";

    const restRuns = columns.slice(1).flatMap((col) => col.runs || []);
    const byline = readByline(restRuns);
    const fixed = (r.fixedColumns || [])
      .map((col) => textOf(col.musicResponsiveListItemFixedColumnRenderer && col.musicResponsiveListItemFixedColumnRenderer.text))
      .find((label) => DURATION.test(label));
    const duration = byline.duration || toSeconds(fixed);
    const cover = coverOf(r.thumbnail);

    if (videoId) {
      const artists = byline.artists.length ? byline.artists : looseArtist(byline.loose);
      return {
        type: "track",
        videoId,
        title,
        artistGuessed: !byline.artists.length,
        plays: byline.plays || fixedPlays(r),
        artists,
        artist: artists.map((a) => a.name).join(", "),
        album: byline.album,
        duration,
        cover,
        explicit: isExplicit(r),
        unavailable: r.musicItemRendererDisplayPolicy === "MUSIC_ITEM_RENDERER_DISPLAY_POLICY_GREY_OUT",
      };
    }

    const endpoint = r.navigationEndpoint || titleRun.navigationEndpoint;
    const kind = kindOfPage(pageTypeOf(endpoint));
    const browseId = endpoint && endpoint.browseEndpoint && endpoint.browseEndpoint.browseId;
    if (!kind || !browseId) return null;
    return { type: kind, browseId, title, subtitle: textOf({ runs: restRuns }), cover };
  };

  const fromTwoRow = (r) => {
    const title = textOf(r.title);
    if (!title) return null;
    const endpoint = r.navigationEndpoint || ((r.title.runs || [])[0] || {}).navigationEndpoint || {};
    const cover = coverOf(r.thumbnailRenderer);
    const subtitle = textOf(r.subtitle);
    if (endpoint.watchEndpoint && endpoint.watchEndpoint.videoId) {
      const byline = readByline(r.subtitle && r.subtitle.runs);
      const artists = byline.artists.length ? byline.artists : byline.loose.slice(0, 1).map((name) => ({ name, id: "" }));
      return {
        type: "track",
        videoId: endpoint.watchEndpoint.videoId,
        title,
        subtitle,
        plays: byline.plays,
        artists,
        artist: artists.map((a) => a.name).join(", "),
        album: byline.album,
        duration: byline.duration,
        cover,
        explicit: isExplicit(r),
        unavailable: false,
      };
    }
    const kind = kindOfPage(pageTypeOf(endpoint));
    const browseId = endpoint.browseEndpoint && endpoint.browseEndpoint.browseId;
    if (!kind || !browseId) return null;
    return { type: kind, browseId, title, subtitle, cover };
  };

  const fromPanelVideo = (r) => {
    if (!r.videoId) return null;
    const byline = readByline(r.longBylineText && r.longBylineText.runs);
    const artists = byline.artists.length ? byline.artists : byline.loose.slice(0, 1).map((name) => ({ name, id: "" }));
    return {
      type: "track",
      videoId: r.videoId,
      title: textOf(r.title),
      artists,
      artist: artists.map((a) => a.name).join(", ") || textOf(r.shortBylineText),
      album: byline.album,
      duration: toSeconds(textOf(r.lengthText)),
      cover: coverOf(r.thumbnail),
      explicit: isExplicit(r),
      unavailable: false,
    };
  };

  const fromAny = (wrapper) => {
    if (!wrapper || typeof wrapper !== "object") return null;
    if (wrapper.musicResponsiveListItemRenderer) return fromListItem(wrapper.musicResponsiveListItemRenderer);
    if (wrapper.musicTwoRowItemRenderer) return fromTwoRow(wrapper.musicTwoRowItemRenderer);
    if (wrapper.playlistPanelVideoRenderer) return fromPanelVideo(wrapper.playlistPanelVideoRenderer);
    if (wrapper.playlistPanelVideoWrapperRenderer) {
      const inner = wrapper.playlistPanelVideoWrapperRenderer.primaryRenderer;
      return inner && inner.playlistPanelVideoRenderer ? fromPanelVideo(inner.playlistPanelVideoRenderer) : null;
    }
    return null;
  };

  const SHELVES = {
    musicShelfRenderer: (r) => ({ title: textOf(r.title), items: r.contents }),
    musicCarouselShelfRenderer: (r) => ({
      title: textOf(r.header && r.header.musicCarouselShelfBasicHeaderRenderer && r.header.musicCarouselShelfBasicHeaderRenderer.title),
      items: r.contents,
    }),
    musicPlaylistShelfRenderer: (r) => ({ title: "", items: r.contents }),
    musicPlaylistShelfContinuation: (r) => ({ title: "", items: r.contents }),
    musicShelfContinuation: (r) => ({ title: "", items: r.contents }),
    gridRenderer: (r) => ({ title: textOf(r.header && r.header.gridHeaderRenderer && r.header.gridHeaderRenderer.title), items: r.items }),
    gridContinuation: (r) => ({ title: "", items: r.items }),
    playlistPanelRenderer: (r) => ({ title: "", items: r.contents }),
    playlistPanelContinuation: (r) => ({ title: "", items: r.contents }),
    musicCardShelfRenderer: (r) => ({ title: "", items: r.contents, card: r }),
    itemSectionRenderer: (r) => ({ title: "", items: r.contents }),
    continuationItems: (list) => ({ title: "", items: list }),
  };

  const fromCard = (r) => {
    const endpoint = ((r.title && r.title.runs) || [{}])[0].navigationEndpoint || r.onTap || {};
    const title = textOf(r.title);
    const cover = coverOf(r.thumbnail);
    if (endpoint.watchEndpoint && endpoint.watchEndpoint.videoId) {
      const byline = readByline(r.subtitle && r.subtitle.runs);
      const artists = byline.artists.length ? byline.artists : byline.loose.slice(-1).map((name) => ({ name, id: "" }));
      return {
        type: "track",
        videoId: endpoint.watchEndpoint.videoId,
        title,
        artists,
        artist: artists.map((a) => a.name).join(", "),
        album: byline.album,
        duration: byline.duration,
        cover,
        explicit: false,
        unavailable: false,
      };
    }
    const kind = kindOfPage(pageTypeOf(endpoint));
    const browseId = endpoint.browseEndpoint && endpoint.browseEndpoint.browseId;
    if (!kind || !browseId) return null;
    return { type: kind, browseId, title, subtitle: textOf(r.subtitle), cover };
  };

  const collectSections = (root) => {
    const sections = [];
    const walk = (node, depth) => {
      if (!node || typeof node !== "object" || depth > 40) return;
      if (Array.isArray(node)) {
        for (const child of node) walk(child, depth + 1);
        return;
      }
      for (const key of Object.keys(node)) {
        const value = node[key];
        if (SHELVES[key] && value) {
          const shelf = SHELVES[key](value);
          const items = (Array.isArray(shelf.items) ? shelf.items : []).map(fromAny).filter(Boolean);
          if (shelf.card) {
            const top = fromCard(shelf.card);
            if (top) items.unshift(top);
          }
          if (items.length) sections.push({ title: shelf.title || "", items });
        } else if (value && typeof value === "object") {
          walk(value, depth + 1);
        }
      }
    };
    walk(root, 0);
    return sections;
  };

  const findToken = (root) => {
    let token = "";
    const walk = (node, depth) => {
      if (token || !node || typeof node !== "object" || depth > 40) return;
      if (node.continuationCommand && node.continuationCommand.token && node.continuationCommand.request !== "CONTINUATION_REQUEST_TYPE_RELOAD") {
        token = node.continuationCommand.token;
        return;
      }
      if (node.nextContinuationData && node.nextContinuationData.continuation) {
        token = node.nextContinuationData.continuation;
        return;
      }
      for (const key of Object.keys(node)) {
        const value = node[key];
        if (value && typeof value === "object") walk(value, depth + 1);
      }
    };
    walk(root, 0);
    return token;
  };

  const findNode = (root, key) => {
    let found = null;
    const walk = (node, depth) => {
      if (found || !node || typeof node !== "object" || depth > 40) return;
      if (!Array.isArray(node) && node[key]) {
        found = node[key];
        return;
      }
      for (const name of Object.keys(node)) {
        const value = node[name];
        if (value && typeof value === "object") walk(value, depth + 1);
      }
    };
    walk(root, 0);
    return found;
  };

  const HEADERS = [
    "musicResponsiveHeaderRenderer",
    "musicDetailHeaderRenderer",
    "musicImmersiveHeaderRenderer",
    "musicVisualHeaderRenderer",
    "musicHeaderRenderer",
  ];

  const findHeader = (root) => {
    let found = null;
    const walk = (node, depth) => {
      if (found || !node || typeof node !== "object" || depth > 14) return;
      for (const key of Object.keys(node)) {
        if (found) return;
        const value = node[key];
        if (HEADERS.includes(key) && value && value.title) {
          found = value;
          return;
        }
        if (SHELVES[key]) continue;
        if (value && typeof value === "object") walk(value, depth + 1);
      }
    };
    walk(root, 0);
    if (!found) return null;
    const strap = readByline(found.straplineTextOne && found.straplineTextOne.runs);
    const sub = readByline(found.subtitle && found.subtitle.runs);
    const artists = strap.artists.length ? strap.artists : sub.artists;
    return {
      title: textOf(found.title),
      subtitle: textOf(found.subtitle),
      secondSubtitle: textOf(found.secondSubtitle),
      artist: artists.map((a) => a.name).join(", ") || textOf(found.straplineTextOne),
      artists,
      description: textOf(
        found.description && found.description.musicDescriptionShelfRenderer
          ? found.description.musicDescriptionShelfRenderer.description
          : found.description,
      ).slice(0, 600),
      cover: coverOf(found.thumbnail || found.foregroundThumbnail),
    };
  };

  const libraryOf = (data, browseId) => {
    const isAlbum = /^MPRE/.test(browseId);
    if (!isAlbum && !/^VL/.test(browseId)) return null;
    if (browseId === "VLLM" || findNode(data, "musicEditablePlaylistDetailHeaderRenderer")) {
      return { playlistId: browseId.slice(2), saved: true, own: true };
    }
    const toggle = findKey(
      data,
      "toggleButtonRenderer",
      (v) => Boolean(v && v.defaultServiceEndpoint && v.defaultServiceEndpoint.likeEndpoint && (v.defaultServiceEndpoint.likeEndpoint.target || {}).playlistId),
    );
    const like = toggle ? toggle.defaultServiceEndpoint.likeEndpoint : null;
    let playlistId = like ? like.target.playlistId : "";
    if (!playlistId && isAlbum) {
      const play = findKey(data, "musicPlayButtonRenderer", (v) => Boolean(v && v.playNavigationEndpoint));
      const endpoint = play ? play.playNavigationEndpoint : {};
      playlistId = ((endpoint.watchEndpoint || endpoint.watchPlaylistEndpoint || {}).playlistId) || "";
    }
    if (!playlistId && !isAlbum) playlistId = browseId.slice(2);
    if (!playlistId) return null;
    const saved = Boolean(toggle && (toggle.isToggled === true || like.status === "INDIFFERENT"));
    return { playlistId, saved, own: false };
  };

  // Fallback for mixes (id RD…) that browse did not return: take them through next, like an
  // ordinary radio.
  const mixPage = async (playlistId) => {
    const data = await call("next", {
      playlistId,
      isAudioOnly: true,
      enablePersistentPlaylistPanel: true,
    });
    const queue = findNode(data, "musicQueueHeaderRenderer");
    const tracks = collectSections(data)
      .flatMap((section) => section.items)
      .filter((item) => item.type === "track");
    const header = {
      title: textOf(queue && queue.subtitle),
      subtitle: "",
      secondSubtitle: "",
      artist: "",
      artists: [],
      description: "",
      cover: (tracks[0] && tracks[0].cover) || "",
      library: null,
    };
    return { browseId: "VL" + playlistId, header, sections: [{ title: "", items: tracks }] };
  };

  const page = async (browseId, { all = false } = {}) => {
    const playlistId = /^VL/.test(browseId) ? browseId.slice(2) : browseId;
    const mix = /^RD/.test(playlistId);
    let data = await (mix ? call("browse", { browseId: "VL" + playlistId }).catch(() => null) : call("browse", { browseId }));
    const shelf = findNode(data, "musicPlaylistShelfRenderer");
    if (mix && !shelf) return mixPage(playlistId);
    const header = findHeader(data);
    if (header) header.library = libraryOf(data, browseId);
    const sections = collectSections(data);

    // Personal mixes are endless (continuation returns thousands of tracks), so only the first page is
    // taken from them.
    const endless = mix && !/^RDCLAK/.test(playlistId);
    if (all && !endless && shelf && sections.length) {
      const target = sections.reduce((a, b) => (b.items.length > a.items.length ? b : a));
      let scope = shelf;
      for (let guard = 0; guard < 40; guard += 1) {
        const token = findToken(scope);
        if (!token) break;
        data = await call("browse", { continuation: token });
        scope = data;
        const more = collectSections(data).flatMap((section) => section.items);
        if (!more.length) break;
        target.items.push(...more);
      }
    }

    if (header) {
      const isAlbum = /^MPRE/.test(browseId);
      for (const section of sections) {
        for (const item of section.items) {
          if (item.type !== "track") continue;
          if (!item.cover) item.cover = header.cover;
          if (isAlbum) {
            if (!item.album) item.album = { name: header.title, id: browseId };
            if (!item.artist || item.artistGuessed) {
              item.artist = header.artist;
              item.artists = header.artists.length ? header.artists : header.artist ? [{ name: header.artist, id: "" }] : [];
            }
          }
        }
      }
    }
    return { browseId, header, sections };
  };

  const SONGS_FILTER = "EgWKAQIIAWoSEAQQAxAFEAkQChAVEA4QEBAR";

  const NOT_ARTIST = /^(Профіль|Профиль|Подкаст|Profile|Podcast)(\s|$)/;

  // `every` – together with tracks of the same title: their lengths may differ.
  const search = async (query, every = false) => {
    const onlySongs = () => call("search", { query, params: SONGS_FILTER });
    const [mixed, songs] = await Promise.all([call("search", { query }), onlySongs().catch(() => (every ? onlySongs() : null))]);
    const seen = new Set();
    const unique = (items) =>
      items.filter((item) => {
        const id = item.videoId || item.browseId;
        if (seen.has(item.type + id)) return false;
        seen.add(item.type + id);
        return true;
      });
    const all = collectSections(mixed).flatMap((section) => section.items);
    const songItems = songs ? collectSections(songs).flatMap((section) => section.items) : [];
    const sameSong = new Set();
    const tracks = unique([...songItems, ...all].filter((item) => item.type === "track")).filter((item) => {
      const key = `${item.title.trim().toLowerCase()}|${((item.artists[0] || {}).name || item.artist || "").trim().toLowerCase()}`;
      if (!every && sameSong.has(key)) return false;
      sameSong.add(key);
      return true;
    });
    const names = new Set();
    const artists = unique(all.filter((item) => item.type === "artist" && !NOT_ARTIST.test(item.subtitle || ""))).filter((item) => {
      const key = item.title.trim().toLowerCase();
      if (names.has(key)) return false;
      names.add(key);
      return true;
    });
    return {
      query,
      top: all[0] || null,
      tracks,
      songs: tracks.filter((item) => songItems.some((song) => song.videoId === item.videoId)).length,
      albums: unique(all.filter((item) => item.type === "album")),
      artists,
      playlists: unique(all.filter((item) => item.type === "playlist")),
    };
  };

  const releases = async () => {
    const data = await page("FEmusic_new_releases");
    const named = data.sections.filter((section) => section.title);
    const albums = named.find((section) => section.items.some((item) => item.type === "album")) || named[0] || null;
    return { albums: albums ? albums.items : [] };
  };

  const HOME_PAGES = 4;
  const home = async (params = "") => {
    let data = await call("browse", params ? { browseId: "FEmusic_home", params } : { browseId: "FEmusic_home" });
    const moods = [];
    const cloud = findNode(data, "chipCloudRenderer");
    for (const chip of (cloud && cloud.chips) || []) {
      const r = chip.chipCloudChipRenderer;
      const endpoint = r && r.navigationEndpoint && r.navigationEndpoint.browseEndpoint;
      if (endpoint && endpoint.params) moods.push({ title: textOf(r.text), params: endpoint.params });
    }
    const sections = collectSections(data);
    for (let i = 1; i < HOME_PAGES; i += 1) {
      const token = findToken(findNode(data, "sectionListRenderer") || data);
      if (!token) break;
      try {
        data = await call("browse", { continuation: token });
      } catch (_) {
        break;
      }
      const more = collectSections(data);
      if (!more.length) break;
      sections.push(...more);
    }
    return { moods, sections };
  };

  // Without `params` – mood and genre tiles in groups, with `params` – the collections of
  // the chosen category.
  const moods = async (params = "") => {
    const browseId = "FEmusic_moods_and_genres";
    if (params) return { sections: collectSections(await call("browse", { browseId: browseId + "_category", params })) };
    const list = findNode(await call("browse", { browseId }), "sectionListRenderer") || {};
    const tile = (item) => {
      const r = item.musicNavigationButtonRenderer;
      const endpoint = r && r.clickCommand && r.clickCommand.browseEndpoint;
      if (!endpoint || !endpoint.params) return null;
      const argb = (r.solid && r.solid.leftStripeColor) || 0;
      return { title: textOf(r.buttonText), params: endpoint.params, color: argb ? "#" + (argb & 0xffffff).toString(16).padStart(6, "0") : "" };
    };
    const groups = (list.contents || []).filter((shelf) => shelf.gridRenderer).map(({ gridRenderer: grid }) => ({
      title: SHELVES.gridRenderer(grid).title,
      items: (grid.items || []).map(tile).filter(Boolean),
    }));
    return { groups: groups.filter((group) => group.items.length) };
  };

  const webVersion = () => {
    const d = new Date(Date.now() - 30 * 864e5);
    const pad = (n) => String(n).padStart(2, "0");
    return `2.${d.getUTCFullYear()}${pad(d.getUTCMonth() + 1)}${pad(d.getUTCDate())}.00.00`;
  };
  const toNumber = (text) => {
    const groups = String(text || "").match(/\d{1,3}(?:[\s\u00a0\u202f.,]\d{3})+|\d+/g);
    if (!groups) return 0;
    return Math.max(...groups.map((g) => Number(g.replace(/\D/g, "")) || 0));
  };
  const findKey = (root, key, test) => {
    let found;
    const walk = (node, depth) => {
      if (found !== undefined || !node || typeof node !== "object" || depth > 60) return;
      if (!Array.isArray(node) && key in node && (!test || test(node[key]))) {
        found = node[key];
        return;
      }
      for (const name of Object.keys(node)) {
        const value = node[name];
        if (value && typeof value === "object") walk(value, depth + 1);
      }
    };
    walk(root, 0);
    return found;
  };
  const statsCache = new Map();

  const stats = async (videoId) => {
    if (statsCache.has(videoId)) return statsCache.get(videoId);
    const web = { client: { clientName: "WEB", clientVersion: webVersion(), hl: hl(), gl: gl() } };
    const data = await call("next", { videoId }, web);

    const counter = findKey(data, "videoViewCountRenderer");
    const views =
      Number((counter && counter.originalViewCount) || 0) ||
      toNumber(counter && textOf(counter.viewCount)) ||
      0;

    const like = findKey(data, "likeButtonViewModel", (v) => v && typeof v === "object");
    const likeA11y = like ? findKey(like, "accessibilityText", (v) => typeof v === "string") : "";
    const likeTitle = like ? findKey(like, "title", (v) => typeof v === "string") : "";
    const likes = toNumber(likeA11y) || toNumber(likeTitle) || 0;

    const description = String(findKey(data, "attributedDescription", (v) => v && v.content) ? findKey(data, "attributedDescription").content : "");
    const released = (description.match(/Released on:\s*(\d{4}-\d{2}-\d{2})/) || [])[1] || "";
    const dateText = findKey(data, "dateText", (v) => v && v.simpleText);

    const result = {
      videoId,
      views,
      likes,
      released,
      published: dateText ? dateText.simpleText : "",
    };
    statsCache.set(videoId, result);
    if (statsCache.size > 300) statsCache.delete(statsCache.keys().next().value);
    return result;
  };

  const ANDROID_MUSIC = { name: "21", version: "7.21.50" };
  const lyricsSource = (text) => String(text || "").replace(/^[^:]*:\s*/, "").trim();
  const lyrics = async (videoId) => {
    const next = await call("next", { videoId });
    const tab = findKey(next, "browseEndpoint", (e) => pageTypeOf({ browseEndpoint: e }) === "MUSIC_PAGE_TYPE_TRACK_LYRICS");
    const browseId = tab && tab.browseId;
    if (!browseId) return null;

    const client = pageClient();
    const android = {
      client: {
        clientName: "ANDROID_MUSIC",
        clientVersion: ANDROID_MUSIC.version,
        androidSdkVersion: 30,
        hl: hl(),
        gl: gl(),
        visitorData: client.visitorData || cfg("VISITOR_DATA") || undefined,
      },
    };
    const timed = await fetch("/youtubei/v1/browse?prettyPrint=false", {
      method: "POST",
      credentials: "omit",
      headers: {
        "content-type": "application/json",
        "x-youtube-client-name": ANDROID_MUSIC.name,
        "x-youtube-client-version": ANDROID_MUSIC.version,
      },
      body: JSON.stringify({ context: android, browseId }),
    })
      .then((response) => (response.ok ? response.json() : null))
      .catch(() => null);
    const data = timed && findKey(timed, "timedLyricsModel", (v) => v && v.lyricsData);
    const lines = ((data && data.lyricsData.timedLyricsData) || [])
      .map((row) => ({
        start: Number((row.cueRange || {}).startTimeMilliseconds) / 1000,
        end: Number((row.cueRange || {}).endTimeMilliseconds) / 1000,
        text: String(row.lyricLine || "").trim(),
      }))
      .filter((row) => Number.isFinite(row.start));
    if (lines.length) {
      return {
        synced: lines,
        plain: lines.map((row) => row.text).filter((text) => text && text !== "♪").join("\n"),
        source: lyricsSource(data.lyricsData.sourceMessage),
      };
    }

    const sheet = await call("browse", { browseId });
    const shelf = findNode(sheet, "musicDescriptionShelfRenderer");
    const plain = shelf ? textOf(shelf.description).replace(/\r\n?/g, "\n").trim() : "";
    if (!plain) return null;
    return { synced: [], plain, source: lyricsSource(textOf(shelf.footer)) };
  };

  const LIBRARY = {
    playlists: "FEmusic_liked_playlists",
    albums: "FEmusic_liked_albums",
    artists: "FEmusic_library_corpus_track_artists",
    subscriptions: "FEmusic_library_corpus_artists",
    history: "FEmusic_history",
  };
  const library = async (kind = "playlists") => {
    const browseId = LIBRARY[kind];
    if (!browseId) throw new Error(say("невідомий розділ бібліотеки"));
    let data = await call("browse", { browseId });
    const sections = collectSections(data);
    if (kind !== "history" && sections.length) {
      const target = sections.reduce((a, b) => (b.items.length > a.items.length ? b : a));
      for (let guard = 0; guard < 20; guard += 1) {
        const token = findToken(data);
        if (!token) break;
        data = await call("browse", { continuation: token });
        const more = collectSections(data).flatMap((section) => section.items);
        if (!more.length) break;
        target.items.push(...more);
      }
    }
    return { kind, sections };
  };

  const rating = async (videoId) => {
    const data = await call("next", { videoId });
    const button = findNode(data.playerOverlays || data, "likeButtonRenderer");
    return { videoId, status: (button && button.likeStatus) || "INDIFFERENT" };
  };

  const RATE = { LIKE: "like/like", DISLIKE: "like/dislike", INDIFFERENT: "like/removelike" };
  const rate = async (videoId, status) => {
    if (!RATE[status]) throw new Error(say("невідома оцінка"));
    if (!cfg("LOGGED_IN")) throw new Error(say("Щоб оцінювати треки, увійди в Google"));
    await call(RATE[status], { target: { videoId } });
    return { videoId, status };
  };

  const PLAYLIST_OPTIONS = ["playlistAddToOptionRenderer", "addToPlaylistItemRenderer"];
  const plainId = (id) => String(id || "").replace(/^VL/, "");

  const playlists = async (videoId) => {
    if (!cfg("LOGGED_IN")) throw new Error(say("Щоб додавати в плейлисти, увійди в Google"));
    const [menu, saved] = await Promise.all([
      call("playlist/get_add_to_playlist", { videoIds: [videoId] }),
      call("browse", { browseId: LIBRARY.playlists }).catch(() => null),
    ]);
    const known = new Map();
    for (const item of saved ? collectSections(saved).flatMap((section) => section.items) : []) {
      if (item.type === "playlist") known.set(plainId(item.browseId), item);
    }
    const out = [];
    const push = (playlistId, title, cover, contains) => {
      const id = plainId(playlistId);
      if (!id || !title || id === "LM" || out.some((p) => p.playlistId === id)) return;
      const lib = known.get(id);
      out.push({ playlistId: id, title, cover: cover || (lib && lib.cover) || "", subtitle: (lib && lib.subtitle) || "", contains });
    };
    const walk = (node, depth) => {
      if (!node || typeof node !== "object" || depth > 30) return;
      for (const key of Object.keys(node)) {
        const value = node[key];
        if (!value || typeof value !== "object") continue;
        if (PLAYLIST_OPTIONS.includes(key)) {
          const id = value.playlistId || findKey(value, "playlistId", (v) => typeof v === "string");
          const contains = value.containsSelectedVideos === "ALL" || value.selected === true;
          push(id, textOf(value.title), coverOf(value.thumbnail), contains);
        } else if (key === "musicResponsiveListItemRenderer" || key === "musicTwoRowItemRenderer") {
          const item = fromAny({ [key]: value });
          if (item && item.type === "playlist") push(item.browseId, item.title, item.cover, false);
        } else {
          walk(value, depth + 1);
        }
      }
    };
    walk(menu, 0);
    return out;
  };

  const playlistAdd = async (playlistId, videoId, title = "") => {
    if (!cfg("LOGGED_IN")) throw new Error(say("Щоб додавати в плейлисти, увійди в Google"));
    if (!videoId) throw new Error(say("Немає треку"));
    if (!playlistId) {
      const name = String(title || "").replace(/[<>]/g, "").trim();
      if (!name) throw new Error(say("Вкажи назву плейлиста"));
      const data = await call("playlist/create", { title: name, description: "", privacyStatus: "PRIVATE", videoIds: [videoId] });
      const id = data.playlistId || findKey(data, "playlistId", (v) => typeof v === "string" && v.length > 2);
      if (!id) throw new Error(say("YouTube Music не створив плейлист"));
      return { playlistId: plainId(id), videoId, title: name, added: true, created: true };
    }
    const id = plainId(playlistId);
    const data = await call("browse/edit_playlist", {
      playlistId: id,
      actions: [{ action: "ACTION_ADD_VIDEO", addedVideoId: videoId }],
    });
    if (/SUCCEEDED/.test(String(data.status || ""))) return { playlistId: id, videoId, added: true };
    if (JSON.stringify(data).includes("DEDUPE_OPTION_SKIP")) return { playlistId: id, videoId, added: false, already: true };
    throw new Error(say("YouTube Music не додав трек у плейлист"));
  };

  const playlistCreate = async (title, videoIds) => {
    if (!cfg("LOGGED_IN")) throw new Error(say("Щоб створювати плейлисти, увійди в Google"));
    const name = String(title || "").replace(/[<>]/g, "").trim();
    const ids = (Array.isArray(videoIds) ? videoIds : []).filter((id) => typeof id === "string" && id).slice(0, 500);
    if (!name) throw new Error(say("Вкажи назву плейлиста"));
    if (!ids.length) throw new Error(say("Черга порожня"));
    const data = await call("playlist/create", { title: name, description: "", privacyStatus: "PRIVATE", videoIds: ids });
    const id = data.playlistId || findKey(data, "playlistId", (v) => typeof v === "string" && v.length > 2);
    if (!id) throw new Error(say("YouTube Music не створив плейлист"));
    return { playlistId: plainId(id), title: name, count: ids.length };
  };

  const artistReleases = async (artistIds) => {
    const ids = (Array.isArray(artistIds) ? artistIds : []).filter((id) => /^UC[\w-]{10,}$/.test(String(id))).slice(0, 10);
    const now = new Date();
    const years = new Set([String(now.getFullYear())]);
    if (now.getMonth() === 0) years.add(String(now.getFullYear() - 1));
    const pages = await Promise.all(ids.map((id) => page(id).catch(() => null)));
    const out = [];
    const seen = new Set();
    pages.forEach((data, i) => {
      if (!data) return;
      const artist = (data.header && data.header.title) || "";
      let taken = 0;
      for (const section of data.sections) {
        for (const item of section.items) {
          if (item.type !== "album" || seen.has(item.browseId) || taken >= 3) continue;
          const year = (String(item.subtitle || "").match(/\b(19|20)\d{2}\b/) || [""])[0];
          if (!years.has(year)) continue;
          seen.add(item.browseId);
          taken += 1;
          out.push({ ...item, artistId: ids[i], artistName: artist });
        }
      }
    });
    return out;
  };

  const librarySave = async (kind, id, save) => {
    if (!cfg("LOGGED_IN")) throw new Error(say("Щоб зберігати в бібліотеку, увійди в Google"));
    let playlistId = String(id || "");
    if (/^MPRE/.test(playlistId)) {
      const lib = libraryOf(await call("browse", { browseId: playlistId }), playlistId);
      playlistId = lib ? lib.playlistId : "";
    }
    playlistId = plainId(playlistId);
    if (!playlistId) throw new Error(say(kind === "album" ? "Не вдалося знайти, як зберегти цей альбом" : "Не вдалося знайти, як зберегти цей плейлист"));
    await call(save ? RATE.LIKE : RATE.INDIFFERENT, { target: { playlistId } });
    return { kind, playlistId, saved: Boolean(save) };
  };

  const suggestions = async (input) => {
    const data = await call("music/get_search_suggestions", { input });
    const queries = [];
    const items = [];
    const walk = (node, depth) => {
      if (!node || typeof node !== "object" || depth > 12) return;
      if (node.searchSuggestionRenderer) {
        const label = textOf(node.searchSuggestionRenderer.suggestion);
        if (label) queries.push(label);
        return;
      }
      if (node.musicResponsiveListItemRenderer) {
        const item = fromListItem(node.musicResponsiveListItemRenderer);
        if (item && !(item.type === "artist" && NOT_ARTIST.test(item.subtitle || ""))) items.push(item);
        return;
      }
      for (const key of Object.keys(node)) {
        const value = node[key];
        if (value && typeof value === "object") walk(value, depth + 1);
      }
    };
    walk(data, 0);
    return { queries: queries.slice(0, 6), items: items.slice(0, 5) };
  };

  const VIDEO_TYPES = new Set(["MUSIC_VIDEO_TYPE_OMV", "MUSIC_VIDEO_TYPE_UGC", "MUSIC_VIDEO_TYPE_OFFICIAL_SOURCE_MUSIC"]);
  const videoTypeOf = (r) => findKey(r && r.navigationEndpoint, "musicVideoType", (v) => typeof v === "string") || "";
  const NOISE = /official|video|clip|кліп|відео|клип|lyric|текст|audio|аудіо|аудио|visuali[sz]er|\bhd\b|\b4k\b|\bmv\b|m\/v|premiere|прем.?єр|премьер/i;
  const songKey = (text) =>
    String(text || "")
      .toLowerCase()
      .replace(/[([{][^)\]}]*[)\]}]/g, (group) => (NOISE.test(group) || /\b(feat|ft)\b/.test(group) ? " " : group))
      .replace(/\s(feat|ft)\.?\s.*$/, " ")
      .replace(/\s[|/]\s.*$/, (tail) => (NOISE.test(tail) ? " " : tail))
      .replace(/[^\p{L}\p{N}]+/gu, " ")
      .trim();
  const sameArtist = (song, video) => {
    const where = `${songKey(video.artist)} ${songKey(video.title)}`;
    return song.artists.some((a) => {
      const name = songKey(a.name);
      return name && where.includes(name);
    });
  };
  const matchesVideo = (song, video) => {
    if (song.unavailable) return false;
    if (song.duration && video.duration && song.duration > video.duration + 20) return false;
    const title = songKey(video.title);
    if (songKey(song.title) === title) return sameArtist(song, video);
    const first = (song.artists[0] || {}).name || song.artist;
    return [`${first} ${song.title}`, `${song.artist} ${song.title}`, `${song.title} ${first}`].some((t) => songKey(t) === title);
  };

  // Search loses even the best-known songs. The artist's full list (up to a hundred, with durations and
  // albums) does not.
  const artistSongs = async (browseId, titles = "") => {
    const data = await call("browse", { browseId }, null, titles);
    const more = findKey(findNode(data, "musicShelfRenderer"), "browseEndpoint", (e) => e && /^VL/.test(e.browseId || ""));
    const list = more ? await call("browse", { browseId: more.browseId, params: more.params }, null, titles) : data;
    return { tracks: collectSections(list).flatMap((section) => section.items).filter((item) => item.type === "track") };
  };

  // Mixed search results show no duration: the page of the track itself knows it.
  const track = async (videoId) => {
    const row = findKey(await call("next", { videoId, isAudioOnly: true }), "playlistPanelVideoRenderer", (r) => r && r.videoId === videoId);
    return row ? fromPanelVideo(row) : null;
  };

  const audioVersion = async (videoId) => {
    const data = await call("next", { videoId, isAudioOnly: true });
    const wrapper = findKey(data, "playlistPanelVideoWrapperRenderer", (w) => {
      const r = w && w.primaryRenderer && w.primaryRenderer.playlistPanelVideoRenderer;
      return Boolean(r && r.videoId === videoId);
    });
    const panel = wrapper ? wrapper.primaryRenderer.playlistPanelVideoRenderer : findKey(data, "playlistPanelVideoRenderer", (r) => r && r.videoId === videoId);
    if (!panel || !VIDEO_TYPES.has(videoTypeOf(panel))) return null;
    const video = fromPanelVideo(panel);
    if (!video) return null;

    for (const item of (wrapper && wrapper.counterpart) || []) {
      const r = item.counterpartRenderer && item.counterpartRenderer.playlistPanelVideoRenderer;
      if (r && videoTypeOf(r) === "MUSIC_VIDEO_TYPE_ATV") return fromPanelVideo(r);
    }

    const query = `${video.artist} ${songKey(video.title)}`.trim();
    const found = await call("search", { query, params: SONGS_FILTER });
    const songs = collectSections(found)
      .flatMap((section) => section.items)
      .filter((item) => item.type === "track" && item.videoId !== videoId)
      .slice(0, 6);
    return songs.find((song) => matchesVideo(song, video)) || null;
  };

  const radio = async (videoId) => {
    const data = await call("next", {
      videoId,
      playlistId: "RDAMVM" + videoId,
      isAudioOnly: true,
      enablePersistentPlaylistPanel: true,
    });
    const tracks = collectSections(data)
      .flatMap((section) => section.items)
      .filter((item) => item.type === "track");
    return { videoId, tracks };
  };

  const account = () => ({
    loggedIn: Boolean(cfg("LOGGED_IN")),
    ready: Boolean(cfg("INNERTUBE_API_KEY")),
  });

  return { page, search, moods, suggestions, radio, track, artistSongs, audioVersion, library, releases, stats, rating, rate, lyrics, playlists, playlistAdd, playlistCreate, artistReleases, librarySave, home, account, setLang, say };
})();
