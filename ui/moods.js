"use strict";

// Mood and genre tiles of the enabled service on the empty search page, and the page of the chosen
// category.
const moodGroups = new Map();
function cachedMoods() {
  const lang = `${service} ${i18n.lang}`;
  if (!moodGroups.has(lang)) {
    moodGroups.set(
      lang,
      yt("moods")
        .then((data) => data.groups)
        .catch((error) => {
          moodGroups.delete(lang);
          throw error;
        }),
    );
  }
  return moodGroups.get(lang);
}

function moodTile({ title, params, color }) {
  const tile = h("button", { class: "mood-tile", type: "button", text: title, onclick: () => navigate({ name: "mood", title, params }) });
  if (color) tile.style.setProperty("--tile", color);
  return tile;
}

async function searchHome() {
  const groups = await cachedMoods();
  const past = h("div", { id: "search-history", class: "search-history" }, recentRows());
  if (!groups.length) return [past, stateBox(t("Пошук"), t("Введи назву треку, виконавця чи альбому вгорі – або натисни Ctrl+K."))];
  return [h("h1", { text: t("Пошук") }), past, ...groups.map((group) => section(group.title, h("div", { class: "mood-grid" }, group.items.map(moodTile))))];
}

VIEWS.mood = async ({ title, params }) => {
  const { sections } = await (onSpotify() ? sp("yt", { method: "moods", args: [params] }, HOURS) : yt("moods", params));
  if (!sections.length) return [h("h1", { text: title }), stateBox(t("Порожньо"), onSpotify() ? t("Spotify нічого не повернув.") : t("YouTube Music не повернув рекомендацій."))];
  return [h("h1", { text: title }), ...sections.map((s) => renderSection(s, { asGrid: sections.length === 1 }))];
};
