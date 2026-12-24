"use strict";

// Під'єднання акаунта Spotify: власний Client ID, вхід у браузері, відключення. Сам вхід живе в Rust і
// Windows Credential Manager – сюди токени не потрапляють.
let spotify = { signedIn: false, waiting: false, name: "", full: false, edit: false, premium: null, clientId: "", redirect: "" };
const onPhone = document.documentElement.classList.contains("remote");

// З пульта трек відкривається на самому телефоні, а не на ПК.
const openSpotify = (uri) =>
  onPhone ? window.open(`https://open.spotify.com/${uri.split(":").slice(1).join("/")}`, "_blank") : invoke("spotify_open", { uri }).catch((error) => toast(String(error)));
const spotifyLogo = () => h("img", { class: "spotify-logo", src: "spotify-logo.svg", alt: "Spotify", draggable: "false" });

async function copyText(text, done) {
  try {
    await navigator.clipboard.writeText(text);
    toast(done);
  } catch (_) {}
}

// `forPlayback` – права на режим Spotify; для імпорту вистачає читання.
async function spotifyLogin(clientId, forPlayback) {
  try {
    spotify = await invoke("spotify_login", { clientId, listen: forPlayback });
    toast(t("Spotify під'єднано"));
  } catch (error) {
    toast(String(error));
  }
  paintSpotify();
}
async function spotifyLogout() {
  try {
    spotify = await invoke("spotify_logout");
    toast(t("Spotify відключено, вхід видалено з цього ПК"));
  } catch (error) {
    toast(String(error));
  }
  paintSpotify();
}

// Вхід, зроблений раніше, не дозволяв змінювати бібліотеку: слухати можна й так, а для змін треба ввійти ще раз.
const spotifyEditRow = () =>
  h(
    "div",
    { class: "sp-row" },
    h("span", { class: "sp-grow sp-note", text: t("Щоб ставити вподобання, додавати треки в плейлисти й зберігати альбоми, увійди ще раз і дозволь Nota змінювати бібліотеку Spotify. Відтворення працює й без цього.") }),
    h("button", { class: "primary", type: "button", text: t("Увійти ще раз"), onclick: () => (closePlaylists(), spotifyLogin(spotify.clientId, true)) }),
  );
// true – дії ще не дозволено, пояснення вже на екрані. На телефоні вхід не видно: там відповість сам ПК.
function needsSpotifyEdit() {
  if (!onSpotify() || onPhone || spotify.edit) return false;
  showPlaylistDialog(t("Потрібен ще один вхід"));
  $("playlist-list").replaceChildren(spotifyEditRow());
  return true;
}

// Панель під'єднання; сама перемальовується, коли змінюється стан входу.
function spotifySetup(forPlayback = false) {
  const box = h("div", { class: "sp-setup", "data-spotify-setup": forPlayback ? "playback" : "import" });
  fillSpotifySetup(box);
  return box;
}
function fillSpotifySetup(box) {
  const forPlayback = box.dataset.spotifySetup === "playback";
  if (spotify.signedIn && forPlayback && !spotify.full && !spotify.waiting) {
    box.replaceChildren(
      h(
        "div",
        { class: "sp-row" },
        h("span", { class: "sp-grow", text: t("Цей вхід дозволяє лише імпорт плейлистів. Щоб слухати Spotify у Nota, увійди ще раз і дозволь відтворення.") }),
        h("button", { class: "primary", type: "button", text: t("Увійти"), onclick: () => spotifyLogin(spotify.clientId, true) }),
      ),
    );
    return;
  }
  if (spotify.signedIn && !spotify.waiting) {
    box.replaceChildren(
      h(
        "div",
        { class: "sp-row" },
        h("span", { class: "sp-grow", text: t("Під'єднано: {name}", { name: spotify.name }) }),
        h("button", { class: "text-btn", type: "button", text: t("Відключити"), onclick: spotifyLogout }),
      ),
      forPlayback && spotify.premium === false ? h("p", { class: "sp-note", text: t("Без Spotify Premium треки відкриваються в застосунку Spotify. Щойно оформиш Premium – увійди ще раз.") }) : "",
      forPlayback && !spotify.edit ? spotifyEditRow() : "",
    );
    return;
  }
  if (spotify.waiting) {
    box.replaceChildren(
      h(
        "div",
        { class: "sp-row" },
        h("div", { class: "spinner" }),
        h("span", { class: "sp-grow", text: t("У браузері відкрилась сторінка Spotify – увійди й дозволь доступ…") }),
        h("button", { class: "text-btn", type: "button", text: t("Скасувати"), onclick: () => invoke("spotify_cancel").catch(() => {}) }),
      ),
    );
    return;
  }
  const typed = box.querySelector("input");
  const input = h("input", { class: "pl-input", type: "text", maxlength: "40", placeholder: "Client ID", "aria-label": "Client ID", spellcheck: "false", autocomplete: "off" });
  input.value = (typed && typed.value) || spotify.clientId;
  box.replaceChildren(
    h(
      "ol",
      { class: "sp-steps" },
      h(
        "li",
        null,
        t("Відкрий Spotify Dashboard і натисни «Create app». Власнику застосунку потрібен Spotify Premium."),
        " ",
        h("button", { class: "text-btn sp-inline", type: "button", text: t("Відкрити Dashboard"), onclick: () => openSpotify("dashboard") }),
      ),
      h(
        "li",
        null,
        t("У «Redirect URIs» додай цю адресу, а в «APIs» познач Web API і Web Playback SDK:"),
        " ",
        h("button", { class: "sp-code", type: "button", title: t("Скопіювати"), text: spotify.redirect, onclick: () => copyText(spotify.redirect, t("Адресу скопійовано")) }),
      ),
      h("li", { text: t("Скопіюй звідти Client ID, встав нижче й увійди.") }),
    ),
    h("p", { class: "sp-note", text: t("Нема Premium? Попроси друга з Premium створити застосунок і додати твій email у «User Management» – і встав його Client ID.") }),
    h(
      "form",
      {
        class: "sp-row",
        onsubmit: (event) => {
          event.preventDefault();
          spotifyLogin(input.value, forPlayback);
        },
      },
      input,
      h("button", { class: "primary", type: "submit", text: t("Увійти") }),
    ),
    h("p", { class: "sp-note", text: t("Вхід зберігається лише у Windows Credential Manager на цьому ПК. Nota не пов'язана зі Spotify.") }),
  );
}
// Набраний, але ще не використаний Client ID – і в налаштуваннях, і просто на сторінці.
pageHolds.push(() => [...document.querySelectorAll("[data-spotify-setup] input")].some((input) => input.value && input.value !== spotify.clientId));
function paintSpotify() {
  for (const box of document.querySelectorAll("[data-spotify-setup]")) fillSpotifySetup(box);
  window.dispatchEvent(new Event("spotify"));
}
if (!onPhone) {
  listen("spotify", (event) => {
    spotify = event.payload;
    paintSpotify();
  });
  invoke("spotify_get")
    .then((view) => {
      spotify = view;
      paintSpotify();
    })
    .catch(() => {});
}
