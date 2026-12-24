"use strict";

// Playlist import: source (CSV, and for YouTube Music also Spotify) → search in the enabled service → review
// → a new private playlist. The state lives here, not in the page: the search goes on while you browse
// elsewhere. Only the "Create playlist" button writes to the account.
{
  const PAGE = 100;
  const fresh = () => ({ stage: "source", token: 0, name: "", link: "", fromSpotify: false, skipped: 0, cut: 0, rows: [], filter: "all", shown: PAGE, busy: "", done: 0, total: 0, error: "", written: null });
  let job = fresh();
  let tokens = 0;
  let playlists = { items: null, error: "", loading: false };

  const container = () => document.querySelector("[data-import]");
  // The matches, the choices and the title live only here; the summary holds the page while
  // it is on screen.
  pageHolds.push(() => Boolean(job.busy) || (job.stage === "review" && job.rows.length > 0) || (job.stage === "done" && Boolean(container())));
  const count = (n) => `${n} ${plural(n, "трек", "треки", "треків")}`;
  // Two songs may have pointed to the same track: it goes into the playlist once.
  const chosen = () => [...new Set(job.rows.filter((row) => row.on && row.pick).map((row) => row.pick.videoId))];
  const inFilter = {
    all: () => true,
    confident: (row) => row.verdict === "confident",
    doubtful: (row) => row.verdict === "doubtful",
    missing: (row) => row.checked && row.verdict !== "confident" && row.verdict !== "doubtful",
  };

  const reset = () => {
    if (job.busy) invoke("import_cancel").catch(() => {});
    job = fresh();
    render();
  };

  // Source

  async function loadPlaylists() {
    playlists = { items: null, error: "", loading: true };
    render();
    try {
      playlists = { items: await invoke("spotify_playlists"), error: "", loading: false };
    } catch (error) {
      playlists = { items: null, error: String(error), loading: false };
    }
    render();
  }

  async function begin(name, read, extra = {}) {
    job = { ...fresh(), token: ++tokens, name, busy: "read", ...extra };
    const mine = job;
    render();
    try {
      const source = await read(mine.token);
      if (job !== mine) return;
      job.skipped = source.skipped;
      job.cut = source.cut;
      job.rows = source.songs.map((song) => ({ song, checked: false, verdict: null, options: [], pick: null, on: false, open: false }));
      job.stage = "review";
      job.busy = "";
      if (!job.rows.length) job.error = t("У цьому списку немає пісень, які можна перенести.");
      else match(job.rows);
    } catch (error) {
      if (job !== mine) return;
      job = { ...fresh(), error: String(error) };
    }
    render();
  }

  const fromSpotify = (playlist) =>
    begin(playlist.title, (token) => invoke("import_spotify", { id: playlist.id, token }), { fromSpotify: true, link: playlist.id ? `spotify:playlist:${playlist.id}` : "" });
  const fromFile = (file) =>
    begin(file.name.replace(/\.(csv|tsv|txt)$/i, "").replace(/_/g, " ").trim(), async () => invoke("import_csv", new Uint8Array(await file.arrayBuffer())));

  // Search

  async function match(rows) {
    const mine = job;
    const token = (job.token = ++tokens);
    Object.assign(job, { busy: "match", error: "", done: 0, total: rows.length });
    render();
    try {
      const songs = rows.map((row) => [job.rows.indexOf(row), row.song]);
      await invoke("import_match", { songs, token });
    } catch (error) {
      if (job === mine && job.token === token) job.error = t("Пошук зупинився: {error}", { error });
    }
    if (job !== mine || job.token !== token) return;
    job.busy = "";
    render();
  }

  const applyMatch = ({ index, verdict, options }) => {
    const row = job.rows[index];
    if (!row) return;
    job.done += 1;
    Object.assign(row, { checked: true, verdict, options, pick: options.length && verdict !== "missing" ? options[0].track : null, on: verdict === "confident" });
    repaintRow(row);
    paintHead();
  };

  if (!onPhone) {
    listen("import", ({ payload: { token, stage, data } }) => {
      if (token !== job.token) return;
      if (stage === "match") return applyMatch(data);
      job.done = data.done;
      job.total = data.total;
      paintHead();
    });
  }

  // Review

  const trackLine = (track) => [track.artist, track.duration ? formatTime(track.duration) : ""].filter(Boolean).join(" · ");

  function pickTrack(row, track) {
    Object.assign(row, { pick: track, on: true, open: false });
    repaintRow(row);
    paintHead();
  }

  function optionButton(row, track, score) {
    return h(
      "button",
      { class: "im-option" + (row.pick && row.pick.videoId === track.videoId ? " current" : ""), type: "button", onclick: () => pickTrack(row, track) },
      h("span", { class: "track-art" }, image(track.cover, 96)),
      h("span", { class: "im-text" }, h("span", { class: "im-title", text: track.title }), h("span", { class: "im-sub", text: [trackLine(track), track.album && track.album.name].filter(Boolean).join(" · ") })),
      score === undefined ? null : h("span", { class: "im-score", text: `${Math.round(score * 100)}%` }),
    );
  }

  function optionsPanel(row) {
    const list = h("div", { class: "im-options" }, row.options.map((option) => optionButton(row, option.track, option.score)));
    const input = h("input", { class: "pl-input", type: "search", "aria-label": t("Знайти інший трек"), placeholder: t("Знайти інший трек"), spellcheck: "false" });
    input.value = [row.song.artists[0], row.song.title].filter(Boolean).join(" ");
    const search = async (event) => {
      event.preventDefault();
      const query = input.value.trim();
      if (!query) return;
      list.replaceChildren(loadingBox());
      try {
        const found = (await yt("search", query)).tracks.filter((track) => !track.unavailable).slice(0, 8);
        list.replaceChildren(...(found.length ? found.map((track) => optionButton(row, track)) : [h("div", { class: "side-empty", text: t("Нічого не знайшлося") })]));
      } catch (error) {
        list.replaceChildren(h("div", { class: "side-empty", text: String(error) }));
      }
    };
    return h(
      "div",
      { class: "im-panel" },
      list,
      h("form", { class: "sp-row", onsubmit: search }, input, h("button", { class: "secondary", type: "submit" }, icon("search"), t("Знайти"))),
    );
  }

  const badge = (row) => {
    if (!row.checked) return h("span", { class: "im-badge", text: job.busy === "match" ? "…" : t("не перевірено") });
    if (row.verdict === "confident") return h("span", { class: "im-badge good", text: t("збіг") });
    if (row.verdict === "doubtful") return h("span", { class: "im-badge doubt", text: t("перевір") });
    return h("span", { class: "im-badge bad", text: row.verdict ? t("не знайдено") : t("збій пошуку") });
  };

  function rowNode(row) {
    const { song, pick } = row;
    const box = h("input", { type: "checkbox", class: "im-check", "aria-label": t("Перенести цей трек"), disabled: !pick || job.busy === "write" });
    box.checked = Boolean(row.on && pick);
    box.addEventListener("change", () => {
      row.on = box.checked;
      paintHead();
    });
    const original = h(
      "div",
      { class: "im-text" },
      song.spotify
        ? h("span", { class: "im-title link", title: t("Відкрити в Spotify"), text: song.title, onclick: () => openSpotify(`spotify:track:${song.spotify}`) })
        : h("span", { class: "im-title", text: song.title }),
      h("span", { class: "im-sub", text: [song.artists.join(", "), song.duration ? formatTime(song.duration) : ""].filter(Boolean).join(" · ") }),
    );
    const target = pick
      ? h("div", { class: "im-target" }, h("span", { class: "track-art" }, image(pick.cover, 96)), h("div", { class: "im-text" }, h("span", { class: "im-title", text: pick.title }), h("span", { class: "im-sub", text: trackLine(pick) })))
      : h("div", { class: "im-target empty", text: row.checked ? t("Пропущу, якщо не вибереш трек") : "" });
    row.node = h(
      "div",
      { class: "im-row" },
      box,
      original,
      target,
      badge(row),
      h(
        "button",
        {
          class: "icon-btn",
          type: "button",
          title: t("Вибрати інший трек"),
          "aria-label": t("Вибрати інший трек"),
          "aria-expanded": String(row.open),
          disabled: !row.checked || job.busy === "write",
          onclick: () => {
            row.open = !row.open;
            repaintRow(row);
          },
        },
        icon("search"),
      ),
      row.open ? optionsPanel(row) : null,
    );
    return row.node;
  }
  function repaintRow(row) {
    if (row.node && row.node.isConnected) row.node.replaceWith(rowNode(row));
  }

  // Header with the progress and buttons: changes with every track found, so it is drawn no more
  // than once per frame.
  let headFrame = 0;
  function paintHead() {
    if (!headFrame) {
      headFrame = requestAnimationFrame(() => {
        headFrame = 0;
        const box = document.querySelector("[data-import-head]");
        if (box) box.replaceChildren(...headNodes());
      });
    }
  }

  function progress() {
    const label = { read: t("Читаю список…"), match: t("Шукаю в {name}", { name: SERVICE_NAMES[service] }), write: t("Додаю в плейлист") }[job.busy];
    return h(
      "div",
      { class: "im-progress" },
      h("div", { class: "sp-row" }, h("span", { class: "sp-grow", text: job.total ? `${label} – ${job.done} / ${job.total}` : label }), h("button", { class: "text-btn", type: "button", text: t("Скасувати"), onclick: cancel })),
      h("progress", { max: String(job.total || 1), value: job.total ? String(job.done) : null }),
    );
  }
  function cancel() {
    invoke("import_cancel").catch(() => {});
    if (job.busy === "read") {
      job = fresh();
      render();
    }
  }

  function headNodes() {
    if (job.busy) return [progress()];
    const picked = chosen().length;
    const unchecked = job.rows.filter((row) => !row.checked || row.verdict === null);
    const name = h("input", { class: "pl-input", type: "text", maxlength: "150", "aria-label": t("Назва плейлиста"), placeholder: t("Назва плейлиста") });
    name.value = job.name;
    name.addEventListener("input", () => (job.name = name.value));
    return [
      job.error ? h("div", { class: "im-error", role: "alert", text: job.error }) : null,
      unchecked.length ? h("div", { class: "sp-row" }, h("span", { class: "sp-grow", text: t("Не перевірено: {n}", { n: unchecked.length }) }), h("button", { class: "secondary", type: "button", text: t("Дошукати"), onclick: () => match(unchecked) })) : null,
      job.rows.length
        ? h(
            "form",
            {
              class: "sp-row",
              onsubmit: (event) => {
                event.preventDefault();
                write(chosen());
              },
            },
            name,
            h("button", { class: "primary", type: "submit", disabled: !picked }, icon("playlistAdd"), t("Створити плейлист ({n})", { n: picked })),
          )
        : null,
      job.rows.length ? h("p", { class: "sp-note", text: t("До цієї кнопки в акаунт нічого не пишеться. Після неї в {name} з'явиться новий приватний плейлист із позначеними треками.", { name: SERVICE_NAMES[service] }) }) : null,
    ].filter(Boolean);
  }

  // Writing

  async function write(ids, playlist = null) {
    if (needsSpotifyEdit()) return;
    if (!onSpotify() && !loggedIn) {
      showPlaylistDialog(t("Імпорт плейлиста"));
      $("playlist-list").replaceChildren(loginPrompt(t("Плейлист з'явиться в акаунті YouTube Music – щоб його створити, увійди.")));
      return;
    }
    if (!job.name.trim()) return toast(t("Дай плейлисту назву"));
    const mine = job;
    const before = job.written;
    Object.assign(job, { token: ++tokens, busy: "write", error: "", done: 0, total: 0 });
    render();
    try {
      const written = await invoke("import_write", { title: job.name, playlist, ids, token: job.token });
      if (job !== mine) return;
      Object.assign(job, { stage: "done", written: { ...written, added: written.added + (before ? before.added : 0) } });
    } catch (error) {
      if (job !== mine) return;
      job.error = String(error);
    }
    job.busy = "";
    render();
  }

  function doneNodes() {
    const { written } = job;
    const titles = new Map(job.rows.filter((row) => row.pick).map((row) => [row.pick.videoId, `${row.pick.title} – ${row.pick.artist}`]));
    const summary = written.cancelled ? t("Зупинено. У плейлисті вже {count}.", { count: count(written.added) }) : t("У плейлисті {count}.", { count: count(written.added) });
    return [
      h("div", { class: "im-card" },
        h("h2", { text: `«${written.title}»` }),
        h("p", { text: summary }),
        job.error ? h("div", { class: "im-error", role: "alert", text: job.error }) : null,
        written.failed.length ? h("p", { class: "sp-note", text: t("Не додано: {count}", { count: count(written.failed.length) }) }) : null,
        written.failed.length ? h("ul", { class: "im-failed" }, written.failed.slice(0, PAGE).map((id) => h("li", { text: titles.get(id) || id }))) : null,
        job.busy
          ? progress()
          : h(
              "div",
              { class: "hero-actions" },
              h("button", { class: "primary", type: "button", onclick: () => navigate({ name: "page", id: onSpotify() ? written.playlistId : `VL${written.playlistId}`, kind: "playlist" }) }, icon("library"), t("Відкрити плейлист")),
              written.failed.length ? h("button", { class: "secondary", type: "button", text: t("Дописати решту"), onclick: () => write(written.failed, written.playlistId) }) : null,
              h("button", { class: "secondary", type: "button", text: t("Імпортувати ще"), onclick: reset }),
            ),
      ),
    ];
  }

  // Page

  function sourceNodes() {
    if (job.busy) return [progress()];
    const file = h("input", { type: "file", accept: ".csv,.tsv,.txt,text/csv", hidden: true });
    file.addEventListener("change", () => file.files[0] && fromFile(file.files[0]));
    const spotifyBody = [];
    if (!spotify.signedIn) spotifyBody.push(spotifySetup());
    else {
      spotifyBody.push(spotifySetup());
      if (playlists.loading) spotifyBody.push(loadingBox());
      else if (playlists.error) spotifyBody.push(h("div", { class: "im-error", role: "alert", text: playlists.error }), h("button", { class: "secondary", type: "button", text: t("Спробувати ще раз"), onclick: loadPlaylists }));
      else if (playlists.items) {
        const items = [{ id: "", title: t("Улюблені треки"), count: null }, ...playlists.items];
        spotifyBody.push(
          h("div", { class: "im-lists" }, items.map((item) =>
            h("button", { class: "pl-item", type: "button", onclick: () => fromSpotify(item) },
              h("span", { class: "pl-art" }, icon(item.id ? "library" : "heart")),
              h("span", { class: "pl-text" }, h("span", { class: "pl-title", text: item.title }), item.count === null ? null : h("span", { class: "pl-sub", text: count(item.count) }))),
          )),
        );
      }
    }
    return [
      job.error ? h("div", { class: "im-error", role: "alert", text: job.error }) : null,
      h(
        "div",
        { class: "im-card" },
        h("h2", { text: t("Файл CSV") }),
        h("p", { class: "sp-note", text: onSpotify() ? t("Підійде будь-який CSV із колонками назви й виконавця. Кожна пісня – це запит до Spotify, а їх кількість обмежена, тож довгий список може зупинитись.") : t("Акаунт Spotify не потрібен. Підійде таблиця з Exportify чи будь-який CSV із колонками назви й виконавця.") }),
        h("button", { class: "primary", type: "button", onclick: () => file.click() }, icon("plus"), t("Вибрати файл")),
        file,
      ),
      // There is no point in transferring the user's own Spotify playlist to Spotify.
      onSpotify() ? null : h("div", { class: "im-card" }, spotifyLogo(), h("p", { class: "sp-note", text: t("Твої власні плейлисти й улюблені треки. Nota лише читає їх назви.") }), ...spotifyBody),
    ].filter(Boolean);
  }

  function reviewNodes() {
    const rows = job.rows.filter(inFilter[job.filter]);
    const label = (key, text) => [key, `${text} · ${job.rows.filter(inFilter[key]).length}`];
    const notes = [
      job.skipped ? t("Пропущено рядків без пісень: {n}", { n: job.skipped }) : "",
      job.cut ? t("{name} приймає до 5000 треків, тож {n} останніх не ввійшло", { name: SERVICE_NAMES[service], n: job.cut }) : "",
    ].filter(Boolean);
    return [
      h(
        "div",
        { class: "sp-row im-from" },
        job.fromSpotify || job.rows.some((row) => row.song.spotify) ? spotifyLogo() : null,
        job.link ? h("button", { class: "text-btn", type: "button", text: t("Відкрити в Spotify"), onclick: () => openSpotify(job.link) }) : null,
        h("span", { class: "sp-grow", text: count(job.rows.length) }),
        h("button", { class: "text-btn", type: "button", text: t("Інший плейлист"), onclick: reset }),
      ),
      notes.length ? h("p", { class: "sp-note", text: notes.join(". ") }) : null,
      h("div", { class: "im-card", "data-import-head": "" }, headNodes()),
      chips(
        [label("all", t("Усі")), label("confident", t("Збіги")), label("doubtful", t("Перевір")), label("missing", t("Не знайдено"))],
        job.filter,
        (value) => {
          Object.assign(job, { filter: value, shown: PAGE });
          render();
        },
      ),
      h("div", { class: "im-rows" }, rows.slice(0, job.shown).map(rowNode)),
      rows.length > job.shown
        ? h("button", { class: "secondary im-more", type: "button", text: t("Показати ще"), onclick: () => ((job.shown += PAGE), render()) })
        : null,
    ].filter(Boolean);
  }

  function render() {
    const box = container();
    if (!box) return;
    box.replaceChildren(...{ source: sourceNodes, review: reviewNodes, done: doneNodes }[job.stage]());
  }

  window.addEventListener("spotify", () => {
    if (!spotify.signedIn) playlists = { items: null, error: "", loading: false };
    else if (container() && !onSpotify() && !playlists.items && !playlists.loading) return loadPlaylists();
    if (job.stage === "source" && !job.busy) render();
  });

  // What was found in one service does not suit another.
  listen("service", reset);

  VIEWS.import = async () => {
    const box = h("div", { class: "im", "data-import": "" });
    // The content appears once the page is in the document: from then on events redraw it.
    queueMicrotask(() => requestAnimationFrame(() => (spotify.signedIn && !onSpotify() && !playlists.items && job.stage === "source" ? loadPlaylists() : render())));
    return [h("h1", { text: t("Імпорт плейлиста") }), box];
  };
}
const importButton = () => (onPhone ? null : h("button", { class: "secondary", type: "button", onclick: () => navigate({ name: "import" }) }, icon("playlistAdd"), onSpotify() ? t("Імпорт з CSV") : t("Імпорт зі Spotify або CSV")));
