// Replaces `engine_api.js` in the local files window (`local.rs`): `inject.js` sees a player with the
// same methods as the site's #movie_player, but underneath is an ordinary <video> with a file from the
// notalocal protocol.
const notaApi = (() => {
  const attach = () => {
    const p = document.getElementById("movie_player");
    const media = p.firstElementChild;
    let id = "";
    let broken = false;
    const open = (next, start) => {
      id = next;
      broken = false;
      media.src = `/file/${next}`;
      media.currentTime = start || 0;
    };
    Object.assign(p, {
      getVideoData: () => ({ video_id: id, title: "" }),
      getDuration: () => media.duration,
      getCurrentTime: () => (broken ? 0 : media.currentTime),
      getPlayerState: () => (!id || broken ? -1 : media.ended ? 0 : media.paused ? 2 : media.readyState < 3 ? 3 : 1),
      isMuted: () => media.muted,
      mute: () => (media.muted = true),
      unMute: () => (media.muted = false),
      setVolume: (value) => (media.volume = value / 100),
      cueVideoById: open,
      loadVideoById: (next, start) => {
        open(next, start);
        p.playVideo();
      },
      playVideo: () => media.play().catch(() => {}),
      pauseVideo: () => media.pause(),
      seekTo: (time) => (media.currentTime = time),
      stopVideo: () => {
        id = "";
        media.removeAttribute("src");
        media.load();
      },
    });
    // There is no site queue here: inject.js does not have to cut the track off just before
    // its end.
    site.store = { getState: () => ({ queue: { items: [], automixItems: [] } }), dispatch() {} };
    // The file is gone or damaged: report "error" at once, not after 12 s of waiting.
    media.addEventListener("error", () => {
      if (!id) return;
      broken = true;
      want.ended = false;
      want.waitFrom = 0;
      tick(true);
    });
  };
  document.addEventListener("DOMContentLoaded", attach, { once: true });
  return { account: () => ({ ready: true, loggedIn: false }), setLang() {}, say: (text) => text };
})();
