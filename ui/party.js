(() => {
  const key = new URLSearchParams(location.search).get("k") || "";
  const $ = (id) => document.getElementById(id);
  const api = (path, params = {}) => `/party/api/${path}?${new URLSearchParams({ k: key, ...params })}`;

  const el = (tag, attrs = {}, ...children) => {
    const node = document.createElement(tag);
    for (const [name, value] of Object.entries(attrs)) {
      if (name === "text") node.textContent = value;
      else if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
      else if (value != null) node.setAttribute(name, value);
    }
    node.append(...children.filter(Boolean));
    return node;
  };
  const cover = (url) => (url ? el("img", { src: url, alt: "", loading: "lazy", referrerpolicy: "no-referrer" }) : el("img", { alt: "" }));
  const trackText = (t) => el("div", { class: "text" }, el("div", { class: "title", text: t.title || "" }), el("div", { class: "artist", text: t.artist || "" }));

  let toastTimer = 0;
  const toast = (text) => {
    const node = $("toast");
    node.textContent = text;
    node.classList.add("shown");
    clearTimeout(toastTimer);
    toastTimer = setTimeout(() => node.classList.remove("shown"), 2200);
  };
  const DICT = {
    "Nota – вечірка": ["Nota – party", "Nota – вечеринка"],
    "🎉 Вечірка з Nota": ["🎉 Nota party", "🎉 Вечеринка с Nota"],
    "Знайди пісню й додай у чергу": ["Find a song and add it to the queue", "Найди песню и добавь в очередь"],
    "Знайти": ["Search", "Найти"],
    "Далі в черзі": ["Up next", "Дальше в очереди"],
    "На паузі · {artist}": ["Paused · {artist}", "На паузе · {artist}"],
    "Зараз грає · {artist}": ["Now playing · {artist}", "Сейчас играет · {artist}"],
    "Зараз нічого не грає – додай першу пісню": ["Nothing's playing – add the first song", "Сейчас ничего не играет – добавь первую песню"],
    "Черга порожня": ["Queue is empty", "Очередь пуста"],
    "Додано": ["Added", "Добавлено"],
    "«{title}» – у черзі": ["“{title}” is in the queue", "«{title}» – в очереди"],
    "Не вдалося додати": ["Couldn't add", "Не удалось добавить"],
    "Шукаю…": ["Searching…", "Ищу…"],
    "Нічого не знайшлося": ["Nothing found", "Ничего не нашлось"],
    "Знайдено": ["Results", "Найдено"],
    "Додати": ["Add", "Добавить"],
    "Пошук не вдався – спробуй ще": ["Search failed – try again", "Поиск не удался – попробуй ещё"],
  };
  const base = (navigator.language || "en").toLowerCase().split("-")[0];
  const lang = ["uk", "en", "ru"].includes(base) ? base : "en";
  const column = { en: 0, ru: 1 }[lang];
  const t = (src, params = {}) => {
    const text = lang === "uk" || !DICT[src] ? src : DICT[src][column];
    return text.replace(/\{(\w+)\}/g, (all, name) => (name in params ? String(params[name]) : all));
  };
  document.documentElement.lang = lang;
  document.title = t(document.title);
  for (const node of document.querySelectorAll("[data-i18n]")) node.textContent = t(node.textContent.trim());
  $("query").placeholder = t($("query").placeholder);

  const renderState = (state) => {
    const now = $("now");
    if (state.track) {
      const playing = t(state.paused ? "На паузі · {artist}" : "Зараз грає · {artist}", { artist: state.track.artist });
      now.replaceChildren(cover(state.track.cover), el("div", {}, el("div", { class: "title", text: state.track.title }), el("div", { class: "artist", text: playing })));
    } else {
      now.replaceChildren(el("div", { class: "artist", text: t("Зараз нічого не грає – додай першу пісню") }));
    }
    const list = $("upcoming");
    list.replaceChildren(...state.upcoming.map((track) => el("div", { class: "row" }, cover(track.cover), trackText(track))));
    if (!state.upcoming.length) list.replaceChildren(el("div", { class: "empty", text: t("Черга порожня") }));
  };

  const refresh = async () => {
    try {
      const response = await fetch(api("state"));
      if (response.status === 403) {
        location.reload();
        return;
      }
      renderState(await response.json());
    } catch (_) {}
  };

  const add = async (track, button) => {
    button.disabled = true;
    try {
      const response = await fetch(api("add"), { method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(track) });
      if (!response.ok) throw new Error((await response.json().catch(() => ({}))).error || t("Не вдалося додати"));
      button.textContent = t("Додано");
      toast(t("«{title}» – у черзі", { title: track.title }));
      refresh();
    } catch (error) {
      button.disabled = false;
      toast(error.message || t("Не вдалося додати"));
    }
  };

  $("search").addEventListener("submit", async (event) => {
    event.preventDefault();
    const q = $("query").value.trim();
    if (!q) return;
    $("query").blur();
    const results = $("results");
    results.replaceChildren(el("div", { class: "empty", text: t("Шукаю…") }));
    try {
      const response = await fetch(api("search", { q }));
      const data = await response.json().catch(() => ({}));
      if (!response.ok) {
        results.replaceChildren(el("div", { class: "empty", text: data.error || t("Пошук не вдався – спробуй ще") }));
        return;
      }
      const tracks = data.tracks || [];
      if (!tracks.length) {
        results.replaceChildren(el("div", { class: "empty", text: t("Нічого не знайшлося") }));
        return;
      }
      results.replaceChildren(
        el("h2", { text: t("Знайдено") }),
        el(
          "div",
          { class: "list" },
          ...tracks.map((track) => {
            const button = el("button", { type: "button", text: t("Додати") });
            button.addEventListener("click", () => add(track, button));
            return el("div", { class: "row" }, cover(track.cover), trackText(track), button);
          }),
        ),
      );
    } catch (_) {
      results.replaceChildren(el("div", { class: "empty", text: t("Пошук не вдався – спробуй ще") }));
    }
  });

  refresh();
  setInterval(refresh, 5000);
})();
