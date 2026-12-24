"use strict";

(() => {
  document.documentElement.classList.add("remote");

  const handlers = new Map();
  const dispatch = (event, payload) => {
    for (const handler of handlers.get(event) || []) handler({ event, payload });
  };

  async function invoke(command, args = {}) {
    const response = await fetch(`/api/${encodeURIComponent(command)}`, {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify(args),
    });
    if (response.status === 401) {
      location.reload();
      throw new Error(t("Немає доступу – відскануй QR-код ще раз"));
    }
    const body = await response.json().catch(() => ({}));
    if (!response.ok) throw body.error || t("Помилка {status}", { status: response.status });
    return body.data;
  }

  let connectedOnce = false;
  const source = new EventSource("/api/events");
  source.onmessage = (message) => {
    try {
      const { event, payload } = JSON.parse(message.data);
      dispatch(event, payload);
    } catch (_) {}
  };
  // CLOSED means a non-200 answer (most often 401: the PC disconnected the device) – a reload will show the
  // pairing page.
  source.onerror = () => {
    if (source.readyState === EventSource.CLOSED) location.reload();
  };
  source.onopen = () => {
    if (!connectedOnce) {
      connectedOnce = true;
      return;
    }
    invoke("get_snapshot")
      .then((snapshot) => {
        dispatch("service", snapshot.player.service);
        dispatch("queue", snapshot.queue);
        dispatch("player-state", snapshot.player);
        dispatch("lyrics", snapshot.lyrics);
      })
      .catch(() => {});
  };

  window.__TAURI__ = {
    core: { invoke },
    event: {
      listen: async (event, handler) => {
        if (!handlers.has(event)) handlers.set(event, new Set());
        handlers.get(event).add(handler);
        return () => handlers.get(event).delete(handler);
      },
    },
  };
})();
