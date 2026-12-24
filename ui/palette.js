"use strict";

// Command palette (Ctrl+K): playback actions, navigation and quick track search in one
// window.
{
  const scrim = $("palette");
  const input = $("palette-input");
  const list = $("palette-list");
  let items = [];
  let active = -1;
  let searchTimer = 0;
  let searchToken = 0;

  const settings = () => $("settings-open").click();

  // Static actions; `when` hides unavailable ones (e.g. without a current track).
  const actions = () => [
    { icon: player.paused ? "play" : "pause", title: player.paused ? t("Відтворити") : t("Пауза"), keys: "play pause відтворити пауза", when: () => player.track, run: () => control("toggle") },
    { icon: "next", title: t("Наступний трек"), keys: "next наступний", when: () => player.track, run: () => control("next") },
    { icon: "prev", title: t("Попередній трек"), keys: "previous попередній", when: () => player.track, run: () => control("previous") },
    { icon: "shuffle", title: t("Перемішати"), keys: "shuffle перемішати", run: () => control("shuffle") },
    { icon: "repeat", title: t("Повтор"), keys: "repeat повтор", run: () => control("repeat") },
    { icon: "heart", title: t("Подобається"), keys: "like подобається лайк", when: () => player.track && !isLocal(player.track), run: () => rateTrack(player.track.videoId, player.rating, player.rating === "LIKE" ? "INDIFFERENT" : "LIKE") },
    { icon: "radio", title: t("Радіо від цього треку"), keys: "radio радіо", when: () => player.track && !isLocal(player.track), run: () => playRadio(player.track) },
    { icon: "playlistAdd", title: t("Додати в плейлист"), keys: "playlist плейлист", when: () => player.track && !isLocal(player.track), run: () => openPlaylists(player.track) },
    { icon: "home", title: t("Головна"), keys: "home головна", run: () => navigate({ name: "home" }) },
    { icon: "search", title: t("Пошук"), keys: "search пошук", run: () => navigate({ name: "search" }) },
    { icon: "library", title: t("Бібліотека"), keys: "library бібліотека", run: () => navigate({ name: "library" }) },
    { icon: "playlistAdd", title: t("Імпорт плейлиста"), keys: "import імпорт spotify csv", when: () => !onPhone, run: () => navigate({ name: "import" }) },
    { icon: "chart", title: t("Статистика"), keys: "stats статистика", run: () => navigate({ name: "stats" }) },
    { icon: "fullscreen", title: t("Зараз грає"), keys: "now зараз грає", when: () => player.track, run: () => (isOpen($("now")) ? closeNow() : openNow()) },
    { icon: "phone", title: t("Міні-плеєр"), keys: "mini міні", run: () => invoke("toggle_mini_player").catch(() => {}) },
    { icon: "refresh", title: onSpotify() ? t("Увімкнути YouTube Music") : t("Увімкнути Spotify"), keys: "service сервіс spotify youtube", run: () => chooseService(onSpotify() ? "youtube" : "spotify") },
    { icon: "listen", title: t("Слухати разом: скопіювати посилання"), keys: "listen along слухати разом посилання link", when: () => !onPhone && listenState.mode !== "guest", run: () => (listenState.mode === "host" ? copyListenLink() : startListen()) },
    { icon: "sleep", title: t("Таймер сну"), keys: "sleep timer сон таймер", run: () => openSleep() },
    { icon: "settings", title: t("Налаштування"), keys: "settings налаштування", run: settings },
  ];

  const render = () => {
    list.replaceChildren(
      ...items.map((item, i) =>
        h(
          "button",
          {
            class: "palette-item" + (i === active ? " active" : ""),
            type: "button",
            role: "option",
            "aria-selected": i === active ? "true" : "false",
            onmousemove: () => setActive(i),
            onclick: () => choose(i),
          },
          item.cover !== undefined ? h("span", { class: "palette-art" }, image(item.cover, 48)) : icon(item.icon),
          h("span", { class: "palette-text" }, h("span", { class: "palette-title", text: item.title }), item.sub ? h("span", { class: "palette-sub", text: item.sub }) : null),
        ),
      ),
    );
    const node = list.children[active];
    if (node) node.scrollIntoView({ block: "nearest" });
  };

  const setActive = (i) => {
    active = i;
    for (let n = 0; n < list.children.length; n += 1) {
      const on = n === i;
      list.children[n].classList.toggle("active", on);
      list.children[n].setAttribute("aria-selected", on ? "true" : "false");
    }
  };

  const build = (query) => {
    const q = query.trim().toLowerCase();
    const acts = actions().filter((a) => (!a.when || a.when()) && (!q || a.title.toLowerCase().includes(q) || a.keys.includes(q)));
    items = acts.map((a) => ({ icon: a.icon, title: a.title, run: a.run }));
    active = items.length ? 0 : -1;
    render();
  };

  const addTracks = (tracks) => {
    const rows = tracks
      .filter((tr) => tr.videoId && !tr.unavailable)
      .slice(0, 6)
      .map((tr) => ({ cover: tr.cover || null, title: tr.title, sub: tr.artist || "", run: () => playRadio(tr) }));
    if (!rows.length) return;
    items = [...items, ...rows];
    if (active < 0) active = 0;
    render();
  };

  const search = (query) => {
    clearTimeout(searchTimer);
    const q = query.trim();
    if (q.length < 2) return;
    const token = (searchToken += 1);
    searchTimer = setTimeout(async () => {
      try {
        const data = onSpotify() ? await spSearch(q, "track") : await yt("search", q);
        if (token === searchToken && isOpen(scrim)) addTracks((onSpotify() ? data.tracks.items : data.tracks) || []);
      } catch (_) {}
    }, onSpotify() ? 700 : 250);
  };

  const choose = (i) => {
    const item = items[i];
    if (!item) return;
    close();
    item.run();
  };

  const open = () => {
    if (isOpen(scrim)) return;
    showAnimated(scrim);
    input.value = "";
    build("");
    input.focus();
  };
  const close = () => {
    clearTimeout(searchTimer);
    searchToken += 1;
    hideAnimated(scrim);
  };

  input.addEventListener("input", () => {
    build(input.value);
    search(input.value);
  });
  input.addEventListener("keydown", (event) => {
    if (event.key === "ArrowDown") {
      event.preventDefault();
      if (items.length) setActive((active + 1) % items.length);
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      if (items.length) setActive((active - 1 + items.length) % items.length);
    } else if (event.key === "Enter") {
      event.preventDefault();
      choose(active);
    } else if (event.key === "Escape") {
      event.preventDefault();
      close();
    }
  });
  scrim.addEventListener("click", (event) => {
    if (event.target === scrim) close();
  });
  window.addEventListener("keydown", (event) => {
    if ((event.ctrlKey || event.metaKey) && !event.altKey && (event.key === "k" || event.key === "K" || event.key === "л" || event.key === "Л")) {
      event.preventDefault();
      isOpen(scrim) ? close() : open();
    }
  });
}
