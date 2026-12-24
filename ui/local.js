"use strict";

// "Local files": folders, search and playback of files on this PC. The list comes from Rust in pages,
// because there may be thousands of files. The remote does not have these commands, so the section is
// hidden there.
const LOCAL_PAGE = 100;
let localQuery = "";
let localToken = 0;

const localRow = (track, index) => trackRow(track, [track], index, { play: () => localPlay({ id: track.videoId }) });
const localPlay = ({ id = null, shuffle = false } = {}) => invoke("local_play", { query: localQuery, id, shuffle }).catch((error) => toast(String(error)));

function localStatus({ scanning, done, found, failed, total }) {
  const count = `${exact.format(total)} ${plural(total, "трек", "треки", "треків")}`;
  if (scanning) return found ? t("Сканую: {done} з {found}", { done, found }) : t("Шукаю файли…");
  return failed ? `${count} · ${t("не вдалося прочитати: {failed}", { failed })}` : count;
}

async function fillLocalList(size = LOCAL_PAGE) {
  const list = $("local-list");
  if (!list) return;
  const token = ++localToken;
  const load = async (offset) => {
    const { total, tracks } = await invoke("local_search", { query: localQuery, offset, limit: LOCAL_PAGE });
    if (token !== localToken) return;
    const rows = rowParts(tracks.length, (i) => localRow(tracks[i], offset + i));
    if (offset) list.append(...rows);
    else list.replaceChildren(...rows);
    if (!total) list.replaceChildren(stateBox(localQuery ? t("Нічого не знайшлося") : t("Тут порожньо"), localQuery ? t("Спробуй інший запит.") : t("Додай теку з музикою – Nota знайде в ній mp3, m4a, flac, ogg, opus і wav.")));
    const shown = offset + tracks.length;
    if (shown >= total) return;
    if (shown < size) return load(shown);
    const more = new IntersectionObserver(([entry]) => {
      if (!entry.isIntersecting) return;
      more.disconnect();
      load(shown).catch(() => {});
    }, { root: view, rootMargin: "800px" });
    more.observe(list.lastElementChild);
  };
  await load(0);
}

async function paintLocal() {
  const state = await invoke("local_get");
  if (!$("local-folders")) return;
  $("local-status").textContent = localStatus(state);
  $("local-folders").replaceChildren(
    ...state.folders.map(({ path, count, missing }) =>
      h(
        "div",
        { class: "local-folder" },
        icon("folder"),
        h("span", { class: "local-path", text: path, title: path }),
        h("span", { class: "library-count", text: missing ? t("теки зараз немає") : `${exact.format(count)} ${plural(count, "трек", "треки", "треків")}` }),
        h("button", { class: "icon-btn", title: t("Прибрати теку"), "aria-label": t("Прибрати теку"), onclick: () => localAction("local_remove_folder", { path }) }, icon("close")),
      ),
    ),
  );
}

async function localAction(command, args) {
  try {
    if ((await invoke(command, args)) === false) return;
    await paintLocal();
    await fillLocalList();
  } catch (error) {
    toast(String(error));
  }
}

VIEWS.local = async () => {
  const search = h("input", { class: "sync-input local-search", type: "search", value: localQuery, placeholder: t("Пошук у локальних файлах"), "aria-label": t("Пошук у локальних файлах") });
  let timer = 0;
  search.addEventListener("input", () => {
    clearTimeout(timer);
    timer = setTimeout(() => {
      localQuery = search.value.trim();
      fillLocalList().catch(() => {});
    }, 150);
  });
  // The content arrives when the page is already in place: `render` inserts the nodes right after
  // this function.
  setTimeout(() => {
    paintLocal().catch(() => {});
    fillLocalList().catch(() => {});
  }, 0);
  const list = h("div", { id: "local-list", class: "tracks", "data-grows": "" });
  list.size = () => list.childElementCount * ROWS_PART;
  // After the ordinary fill above (timers run in order): the last one wins.
  list.grow = (size) => new Promise((done) => setTimeout(done)).then(() => Promise.all([paintLocal(), fillLocalList(size)]));
  return [
    h("h1", { text: t("Локальні файли") }),
    h("div", { id: "local-folders", class: "local-folders" }),
    h(
      "div",
      { class: "hero-actions library-actions" },
      h("button", { class: "primary", onclick: () => localPlay() }, icon("play"), t("Слухати")),
      h("button", { class: "secondary", onclick: () => localPlay({ shuffle: true }) }, icon("shuffle"), t("Перемішати")),
      h("button", { class: "secondary", onclick: () => localAction("local_add_folder") }, icon("plus"), t("Додати теку")),
      h("button", { class: "secondary", onclick: () => localAction("local_scan") }, icon("refresh"), t("Пересканувати")),
      h("span", { id: "local-status", class: "library-count" }),
    ),
    search,
    list,
  ];
};

listen("local", ({ payload }) => {
  const status = $("local-status");
  if (!status) return;
  status.textContent = localStatus(payload);
  if (!payload.scanning) {
    paintLocal().catch(() => {});
    fillLocalList().catch(() => {});
  }
});
invoke("local_get")
  .then(() => (document.querySelector('[data-quick="local"]').hidden = false))
  .catch(() => {});
