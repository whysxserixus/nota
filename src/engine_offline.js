// Завантаження самого YouTube Music (потрібна передплата). Право на копію, її шифрування, строк дії й програвання –
// справа сайту: тут лише натискаємо його «Завантажити», читаємо стан і вмикаємо копію тим самим переходом, що й він.
(() => {
  "use strict";
  if (window.top !== window || !window.__nota || window.__notaOffline) return;

  const tell = (command, payload) => window.__TAURI_INTERNALS__.invoke(command, payload);
  const entities = () => {
    const store = window.__nota.store();
    return (store && store.getState().entities) || null;
  };
  // Ключ запису – protobuf у base64: 0x12, довжина, id, далі вид запису.
  const idOf = (key) => {
    try {
      const raw = atob(decodeURIComponent(key));
      return raw.slice(2, 2 + raw.charCodeAt(1));
    } catch (_) {
      return "";
    }
  };

  // Кнопка меню сайту вміє виконати будь-яку його команду.
  const resolve = (command) => {
    const app = document.querySelector("ytmusic-app");
    if (!app) return;
    const button = document.createElement("ytmusic-menu-service-item-download-renderer");
    button.data = { serviceEndpoint: command };
    app.append(button);
    try {
      button.sendOfflineAction("");
    } finally {
      setTimeout(() => button.remove(), 5000);
    }
  };
  const video = (id, action) =>
    resolve({ offlineVideoEndpoint: { videoId: id, action, onAddCommand: { getDownloadActionCommand: { videoId: id, params: "CAI%3D" } } } });
  const signal = (name, targetId) =>
    resolve({ signalServiceEndpoint: { signal: "CLIENT_SIGNAL", actions: [{ signalAction: { signal: name, targetId } }] } });

  const add = (id) => {
    const transfer = Object.entries((entities() || {}).transfer || {}).find(([key]) => idOf(key) === id);
    const state = transfer && transfer[1].transferState;
    if (state === "TRANSFER_STATE_COMPLETE") return;
    if (state === "TRANSFER_STATE_FAILED") video(id, "ACTION_RETRY");
    else if (state === "TRANSFER_STATE_PAUSED_BY_USER") video(id, "ACTION_RESUME");
    else video(id, "ACTION_ADD");
  };

  const network = () => window.yt && window.yt.networkStatusManager && window.yt.networkStatusManager.instance;

  // Без мережі сайт бере копію, а з мережею – потік: `copy` каже, звідки грає зараз.
  let opening = { id: "", until: 0, copy: false, start: 0, since: 0, at: 0, pushes: 0 };
  /** Без мережі прямий loadVideoById зависає: копію знає лише перехід самого сайту. */
  const play = (id, start) => {
    const app = document.querySelector("ytmusic-app");
    if (!app) return;
    // Що мережі нема, сайт дізнається із запізненням і встиг би взяти потік замість копії.
    const net = network();
    if (net && !navigator.onLine && net.isNetworkAvailable()) net.networkStatusHint(false);
    opening = { id, until: Date.now() + 8000, copy: net ? !net.isNetworkAvailable() : !navigator.onLine, start, since: Date.now(), at: Date.now(), pushes: 6 };
    const endpoint = {
      watchEndpoint: {
        videoId: id,
        playlistId: "PPOM",
        startTimeSeconds: start > 0 ? start : undefined,
        watchEndpointMusicSupportedConfigs: { watchEndpointMusicConfig: { musicVideoType: "MUSIC_VIDEO_TYPE_ATV" } },
      },
      commandMetadata: { webCommandMetadata: { url: `/watch?v=${id}&list=PPOM`, rootVe: 3832, webPageType: "WEB_PAGE_TYPE_WATCH" } },
    };
    app.dispatchEvent(new CustomEvent("yt-navigate", { bubbles: true, composed: true, detail: { endpoint } }));
  };
  /** Сайт іще відкриває копію: чужий id у плеєрі – це попередній трек. */
  const busy = (now) => {
    if (now === opening.id) opening.until = 0;
    return Date.now() < opening.until;
  };

  /** Мережа є лише на вигляд: сайтові про це сказали ми. */
  let dead = false;
  let stalledAt = 0;
  /** Мережа зникла посеред завантаженої пісні: щойно запас потоку вичерпано, далі з того ж місця грає копія. */
  const rescue = () => {
    const id = window.__nota.copy();
    const player = document.getElementById("movie_player");
    const media = document.querySelector("video");
    if (!id || !player || !media || !player.getPlayerState || opening.copy || Date.now() < opening.until) return;
    const state = player.getPlayerState();
    if (state !== 1 && state !== 3) {
      stalledAt = 0;
      return;
    }
    const at = media.currentTime;
    if (media.duration && media.duration - at < 3) return;
    stalledAt = state === 3 ? stalledAt || Date.now() : 0;
    let ahead = 0;
    for (let i = 0; i < media.buffered.length; i += 1) if (media.buffered.start(i) <= at + 0.5) ahead = Math.max(ahead, media.buffered.end(i) - at);
    const stuck = stalledAt && Date.now() - stalledAt > 6000;
    if (!stuck && (navigator.onLine || ahead > 1.5)) return;
    stalledAt = 0;
    if (navigator.onLine) {
      dead = true;
      window.dispatchEvent(new Event("offline"));
      setTimeout(() => {
        dead = false;
        if (navigator.onLine) window.dispatchEvent(new Event("online"));
      }, 30000);
    }
    play(id, at);
  };

  /** На завантаженому роботою телефоні сайт інколи відкриває пісню й не вмикає її: стоїть готова, а Nota чекає. */
  const push = () => {
    const player = document.getElementById("movie_player");
    const media = document.querySelector("video");
    if (!opening.pushes || !player || !media || !player.getPlayerState || Date.now() - opening.at < 1500) return;
    const state = player.getPlayerState();
    if (state === 1 || window.__nota.copy() !== opening.id) opening.pushes = 0;
    else if ((state === -1 || state === 5) && media.paused && media.readyState >= 2 && player.getVideoData().video_id === opening.id) {
      opening.pushes -= 1;
      opening.at = Date.now();
      player.playVideo();
    } else if (!opening.copy && !navigator.onLine && state !== 1 && Date.now() - opening.since > 3000) {
      // Мережа зникла, поки пісня відкривалась потоком: починаємо з копії.
      play(opening.id, opening.start);
    }
  };
  /** Поставили на паузу, поки пісня відкривалась: сама вона вже не вмикається. */
  const calm = () => {
    opening.pushes = 0;
  };

  const best = (thumbs) => (thumbs || []).reduce((a, b) => ((b.width || 0) > (a.width || 0) ? b : a), {}).url || "";
  const collect = (all) => {
    const items = new Map();
    const at = (id) => items.get(id) || items.set(id, { id, state: "", bytes: 0, total: 0, expires: 0 }).get(id);
    for (const [key, t] of Object.entries(all.transfer || {})) {
      const item = at(idOf(key));
      item.state = String(t.transferState || "").replace("TRANSFER_STATE_", "").toLowerCase();
      if (t.failureReason) item.reason = String(t.failureReason);
    }
    for (const [key, s] of Object.entries(all.offlineVideoStreams || {})) {
      const id = idOf(key);
      if (!items.has(id)) continue;
      for (const part of s.streamsProgress || []) {
        at(id).bytes += Number(part.numBytesDownloaded) || 0;
        at(id).total += Number(part.numTotalBytes) || 0;
      }
    }
    for (const [key, p] of Object.entries(all.offlineVideoPolicy || {})) {
      const item = items.get(idOf(key));
      if (!item) continue;
      item.expires = Number(p.expirationTimestamp) || 0;
      if (p.action && p.action !== "OFFLINE_VIDEO_POLICY_ACTION_OK") item.denied = true;
    }
    for (const track of Object.values(all.musicTrack || {})) {
      const item = items.get(track.videoId);
      if (!item) continue;
      item.title = track.title || "";
      item.artist = track.artistNames || "";
      item.album = track.albumTitle || "";
      item.duration = Math.round(Number(track.lengthMs) / 1000) || 0;
      item.cover = best(track.thumbnailDetails && track.thumbnailDetails.thumbnails);
    }
    for (const [key, d] of Object.entries(all.downloadStatusEntity || {})) if (d.downloadState === "DOWNLOAD_STATE_USER_DELETED") items.delete(idOf(key));
    return items;
  };

  /** Скільки копій у сховищі сайту: у свій стан він читає їх лише за кілька секунд після запуску. */
  const stored = async () => {
    const base = (await indexedDB.databases()).find((d) => d.name.startsWith("PersistentEntityStoreDb"));
    if (!base) return 0;
    const wait = (request) => new Promise((ok, no) => Object.assign(request, { onsuccess: () => ok(request.result), onerror: () => no(request.error) }));
    const db = await wait(indexedDB.open(base.name));
    try {
      const keys = await wait(db.transaction("EntityStore").objectStore("EntityStore").getAllKeys());
      return keys.filter((key) => /^.{2}[\w-]{11} x/s.test(atob(decodeURIComponent(key)))).length;
    } finally {
      db.close();
    }
  };

  const sent = new Map();
  let seen = null;
  let first = true;
  let asking = false;
  const report = async () => {
    const all = entities();
    if (!all || asking || (all === seen && !first)) return;
    // Порожній стан одразу після запуску ще не означає, що завантажених пісень нема.
    if (first && !Object.keys(all.transfer || {}).length) {
      asking = true;
      const left = await stored().catch(() => 1);
      asking = false;
      if (left) return;
    }
    seen = all;
    const items = collect(all);
    const changed = [];
    for (const [id, item] of items) {
      const text = JSON.stringify(item);
      if (sent.get(id) === text) continue;
      sent.set(id, text);
      changed.push(item);
    }
    const gone = [...sent.keys()].filter((id) => !items.has(id));
    gone.forEach((id) => sent.delete(id));
    if (first || changed.length || gone.length) tell("engine_downloads", { all: first, changed, gone });
    first = false;
  };
  const storage = async () => {
    try {
      const { usage, quota } = await navigator.storage.estimate();
      tell("engine_storage", { usage, quota, persisted: await navigator.storage.persisted() });
    } catch (_) {}
  };

  const run = (action, value) => {
    if (action === "add") add(value);
    else if (action === "pause") video(value, "ACTION_PAUSE");
    else if (action === "remove") signal("DELETE_DOWNLOAD", value);
    else if (action === "clear") signal("DELETE_ALL_DOWNLOADS");
    else if (action === "persist") navigator.storage.persist().then(storage, storage);
    else if (action === "storage") storage();
  };

  // Після повернення мережі сайт перевіряє її один раз і, якщо поспішив, лишається «без інтернету»: завантаження стоять.
  const wake = () => {
    const net = network();
    if (net && navigator.onLine && !dead && !net.isNetworkAvailable()) net.sendNetworkCheckRequest();
  };

  window.__notaOffline = { play, busy, calm, run };
  setInterval(report, 1000);
  setInterval(rescue, 500);
  setInterval(push, 500);
  setInterval(wake, 3000);
})();
