"use strict";

// Hidden page of the Spotify player on the phone: the official Web Playback SDK. Reports to Nota what is
// playing and carries out its commands; no queue is kept here – the SDK gets one track at a time. Counterpart
// of ui/spotify-player.js on the PC.
(() => {
  const home = location.pathname;
  const send = (kind, data = null) => fetch(`${home}event`, { method: "POST", body: JSON.stringify([kind, data]) }).catch(() => {});
  const fail = (code, message = "") => send("error", { code, message: String(message) });
  const sleep = (ms) => new Promise((done) => setTimeout(done, ms));
  const idOf = (uri) => String(uri || "").split(":").pop();

  let player = null;
  let rejected = false;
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
  // Events arrive only on changes, while the position is needed every second during
  // playback.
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
    // Silences this very track: if another one is already playing, the command came too
    // late.
    hush: async (id) => {
      const state = await player.getCurrentState();
      if (state && !state.paused && brief(state).id === id) await player.pause();
    },
  };
  const obey = async () => {
    for (;;) {
      try {
        const reply = await fetch(`${home}next`, { cache: "no-store" });
        if (!reply.ok) return;
        for (const [action, value] of await reply.json()) if (player && commands[action]) await commands[action](value);
      } catch (error) {
        fail("command", error && error.message);
        await sleep(1000);
      }
    }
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
      name: "Nota (телефон)",
      volume: 1,
      getOAuthToken: async (done) => {
        const reply = await fetch(`${home}token${rejected ? "?rejected" : ""}`, { cache: "no-store" }).catch(() => null);
        rejected = false;
        if (reply && reply.ok) done(await reply.text());
        else fail("token");
      },
    });
    player.addListener("ready", ({ device_id: id }) => send("ready", id));
    player.addListener("not_ready", () => send("not_ready"));
    player.addListener("player_state_changed", report);
    player.addListener("autoplay_failed", () => fail("autoplay"));
    player.addListener("initialization_error", ({ message }) => fail("initialization", message));
    player.addListener("authentication_error", ({ message }) => {
      rejected = true;
      fail("authentication", message);
    });
    player.addListener("account_error", ({ message }) => fail("account", message));
    player.addListener("playback_error", ({ message }) => fail("playback", message));
    player.connect().then(
      // The SDK gives the real reason a little later than the failure itself.
      (ok) => ok || setTimeout(() => fail("connect"), 1500),
      (error) => fail("connect", error),
    );
  };

  obey();
  const script = document.createElement("script");
  script.src = "https://sdk.scdn.co/spotify-player.js";
  script.onerror = () => fail("script");
  document.head.append(script);
})();
