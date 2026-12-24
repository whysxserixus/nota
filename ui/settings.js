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
$("cover-motion").addEventListener("change", (event) => {
  setCoverMotion(event.target.checked);
  invoke("cover_motion_set", { on: event.target.checked }).catch((error) => toast(String(error)));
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
function renderSync(info) {
  const key = info && info.key ? info.key : "";
  const on = !!key;
  $("sync-qr").hidden = !(on && info.qr);
  if (on && info.qr) $("sync-qr").src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qr)}`;
  $("sync-key").hidden = !on;
  $("sync-key").textContent = key;
  $("sync-input").hidden = true;
  $("sync-input").value = "";
  $("sync-apply").hidden = true;
  $("sync-off").hidden = !on;
  $("sync-paste").hidden = false;
  $("sync-generate").textContent = on ? t("Створити новий") : t("Створити ключ");
}
async function loadSync() {
  try {
    renderSync(await invoke("sync_get"));
  } catch (_) {
    document.querySelector(".sync-setting")?.setAttribute("hidden", "");
  }
}
$("sync-generate").addEventListener("click", async () => {
  try {
    await invoke("sync_generate");
    await loadSync();
  } catch (error) {
    toast(String(error));
  }
});
$("sync-paste").addEventListener("click", () => {
  $("sync-input").hidden = false;
  $("sync-apply").hidden = false;
  $("sync-input").focus();
});
$("sync-apply").addEventListener("click", async () => {
  try {
    await invoke("sync_set", { key: $("sync-input").value.trim() });
    await loadSync();
    toast(t("Синхронізацію ввімкнено"));
  } catch (error) {
    toast(String(error));
  }
});
$("sync-input").addEventListener("keydown", (event) => {
  if (event.key === "Enter") $("sync-apply").click();
});
$("sync-off").addEventListener("click", async () => {
  try {
    await invoke("sync_set", { key: "" });
    await loadSync();
    toast(t("Синхронізацію вимкнено"));
  } catch (error) {
    toast(String(error));
  }
});
$("sync-key").addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText($("sync-key").textContent);
    toast(t("Ключ скопійовано"));
  } catch (_) {}
});
function openSettings() {
  showAnimated($("settings-dialog"));
  loadSettings();
  watchSpectrum();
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
    $("normalize").checked = sound.normalize;
    renderSound(sound);
    renderCrossfade(sound.crossfade ?? 0);
    renderPrivacy(await invoke("privacy_get"));
    renderLastfm(await invoke("lastfm_get"));
  } catch (_) {
    $("compressor").closest(".switch-row").hidden = true;
    for (const id of ["discord-enabled", "discord-spotify"]) $(id).closest(".switch-row").hidden = true;
    $("discord-lyrics").closest(".switch-row").hidden = true;
    for (const id of ["eq-choice", "effect-choice"]) $(id).closest(".setting-choice").hidden = true;
    $("eq-panel").hidden = true;
  }
  try {
    renderResume(await invoke("resume_get"));
  } catch (_) {}
  try {
    $("cover-motion").checked = await invoke("cover_motion_get");
  } catch (_) {
    $("cover-motion").closest(".switch-row").hidden = true;
  }
  try {
    $("skip-disliked").checked = await invoke("skip_disliked_get");
  } catch (_) {
    $("skip-disliked").closest(".switch-row").hidden = true;
  }
  await loadSync();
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
$("skip-disliked").addEventListener("change", (event) => {
  invoke("skip_disliked_set", { on: event.target.checked }).catch((error) => toast(String(error)));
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
  $("discord-spotify").checked = state.spotify;
  $("discord-lyrics").closest(".switch-row").hidden = !(onSpotify() ? state.spotify : state.discord) || $("discord-enabled").closest(".switch-row").hidden;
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
$("discord-spotify").addEventListener("change", (event) => setPrivacy("spotify", event.target.checked));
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
$("normalize").addEventListener("change", (event) => {
  invoke("normalize_set", { on: event.target.checked }).catch(() => {});
  toast(event.target.checked ? t("Гучність треків нормалізується") : t("Нормалізацію гучності вимкнено"));
});
