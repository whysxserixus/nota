"use strict";

const EQ_HZ = ["60", "170", "500", "1.5k", "5k", "12k"];
const EQ_MAX = 12;
const EQ_NAMES = () => ({
  off: t("Вимкнено"),
  bass: t("Більше басів"),
  vocal: t("Голос"),
  rock: t("Рок"),
  electronic: t("Електроніка"),
  hiphop: t("Хіп-хоп"),
  pop: t("Поп"),
  treble: t("Більше верхів"),
  night: t("Ніч"),
  custom: t("Свій"),
});
const EFFECTS = () => [
  ["none", t("Без ефекту")],
  ["underwater", t("Під водою")],
  ["hall", t("Концертна зала")],
  ["orbit", t("Навколо голови")],
  ["phone", t("Старе радіо")],
];

let eqGains = EQ_HZ.map(() => 0);
let eqTimer = 0;
let eqDragging = false;

const eqX = (i) => ((i + 0.5) / EQ_HZ.length) * 100;
const eqY = (gain) => 50 - (gain / EQ_MAX) * 42;

const eqPoints = EQ_HZ.map((hz, i) => {
  const point = h("button", {
    class: "eq-point",
    type: "button",
    role: "slider",
    "aria-label": `${hz} Hz`,
    "aria-orientation": "vertical",
    "aria-valuemin": -EQ_MAX,
    "aria-valuemax": EQ_MAX,
  });
  point.style.left = `${eqX(i)}%`;
  point.addEventListener("pointerdown", (event) => {
    if (event.button) return;
    point.setPointerCapture(event.pointerId);
    eqDragging = true;
  });
  point.addEventListener("pointermove", (event) => {
    if (!point.hasPointerCapture(event.pointerId)) return;
    const box = $("eq-graph").getBoundingClientRect();
    const percent = ((event.clientY - box.top) / box.height) * 100;
    changeEqBand(i, ((50 - percent) / 42) * EQ_MAX);
  });
  point.addEventListener("lostpointercapture", () => (eqDragging = false));
  point.addEventListener("dblclick", () => changeEqBand(i, 0));
  point.addEventListener("keydown", (event) => {
    const step = { ArrowUp: 1, ArrowRight: 1, ArrowDown: -1, ArrowLeft: -1 }[event.key];
    if (!step && event.key !== "Home") return;
    event.preventDefault();
    event.stopPropagation();
    changeEqBand(i, step ? eqGains[i] + step : 0);
  });
  return point;
});
$("eq-graph").append(...eqPoints);
$("eq-labels").append(...EQ_HZ.map((hz) => h("span", { text: hz })));

function drawEq() {
  let path = `M0 ${eqY(eqGains[0])}`;
  eqGains.forEach((gain, i) => {
    const x = eqX(i);
    const y = eqY(gain);
    if (i) {
      const middle = (eqX(i - 1) + x) / 2;
      path += `C${middle} ${eqY(eqGains[i - 1])} ${middle} ${y} ${x} ${y}`;
    } else {
      path += `L${x} ${y}`;
    }
    const text = `${gain > 0 ? "+" : ""}${gain}`;
    eqPoints[i].style.top = `${y}%`;
    eqPoints[i].dataset.gain = text;
    eqPoints[i].classList.toggle("high", gain > 8);
    eqPoints[i].setAttribute("aria-valuenow", gain);
    eqPoints[i].setAttribute("aria-valuetext", `${text} dB`);
  });
  $("eq-curve").setAttribute("d", `${path}L100 ${eqY(eqGains.at(-1))}`);
}

function changeEqBand(i, value) {
  const gain = Math.max(-EQ_MAX, Math.min(EQ_MAX, Math.round(value * 2) / 2)) || 0;
  if (gain === eqGains[i]) return;
  eqGains[i] = gain;
  drawEq();
  if (eqTimer) return;
  eqTimer = setTimeout(() => {
    eqTimer = 0;
    soundInvoke("eq_bands_set", { bands: eqGains });
  }, 80);
}

async function soundInvoke(command, args) {
  try {
    renderSound(await invoke(command, args));
    return true;
  } catch (error) {
    toast(String(error));
    return false;
  }
}

function renderSound(sound) {
  const names = EQ_NAMES();
  const mine = sound.eqMine.map((preset) => [`my:${preset.name}`, preset.name]);
  const options = [["off", names.off], ...sound.eqPresets.map(({ id }) => [id, names[id] || id]), ...mine, ["custom", names.custom]];
  $("eq-choice").replaceChildren(chips(options, sound.eq, (preset) => soundInvoke("eq_set", { preset })));
  $("effect-choice").replaceChildren(chips(EFFECTS(), sound.effect, (effect) => soundInvoke("effect_set", { effect })));

  const own = sound.eq.startsWith("my:");
  $("eq-delete").hidden = !own;
  $("eq-delete").dataset.name = own ? sound.eq.slice(3) : "";
  $("eq-save-row").hidden = sound.eq !== "custom";
  $("eq-graph").classList.toggle("off", sound.eq === "off");

  // While the point is being dragged, the answer to the previous step is already outdated.
  if (eqDragging || eqTimer) return;
  const preset = [...sound.eqPresets, ...sound.eqMine.map((p) => ({ id: `my:${p.name}`, bands: p.bands }))].find(({ id }) => id === sound.eq);
  eqGains = sound.eq === "off" ? EQ_HZ.map(() => 0) : [...(preset ? preset.bands : sound.eqBands)];
  drawEq();
}

$("eq-save-row").addEventListener("submit", async (event) => {
  event.preventDefault();
  if (await soundInvoke("eq_preset_save", { name: $("eq-name").value })) $("eq-name").value = "";
});
$("eq-delete").addEventListener("click", () => soundInvoke("eq_preset_delete", { name: $("eq-delete").dataset.name }));

const spectrumBox = $("eq-spectrum");
listen("spectrum", ({ payload: bins }) => {
  const { clientWidth: width, clientHeight: height } = spectrumBox;
  if (!width || !bins.length) return;
  const ratio = window.devicePixelRatio || 1;
  if (spectrumBox.width !== Math.round(width * ratio)) spectrumBox.width = Math.round(width * ratio);
  if (spectrumBox.height !== Math.round(height * ratio)) spectrumBox.height = Math.round(height * ratio);
  const paint = spectrumBox.getContext("2d");
  const step = spectrumBox.width / bins.length;
  paint.clearRect(0, 0, spectrumBox.width, spectrumBox.height);
  paint.fillStyle = getComputedStyle(spectrumBox).color;
  bins.forEach((bin, i) => {
    const bar = (bin / 255) * spectrumBox.height;
    paint.fillRect(i * step + step * 0.15, spectrumBox.height - bar, step * 0.7, bar);
  });
});

let spectrumTimer = 0;
function watchSpectrum() {
  clearInterval(spectrumTimer);
  if (document.documentElement.classList.contains("remote") || onSpotify()) return;
  const ask = () => {
    if (!isOpen($("settings-dialog"))) return clearInterval(spectrumTimer);
    if (!document.hidden) invoke("spectrum_watch").catch(() => {});
  };
  spectrumTimer = setInterval(ask, 2000);
  ask();
}
