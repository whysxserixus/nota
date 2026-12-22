"use strict";

(() => {
  const bar = $("pb-progress");
  let active = false;
  const preview = (event) => {
    if (!player.duration) return;
    scrubRatio = ratioFromEvent(event, bar);
    frame();
  };
  bar.addEventListener("pointerdown", (event) => {
    if (!player.duration) return;
    active = true;
    bar.setPointerCapture(event.pointerId);
    preview(event);
  });
  bar.addEventListener("pointermove", (event) => active && preview(event));
  const finish = () => {
    if (!active) return;
    active = false;
    const ratio = scrubRatio;
    scrubRatio = null;
    if (ratio != null) {
      player.position = ratio * player.duration;
      receivedAt = performance.now();
      activeLine = -2;
      control("seek", player.position);
      frame();
    }
  };
  bar.addEventListener("pointerup", finish);
  bar.addEventListener("pointercancel", finish);
})();
$("pb-progress").addEventListener("keydown", (event) => {
  if (!player.duration) return;
  if (event.key === "ArrowRight") control("seek", Math.min(player.duration, position() + 5));
  if (event.key === "ArrowLeft") control("seek", Math.max(0, position() - 5));
});
function setVolume(value) {
  const next = Math.min(100, Math.max(0, Math.round(value)));
  for (const slider of volumeSliders()) {
    slider.value = String(next);
    paintVolume(slider);
  }
  control("volume", next);
}
for (const slider of volumeSliders()) {
  slider.addEventListener("input", () => setVolume(Number(slider.value)));
}
for (const target of [...volumeSliders(), ...document.querySelectorAll(".vol-icon, .now-volume")]) {
  target.addEventListener(
    "wheel",
    (event) => {
      event.preventDefault();
      event.stopPropagation();
      const current = Number($("pb-volume").value);
      const next = Math.min(100, Math.max(0, current + (event.deltaY < 0 ? 5 : -5)));
      if (next !== current) setVolume(next);
    },
    { passive: false },
  );
}
for (const id of ["pb-title", "now-title"]) {
  $(id).addEventListener("click", (event) => {
    if (!player.track) return;
    event.stopPropagation();
    openSong(player.track);
  });
}
// Артист без id (так буває в треках, збережених у черзі й історії раніше): шукаємо його на сторінці альбому,
// а якщо й там нема – відкриваємо пошук за іменем.
async function openTrackArtist(track) {
  let artist = (track.artists || []).find((a) => a.id);
  if (!artist && !onSpotify() && track.album && track.album.id) {
    try {
      const data = await yt("page", track.album.id);
      artist = ((data.header && data.header.artists) || []).find((a) => a.id);
    } catch (_) {}
  }
  closeNow();
  if (artist) navigate({ name: "page", id: artist.id, kind: "artist" });
  else navigate({ name: "search", query: track.artist });
}
for (const id of ["pb-artist", "now-artist"]) {
  $(id).addEventListener("click", (event) => {
    if (!player.track || !player.track.artist) return;
    event.stopPropagation();
    openTrackArtist(player.track);
  });
}

document.addEventListener("keydown", (event) => {
  const typing = event.target instanceof HTMLInputElement;
  if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "k") {
    event.preventDefault();
    searchInput.focus();
    searchInput.select();
    return;
  }
  if (typing) return;
  if (event.code === "Space" && !(event.target instanceof HTMLElement && event.target.closest("button, [role=button]"))) {
    event.preventDefault();
    control("toggle");
  } else if (event.key === "F11") {
    event.preventDefault();
    setFullscreen(!fullscreen);
  } else if (event.key === "Escape" && fullscreen) {
    setFullscreen(false);
  } else if (event.key === "Escape" && !$("now").hidden) {
    closeNow();
  }
});
document.addEventListener("contextmenu", (event) => {
  if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
});

let playerLive = false;
let lyricsLive = false;
let queueLive = false;

listen("player-state", (event) => {
  playerLive = true;
  applyPlayer(event.payload);
});
listen("lyrics", (event) => {
  lyricsLive = true;
  applyLyrics(event.payload);
});
listen("queue", (event) => {
  queueLive = true;
  queue = event.payload;
  renderQueue();
});
listen("account", () => applyAccount(true));
listen("playback-error", (event) =>
  toast({ skip: t("Трек недоступний – пропускаю"), file: t("Файл не знайдено або він пошкоджений") }[event.payload] || t("Не вдалося відтворити – перевір мережу")),
);
listen("lastfm-expired", () => {
  renderLastfm("");
  toast(t("Сесія Last.fm більше не дійсна – підключи Last.fm знову"));
});
listen("history", loadRecent);
loadRecent();

invoke("get_snapshot")
  .then((snapshot) => {
    if (!queueLive) queue = snapshot.queue;
    if (!playerLive) applyPlayer(snapshot.player);
    if (!lyricsLive) applyLyrics(snapshot.lyrics);
  })
  .catch(() => {});

let update = null;
let updateDismissed = "";
let updateStatus = null;
let updateManual = false;
function renderUpdate() {
  const box = $("update");
  box.hidden = !update;
  if (!update) return;
  const install = h("button", { class: "primary", type: "button", text: t("Оновити зараз") });
  install.addEventListener("click", async () => {
    install.disabled = true;
    install.textContent = t("Завантажую оновлення…");
    try {
      await invoke("update_install");
    } catch (error) {
      toast(String(error));
      renderUpdate();
    }
  });
  box.replaceChildren(
    h("strong", { text: t("Вийшла Nota {version}", { version: update.version }) }),
    h("div", { text: t("Оновлення завантажиться, і Nota перезапуститься") }),
    h(
      "div",
      { class: "update-actions" },
      install,
      h("button", { class: "text-btn", type: "button", text: t("Що нового"), onclick: () => invoke("update_open").catch(() => {}) }),
      h("button", { class: "text-btn", type: "button", text: t("Пізніше"), onclick: () => ((updateDismissed = update.version), (update = null), renderUpdate()) }),
    ),
  );
}
function renderUpdateStatus() {
  const status = updateStatus;
  if (!status) return;
  $("update-status").textContent = status.checking
    ? t("Перевіряю оновлення…")
    : status.error
      ? t("Не вдалося перевірити оновлення: {error}", { error: status.error })
      : status.available
        ? t("Вийшла Nota {version}", { version: status.available.version })
        : status.checked
          ? t("Встановлено останню версію – {version}", { version: status.current })
          : t("Версія {version}", { version: status.current });
  $("update-check").disabled = status.checking;
}
function applyUpdate(status) {
  updateStatus = status;
  renderUpdateStatus();
  if (status.checking) return;
  const manual = updateManual;
  updateManual = false;
  const found = status.available;
  if (found && (manual || (found.version !== update?.version && found.version !== updateDismissed))) {
    update = found;
    renderUpdate();
    toast(t("Вийшла Nota {version}", { version: found.version }));
  } else if (manual) {
    toast(status.error ? t("Не вдалося перевірити оновлення: {error}", { error: status.error }) : t("Встановлено останню версію – {version}", { version: status.current }));
  }
}
invoke("update_get").then(applyUpdate).catch(() => {});
listen("update", (event) => applyUpdate(event.payload));
$("update-check").addEventListener("click", () => {
  updateManual = true;
  invoke("update_check")
    .then(applyUpdate)
    .catch((error) => {
      updateManual = false;
      toast(String(error));
    });
});

i18n.onChange(() => {
  const at = receivedAt;
  applyPlayer(player);
  renderUpdate();
  renderUpdateStatus();
  receivedAt = at;
  const account = loggedIn;
  loggedIn = null;
  applyAccount(account);
  renderQueue();
  loadRecent();
  statsFor = "";
  loadStats();
  translation.key = "";
  renderedLyrics = "";
  renderLyrics();
  paintOffset();
  $("now-fullscreen").title = fullscreen ? t("Вийти з повного екрана (F11)") : t("Текст на весь екран (F11)");
  if (privacyState) renderPrivacy(privacyState);
  renderLastfm($("lastfm-button").dataset.user || "");
  if (isOpen($("settings-dialog"))) loadSettings();
  paintServiceSwitch();
  paintSpotify();
  refresh();
});

invoke("service_get")
  .catch(() => "youtube")
  .then((now) => {
    applyService(now, { silent: true });
    if (historyIndex < 0) navigate({ name: "home" });
  });
