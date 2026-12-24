"use strict";

for (const item of document.querySelectorAll(".nav-item")) {
  item.addEventListener("click", () => {
    if (item.dataset.route === "search") {
      navigate({ name: "search", query: searchInput.value });
      searchInput.focus();
    } else {
      navigate({ name: item.dataset.route });
    }
  });
}
$("brand").addEventListener("click", () => navigate({ name: "home" }));
function goBack() {
  if (historyIndex > 0) navigate(historyStack[--historyIndex], { push: false });
}
function goForward() {
  if (historyIndex < historyStack.length - 1) navigate(historyStack[++historyIndex], { push: false });
}
$("go-back").addEventListener("click", goBack);
$("go-forward").addEventListener("click", goForward);
for (const type of ["mousedown", "auxclick"]) {
  window.addEventListener(type, (event) => event.button >= 3 && event.preventDefault());
}
window.addEventListener("mouseup", (event) => {
  if (event.button !== 3 && event.button !== 4) return;
  event.preventDefault();
  if (event.button === 4) goForward();
  else if (isOpen($("now"))) closeNow();
  else goBack();
});

const searchInput = $("search-input");
const suggestionBox = $("suggestions");
let suggestTimer = 0;
let suggestToken = 0;
let suggestIndex = -1;

function hideSuggestions() {
  suggestionBox.hidden = true;
  suggestIndex = -1;
  for (const row of historyRows()) row.classList.remove("active");
}

// On an empty search page the history lives in the page itself (`searchHome`), not in suggestions over the
// tiles.
const historyRows = () => [...document.querySelectorAll("#search-history > *")];
const onSearchHome = () => {
  const route = historyStack[historyIndex];
  return Boolean(route) && route.name === "search" && !(route.query || "").trim();
};

// Each service remembers its own queries.
const searchKey = () => (onSpotify() ? "searchHistorySpotify" : "searchHistory");
const searchHistory = () => {
  try {
    return JSON.parse(localStorage.getItem(searchKey())) || [];
  } catch (_) {
    return [];
  }
};
function rememberSearch(query) {
  if (privacyState?.private) return;
  const list = searchHistory().filter((q) => q.toLowerCase() !== query.toLowerCase());
  localStorage.setItem(searchKey(), JSON.stringify([query, ...list].slice(0, 15)));
}
function forgetSearch(query) {
  localStorage.setItem(searchKey(), JSON.stringify(searchHistory().filter((q) => q !== query)));
}
function pastRows(past) {
  return past.map((label) =>
    h(
      "button",
      { class: "suggestion suggestion-past", type: "button", onmousedown: (event) => event.preventDefault(), onclick: () => runSearch(label) },
      icon("history"),
      h("span", { class: "suggestion-text", text: label }),
      h(
        "span",
        {
          class: "suggestion-forget",
          title: t("Прибрати з історії"),
          onclick: (event) => {
            event.stopPropagation();
            forgetSearch(label);
            refreshSuggestions();
          },
        },
        icon("close"),
      ),
    ),
  );
}
function clearHistoryRow() {
  const clear = () => {
    localStorage.removeItem(searchKey());
    searchInput.value = "";
    refreshSuggestions();
  };
  return h("button", { class: "suggestion suggestion-item", type: "button", text: t("Очистити історію пошуку"), onmousedown: (event) => event.preventDefault(), onclick: clear });
}
const recentRows = () => {
  const past = pastRows(searchHistory().slice(0, 8));
  return past.length ? [...past, clearHistoryRow()] : [];
};
function showSuggestions(past, queries, entities = []) {
  const rows = [
    ...pastRows(past),
    ...queries.filter((label) => !past.some((q) => q.toLowerCase() === label.toLowerCase())).map((label) => h("button", { class: "suggestion", type: "button", text: label, onmousedown: (event) => event.preventDefault(), onclick: () => runSearch(label) })),
    ...entities.map((item) => {
      const row = h(
        "button",
        {
          class: "suggestion suggestion-item",
          type: "button",
          onmousedown: (event) => event.preventDefault(),
          onclick: () => {
            hideSuggestions();
            suggestToken += 1;
            searchInput.blur();
            if (item.type === "track") playRadio(item);
            else navigate({ name: "page", id: item.browseId, kind: item.type });
          },
        },
        h("span", { class: `suggestion-art${item.type === "artist" ? " round" : ""}` }, image(item.cover, 120)),
        h(
          "span",
          { class: "suggestion-text" },
          item.title,
          h("span", { class: "suggestion-sub", text: item.type === "track" ? `${t("Пісня")} • ${item.artist}` : item.type === "artist" ? `${t("Виконавець")} • ${item.subtitle || ""}`.replace(/ • $/, "") : item.subtitle || "" }),
        ),
      );
      return withMenu(row, { item });
    }),
  ];
  openSuggestions(rows);
}
function openSuggestions(rows) {
  suggestionBox.replaceChildren(...rows);
  suggestionBox.hidden = !rows.length;
  suggestIndex = -1;
}
function refreshSuggestions() {
  clearTimeout(suggestTimer);
  const text = searchInput.value.trim();
  if (onSearchHome()) $("search-history")?.replaceChildren(...recentRows());
  if (text.length < 2) {
    suggestToken += 1;
    hideSuggestions();
    if (!onSearchHome() && document.activeElement === searchInput) openSuggestions(recentRows());
    return;
  }
  const past = searchHistory().filter((q) => q.toLowerCase().startsWith(text.toLowerCase()) && q.toLowerCase() !== text.toLowerCase()).slice(0, 3);
  // Spotify has no separate suggestions, so this is the search itself: after a pause in typing, and the
  // answer is kept for Enter.
  if (onSpotify()) {
    const token = ++suggestToken;
    showSuggestions(past, []);
    if (text.length < 3) return;
    suggestTimer = setTimeout(async () => {
      const found = await spSearch(text).catch(() => null);
      if (!found || token !== suggestToken || document.activeElement !== searchInput) return;
      showSuggestions(past, [], [...found.tracks.items.filter((track) => !track.unavailable).slice(0, 3), ...found.artists.items.slice(0, 1), ...found.albums.items.slice(0, 1)]);
    }, 700);
    return;
  }
  suggestTimer = setTimeout(async () => {
    const token = ++suggestToken;
    let found = { queries: [], items: [] };
    try {
      found = await yt("suggestions", text);
    } catch (_) {}
    if (token !== suggestToken || document.activeElement !== searchInput) return;
    showSuggestions(past, found.queries || [], found.items || []);
  }, 220);
}
function runSearch(query) {
  hideSuggestions();
  suggestToken += 1;
  clearTimeout(suggestTimer);
  if (!query.trim()) return navigate({ name: "search" });
  searchInput.value = query;
  rememberSearch(query.trim());
  navigate({ name: "search", query });
  view.focus();
}
searchInput.addEventListener("input", refreshSuggestions);
searchInput.addEventListener("focus", refreshSuggestions);
searchInput.addEventListener("keydown", (event) => {
  const items = suggestionBox.hidden ? historyRows() : [...suggestionBox.children];
  if ((event.key === "ArrowDown" || event.key === "ArrowUp") && items.length) {
    event.preventDefault();
    suggestIndex = (suggestIndex + (event.key === "ArrowDown" ? 1 : -1) + items.length) % items.length;
    items.forEach((node, i) => node.classList.toggle("active", i === suggestIndex));
    const row = items[suggestIndex];
    if (!row.classList.contains("suggestion-item")) searchInput.value = row.querySelector(".suggestion-text")?.textContent ?? row.textContent;
  } else if (event.key === "Enter" && items[suggestIndex]?.classList.contains("suggestion-item")) {
    event.preventDefault();
    items[suggestIndex].click();
  } else if (event.key === "Escape") {
    hideSuggestions();
  }
});
searchInput.addEventListener("blur", () => setTimeout(hideSuggestions, 120));
$("search-form").addEventListener("submit", (event) => {
  event.preventDefault();
  runSearch(searchInput.value);
});

$("pb-play").addEventListener("click", () => control("toggle"));
$("pb-prev").addEventListener("click", () => control("previous"));
$("pb-next").addEventListener("click", () => control("next"));
$("pb-shuffle").addEventListener("click", () => control("shuffle"));
$("pb-repeat").addEventListener("click", () => control("repeat"));
$("pb-mini").addEventListener("click", () => invoke("toggle_mini_player"));
$("pb-open").addEventListener("click", () => (isOpen($("now")) ? closeNow() : openNow()));
$("pb-lyrics").addEventListener("click", () => (isOpen($("now")) ? closeNow() : openNow("off")));
$("now-close").addEventListener("click", closeNow);
$("pb-queue").addEventListener("click", () => {
  if (isOpen($("now"))) {
    $("now").dataset.queue = nowQueueShown() ? "off" : "on";
  } else {
    const panel = $("queue-panel");
    if (isOpen(panel)) hideAnimated(panel);
    else showAnimated(panel);
  }
  syncQueueButton();
  renderQueue();
});
$("queue-clear").addEventListener("click", () => invoke("queue_clear"));

let remoteAddress = null;
async function openRemote(address = remoteAddress) {
  const dialog = $("remote-dialog");
  if (!isOpen(dialog)) showAnimated(dialog);
  remoteAddress = address;
  try {
    const info = await invoke("remote_info", { address });
    $("remote-qr").hidden = !info.enabled;
    if (info.enabled) {
      $("remote-qr").src = `data:image/svg+xml;charset=utf-8,${encodeURIComponent(info.qrSvg)}`;
      $("remote-text").textContent = t("Наведи камеру телефона на код. Телефон має бути в тій самій Wi-Fi мережі, що й ПК.");
    } else {
      $("remote-text").textContent = t("Пульт вимкнено (remote_port = 0 у config.json) або ПК не в мережі.");
    }
    $("remote-url").textContent = info.url;
    const addresses = $("remote-addresses");
    addresses.hidden = info.addresses.length < 2;
    addresses.replaceChildren(
      ...info.addresses.map((option) => {
        const chip = document.createElement("button");
        chip.className = "chip";
        chip.textContent = option;
        chip.title = t("Адреса ПК у мережі – вибери ту, що в одній мережі з телефоном");
        chip.setAttribute("aria-selected", String(info.url.includes(`//${option}:`)));
        chip.addEventListener("click", () => openRemote(option));
        return chip;
      }),
    );
  } catch (error) {
    $("remote-text").textContent = String(error);
  }
  renderRemoteDevices();
}
async function renderRemoteDevices() {
  const devices = await invoke("remote_devices").catch(() => []);
  $("remote-devices-title").hidden = !devices.length;
  $("remote-forget-all").hidden = devices.length < 2;
  $("remote-devices").replaceChildren(
    ...devices.map((device) => {
      const name = document.createElement("div");
      name.className = "remote-device-name";
      name.textContent = device.name || t("Спарений раніше");
      const added = document.createElement("div");
      added.className = "remote-device-added";
      const date = new Date(device.added * 1000).toLocaleDateString(i18n.locale, { day: "numeric", month: "long", year: "numeric" });
      added.textContent = t("Спарено {date}", { date });
      const text = document.createElement("div");
      text.append(name, added);
      const forget = document.createElement("button");
      forget.className = "text-btn";
      forget.textContent = t("Відключити");
      forget.addEventListener("click", () => invoke("remote_forget", { id: device.id }));
      const row = document.createElement("div");
      row.className = "remote-device";
      row.append(text, forget);
      return row;
    }),
  );
}
listen("remote-devices", () => {
  if (isOpen($("remote-dialog"))) openRemote();
});
$("remote-forget-all").addEventListener("click", () => invoke("remote_forget", { id: null }));
let pairId = 0;
const answerPair = (allow) => {
  if (pairId) invoke("pair_answer", { id: pairId, allow });
  pairId = 0;
  hideAnimated($("pair-dialog"));
};
listen("pair-request", (event) => {
  pairId = event.payload.id;
  $("pair-text").textContent = t("«{name}» хоче грати й керувати музикою Nota на цьому ПК і взяти вхід у Google для відтворення на телефоні. Дозволяй лише своєму телефону.", { name: event.payload.name });
  $("pair-code").textContent = event.payload.code;
  showAnimated($("pair-dialog"));
});
listen("pair-done", (event) => {
  if (event.payload.id === pairId) answerPair(false);
});
$("pair-allow").addEventListener("click", () => answerPair(true));
$("pair-deny").addEventListener("click", () => answerPair(false));

const closeRemote = () => hideAnimated($("remote-dialog"));
$("remote-open").addEventListener("click", () => openRemote(null));
$("remote-close").addEventListener("click", closeRemote);
$("remote-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closeRemote();
});

$("now-translate").addEventListener("click", () => {
  translation.on = !translation.on;
  $("now-translate").setAttribute("aria-pressed", String(translation.on));
  renderedLyrics = "";
  renderLyrics();
});

for (const id of ["pb-playlist", "now-playlist"]) {
  $(id).addEventListener("click", (event) => {
    event.stopPropagation();
    openPlaylists(player.track);
  });
}
$("playlist-close").addEventListener("click", closePlaylists);
$("playlist-dialog").addEventListener("click", (event) => {
  if (event.target === event.currentTarget) closePlaylists();
});

for (const box of document.querySelectorAll(".pb-left [data-rate], .now-rate")) {
  box.addEventListener("click", (event) => {
    const button = event.target.closest("[data-rate-value]");
    if (!button || !player.track) return;
    event.stopPropagation();
    rateTrack(player.track.videoId, player.rating, button.dataset.rateValue);
  });
}

// Custom title bar: the main app window has no system frame. On the remote (remote.js)
// there is no window module – then the buttons are hidden through the CSS class .remote.
if (window.__TAURI__.window) {
  const appWindow = window.__TAURI__.window.getCurrentWindow();
  const maxBtn = $("win-max");
  const icMax = maxBtn.querySelector(".ic-max");
  const icRestore = maxBtn.querySelector(".ic-restore");
  const syncMax = async () => {
    let maxed = false;
    try {
      maxed = await appWindow.isMaximized();
    } catch (_) {}
    icMax.hidden = maxed;
    icRestore.hidden = !maxed;
    const label = maxed ? t("Відновити") : t("Розгорнути");
    maxBtn.title = label;
    maxBtn.setAttribute("aria-label", label);
  };
  $("win-min").addEventListener("click", () => appWindow.minimize().catch(() => {}));
  $("win-close").addEventListener("click", () => appWindow.close().catch(() => {}));
  maxBtn.addEventListener("click", async () => {
    await appWindow.toggleMaximize().catch(() => {});
    syncMax();
  });
  subscriptions.push(appWindow.onResized(() => syncMax()));
  window.addEventListener("language", syncMax);
  syncMax();
  for (const handle of document.querySelectorAll(".win-resize .rz")) {
    handle.addEventListener("mousedown", (event) => {
      if (event.button === 0) appWindow.startResizeDragging(handle.dataset.resize).catch(() => {});
    });
  }
}
