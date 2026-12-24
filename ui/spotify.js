"use strict";

// Connecting a Spotify account: the user's own Client ID, sign-in in the browser, disconnecting. The
// sign-in itself lives in Rust and Windows Credential Manager – tokens do not get here.
let spotify = { signedIn: false, waiting: false, name: "", full: false, edit: false, premium: null, clientId: "", redirect: "" };
const onPhone = document.documentElement.classList.contains("remote");

// From the remote a track opens on the phone itself, not on the PC.
const openSpotify = (uri) =>
  onPhone ? window.open(`https://open.spotify.com/${uri.split(":").slice(1).join("/")}`, "_blank") : invoke("spotify_open", { uri }).catch((error) => toast(String(error)));
const spotifyLogo = () => h("img", { class: "spotify-logo", src: "spotify-logo.svg", alt: "Spotify", draggable: "false" });

async function copyText(text, done) {
  try {
    await navigator.clipboard.writeText(text);
    toast(done);
  } catch (_) {}
}

// `forPlayback` – scopes for Spotify mode; reading is enough for the import.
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

// A sign-in made earlier did not allow changing the library: listening works anyway, but changes need another
// sign-in.
const spotifyEditRow = () =>
  h(
    "div",
    { class: "sp-row" },
    h("span", { class: "sp-grow sp-note", text: t("Щоб ставити вподобання, додавати треки в плейлисти й зберігати альбоми, увійди ще раз і дозволь Nota змінювати бібліотеку Spotify. Відтворення працює й без цього.") }),
    h("button", { class: "primary", type: "button", text: t("Увійти ще раз"), onclick: () => (closePlaylists(), spotifyLogin(spotify.clientId, true)) }),
  );
// true – the action is not allowed yet, the explanation is already on screen. On the phone the sign-in
// is not visible: there the PC itself answers.
function needsSpotifyEdit() {
  if (!onSpotify() || onPhone || spotify.edit) return false;
  showPlaylistDialog(t("Потрібен ще один вхід"));
  $("playlist-list").replaceChildren(spotifyEditRow());
  return true;
}

// Connection panel; redraws itself when the sign-in state changes.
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
// A Client ID typed but not used yet – both in the settings and right on the page.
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
