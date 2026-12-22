"use strict";

// Поки Nota довго схована в треї, Rust вивантажує цю сторінку (`src/page.rs`). Перед тим вона складає в sessionStorage,
// що було відкрито, а коли вікно показують, відкриває те саме місце з тих самих відповідей, без запитів у мережу.
const REST_KEY = "nota.rest";

function saveView() {
  const state = {
    service,
    navigation: { ...savedNavigation, [service]: { stack: historyStack, index: historyIndex } },
    seed: pageSeed,
    scroll: view.scrollTop,
    // Скільки довантажено в кожному списку з «Показати ще» (`size` і `grow` самого списку).
    lists: [...view.querySelectorAll("[data-grows]")].map((list) => list.size()),
    localQuery,
    search: searchInput.value,
    now: isOpen($("now")) ? $("now").dataset.queue || "" : null,
    queue: isOpen($("queue-panel")),
    fullscreen,
    translate: translation.on,
    loggedIn,
    updateSeen,
    updateDismissed,
  };
  try {
    sessionStorage.setItem(REST_KEY, JSON.stringify({ ...state, data: [...pageData] }));
  } catch (_) {
    // Відповіді завеликі для сховища: місце те саме, а дані сторінка завантажить знову.
    sessionStorage.setItem(REST_KEY, JSON.stringify({ ...state, data: [] }));
  }
}

function takeView() {
  const saved = JSON.parse(sessionStorage.getItem(REST_KEY));
  sessionStorage.removeItem(REST_KEY);
  return saved;
}

async function restoreView(saved) {
  const here = saved.navigation[service];
  historyStack.push(...here.stack);
  historyIndex = here.index;
  searchInput.value = saved.search;
  translation.on = saved.translate;
  $("now-translate").setAttribute("aria-pressed", String(translation.on));
  if (saved.loggedIn !== null) applyAccount(saved.loggedIn);
  invoke("party_active")
    .then((on) => $("party-open").setAttribute("aria-pressed", String(on)))
    .catch(() => {});

  const painted = navigate(historyStack[historyIndex], { push: false, saved });
  if (saved.queue) showAnimated($("queue-panel"));
  if (saved.now !== null) openNow(saved.now);
  if (saved.fullscreen) setFullscreen(true);
  syncQueueButton();
  if (!(await painted)) return;
  const lists = [...view.querySelectorAll("[data-grows]")];
  await Promise.allSettled(lists.map((list, i) => saved.lists[i] && list.grow(saved.lists[i])));
  if (historyStack[historyIndex] === here.stack[here.index]) view.scrollTop = saved.scroll;
}

listen("page-rest", async () => {
  // У відкритому діалозі міг лишитися набраний текст: сторінка чекає, поки його закриють.
  if ([...document.querySelectorAll(".scrim")].some(isOpen) || pageHolds.some((held) => held())) return;
  saveView();
  await Promise.allSettled(subscriptions.map(async (done) => (await done)()));
  invoke("page_rest");
});

// Останній крок запуску: сторінка відкривається й каже Rust, що слухає події (на пульті казати нема кому).
async function openPage() {
  const saved = takeView();
  if (saved) {
    // Одразу: відповідь `update_get` уже в дорозі, і відкладене оновлення не має показатися знову.
    ({ updateSeen, updateDismissed, localQuery } = saved);
    Object.assign(savedNavigation, saved.navigation);
  }
  const [next] = await Promise.all([invoke("service_get").catch(() => "youtube"), i18n.ready]);
  applyService(next, { start: true });
  if (saved && saved.service === service) restoreView(saved);
  else openSavedNavigation();
  if (window.__TAURI__.window) Promise.all(subscriptions).then(() => invoke("page_ready"));
}
