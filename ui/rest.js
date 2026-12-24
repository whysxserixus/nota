"use strict";

// While Nota stays hidden in the tray for long, Rust unloads this page (`src/page.rs`). Before that it puts
// what was open into sessionStorage, and when the window is shown, opens the same place from the same
// answers, without network requests.
const REST_KEY = "nota.rest";

function saveView() {
  const state = {
    service,
    navigation: { ...savedNavigation, [service]: { stack: historyStack, index: historyIndex } },
    seed: pageSeed,
    scroll: view.scrollTop,
    // How much was loaded in each list with "Show more" (`size` and `grow` of the list
    // itself).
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
    // The answers are too large for the storage: the place is the same, but the page loads
    // the data again.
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
  // An open dialog may hold typed text: the page waits until it is closed.
  if ([...document.querySelectorAll(".scrim")].some(isOpen) || pageHolds.some((held) => held())) return;
  saveView();
  await Promise.allSettled(subscriptions.map(async (done) => (await done)()));
  invoke("page_rest");
});

// The last step of the launch: the page opens and tells Rust that it listens to events (on the remote
// there is nobody to tell).
async function openPage() {
  const saved = takeView();
  if (saved) {
    // At once: the `update_get` answer is already on its way, and a postponed update must not
    // show up again.
    ({ updateSeen, updateDismissed, localQuery } = saved);
    Object.assign(savedNavigation, saved.navigation);
  }
  const [next] = await Promise.all([invoke("service_get").catch(() => "youtube"), i18n.ready]);
  applyService(next, { start: true });
  if (saved && saved.service === service) restoreView(saved);
  else openSavedNavigation();
  if (window.__TAURI__.window) Promise.all(subscriptions).then(() => invoke("page_ready"));
}
