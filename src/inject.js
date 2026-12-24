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
  // During an ad getPlayerState stays at -1 or 1 and ignores a pause, so ask the video itself.
  const stateOf = (p) => {
    const video = isAd(p) ? document.querySelector("video") : null;
    return video ? (video.paused ? 2 : 1) : p.getPlayerState();
  };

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

  const want = { id: "", title: "", length: 0, alias: "", loadedAt: 0, waitFrom: 0, reloads: 0, ended: false, from: 0, lastPosition: 0, lastDuration: 0 };
  let volume = 100;

  const isWanted = (id) => Boolean(id) && (id === want.id || id === want.alias);

  const site = { store: null, tidying: false };

  /** A copy downloaded by YouTube Music itself is started by `engine_offline.js` (only in the phone Nota). */
  const begin = (p, start = 0) => {
    if (want.local && window.__notaOffline) window.__notaOffline.play(want.id, start);
    else p.loadVideoById(want.id, start);
  };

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
  // Sleep timer: a long fade, then a pause. The state stays "playing" because the sound can still be
  // heard; a pause, playback or a new fade simply take over the same `ramp`. 0 – changed their mind:
  // the volume returns.
  let dozing = false;
  const doze = (p, ms) => {
    if (!ms) {
      if (dozing && !fadingOut) ramp(fade, 1, 300);
      dozing = false;
      return;
    }
    dozing = true;
    ramp(fade, 0, ms, () => {
      dozing = false;
      p.pauseVideo();
      setFade(1);
    });
  };
  const pauseSoftly = (p) => {
    dozing = false;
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
    dozing = false;
    fadingOut = false;
    setFade(0);
    p.playVideo();
    ramp(0, 1, 300);
    tick(true);
  };

  let crossfade = 0;
  // Sleep timer "at the end of the track": the sound fades for this many seconds at the
  // end.
  let sleepTail = 0;
  const edgeFade = () => {
    const tail = Math.max(crossfade, sleepTail);
    if (!tail || fadeTimer || fadingOut) return;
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
      let level = head ? Math.min(1, position / head) : 1;
      if (duration) level = Math.min(level, (duration - position) / tail);
      level = Math.max(0, level);
      if (Math.abs(level - fade) > 0.01) setFade(level);
    } catch (_) {}
  };
  setInterval(edgeFade, 100);
  const steady = () => {
    if (!crossfade && !sleepTail && fade !== 1 && !fadeTimer) setFade(1);
  };
  const setCrossfade = (value) => {
    crossfade = Math.max(0, Math.min(12, Number(value) || 0));
    steady();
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
      if (want.local && window.__notaOffline && window.__notaOffline.busy(now.id)) return;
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

      // Fresh load: GeckoView returns the id of the previous track for a moment longer. Leave it
      // alone for the first ~1.2 s, so that a stale id does not cause a needless reload and a
      // pause of the already correct track.
      if (Date.now() - want.loadedAt < 1200) return;

      mute(p);
      if (fresh && want.reloads < 1) {
        want.reloads += 1;
        begin(p);
        return;
      }
      if (state !== 2) p.pauseVideo();
    } catch (_) {}
  };

  // Through the equaliser and other effects the sound is heard slightly later than the player says: without a
  // correction the words of the song would run ahead of it.
  const lag = () => (audio.source && audio.ctx.outputLatency) || 0;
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
      const code = stateOf(p);
      const now = playing(p);
      base.ad = isAd(p);
      if (base.ad) want.waitFrom = Date.now();
      base.videoId = isWanted(now.id) ? want.id : now.id;
      if (want.ended && isWanted(now.id) && !base.ad) {
        return { ...base, videoId: want.id, status: "ended", position: want.lastDuration, duration: want.lastDuration };
      }
      base.position = Math.max(0, number(p.getCurrentTime()) - lag());
      base.duration = trackDuration(p);
      const cued = code === 5 && isWanted(now.id);
      base.status =
        code === 1 && fadingOut ? "paused" : code === 1 ? "playing" : code === 2 || cued ? "paused" : code === 3 ? "buffering" : code === 0 ? "ended" : "idle";
      if (!base.duration && want.id && !base.ad) base.duration = want.length;
      if (want.ended && want.id && !isWanted(now.id) && !base.ad) {
        return { ...base, videoId: want.id, status: "ended", position: want.lastDuration, duration: want.lastDuration };
      }
      const stuck = want.id && code === -1 && !base.ad && Math.abs(base.position - want.from) < 0.5 && Date.now() - want.waitFrom > 12000;
      // The track was loaded, but the page never recognised it and started nothing (not
      // playing, not buffering, no duration) – that is a loading error, not a pause by the
      // user.
      const stalled = want.id && !base.ad && !isWanted(now.id) && !want.lastDuration && code !== 1 && code !== 3 && Date.now() - want.loadedAt > 12000;
      if (stuck || stalled) {
        base.status = "error";
        const told = ((p.getPlayerResponse && p.getPlayerResponse()) || {}).playabilityStatus || {};
        base.reason = [stuck ? "не почав грати" : "сторінка не прийняла трек", `код ${code}`, `на сторінці ${now.id || "нічого"}`, told.status, told.reason].filter(Boolean).join(", ");
      }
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

  const load = (p, id, title, length, start = 0, paused = false, local = false) => {
    const now = Date.now();
    Object.assign(want, { id, title, length, local, alias: "", loadedAt: now, waitFrom: now, reloads: 0, ended: false, from: start, lastPosition: start, lastDuration: 0 });
    // The pause is still fading (250 ms) while another track is being started: its end must
    // not stop the new one.
    clearInterval(fadeTimer);
    fadeTimer = 0;
    fadingOut = false;
    fade = 1;
    tidyQueue();
    applyVolume();
    if (paused) p.cueVideoById(id, start);
    else begin(p, start);
  };

  // `gains` – band gains in dB, or null when the equaliser is off; the sender of the command knows the
  // presets.
  const audio = { ctx: null, source: null, comp: null, makeup: null, video: null, compressor: false, gains: null, bands: null, pre: null, normalize: false, norm: null, effect: "none", fx: null, analyser: null };
  const BAND_HZ = [60, 170, 500, 1500, 5000, 12000];
  const EFFECTS = {
    underwater: (ctx) => {
      const input = new BiquadFilterNode(ctx, { type: "lowpass", frequency: 520, Q: 2 });
      const soft = new BiquadFilterNode(ctx, { type: "lowpass", frequency: 900 });
      const output = new GainNode(ctx, { gain: 1.3 });
      const wave = new OscillatorNode(ctx, { frequency: 0.25 });
      wave.connect(new GainNode(ctx, { gain: 180 })).connect(input.frequency);
      input.connect(soft).connect(output);
      wave.start();
      return { input, output, wave };
    },
    hall: (ctx) => {
      const length = Math.round(ctx.sampleRate * 2.4);
      const buffer = ctx.createBuffer(2, length, ctx.sampleRate);
      for (let channel = 0; channel < 2; channel++) {
        const data = buffer.getChannelData(channel);
        for (let i = 0; i < length; i++) data[i] = (Math.random() * 2 - 1) * Math.pow(1 - i / length, 3);
      }
      const input = new GainNode(ctx, { gain: 1 });
      const output = new GainNode(ctx, { gain: 1 });
      input.connect(new GainNode(ctx, { gain: 0.7 })).connect(output);
      input.connect(new ConvolverNode(ctx, { buffer })).connect(new GainNode(ctx, { gain: 0.45 })).connect(output);
      return { input, output };
    },
    orbit: (ctx) => {
      const pan = new StereoPannerNode(ctx);
      const wave = new OscillatorNode(ctx, { frequency: 0.12 });
      wave.connect(new GainNode(ctx, { gain: 0.85 })).connect(pan.pan);
      wave.start();
      return { input: pan, output: pan, wave };
    },
    phone: (ctx) => {
      const input = new BiquadFilterNode(ctx, { type: "highpass", frequency: 400 });
      const top = new BiquadFilterNode(ctx, { type: "lowpass", frequency: 3200 });
      const output = new BiquadFilterNode(ctx, { type: "peaking", frequency: 1600, gain: 4 });
      input.connect(top).connect(output);
      return { input, output };
    },
  };
  // Band gains; the level before them is lowered by the greatest boost so that the sound
  // does not clip.
  const tuneEq = () => {
    const now = audio.ctx.currentTime;
    audio.bands.forEach((band, i) => band.gain.setTargetAtTime(audio.gains[i], now, 0.02));
    audio.pre.gain.setTargetAtTime(Math.pow(10, -Math.max(0, ...audio.gains) / 20), now, 0.02);
  };
  // Normalisation: YouTube gives the track loudness in `loudnessDb` – compensate for it so that all tracks
  // sound at the same level.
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
    for (const node of [audio.source, audio.norm, audio.pre, ...audio.bands, audio.fx && audio.fx.output, audio.comp, audio.makeup]) if (node) node.disconnect();
    let tail = audio.source;
    if (audio.norm) {
      tail.connect(audio.norm);
      tail = audio.norm;
      updateNorm();
    }
    if (audio.gains) {
      tuneEq();
      tail.connect(audio.pre);
      tail = audio.pre;
      for (const band of audio.bands) {
        tail.connect(band);
        tail = band;
      }
    }
    if (audio.fx) {
      tail.connect(audio.fx.input);
      tail = audio.fx.output;
    }
    if (audio.compressor) {
      tail.connect(audio.comp);
      audio.comp.connect(audio.makeup);
      tail = audio.makeup;
    }
    tail.connect(audio.analyser);
    tail.connect(audio.ctx.destination);
  };
  // A second `createMediaElementSource` for the same element throws, so the sources are remembered.
  const sources = new WeakMap();
  const sourceOf = (ctx, video) => {
    let source = sources.get(video);
    if (source) return source;
    source = ctx.createMediaElementSource(video);
    sources.set(video, source);
    for (const name of ["seeking", "waiting", "play"]) video.addEventListener(name, () => ctx.state !== "running" && ctx.resume().catch(() => {}));
    for (const name of ["loadeddata", "playing"]) video.addEventListener(name, updateNorm);
    return source;
  };
  const soundGraph = () => {
    const video = document.querySelector("video");
    if (!video) return;
    if (audio.video !== video) {
      try {
        const ctx = context();
        audio.source = sourceOf(ctx, video);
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
          audio.analyser = new AnalyserNode(ctx, { fftSize: 2048, smoothingTimeConstant: 0.75 });
          audio.norm = ctx.createGain();
          audio.norm.gain.value = 1;
          audio.bands = BAND_HZ.map((frequency, i) => {
            const type = i === 0 ? "lowshelf" : i === BAND_HZ.length - 1 ? "highshelf" : "peaking";
            return new BiquadFilterNode(ctx, { type, frequency, Q: 0.9 });
          });
        }
      } catch (_) {
        return;
      }
    }
    route();
  };
  // The settings may have arrived before the video element, or the page created a new one.
  const keepGraph = () => {
    const wanted = audio.source || audio.gains || audio.fx || audio.compressor || audio.normalize;
    if (wanted && audio.video !== document.querySelector("video")) soundGraph();
  };
  const setAudio = (key, value) => {
    audio[key] = Boolean(value);
    if (audio[key] || audio.source) soundGraph();
    if (key === "normalize") updateNorm();
  };
  const setEq = (value) => {
    const live = audio.source && audio.gains && audio.video === document.querySelector("video");
    audio.gains = Array.isArray(value) ? BAND_HZ.map((_, i) => Math.max(-12, Math.min(12, Number(value[i]) || 0))) : null;
    if (live && audio.gains) tuneEq();
    else if (audio.gains || audio.source) soundGraph();
  };
  const setEffect = (value) => {
    const name = Object.hasOwn(EFFECTS, value) ? value : "none";
    if (name === audio.effect) return;
    const old = audio.fx;
    audio.fx = name === "none" ? null : EFFECTS[name](context());
    audio.effect = name;
    if (old) {
      old.output.disconnect();
      if (old.wave) old.wave.stop();
    }
    soundGraph();
  };

  const SPECTRUM_BARS = 48;
  let spectrumTimer = 0;
  let spectrumUntil = 0;
  // The interface repeats the request while it shows the spectrum; without a new request
  // the stream stops by itself.
  const watchSpectrum = () => {
    spectrumUntil = Date.now() + 5000;
    if (spectrumTimer) return;
    soundGraph();
    if (!audio.analyser) return;
    const bytes = new Uint8Array(audio.analyser.frequencyBinCount);
    const width = audio.ctx.sampleRate / audio.analyser.fftSize;
    const edge = (i) => Math.floor((40 * Math.pow(400, i / SPECTRUM_BARS)) / width);
    spectrumTimer = setInterval(() => {
      if (Date.now() > spectrumUntil) {
        clearInterval(spectrumTimer);
        spectrumTimer = 0;
        return;
      }
      audio.analyser.getByteFrequencyData(bytes);
      const bins = Array.from({ length: SPECTRUM_BARS }, (_, i) => Math.max(...bytes.subarray(edge(i), Math.max(edge(i) + 1, edge(i + 1)))));
      invoke("engine_spectrum", { bins });
    }, 50);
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
          if (id) load(p, id, title, length, length ? Math.min(start, Math.max(0, length - 1)) : start, spec.paused === true, spec.local === true);
          break;
        }
        case "play":
          if (foreign && !isAd(p)) load(p, want.id, want.title, want.length, 0, false, want.local);
          else playSoftly(p);
          break;
        case "pause":
          if (window.__notaOffline) window.__notaOffline.calm();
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
          const state = stateOf(p);
          if ((state === 1 || state === 3) && !fadingOut) pauseSoftly(p);
          else if (foreign && !isAd(p)) load(p, want.id, want.title, want.length, 0, false, want.local);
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
        case "doze":
          doze(p, Number(value) || 0);
          break;
        case "sleep-tail":
          sleepTail = Number(value) || 0;
          steady();
          break;
        case "compressor":
        case "normalize":
          setAudio(action, value);
          break;
        case "eq":
          setEq(value);
          break;
        case "effect":
          setEffect(value);
          break;
        case "spectrum":
          watchSpectrum();
          return;
      }
    } catch (_) {}
    setTimeout(() => tick(true), 120);
  };

  const METHODS = ["page", "search", "moods", "suggestions", "radio", "track", "artistSongs", "audioVersion", "library", "releases", "stats", "rating", "rate", "lyrics", "playlists", "playlistAdd", "playlistCreate", "artistReleases", "librarySave", "home"];
  const rpc = async (id, method, args) => {
    try {
      if (!METHODS.includes(method)) throw new Error(notaApi.say("невідомий запит"));
      const data = await notaApi[method](...(Array.isArray(args) ? args : []));
      invoke("engine_reply", { id, ok: true, data });
    } catch (error) {
      invoke("engine_reply", { id, ok: false, data: String((error && error.message) || error) });
    }
  };

  window.__nota = { cmd, rpc, store: () => site.store, copy: () => (want.local ? want.id : "") };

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
          if (!(event.target instanceof HTMLMediaElement)) return;
          keepGraph();
          tick(true);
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
