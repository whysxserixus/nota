"use strict";

// Схована сторінка плеєра Spotify: офіційний Web Playback SDK. Звітує Nota, що звучить, і виконує її команди;
// чергу тут не ведемо – SDK щоразу отримує один трек (`spotify/sdk.rs`).
(() => {
  const { invoke } = window.__TAURI__.core;
  const send = (kind, data = null) => invoke("spotify_event", { kind, data }).catch(() => {});
  const fail = (code, message = "") => send("error", { code, message: String(message) });
  const idOf = (uri) => String(uri || "").split(":").pop();

  let player = null;
  let token = "";
  let rejected = null;
  let timer = 0;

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
  // Події приходять лише на зміни, а позиція потрібна щосекунди, поки грає.
  const report = (state) => {
    clearTimeout(timer);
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
    seek: (ms) => player.seek(ms),
    volume: (gain) => player.setVolume(gain),
    // Глушить саме цей трек: якщо вже грає інший, команда запізнилась.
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
      // Справжню причину (`authentication_error`, `account_error`) SDK каже трохи пізніше за саму відмову.
      (ok) => ok || setTimeout(() => fail("connect"), 1500),
      (error) => fail("connect", error),
    );
  };

  const script = document.createElement("script");
  script.src = window.__sdk;
  script.onerror = () => fail("script");
  document.head.append(script);
})();
