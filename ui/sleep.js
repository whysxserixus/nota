"use strict";

// Sleep timer: the countdown runs in Rust (`src/timer.rs`), here are the `.sleep-open` buttons, the
// dialog and the time left.
const SLEEP_MINUTES = [15, 30, 45, 60, 90];
let sleepTimer = { mode: "off", minutes: 0, left: 0 };
let sleepUntil = 0;

function sleepLabel() {
  if (sleepTimer.mode === "track") return t("Пауза в кінці треку");
  if (sleepTimer.mode === "time") return t("Пауза через {n} хв", { n: Math.max(1, Math.ceil((sleepUntil - Date.now()) / 60000)) });
  return "";
}

function renderSleep() {
  const label = sleepLabel();
  for (const button of document.querySelectorAll(".sleep-open")) {
    button.title = label || t("Таймер сну");
    button.setAttribute("aria-label", label ? `${t("Таймер сну")}: ${label}` : t("Таймер сну"));
    button.setAttribute("aria-pressed", String(Boolean(label)));
  }
  if (!isOpen($("sleep-dialog"))) return;
  $("sleep-text").textContent = label || t("Музика плавно стихне й стане на паузу.");
  $("sleep-off").hidden = !label;
  const options = [...SLEEP_MINUTES.map((n) => [n, t("{n} хв", { n })]), ["track", t("У кінці треку")]];
  $("sleep-choice").replaceChildren(chips(options, sleepTimer.mode === "time" ? sleepTimer.minutes : sleepTimer.mode, (value) => (value === "track" ? setSleep(null, true) : setSleep(value))));
}

function applySleep(next) {
  sleepTimer = next;
  sleepUntil = Date.now() + next.left * 1000;
  renderSleep();
}

async function setSleep(minutes, track = false) {
  try {
    applySleep(await invoke("sleep_set", { minutes, track }));
  } catch (error) {
    toast(String(error));
  }
}

function openSleep() {
  showAnimated($("sleep-dialog"));
  renderSleep();
}

const closeSleep = () => hideAnimated($("sleep-dialog"));
for (const button of document.querySelectorAll(".sleep-open")) button.addEventListener("click", openSleep);
$("sleep-off").addEventListener("click", () => setSleep(null));
$("sleep-close").addEventListener("click", closeSleep);
$("sleep-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeSleep();
});
$("sleep-custom").addEventListener("submit", (event) => {
  event.preventDefault();
  const minutes = Math.round(Number($("sleep-minutes").value));
  if (minutes > 0) setSleep(minutes);
  $("sleep-minutes").value = "";
});
listen("sleep-timer", (event) => applySleep(event.payload));
i18n.onChange(renderSleep);
setInterval(() => sleepTimer.mode === "time" && !document.hidden && renderSleep(), 10000);
invoke("sleep_get").then(applySleep).catch(() => {});
