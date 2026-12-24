"use strict";

const openSong = (track) => navigate({ name: "song", track });

function artistLinks(track) {
  const nodes = [];
  const artists = track.artists && track.artists.length ? track.artists : [{ name: track.artist, id: "" }];
  artists.forEach((artist, i) => {
    if (i) nodes.push(", ");
    nodes.push(
      artist.id
        ? h("span", {
            class: "link",
            text: artist.name,
            onclick: (event) => {
              event.stopPropagation();
              navigate({ name: "page", id: artist.id, kind: "artist" });
            },
          })
        : artist.name,
    );
  });
  return nodes;
}

// A number only in ordered lists (`numbered`); without it there is no space for it either. radio:
// clicking a song plays it and a mix based on it (search, shelves of the home page), otherwise the
// whole list in order.
function trackRow(track, list, index, { numbered = false, radio = false, play = () => (radio ? playRadio(track) : playTracks(list, index)) } = {}) {
  const artistNodes = artistLinks(track);
  const local = isLocal(track);

  const row = h(
    "div",
    {
      class: "track" + (numbered ? "" : " no-num") + (track.unavailable ? " unavailable" : ""),
      "data-video": track.videoId,
      role: "button",
      tabindex: "0",
      ondblclick: play,
      onclick: (event) => {
        if (event.detail === 1 && event.target.closest(".track-num, .track-art")) play();
      },
      onkeydown: (event) => {
        if (event.key === "Enter") play();
      },
    },
    numbered ? h("div", { class: "track-num" }, h("span", { text: String(index + 1) }), icon("play"), icon("bars")) : null,
    h("div", { class: "track-art" }, image(track.cover, 96)),
    h(
      "div",
      { class: "track-main" },
      h(
        "div",
        { class: "track-title" },
        h("span", {
          class: local ? null : "link",
          text: track.title,
          title: local ? null : t("Сторінка пісні"),
          onclick: local
            ? null
            : (event) => {
                event.stopPropagation();
                openSong(track);
              },
        }),
        track.explicit ? h("span", { class: "badge", text: "E" }) : null,
      ),
      h("div", { class: "track-artist" }, artistNodes, track.plays ? h("span", { class: "track-plays", text: ` · ${track.plays}` }) : null),
    ),
    h(
      "div",
      { class: "track-album" },
      track.album && track.album.id
        ? h("span", {
            class: "link",
            text: track.album.name,
            onclick: (event) => {
              event.stopPropagation();
              navigate({ name: "page", id: track.album.id, kind: "album" });
            },
          })
        : (track.album && track.album.name) || "",
    ),
    h(
      "div",
      { class: "track-actions" },
      h(
        "button",
        {
          class: "icon-btn",
          title: t("Грати наступною"),
          "aria-label": t("Грати наступною"),
          onclick: (event) => {
            event.stopPropagation();
            addToQueue([track], true);
          },
        },
        icon("addNext"),
      ),
      h(
        "button",
        {
          class: "icon-btn",
          title: t("Додати в чергу"),
          "aria-label": t("Додати в чергу"),
          onclick: (event) => {
            event.stopPropagation();
            addToQueue([track], false);
          },
        },
        icon("queue"),
      ),
      h(
        "button",
        {
          class: "icon-btn track-playlist",
          hidden: local,
          title: t("Додати в плейлист"),
          "aria-label": t("Додати в плейлист"),
          onclick: (event) => {
            event.stopPropagation();
            openPlaylists(track);
          },
        },
        icon("playlistAdd"),
      ),
      onSpotify()
        ? h(
            "button",
            {
              class: "icon-btn track-playlist spotify-mark",
              title: t("Відкрити в Spotify"),
              "aria-label": t("Відкрити в Spotify"),
              onclick: (event) => {
                event.stopPropagation();
                openSpotify(`spotify:track:${track.videoId}`);
              },
            },
            h("img", { src: "spotify-icon.svg", alt: "" }),
          )
        : null,
    ),
    h("div", { class: "track-time", text: track.duration ? formatTime(track.duration) : "" }),
  );
  if (track.videoId === currentId()) row.classList.add("current");
  return withMenu(row, { item: track, play: radio ? undefined : play });
}

/** `from` – draw only the rows from this number (the list grows). */
function trackList(tracks, options, from = 0) {
  return h("div", { class: "tracks" }, rowParts(tracks.length - from, (i) => trackRow(tracks[from + i], tracks, from + i, options)));
}

function card(item, siblings) {
  const isTrack = item.type === "track";
  const open = () => {
    if (isTrack && item.unavailable) toast(t("Цей трек зараз недоступний"));
    else if (isTrack) playRadio(item);
    else navigate({ name: "page", id: item.browseId, kind: item.type });
  };
  const playButton = h(
    "span",
    {
      class: "card-play",
      title: t("Увімкнути"),
      onclick: (event) => {
        event.stopPropagation();
        if (isTrack) open();
        else playCollection(item);
      },
    },
    icon("play"),
  );
  const subtitle = isTrack
    ? item.subtitle || [t("Пісня"), item.artist, item.plays].filter(Boolean).join(" • ")
    : item.subtitle || "";
  const node = h(
    "div",
    {
      class: `card card-${item.type}`,
      role: "button",
      tabindex: "0",
      "data-video": isTrack ? item.videoId : null,
      onclick: open,
      onkeydown: (event) => {
        if (event.key === "Enter") open();
      },
    },
    h("span", { class: "card-art" }, image(item.cover, 360), item.type === "artist" ? null : playButton),
    h("span", {
      class: "card-title" + (isTrack ? " link" : ""),
      text: item.title,
      title: isTrack ? t("Сторінка пісні") : item.title,
      onclick: isTrack
        ? (event) => {
            event.stopPropagation();
            openSong(item);
          }
        : null,
    }),
    h("span", { class: "card-sub", text: subtitle }),
  );
  if (isTrack && item.videoId === currentId()) node.classList.add("current");
  return isTrack || ["album", "playlist", "artist"].includes(item.type) ? withMenu(node, { item }) : node;
}

function section(title, body, extra) {
  return h(
    "section",
    { class: "section" },
    title || extra ? h("div", { class: "section-head" }, h("h2", { text: title || "" }), extra || null) : null,
    body,
  );
}

function renderSection(data, { asGrid = false, numbered = false, radio = false } = {}) {
  const tracks = data.items.filter((item) => item.type === "track");
  if (tracks.length && tracks.length >= data.items.length / 2 && tracks.some((t) => t.duration || t.album)) {
    return section(data.title, trackList(tracks, { numbered, radio }));
  }
  const cards = data.items.map((item) => card(item, data.items));
  return section(data.title, h("div", { class: asGrid ? "grid" : "shelf" }, cards));
}

function stateBox(title, text, action) {
  return h("div", { class: "state" }, h("div", null, title ? h("strong", { text: title }) : null, text || null, action || null));
}
const loadingBox = () => h("div", { class: "state loading" }, h("div", null, h("div", { class: "spinner" }), t("Завантажую…")));

function loginPrompt(text) {
  return stateBox(
    t("Потрібен вхід у Google"),
    text,
    h("div", { class: "hero-actions", style: "justify-content:center" }, h("button", { class: "primary", text: t("Увійти"), onclick: () => invoke("open_login") })),
  );
}

function chips(options, active, onPick) {
  return h(
    "div",
    { class: "chips", role: "tablist" },
    options.map(([value, label]) =>
      h("button", { class: "chip", role: "tab", "aria-selected": String(value === active), onclick: () => value !== active && onPick(value) }, label),
    ),
  );
}

const LIBRARY_TABS = () => [
  ["playlists", t("Плейлисти")],
  ["songs", t("Улюблені пісні")],
  ["albums", t("Альбоми")],
  ["artists", t("Виконавці")],
  ["subscriptions", t("Підписки")],
  ["history", t("Історія")],
];
const LIBRARY_EMPTY = {
  playlists: () => t("Створи або збережи плейлист у YouTube Music."),
  albums: () => t("Збережи альбом у бібліотеку в YouTube Music."),
  artists: () => t("Тут з'являться виконавці треків з твоєї бібліотеки."),
  subscriptions: () => t("Підпишись на виконавця в YouTube Music."),
};
const STAT_PERIODS = () => [
  [7, t("7 днів")],
  [30, t("30 днів")],
  [365, t("Рік")],
  [0, t("Весь час")],
];

const bigStat = (value, label) => h("div", { class: "big-stat" }, h("span", { class: "big-value", text: value }), h("span", { class: "big-label", text: label }));

const WRAPPED_PERIODS = () => [
  ["month", t("Цей місяць")],
  ["year", t("Цей рік")],
];

function wrappedBounds(period) {
  const now = new Date();
  const y = now.getFullYear();
  if (period === "year") {
    return { from: new Date(y, 0, 1) / 1000, to: new Date(y + 1, 0, 1) / 1000, label: t("{y} рік", { y }) };
  }
  const m = now.getMonth();
  const month = new Date(y, m, 1).toLocaleDateString(i18n.locale, { month: "long" });
  return { from: new Date(y, m, 1) / 1000, to: new Date(y, m + 1, 1) / 1000, label: `${month.charAt(0).toUpperCase()}${month.slice(1)} ${y}` };
}

async function shareWrapped(button, { label, period, data, compare }) {
  button.disabled = true;
  try {
    const css = getComputedStyle(document.documentElement);
    const color = (name, fallback) => css.getPropertyValue(name).trim() || fallback;
    const W = 1080;
    const H = 1920;
    const canvas = document.createElement("canvas");
    canvas.width = W;
    canvas.height = H;
    const ctx = canvas.getContext("2d");
    await document.fonts.ready;
    const loadImage = async (url, px) => {
      if (!url) return null;
      try {
        const bytes = await invoke("image_bytes", { url: sized(url, px) });
        const img = new Image();
        img.src = URL.createObjectURL(new Blob([bytes]));
        await img.decode();
        return img;
      } catch (_) {
        return null;
      }
    };
    const artist = data.topArtists[0];
    const top = data.topTracks.slice(0, 5);
    const [artistImg, ...covers] = await Promise.all([loadImage(artist && artist.cover, 480), ...top.map((t) => loadImage(t.track.cover, 160))]);

    const bg = ctx.createLinearGradient(0, 0, W * 0.4, H);
    bg.addColorStop(0, color("--primary-container", "#4f378b"));
    bg.addColorStop(0.55, color("--surface-container", "#211f26"));
    bg.addColorStop(1, color("--surface-lowest", "#0f0d13"));
    ctx.fillStyle = bg;
    ctx.fillRect(0, 0, W, H);
    const font = (weight, size) => `${weight} ${size}px "Roboto Flex", "Segoe UI", sans-serif`;
    const text = (value, x, y, style, fill, maxWidth) => {
      ctx.font = style;
      ctx.fillStyle = fill;
      let shown = value;
      if (maxWidth) while (shown.length > 1 && ctx.measureText(shown).width > maxWidth) shown = shown.slice(0, -2) + "…";
      ctx.fillText(shown, x, y);
    };
    const rounded = (img, x, y, size, radius) => {
      ctx.save();
      ctx.beginPath();
      ctx.roundRect(x, y, size, size, radius);
      ctx.clip();
      if (img) {
        const side = Math.min(img.naturalWidth, img.naturalHeight);
        ctx.drawImage(img, (img.naturalWidth - side) / 2, (img.naturalHeight - side) / 2, side, side, x, y, size, size);
      } else {
        ctx.fillStyle = color("--surface-highest", "#36343b");
        ctx.fill();
      }
      ctx.restore();
    };
    const primary = color("--primary", "#d0bcff");
    const on = color("--on-surface", "#e6e0e9");
    const muted = color("--on-surface-variant", "#cac4d0");
    const pad = 84;

    text(t("МІЙ ПІДСУМОК У NOTA"), pad, 170, font(700, 38), primary);
    text(label, pad, 260, font(850, 76), on, W - pad * 2);
    text(exact.format(data.minutes), pad, 500, font(900, 230), on);
    text(`${plural(data.minutes, "хвилина музики", "хвилини музики", "хвилин музики")} · ${exact.format(data.plays)} ${plural(data.plays, "прослуховування", "прослуховування", "прослуховувань")}`, pad, 572, font(600, 40), muted, W - pad * 2);
    if (compare) text(compare, pad, 632, font(700, 38), primary, W - pad * 2);

    let y = 730;
    if (artist) {
      rounded(artistImg, pad, y, 230, 115);
      text(t("ГОЛОВНИЙ ВИКОНАВЕЦЬ"), pad + 270, y + 70, font(700, 32), primary);
      text(artist.name, pad + 270, y + 140, font(850, 64), on, W - pad * 2 - 270);
      text(`${exact.format(artist.minutes)} ${t("хв")} · ${artist.plays} ${plural(artist.plays, "раз", "рази", "разів")}`, pad + 270, y + 196, font(600, 36), muted);
      y += 320;
    }
    if (top.length) {
      text(t("ТОП-5 ТРЕКІВ"), pad, y, font(700, 32), primary);
      y += 36;
      top.forEach((t, i) => {
        const rowY = y + i * 132;
        text(String(i + 1), pad, rowY + 78, font(900, 52), primary);
        rounded(covers[i], pad + 70, rowY + 12, 104, 24);
        text(t.track.title, pad + 200, rowY + 58, font(750, 42), on, W - pad * 2 - 200);
        text(`${t.track.artist} · ${t.plays} ${plural(t.plays, "раз", "рази", "разів")}`, pad + 200, rowY + 106, font(500, 32), muted, W - pad * 2 - 200);
      });
      y += top.length * 132 + 50;
    }
    if (y < H - 230) {
      text(t("ХТО Я ЯК СЛУХАЧ"), pad, y + 20, font(700, 32), primary);
      text(listenerPersona(data.byHour).title, pad, y + 90, font(850, 56), on, W - pad * 2);
    }
    ctx.textAlign = "right";
    text("Nota", W - pad, H - 90, font(900, 52), primary);

    const blob = await new Promise((resolve) => canvas.toBlob(resolve, "image/png"));
    const bytes = new Uint8Array(await blob.arrayBuffer());
    await invoke("save_image", bytes, { headers: { name: `nota-wrapped-${period}-${new Date().toISOString().slice(0, 10)}` } });
    try {
      await navigator.clipboard.write([new ClipboardItem({ "image/png": blob })]);
      toast(t("Картинку збережено в «Зображення\\Nota» і скопійовано"));
    } catch (_) {
      toast(t("Картинку збережено в «Зображення\\Nota»"));
    }
  } catch (error) {
    toast(t("Не вдалося зробити картинку: {error}", { error }));
  } finally {
    button.disabled = false;
  }
}

function listenerPersona(byHour) {
  const peak = byHour.indexOf(Math.max(...byHour));
  const at = t("Найбільше музики – о {hour}:00.", { hour: peak });
  if (peak >= 5 && peak < 11) return { title: t("Ранкова пташка"), text: `${at} ${t("День починається з музики.")}` };
  if (peak >= 11 && peak < 17) return { title: t("Денний слухач"), text: `${at} ${t("Музика – фон для справ і дороги.")}` };
  if (peak >= 17 && peak < 23) return { title: t("Вечірній слухач"), text: `${at} ${t("Музика – щоб видихнути після дня.")}` };
  return { title: t("Нічна сова"), text: `${at} ${t("Найкраща музика – коли всі сплять.")}` };
}

function statArtist(artist, index) {
  const open = artist.id ? () => navigate({ name: "page", id: artist.id, kind: "artist" }) : null;
  const minutes = `${exact.format(artist.minutes)} ${t("хв")}`;
  const node = h(
    "div",
    { class: "card card-artist" + (open ? "" : " static"), role: open ? "button" : null, tabindex: open ? "0" : null, onclick: open },
    h("span", { class: "card-art" }, image(artist.cover, 360), h("span", { class: "rank", text: String(index + 1) })),
    h("span", { class: "card-title", text: artist.name }),
    h("span", { class: "card-sub", text: `${artist.plays} ${plural(artist.plays, "прослуховування", "прослуховування", "прослуховувань")} · ${minutes}` }),
  );
  return open ? withMenu(node, { item: { type: "artist", browseId: artist.id, title: artist.name } }) : node;
}

function hoursChart(byHour) {
  const max = Math.max(...byHour, 1);
  const peak = byHour.indexOf(Math.max(...byHour));
  return h(
    "div",
    { class: "hours-card" },
    h("div", { class: "hours-peak", text: t("Найбільше – о {hour}:00", { hour: peak }) }),
    h(
      "div",
      { class: "hours" },
      byHour.map((minutes, hour) =>
        h(
          "div",
          { class: "hour" + (hour === peak ? " peak" : ""), title: t("{hour}:00 – {minutes} хв", { hour, minutes }) },
          h("span", { class: "hour-bar", style: `--v:${(minutes / max).toFixed(3)}` }),
          h("span", { class: "hour-label", text: hour % 6 === 0 ? String(hour) : "" }),
        ),
      ),
    ),
  );
}
