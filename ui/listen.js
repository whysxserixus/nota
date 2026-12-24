"use strict";

// "Listen along": the state comes from Rust (`listen_get`, the `listen` event), here are only the
// display and buttons.
let listenState = { mode: "off" };
let listenBusy = false;
let listenAuto = false;
let listenName = "";
// A room Spotify did not let into without a sign-in or Premium: offer it through YouTube
// Music.
let listenOffer = null;

function listenAutoSwitch() {
  const input = h("input", { class: "switch", type: "checkbox", role: "switch", checked: listenAuto });
  input.addEventListener("change", async () => {
    try {
      await invoke("listen_auto_set", { on: input.checked });
      listenAuto = input.checked;
    } catch (error) {
      input.checked = listenAuto;
      toast(String(error));
    }
  });
  return h(
    "label",
    { class: "switch-row listen-auto" },
    h("span", {}, h("span", { text: t("Відкривати кімнату самому") }), h("small", {
      text:
        onSpotify() && !(privacyState && privacyState.spotify)
          ? t("У Spotify – лише коли ввімкнено «Статус Nota в Discord для Spotify»: кнопка «Слухати разом» живе в цій картці")
          : t("Щойно заграє музика – у статусі Discord з'являється «Слухати разом». Після 10 хв тиші кімната закривається"),
    })),
    input,
  );
}

// Name for friends. Without it friends see the Windows user name, and Discord only the number.
function listenNameRow() {
  const input = h("input", { class: "pl-input", type: "text", maxlength: 32, value: listenName, placeholder: t("Твоє ім'я"), "aria-label": t("Твоє ім'я"), spellcheck: "false" });
  input.addEventListener("change", async () => {
    try {
      listenName = await invoke("listen_name_set", { name: input.value });
      input.value = listenName;
      toast(listenName ? t("Друзі бачитимуть: {name}", { name: listenName }) : t("Ім'я прибрано"));
    } catch (error) {
      toast(String(error));
    }
  });
  input.addEventListener("keydown", (event) => event.key === "Enter" && input.blur());
  return h("label", { class: "listen-name" }, input, h("small", { text: t("Його побачать друзі в кімнаті, а поки слухаєте разом – і всі в Discord. Порожнє – у Discord буде лише кількість.") }));
}

const copyListenLink = () =>
  navigator.clipboard
    .writeText(listenState.url)
    .then(() => toast(t("Посилання скопійовано")))
    .catch(() => toast(listenState.url));

async function startListen() {
  listenBusy = true;
  renderListen();
  try {
    listenState = await invoke("listen_start");
    await copyListenLink();
  } catch (error) {
    toast(String(error));
  }
  listenBusy = false;
  renderListen();
}

// Why there is no "Listen along" button in the Discord status and how to fix it with one
// click.
function listenButtonNote(s) {
  const open = { text: t("Відкрити кімнату"), run: resumeAutoListen };
  const notes = {
    card: [
      onSpotify() ? t("Кнопки «Слухати разом» у Discord нема: картку Nota для Spotify вимкнено.") : t("Кнопки «Слухати разом» у Discord нема: статус Nota вимкнено."),
      { text: t("Увімкнути картку"), run: showListenCard },
    ],
    private: [t("Кнопки «Слухати разом» у Discord нема: увімкнено приватний режим.")],
    silence: [t("Кнопка «Слухати разом» у Discord з'явиться, щойно заграє музика.")],
    local: [t("Кнопки «Слухати разом» у Discord нема: грає файл із комп'ютера, друзям його не чути.")],
    guest: [t("Кнопки «Слухати разом» у Discord нема: хост не показує цю кімнату всім.")],
    paused: [t("Кнопки «Слухати разом» у Discord нема: кімнату завершено. Сама відкриється, коли знову почнеш слухати."), open],
    manual: [t("Кнопки «Слухати разом» у Discord нема: кімнату не відкрито."), { text: open.text, run: startListen }],
    relay: [t("Кнопки «Слухати разом» у Discord нема: сервер не створив кімнату. Скоро спробую ще раз."), open],
    starting: [t("Відкриваю кімнату для кнопки «Слухати разом»…")],
  };
  const [text, action] = notes[s.noButton] || [];
  if (!text) return null;
  return h(
    "div",
    { class: "listen-count listen-paused" },
    h("span", { text }),
    action ? h("button", { class: "secondary", type: "button", text: action.text, disabled: listenBusy, onclick: action.run }) : null,
  );
}

// The Discord card and a room for it – with one click.
async function showListenCard() {
  try {
    renderPrivacy(await invoke("privacy_set", { key: onSpotify() ? "spotify" : "discord", on: true }));
  } catch (error) {
    return toast(String(error));
  }
  if (listenState.mode === "off") await resumeAutoListen();
}

async function resumeAutoListen() {
  listenBusy = true;
  renderListen();
  try {
    listenState = await invoke("listen_auto_resume");
  } catch (error) {
    if (String(error)) toast(String(error));
  }
  listenBusy = false;
  renderListen();
}

const wrongSong = () => invoke("listen_wrong").catch((error) => toast(String(error)));

const stopListen = () => invoke("listen_stop").catch((error) => toast(String(error)));

async function joinListen(input) {
  try {
    await invoke("listen_join", { link: input.value });
    if (!listenOffer) hideAnimated($("listen-dialog"));
  } catch (error) {
    toast(String(error));
  }
}

// The same room, but through YouTube Music.
async function joinThroughYoutube() {
  const { code } = listenOffer;
  listenOffer = null;
  hideAnimated($("listen-dialog"));
  await chooseService("youtube");
  if (!onSpotify()) invoke("listen_join", { link: code }).catch((error) => toast(String(error)));
}

function listenTitle(s) {
  if (s.mode === "host") return t("Слухають разом: {n}", { n: s.listeners || 0 });
  return s.hostName ? t("Слухаю разом з {name}", { name: s.hostName }) : t("Слухати разом");
}

function listenNote(s) {
  if (!s.connected) return t("Немає зв'язку з сервером – перепідключаюсь");
  if (s.mode !== "guest") return "";
  if (!s.hostOnline) return t("Хост зник – чекаю…");
  const name = SERVICE_NAMES[service];
  if (s.trouble) return t("{error} – скоро спробую ще раз", { error: s.trouble });
  if (s.searching) return t("Шукаю в {name}: {title}", { name, title: s.searching });
  if (s.unmatched) return t("Зараз грає {title}. У {name} певного збігу нема – чекаю наступного", { name, title: s.unmatched });
  if (s.ended) return t("{title}: у {name} ця версія коротша – чекаю наступного", { name, title: s.ended });
  if (s.outdated) return t("Щоб чути цей трек, онови Nota: ця версія ще не знає сервісу хоста");
  if (s.unavailable) return t("Трек недоступний: {title} – чекаю наступного", { title: s.unavailable });
  return "";
}

function closeListenDialog() {
  listenOffer = null;
  hideAnimated($("listen-dialog"));
}

function renderListenDialog() {
  const s = listenState;
  const text = $("listen-text");
  const body = [];
  const actions = [];
  if (listenOffer && s.mode === "off") {
    const premium = listenOffer.reason === "premium";
    text.textContent = premium
      ? t("Тебе запросили слухати разом. Твій Spotify без Premium, а без нього він не дає звуку іншим програмам. У YouTube Music почуєш те саме: Nota знайде ті самі пісні там.")
      : t("Тебе запросили слухати разом. Щоб слухати через Spotify, спершу ввійди в нього з дозволом на відтворення (потрібен Premium). Або слухай через YouTube Music: Nota знайде ті самі пісні там.");
    body.push(h("button", { class: "primary listen-start", type: "button", text: t("Приєднатися через YouTube Music"), onclick: joinThroughYoutube }));
    $("listen-body").replaceChildren(...body);
    $("listen-actions").replaceChildren(h("button", { class: "text-btn", type: "button", text: t("Закрити"), onclick: closeListenDialog }));
    return;
  }
  if (s.mode === "off") {
    text.textContent = t("Друзі з Nota чутимуть те саме, що й ти, в ту саму секунду – кожен зі свого YouTube Music або Spotify. Хто ще без Nota, за посиланням отримає сторінку завантаження.");
    body.push(
      h("button", {
        class: "primary listen-start",
        type: "button",
        text: listenBusy ? t("Створюю кімнату…") : t("Почати й скопіювати посилання"),
        disabled: listenBusy,
        onclick: startListen,
      }),
    );
    const input = h("input", { class: "pl-input", type: "text", placeholder: t("Посилання або код від друга"), spellcheck: "false" });
    input.addEventListener("keydown", (event) => event.key === "Enter" && joinListen(input));
    body.push(h("div", { class: "listen-join" }, input, h("button", { class: "secondary", type: "button", text: t("Приєднатися"), onclick: () => joinListen(input) })));
  } else if (s.mode === "host") {
    text.textContent = [
      t("Надішли посилання друзям: вони почують те саме, кожен зі свого YouTube Music або Spotify."),
      !s.noButton ? t("Поки ти ведеш, у статусі Discord є кнопка «Слухати разом».") : "",
      onSpotify() ? t("Треки зі Spotify чують лише друзі з цією версією Nota або новішою.") : "",
    ].filter(Boolean).join(" ");
    body.push(
      h("button", { class: "remote-url listen-link", type: "button", title: t("Скопіювати посилання"), text: s.url, onclick: copyListenLink }),
      h("div", { class: "listen-count", text: [listenTitle(s), listenNote(s)].filter(Boolean).join(" · ") }),
      h("button", { class: "primary listen-start", type: "button", text: t("Скопіювати посилання"), onclick: copyListenLink }),
    );
    actions.push(h("button", { class: "text-btn", type: "button", text: t("Завершити"), onclick: stopListen }));
  } else {
    text.textContent = listenTitle(s);
    const note = listenNote(s);
    if (note) body.push(h("div", { class: "listen-count", text: note }));
    else if (s.replaced)
      body.push(
        h(
          "div",
          { class: "listen-count listen-paused" },
          h("span", { text: s.similar ? t("Схожа версія: {title}", { title: s.similar }) : t("Пісню хоста Nota знайшла в {name}.", { name: SERVICE_NAMES[service] }) }),
          h("button", { class: "secondary", type: "button", text: t("Не та пісня"), onclick: wrongSong }),
        ),
      );
    if (s.url) body.push(h("button", { class: "primary listen-start", type: "button", text: t("Скопіювати посилання"), onclick: copyListenLink }));
    actions.push(h("button", { class: "text-btn", type: "button", text: t("Від'єднатися"), onclick: stopListen }));
  }
  if (s.mode !== "guest") body.push(listenNameRow(), listenAutoSwitch());
  const why = listenButtonNote(s);
  if (why) body.push(why);
  actions.push(h("button", { class: "text-btn", type: "button", text: t("Готово"), onclick: closeListenDialog }));
  $("listen-body").replaceChildren(...body);
  $("listen-actions").replaceChildren(...actions);
}

// Host – only the state of the headphones button at the top (highlighted, a badge with the
// number of listeners); guest – a compact chip above the player bar, because their playback
// buttons are disabled.
function renderListen() {
  const s = listenState;
  const note = listenNote(s);
  document.documentElement.classList.toggle("listen-guest", s.mode === "guest");
  const open = $("listen-open");
  const label = s.mode === "off" ? t("Слухати разом") : [listenTitle(s), note].filter(Boolean).join(" · ");
  open.title = label;
  open.setAttribute("aria-label", label);
  open.setAttribute("aria-pressed", String(s.mode !== "off"));
  open.dataset.count = s.mode === "host" && s.listeners ? String(Math.min(s.listeners, 99)) : "";
  open.classList.toggle("listen-offline", s.mode !== "off" && !s.connected);
  const banner = $("listen-banner");
  banner.hidden = s.mode !== "guest";
  if (s.mode === "guest") {
    banner.classList.toggle("warn", Boolean(note));
    banner.title = label;
    const leave = t("Від'єднатися");
    const similar = !note && s.similar ? t("Схожа версія: {title}", { title: s.similar }) : "";
    if (similar) banner.title = similar;
    banner.replaceChildren(
      icon("listen"),
      h("span", { class: "listen-banner-text", text: note || similar || label }),
      similar ? h("button", { class: "listen-wrong", type: "button", text: t("Не та пісня"), onclick: wrongSong }) : "",
      h("button", { class: "listen-leave", type: "button", title: leave, "aria-label": leave, onclick: stopListen }, icon("close")),
    );
  }
  // While a name or a link is being typed the dialog is not redrawn: the field would lose
  // the input.
  const typing = $("listen-dialog").contains(document.activeElement) && document.activeElement.matches("input[type=text]");
  if (isOpen($("listen-dialog")) && !typing) renderListenDialog();
}

$("listen-open").addEventListener("click", () => {
  renderListenDialog();
  showAnimated($("listen-dialog"));
});
$("listen-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeListenDialog();
});
listen("listen", (event) => {
  const before = listenState;
  listenState = event.payload;
  const n = listenState.listeners || 0;
  if (listenState.mode === "host" && before.mode === "host" && before.url === listenState.url && n > (before.listeners || 0)) {
    toast(t("Приєднався слухач – разом: {n}", { n }));
  }
  renderListen();
});
listen("listen-offer", (event) => {
  listenOffer = event.payload;
  renderListenDialog();
  showAnimated($("listen-dialog"));
});
listen("service", () => renderListen());
listen("listen-notice", (event) => toast(event.payload));
i18n.onChange(renderListen);
invoke("listen_name_get")
  .then((name) => (listenName = String(name)))
  .catch(() => {});
invoke("listen_auto_get")
  .then((on) => (listenAuto = Boolean(on)))
  .catch(() => {});
invoke("listen_get")
  .then((state) => {
    listenState = state;
    renderListen();
  })
  .catch(() => {});
