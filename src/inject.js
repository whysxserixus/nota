(() => {
  "use strict";
  if (window.top !== window) return;
  if (location.hostname !== "__NOTA_HOST__") return;
  if (window.__nota) return;

  /*__NOTA_API__*/

  const invoke = (command, payload) => {
    try {
      const ipc = window.__TAURI_INTERNALS__;
      if (ipc && typeof ipc.invoke === "function") ipc.invoke(command, payload).catch(() => {});
    } catch (_) {}
  };

  const player = () => {
    const el = document.getElementById("movie_player");
    return el && typeof el.loadVideoById === "function" ? el : null;
  };
  const number = (value) => (Number.isFinite(value) && value > 0 ? value : 0);
  const isAd = (p) => p.classList.contains("ad-showing") || p.classList.contains("ad-interrupting");

  const trackDuration = (p) => {
    let length = number(p.getDuration());
    try {
      const end = number(p.getProgressState().seekableEnd);
      if (end && end < length) length = end;
    } catch (_) {}
    try {
      const response = p.getPlayerResponse && p.getPlayerResponse();
      const declared = number(Number(response && response.videoDetails && response.videoDetails.lengthSeconds));
      if (declared && length > declared + 1) length = declared;
    } catch (_) {}
    return length;
  };

  const playing = (p) => {
    try {
      const data = p.getVideoData ? p.getVideoData() : null;
      return { id: (data && data.video_id) || "", title: (data && data.title) || "" };
    } catch (_) {
      return { id: "", title: "" };
    }
  };

  const norm = (text) =>
    String(text || "")
      .toLowerCase()
      .replace(/[([{][^)\]}]*[)\]}]/g, " ")
      .replace(/[^\p{L}\p{N}]+/gu, " ")
      .trim();
  const sameSong = (a, b) => {
    const x = norm(a);
    const y = norm(b);
    return Boolean(x && y && (x === y || x.includes(y) || y.includes(x)));
  };

  const want = { id: "", title: "", length: 0, alias: "", loadedAt: 0, waitFrom: 0, reloads: 0, ended: false, lastPosition: 0, lastDuration: 0 };
  let volume = 100;

  const isWanted = (id) => Boolean(id) && (id === want.id || id === want.alias);

  const site = { store: null, tidying: false };

  const tidyQueue = () => {
    const store = site.store;
    if (!store || site.tidying || !want.id) return;
    site.tidying = true;
    try {
      const queue = store.getState().queue || {};
      if (queue.items && queue.items.length) store.dispatch({ type: "RESET_ITEMS", payload: [] });
      if (queue.automixItems && queue.automixItems.length) {
        store.dispatch({
          type: "REPLACE_AUTOMIX_ITEMS",
          payload: { automixItems: [], nextQueueItemId: queue.nextQueueItemId || 0, shouldAssignIds: false },
        });
      }
      if (queue.autoplay) store.dispatch({ type: "SET_AUTOPLAY_ENABLED", payload: false });
      if (queue.repeatMode && queue.repeatMode !== "NONE") store.dispatch({ type: "SET_REPEAT", payload: "NONE" });
    } catch (_) {
    } finally {
      site.tidying = false;
    }
  };

  {
    const set = Map.prototype.set;
    const hooked = function (key, value) {
      try {
        const store = !site.store && key && typeof key === "object" && key.name === "STATE_STORE_TOKEN" && value && value.store;
        if (store && typeof store.getState === "function" && typeof store.dispatch === "function" && typeof store.subscribe === "function") {
          site.store = store;
          store.subscribe(tidyQueue);
          restore();
        }
      } catch (_) {}
      return set.call(this, key, value);
    };
    const restore = () => {
      if (Map.prototype.set === hooked) Map.prototype.set = set;
    };
    Map.prototype.set = hooked;
    window.addEventListener("load", () => setTimeout(restore, 30000), { once: true });
  }

  let gain = 1;
  let curved = false;
  {
    const native = Object.getOwnPropertyDescriptor(HTMLMediaElement.prototype, "volume");
    const asked = new WeakMap();
    if (native && native.get && native.set && native.configurable) {
      Object.defineProperty(HTMLMediaElement.prototype, "volume", {
        configurable: true,
        enumerable: native.enumerable,
        get() {
          return asked.has(this) ? asked.get(this) : native.get.call(this);
        },
        set(value) {
          const v = Number(value);
          native.set.call(this, v >= 0 && v <= 1 ? v * gain : value);
          asked.set(this, v);
        },
      });
      curved = true;
    }
  }

  const sameLength = (p) => {
    try {
      const response = p.getPlayerResponse && p.getPlayerResponse();
      const seconds = number(Number(response && response.videoDetails && response.videoDetails.lengthSeconds));
      return Boolean(want.length && seconds && Math.abs(seconds - want.length) <= 3);
    } catch (_) {
      return false;
    }
  };

  const mute = (p) => {
    try {
      if (!p.isMuted()) p.mute();
    } catch (_) {}
  };
  const unmute = (p) => {
    try {
      if (p.isMuted()) applyVolume();
    } catch (_) {}
  };

  const applyVolume = () => {
    gain = Math.pow(volume / 100, 3) * fade;
    for (const media of document.querySelectorAll("video, audio")) {
      try {
        media.volume = media.volume;
      } catch (_) {}
    }
    const p = player();
    if (!p) return;
    try {
      if (p.isMuted && p.isMuted()) p.unMute();
      p.setVolume(curved ? 100 : Math.round(gain * 100));
    } catch (_) {}
  };

  let fade = 1;
  let fadeTimer = 0;
  let fadingOut = false;
  const setFade = (value) => {
    fade = value;
    gain = Math.pow(volume / 100, 3) * fade;
    for (const media of document.querySelectorAll("video, audio")) {
      try {
        media.volume = media.volume;
      } catch (_) {}
    }
  };
  const ramp = (from, to, ms, done) => {
    clearInterval(fadeTimer);
    fadeTimer = 0;
    if (!curved) {
      setFade(to);
      if (done) done();
      return;
    }
    const startedAt = performance.now();
    setFade(from);
    fadeTimer = setInterval(() => {
      const k = Math.min(1, (performance.now() - startedAt) / ms);
      setFade(from + (to - from) * k);
      if (k < 1) return;
      clearInterval(fadeTimer);
      fadeTimer = 0;
      if (done) done();
    }, 16);
  };
  const pauseSoftly = (p) => {
    fadingOut = true;
    tick(true);
    ramp(fade, 0, 250, () => {
      fadingOut = false;
      try {
        p.pauseVideo();
      } catch (_) {}
      setFade(1);
    });
  };
  const playSoftly = (p) => {
    fadingOut = false;
    setFade(0);
    p.playVideo();
    ramp(0, 1, 300);
    tick(true);
  };

  let crossfade = 0;
  const edgeFade = () => {
    if (!crossfade || fadeTimer || fadingOut) return;
    const p = player();
    if (!p) return;
    try {
      if (isAd(p) || !want.id || !isWanted(playing(p).id)) {
        if (fade !== 1) setFade(1);
        return;
      }
      if (p.getPlayerState() !== 1) return;
      const position = number(p.getCurrentTime());
      const duration = trackDuration(p);
      const head = Math.min(crossfade, 2);
      let level = Math.min(1, position / head);
      if (duration) level = Math.min(level, (duration - position) / crossfade);
      level = Math.max(0, level);
      if (Math.abs(level - fade) > 0.01) setFade(level);
    } catch (_) {}
  };
  setInterval(edgeFade, 100);
  const setCrossfade = (value) => {
    crossfade = Math.max(0, Math.min(12, Number(value) || 0));
    if (!crossfade && fade !== 1 && !fadeTimer) setFade(1);
  };

  const siteQuiet = () => {
    try {
      const queue = site.store && site.store.getState().queue;
      return Boolean(queue && !(queue.items || []).length && !(queue.automixItems || []).length && !queue.autoplay);
    } catch (_) {
      return false;
    }
  };

  let endTimer = 0;
  const stopAtEnd = (p, remaining) => {
    if (endTimer || want.ended || remaining > 1.2 || p.getPlayerState() !== 1) return;
    const token = want.loadedAt;
    endTimer = setTimeout(() => {
      endTimer = 0;
      try {
        if (want.loadedAt !== token || !isWanted(playing(p).id)) return;
        const left = trackDuration(p) - number(p.getCurrentTime());
        if (left > 0.3) return;
        mute(p);
        p.pauseVideo();
        want.ended = true;
        tick(true);
      } catch (_) {}
    }, Math.max(0, (remaining - 0.08) * 1000));
  };

  const guard = () => {
    const p = player();
    if (!p || !want.id) return;
    try {
      const now = playing(p);
      if (!now.id || isAd(p)) return;
      const state = p.getPlayerState();

      if (isWanted(now.id)) {
        if (state === 0) want.ended = true;
        const duration = trackDuration(p);
        if (duration) {
          want.lastPosition = number(p.getCurrentTime());
          want.lastDuration = duration;
          const remaining = duration - want.lastPosition;
          const trim = !siteQuiet();
          if (trim && state === 1 && remaining <= 0.3) mute(p);
          else if (!want.ended && remaining > 0.5) unmute(p);
          if (trim) stopAtEnd(p, remaining);
        }
        return;
      }

      const nearEnd = want.lastDuration && want.lastPosition >= want.lastDuration - 3;
      const played = want.lastDuration && Date.now() - want.loadedAt >= 20000 && !sameSong(now.title, want.title);
      if (!want.ended && (nearEnd || played)) want.ended = true;
      if (want.ended) {
        mute(p);
        if (state !== 2) p.pauseVideo();
        return;
      }

      const fresh = Date.now() - want.loadedAt < 20000 && !want.lastDuration;
      if (sameSong(now.title, want.title) || (fresh && want.reloads >= 1 && sameLength(p))) {
        want.alias = now.id;
        return;
      }

      // Свіже завантаження: GeckoView ще мить віддає id попереднього треку. Не чіпаємо його
      // перші ~1.2 с, щоб застарілий id не спричинив зайвий reload і паузу вже коректного треку.
      if (Date.now() - want.loadedAt < 1200) return;

      mute(p);
      if (fresh && want.reloads < 1) {
        want.reloads += 1;
        p.loadVideoById(want.id);
        return;
      }
      if (state !== 2) p.pauseVideo();
    } catch (_) {}
  };

  const read = () => {
    const p = player();
    const base = {
      ready: Boolean(p) && notaApi.account().ready,
      loggedIn: notaApi.account().loggedIn,
      videoId: "",
      position: 0,
      duration: 0,
      status: "idle",
      ad: false,
    };
    if (!p) return base;
    try {
      const code = p.getPlayerState();
      const now = playing(p);
      base.ad = isAd(p);
      if (base.ad) want.waitFrom = Date.now();
      base.videoId = isWanted(now.id) ? want.id : now.id;
      if (want.ended && isWanted(now.id) && !base.ad) {
        return { ...base, videoId: want.id, status: "ended", position: want.lastDuration, duration: want.lastDuration };
      }
      base.position = number(p.getCurrentTime());
      base.duration = trackDuration(p);
      const cued = code === 5 && isWanted(now.id);
      base.status =
        code === 1 && fadingOut ? "paused" : code === 1 ? "playing" : code === 2 || cued ? "paused" : code === 3 ? "buffering" : code === 0 ? "ended" : "idle";
      if (!base.duration && want.id && !base.ad) base.duration = want.length;
      if (want.ended && want.id && !isWanted(now.id) && !base.ad) {
        return { ...base, videoId: want.id, status: "ended", position: want.lastDuration, duration: want.lastDuration };
      }
      const stuck = want.id && code === -1 && !base.ad && base.position === 0 && Date.now() - want.waitFrom > 12000;
      // Трек завантажено, але сторінка так і не впізнала його й нічого не почала грати (не грає,
      // не буферизує, без тривалості) – це помилка завантаження, а не пауза користувача.
      const stalled = want.id && !base.ad && !isWanted(now.id) && !want.lastDuration && code !== 1 && code !== 3 && Date.now() - want.loadedAt > 12000;
      if (stuck || stalled) base.status = "error";
    } catch (_) {}
    return base;
  };

  const audioOnly = () => {
    const video = document.querySelector("video");
    const tracks = video && video.videoTracks;
    if (!tracks) return;
    for (let i = 0; i < tracks.length; i += 1) if (tracks[i].selected) tracks[i].selected = false;
  };

  let lastKey = "";
  let lastSentAt = 0;
  const tick = (force) => {
    audioOnly();
    guard();
    const state = read();
    const key = [state.ready, state.loggedIn, state.videoId, state.status, state.ad, Math.round(state.duration)].join("|");
    const now = Date.now();
    const due = now - lastSentAt >= (state.status === "playing" ? 1000 : 3000);
    if (force || key !== lastKey || due) {
      lastKey = key;
      lastSentAt = now;
      invoke("engine_state", { state });
    }
  };

  const load = (p, id, title, length, start = 0, paused = false) => {
    const now = Date.now();
    Object.assign(want, { id, title, length, alias: "", loadedAt: now, waitFrom: now, reloads: 0, ended: false, lastPosition: start, lastDuration: 0 });
    tidyQueue();
    applyVolume();
    if (paused) p.cueVideoById(id, start);
    else p.loadVideoById(id, start);
  };

  const audio = { ctx: null, source: null, comp: null, makeup: null, video: null, compressor: false, eq: "off", bands: null, pre: null, custom: [0, 0, 0, 0], normalize: false, norm: null };
  const EQ = {
    bass: [6, 0, 0, 0],
    vocal: [-2, 2, 4, 1],
  };
  // Підсилення активних смуг: пресет або кастомні значення.
  const eqGains = () => (audio.eq === "custom" ? audio.custom : EQ[audio.eq]);
  // Нормалізація: YouTube дає гучність треку в `loudnessDb` – компенсуємо, щоб усі треки звучали на одному рівні.
  const updateNorm = () => {
    if (!audio.norm) return;
    let db = 0;
    try {
      const cfg = player().getPlayerResponse().playerConfig.audioConfig;
      db = Number(cfg.loudnessDb != null ? cfg.loudnessDb : cfg.perceptualLoudnessDb) || 0;
    } catch (_) {}
    audio.norm.gain.value = audio.normalize ? Math.max(0.2, Math.min(2, Math.pow(10, -db / 20))) : 1;
  };
  const context = () => {
    audio.ctx = audio.ctx || new AudioContext();
    if (audio.ctx.state === "suspended") audio.ctx.resume().catch(() => {});
    return audio.ctx;
  };
  const route = () => {
    if (!audio.source) return;
    for (const node of [audio.source, audio.norm, audio.pre, ...audio.bands, audio.comp, audio.makeup]) if (node) node.disconnect();
    let tail = audio.source;
    if (audio.norm) {
      tail.connect(audio.norm);
      tail = audio.norm;
      updateNorm();
    }
    const preset = eqGains();
    if (preset) {
      audio.bands.forEach((band, i) => (band.gain.value = preset[i]));
      tail.connect(audio.pre);
      tail = audio.pre;
      for (const band of audio.bands) {
        tail.connect(band);
        tail = band;
      }
    }
    if (audio.compressor) {
      tail.connect(audio.comp);
      audio.comp.connect(audio.makeup);
      tail = audio.makeup;
    }
    tail.connect(audio.ctx.destination);
  };
  const soundGraph = () => {
    const video = document.querySelector("video");
    if (!video) return;
    if (audio.video !== video) {
      try {
        const ctx = context();
        audio.source = ctx.createMediaElementSource(video);
        audio.video = video;
        if (!audio.comp) {
          audio.comp = ctx.createDynamicsCompressor();
          audio.comp.threshold.value = -26;
          audio.comp.knee.value = 24;
          audio.comp.ratio.value = 4;
          audio.comp.attack.value = 0.005;
          audio.comp.release.value = 0.25;
          audio.makeup = ctx.createGain();
          audio.makeup.gain.value = 1.5;
          audio.pre = ctx.createGain();
          audio.pre.gain.value = 0.7;
          audio.norm = ctx.createGain();
          audio.norm.gain.value = 1;
          audio.bands = [
            ["lowshelf", 110],
            ["peaking", 1000],
            ["peaking", 3200],
            ["highshelf", 8000],
          ].map(([type, frequency]) => {
            const band = ctx.createBiquadFilter();
            band.type = type;
            band.frequency.value = frequency;
            band.Q.value = 1;
            return band;
          });
        }
        for (const name of ["seeking", "waiting", "play"]) video.addEventListener(name, () => audio.ctx && audio.ctx.state !== "running" && audio.ctx.resume().catch(() => {}));
        for (const name of ["loadeddata", "playing"]) video.addEventListener(name, updateNorm);
      } catch (_) {
        return;
      }
    }
    route();
  };
  const setAudio = (key, value) => {
    audio[key] = key === "eq" ? (value === "custom" || EQ[value] ? value : "off") : Boolean(value);
    if (audio.compressor || eqGains() || audio.normalize || audio.source) soundGraph();
    if (key === "normalize") updateNorm();
  };
  const setCustomEq = (value) => {
    const gains = Array.isArray(value) ? value : [];
    audio.custom = [0, 1, 2, 3].map((i) => Math.max(-12, Math.min(12, Number(gains[i]) || 0)));
    if (audio.eq === "custom" && audio.source) route();
  };

  const cmd = (action, value) => {
    if (action === "lang") return notaApi.setLang(String(value));
    const p = player();
    if (!p) return;
    try {
      const foreign = want.id && !isWanted(playing(p).id);
      switch (action) {
        case "load": {
          const spec = typeof value === "object" && value ? value : { id: value };
          const id = String(spec.id || "");
          const title = String(spec.title || "");
          const length = number(Number(spec.duration));
          const start = number(Number(spec.start));
          if (id) load(p, id, title, length, length ? Math.min(start, Math.max(0, length - 1)) : start, spec.paused === true);
          break;
        }
        case "play":
          if (foreign) load(p, want.id, want.title, want.length);
          else playSoftly(p);
          break;
        case "pause":
          if (value === "now") {
            clearInterval(fadeTimer);
            fadingOut = false;
            setFade(1);
            p.pauseVideo();
          } else {
            pauseSoftly(p);
          }
          break;
        case "toggle": {
          const state = p.getPlayerState();
          if ((state === 1 || state === 3) && !fadingOut) pauseSoftly(p);
          else if (foreign) load(p, want.id, want.title, want.length);
          else playSoftly(p);
          break;
        }
        case "seek":
          if (Number.isFinite(value) && !foreign) {
            const duration = trackDuration(p);
            const target = duration ? Math.min(Math.max(0, value), duration - 1) : Math.max(0, value);
            want.lastPosition = target;
            audioOnly();
            p.seekTo(target, true);
          }
          break;
        case "volume":
          volume = Math.max(0, Math.min(100, Math.round(Number(value) || 0)));
          applyVolume();
          break;
        case "stop":
          want.id = "";
          want.alias = "";
          p.stopVideo();
          break;
        case "crossfade":
          setCrossfade(value);
          break;
        case "compressor":
        case "eq":
        case "normalize":
          setAudio(action, value);
          break;
        case "eq_custom":
          setCustomEq(value);
          break;
      }
    } catch (_) {}
    setTimeout(() => tick(true), 120);
  };

  const METHODS = ["page", "search", "suggestions", "radio", "audioVersion", "library", "releases", "stats", "rating", "rate", "lyrics", "playlists", "playlistAdd", "playlistCreate", "artistReleases", "librarySave", "home"];
  const rpc = async (id, method, args) => {
    try {
      if (!METHODS.includes(method)) throw new Error(notaApi.say("невідомий запит"));
      const data = await notaApi[method](...(Array.isArray(args) ? args : []));
      invoke("engine_reply", { id, ok: true, data });
    } catch (error) {
      invoke("engine_reply", { id, ok: false, data: String((error && error.message) || error) });
    }
  };

  window.__nota = { cmd, rpc };

  const claimMediaKeys = () => {
    const session = navigator.mediaSession;
    if (!session || typeof session.setActionHandler !== "function") return;
    try {
      session.setActionHandler("nexttrack", () => invoke("engine_media", { action: "next" }));
      session.setActionHandler("previoustrack", () => invoke("engine_media", { action: "previous" }));
    } catch (_) {}
  };

  const start = () => {
    for (const name of ["ended", "loadstart", "play", "playing", "pause", "durationchange"]) {
      document.addEventListener(
        name,
        (event) => {
          if (event.target instanceof HTMLMediaElement) tick(true);
        },
        true,
      );
    }
    document.addEventListener(
      "timeupdate",
      (event) => {
        if (event.target instanceof HTMLMediaElement) guard();
      },
      true,
    );
    setInterval(() => {
      tick(false);
      claimMediaKeys();
    }, 500);
    claimMediaKeys();
    tick(true);
  };
  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", start, { once: true });
  } else {
    start();
  }
})();
