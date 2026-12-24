"use strict";

// Hidden page of the Spotify player: the official Web Playback SDK. Reports to Nota what is playing and
// carries out its commands; no queue is kept here – the SDK gets one track at a time (`spotify/sdk.rs`).
(() => {
  const { invoke } = window.__TAURI__.core;
  const send = (kind, data = null) => invoke("spotify_event", { kind, data }).catch(() => {});
  const fail = (code, message = "") => send("error", { code, message: String(message) });
  const idOf = (uri) => String(uri || "").split(":").pop();

  let player = null;
  let token = "";
  let rejected = null;
  let timer = 0;

  // Volume: its own (`gain`), the fade at the end of a track with the next one fading in (`fade.over`
  // seconds) and the sleep timer. The SDK does not play two tracks together, so this is not a crossfade:
  // there is silence between them.
  const STEP = 200;
  const fade = { gain: 1, over: 0, rise: 1, doze: null, sent: 1, at: 0, state: null, timer: 0 };
  const clamp = (value) => Math.min(1, Math.max(0, value));
  function level() {
    const now = performance.now();
    // Between tracks the counter stands still: the volume must not manage to grow during
    // loading.
    const passed = Math.min(2 * STEP, now - fade.at);
    fade.at = now;
    const { state } = fade;
    let volume = 1;
    if (state && fade.over && state.duration > fade.over * 3000) {
      const left = (state.duration - state.position - (state.paused ? 0 : now - state.seen)) / 1000;
      // A track that faded out starts the next one from silence: `rise` stays where the end
      // stopped it.
      fade.rise = Math.min(clamp(left / fade.over), fade.rise + passed / (fade.over * 1000));
      volume = fade.rise;
    } else {
      fade.rise = 1;
    }
    if (fade.doze) volume *= clamp(1 - (now - fade.doze.from) / fade.doze.ms);
    return fade.gain * volume * volume;
  }
  function applyVolume() {
    clearTimeout(fade.timer);
    if (!player) return;
    const volume = level();
    if (Math.abs(volume - fade.sent) > 0.002 || (volume === 0 && fade.sent)) player.setVolume((fade.sent = volume));
    if (fade.state && !fade.state.paused && (fade.over || fade.doze)) fade.timer = setTimeout(applyVolume, STEP);
  }
  function hear(state) {
    fade.state = state && { paused: state.paused, position: state.position, duration: state.duration, seen: performance.now() };
    // The sleep timer paused: the next "play" sounds at full volume.
    if (fade.doze && (!state || state.paused)) fade.doze = null;
    applyVolume();
  }

  const brief = (state) => {
    const { current_track: track, previous_tracks: previous } = state.track_window;
    return {
      id: (track && (track.id || idOf(track.uri))) || "",
      linked: (track && track.linked_from && (track.linked_from.id || idOf(track.linked_from.uri))) || "",
      title: (track && track.name) || "",
      previous: (previous || []).map((t) => t.id || idOf(t.uri)),
      paused: Boolean(state.paused),
      loading: Boolean(state.loading),
      position: state.position || 0,
      duration: state.duration || 0,
    };
  };
  // Events arrive only on changes, while the position is needed every second during
  // playback.
  const report = (state) => {
    clearTimeout(timer);
    hear(state);
    if (state && !state.paused) timer = setTimeout(poll, 1000);
    return send("state", state ? brief(state) : null);
  };
  const poll = async () => {
    try {
      report(await player.getCurrentState());
    } catch (_) {
      timer = setTimeout(poll, 1000);
    }
  };

  const commands = {
    play: () => player.resume(),
    pause: () => player.pause(),
    seek: (ms) => {
      fade.rise = 1;
      return player.seek(ms);
    },
    volume: (gain) => {
      fade.gain = gain;
      applyVolume();
    },
    fade: (seconds) => {
      fade.over = seconds;
      applyVolume();
    },
    doze: (ms) => {
      fade.doze = ms ? { from: performance.now(), ms } : null;
      applyVolume();
    },
    // Silences this very track: if another one is already playing, the command came too
    // late.
    hush: async (id) => {
      const state = await player.getCurrentState();
      if (state && !state.paused && brief(state).id === id) await player.pause();
    },
  };
  window.__spotify = {
    cmd: async (action, value) => {
      if (!player || !commands[action]) return;
      try {
        await commands[action](value);
      } catch (error) {
        fail("playback", error && error.message);
      }
    },
  };

  const checkDrm = async () => {
    const audio = [{ contentType: 'audio/mp4; codecs="mp4a.40.2"' }];
    try {
      const access = await navigator.requestMediaKeySystemAccess("com.widevine.alpha", [{ initDataTypes: ["cenc"], audioCapabilities: audio }]);
      await access.createMediaKeys();
      send("drm", "ok");
    } catch (error) {
      send("drm", `${error.name}: ${error.message}`);
    }
  };

  window.onSpotifyWebPlaybackSDKReady = () => {
    checkDrm();
    player = new window.Spotify.Player({
      name: "Nota",
      getOAuthToken: async (done) => {
        try {
          token = await invoke("spotify_token", { rejected });
          rejected = null;
          done(token);
        } catch (error) {
          fail("token", error);
        }
      },
    });
    player.addListener("ready", ({ device_id: id }) => send("ready", id));
    player.addListener("not_ready", () => send("not_ready"));
    player.addListener("player_state_changed", report);
    player.addListener("autoplay_failed", () => fail("autoplay"));
    player.addListener("initialization_error", ({ message }) => fail("initialization", message));
    player.addListener("authentication_error", ({ message }) => {
      rejected = token;
      fail("authentication", message);
    });
    player.addListener("account_error", ({ message }) => fail("account", message));
    player.addListener("playback_error", ({ message }) => fail("playback", message));
    player.connect().then(
      // The SDK gives the real reason (`authentication_error`, `account_error`) a little later than
      // the failure itself.
      (ok) => ok || setTimeout(() => fail("connect"), 1500),
      (error) => fail("connect", error),
    );
  };

  const script = document.createElement("script");
  script.src = window.__sdk;
  script.onerror = () => fail("script");
  document.head.append(script);
})();
