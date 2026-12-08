"use strict";

// «Слухати разом»: стан приходить з Rust (`listen_get`, подія `listen`), тут лише показ і кнопки.
let listenState = { mode: "off" };
let listenBusy = false;
let listenAuto = false;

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
    h("span", {}, h("span", { text: t("Відкривати кімнату самому") }), h("small", { text: t("Щойно заграє музика – у статусі Discord з'являється «Listen along». Після 10 хв тиші кімната закривається") })),
    input,
  );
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

const stopListen = () => invoke("listen_stop").catch((error) => toast(String(error)));

async function joinListen(input) {
  try {
    await invoke("listen_join", { link: input.value });
    hideAnimated($("listen-dialog"));
  } catch (error) {
    toast(String(error));
  }
}

function listenTitle(s) {
  if (s.mode === "host") return t("Слухають разом: {n}", { n: s.listeners || 0 });
  return s.hostName ? t("Слухаю разом з {name}", { name: s.hostName }) : t("Слухати разом");
}

function listenNote(s) {
  if (!s.connected) return t("Немає зв'язку з сервером – перепідключаюсь");
  if (s.mode !== "guest") return "";
  if (!s.hostOnline) return t("Хост зник – чекаю…");
  if (s.unavailable) return t("Трек недоступний: {title} – чекаю наступного", { title: s.unavailable });
  return "";
}

function renderListenDialog() {
  const s = listenState;
  const text = $("listen-text");
  const body = [];
  const actions = [];
  if (s.mode === "off") {
    text.textContent = t("Друзі з Nota чутимуть те саме, що й ти, в ту саму секунду. Хто ще без Nota, за посиланням отримає сторінку завантаження.");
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
    text.textContent = t("Надішли посилання друзям. Поки ти ведеш, у статусі Discord є кнопка «Listen along».");
    body.push(
      h("div", { class: "remote-url", text: s.url }),
      h("div", { class: "listen-count", text: [listenTitle(s), listenNote(s)].filter(Boolean).join(" · ") }),
      h("button", { class: "primary listen-start", type: "button", text: t("Скопіювати посилання"), onclick: copyListenLink }),
    );
    actions.push(h("button", { class: "text-btn", type: "button", text: t("Завершити"), onclick: stopListen }));
  } else {
    text.textContent = listenTitle(s);
    const note = listenNote(s);
    if (note) body.push(h("div", { class: "listen-count", text: note }));
    actions.push(h("button", { class: "text-btn", type: "button", text: t("Від'єднатися"), onclick: stopListen }));
  }
  if (s.mode !== "guest") body.push(listenAutoSwitch());
  if (s.mode === "off" && listenAuto && s.autoPaused) {
    body.push(
      h(
        "div",
        { class: "listen-count listen-paused" },
        h("span", { text: t("Автокімнату призупинено – відкриється, коли знову почнеш слухати") }),
        h("button", { class: "secondary", type: "button", text: t("Відкрити зараз"), disabled: listenBusy, onclick: resumeAutoListen }),
      ),
    );
  }
  actions.push(h("button", { class: "text-btn", type: "button", text: t("Готово"), onclick: () => hideAnimated($("listen-dialog")) }));
  $("listen-body").replaceChildren(...body);
  $("listen-actions").replaceChildren(...actions);
}

// Хост – лише стан кнопки з навушниками вгорі (підсвічена, бейдж з кількістю слухачів);
// гість – компактна плашка над панеллю плеєра, бо його кнопки керування вимкнено.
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
    banner.replaceChildren(
      icon("listen"),
      h("span", { class: "listen-banner-text", text: label }),
      h("button", { class: "listen-leave", type: "button", title: leave, "aria-label": leave, onclick: stopListen }, icon("close")),
    );
  }
  if (isOpen($("listen-dialog"))) renderListenDialog();
}

$("listen-open").addEventListener("click", () => {
  renderListenDialog();
  showAnimated($("listen-dialog"));
});
$("listen-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) hideAnimated($("listen-dialog"));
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
listen("listen-notice", (event) => toast(event.payload));
i18n.onChange(renderListen);
invoke("listen_auto_get")
  .then((on) => (listenAuto = Boolean(on)))
  .catch(() => {});
invoke("listen_get")
  .then((state) => {
    listenState = state;
    renderListen();
  })
  .catch(() => {});
