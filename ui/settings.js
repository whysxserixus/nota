"use strict";

const RESUME_MODES = () => [
  ["paused", t("На паузі")],
  ["play", t("Одразу грати")],
  ["off", t("Ні")],
];
function renderResume(mode) {
  $("resume-mode").replaceChildren(chips(RESUME_MODES(), mode, pickResume));
}
async function pickResume(mode) {
  try {
    await invoke("resume_set", { mode });
    renderResume(mode);
    toast(t("Діятиме з наступного запуску"));
  } catch (error) {
    toast(String(error));
  }
}
async function openParty() {
  showAnimated($("party-dialog"));
  try {
    const info = await invoke("party_start");
    $("party-qr").src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qrSvg)}`;
    $("party-qr").hidden = false;
    $("party-url").textContent = info.url;
    $("party-open").setAttribute("aria-pressed", "true");
  } catch (error) {
    $("party-qr").hidden = true;
    $("party-url").textContent = String(error);
  }
}
const closeParty = () => hideAnimated($("party-dialog"));
$("party-open").addEventListener("click", openParty);
$("party-close").addEventListener("click", closeParty);
$("party-stop").addEventListener("click", () => {
  invoke("party_stop").catch(() => {});
  $("party-open").setAttribute("aria-pressed", "false");
  closeParty();
  toast(t("Вечірку завершено"));
});
$("party-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeParty();
});
listen("party-added", (event) => toast(t("Гість додав: {title}", { title: event.payload })));
const EQ_PRESETS = () => [
  ["off", t("Вимкнено")],
  ["bass", t("Більше басів")],
  ["vocal", t("Голос")],
];
function renderEq(preset) {
  const known = EQ_PRESETS().some(([value]) => value === preset);
  $("eq-choice").replaceChildren(chips(EQ_PRESETS(), known ? preset : "off", pickEq));
}
async function pickEq(preset) {
  try {
    await invoke("eq_set", { preset });
    renderEq(preset);
  } catch (error) {
    toast(String(error));
  }
}
const CROSSFADE = () => [[0, t("Вимкнено")], ...[2, 3, 5, 8].map((n) => [n, t("{n} с", { n })])];
function renderCrossfade(seconds) {
  $("crossfade-choice").replaceChildren(chips(CROSSFADE(), seconds, pickCrossfade));
}
async function pickCrossfade(seconds) {
  try {
    await invoke("crossfade_set", { seconds });
    renderCrossfade(seconds);
  } catch (error) {
    toast(String(error));
  }
}
function renderMonitors(view) {
  for (const row of document.querySelectorAll(".monitor-setting")) row.hidden = view.monitors.length < 2;
  const screens = view.monitors.map((m) => [m.id, m.primary ? t("{label} (основний)", { label: m.label }) : m.label]);
  $("monitor-choice").replaceChildren(chips([["", t("Де закрив")], ...screens], view.selected, (id) => pickMonitor(id, false, view)));
  $("mini-monitor-choice").replaceChildren(chips([["same", t("Як Nota")], ["", t("Де закрив")], ...screens], view.mini, (id) => pickMonitor(id, true, view)));
  $("mini-hides-main").checked = view.miniHidesMain;
}
async function pickMonitor(id, mini, view) {
  try {
    await invoke("monitor_set", { id, mini });
    renderMonitors(mini ? { ...view, mini: id } : { ...view, selected: id });
  } catch (error) {
    toast(String(error));
  }
}
$("mini-hides-main").addEventListener("change", (event) => {
  invoke("mini_hides_main_set", { on: event.target.checked }).catch((error) => toast(String(error)));
});
const LANGUAGES = () => [
  ["", t("Як у системі")],
  ["uk", "Українська"],
  ["en", "English"],
  ["ru", "Русский"],
];
function renderLanguage(selected) {
  $("language-choice").replaceChildren(chips(LANGUAGES(), selected, pickLanguage));
}
async function pickLanguage(lang) {
  try {
    await invoke("language_set", { lang });
    renderLanguage(lang);
  } catch (error) {
    toast(String(error));
  }
}
function openSettings() {
  showAnimated($("settings-dialog"));
  loadSettings();
}
async function loadSettings() {
  try {
    renderLanguage((await invoke("language_get")).selected);
  } catch (_) {
    $("language-choice").closest(".setting-choice").hidden = true;
  }
  try {
    $("autostart").checked = await invoke("autostart_get");
  } catch (_) {}
  try {
    const sound = await invoke("sound_get");
    $("compressor").checked = sound.compressor;
    renderEq(sound.eq);
    renderCrossfade(sound.crossfade ?? 0);
    renderPrivacy(await invoke("privacy_get"));
    renderLastfm(await invoke("lastfm_get"));
  } catch (_) {
    $("compressor").closest(".switch-row").hidden = true;
    $("discord-enabled").closest(".switch-row").hidden = true;
    $("discord-lyrics").closest(".switch-row").hidden = true;
    $("eq-choice").closest(".setting-choice").hidden = true;
  }
  try {
    renderResume(await invoke("resume_get"));
  } catch (_) {}
  try {
    renderMonitors(await invoke("monitors_get"));
  } catch (_) {
    for (const row of document.querySelectorAll(".monitor-setting")) row.hidden = true;
    $("mini-hides-main").closest(".switch-row").hidden = true;
  }
}
const closeSettings = () => hideAnimated($("settings-dialog"));
$("settings-open").addEventListener("click", openSettings);
$("settings-close").addEventListener("click", closeSettings);
$("settings-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeSettings();
});
$("autostart").addEventListener("change", async (event) => {
  const wanted = event.target.checked;
  try {
    event.target.checked = await invoke("autostart_set", { enabled: wanted });
    toast(wanted ? t("Nota запускатиметься разом з Windows") : t("Автозапуск вимкнено"));
  } catch (error) {
    event.target.checked = !wanted;
    toast(String(error));
  }
});
let privacyState = null;
function renderPrivacy(state) {
  privacyState = state;
  $("discord-enabled").checked = state.discord;
  $("discord-lyrics").checked = state.lyrics;
  $("discord-lyrics").closest(".switch-row").hidden = !state.discord || $("discord-enabled").closest(".switch-row").hidden;
  $("private-open").setAttribute("aria-pressed", String(state.private));
  $("private-open").title = state.private ? t("Приватний режим увімкнено – Discord і Last.fm не бачать, що грає") : t("Приватний режим");
}
async function setPrivacy(key, on) {
  try {
    renderPrivacy(await invoke("privacy_set", { key, on }));
  } catch (error) {
    toast(String(error));
  }
}
$("discord-enabled").addEventListener("change", (event) => setPrivacy("discord", event.target.checked));
$("discord-lyrics").addEventListener("change", (event) => setPrivacy("lyrics", event.target.checked));
$("private-open").addEventListener("click", async () => {
  const on = $("private-open").getAttribute("aria-pressed") !== "true";
  await setPrivacy("private", on);
  toast(on ? t("Приватний режим: Discord і Last.fm не бачать, що ти слухаєш") : t("Приватний режим вимкнено"));
});
listen("privacy", (event) => renderPrivacy(event.payload));
invoke("privacy_get").then(renderPrivacy).catch(() => {});
function renderLastfm(user) {
  $("lastfm-status").textContent = user ? t("Підключено: {user} – скробли й «Зараз слухає»", { user }) : t("Скроблінг і «Зараз слухає»");
  $("lastfm-button").textContent = user ? t("Відключити") : t("Підключити");
  $("lastfm-button").dataset.user = user || "";
}
renderLastfm("");
$("lastfm-button").addEventListener("click", async (event) => {
  const button = event.currentTarget;
  if (button.dataset.user) {
    await invoke("lastfm_disconnect").catch(() => {});
    renderLastfm("");
    return;
  }
  button.disabled = true;
  $("lastfm-status").textContent = t("У браузері відкрилась сторінка Last.fm – натисни «Allow access»…");
  try {
    renderLastfm(await invoke("lastfm_connect"));
    toast(t("Last.fm підключено"));
  } catch (error) {
    renderLastfm("");
    toast(String(error));
  } finally {
    button.disabled = false;
  }
});
$("compressor").addEventListener("change", (event) => {
  invoke("compressor_set", { on: event.target.checked }).catch(() => {});
  toast(event.target.checked ? t("Гучність вирівнюється") : t("Вирівнювання гучності вимкнено"));
});
