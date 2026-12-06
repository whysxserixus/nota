(() => {
  if (window.top !== window || window.__notaPage) return;
  window.__notaPage = true;
  const ready = () => Boolean(window.__nota && window.ytcfg && window.ytcfg.get && window.ytcfg.get("INNERTUBE_API_KEY"));
  const waiting = [];
  const run = (message) => {
    if (message.type === "cmd") window.__nota.cmd(message.action, message.value);
    else if (message.type === "rpc") window.__nota.rpc(message.id, message.method, typeof message.args === "string" ? JSON.parse(message.args) : message.args);
  };
  const flush = () => {
    if (!ready()) return setTimeout(flush, 150);
    while (waiting.length) run(waiting.shift());
  };
  window.addEventListener("message", (event) => {
    if (event.source !== window || event.origin !== location.origin) return;
    const message = event.data && event.data.__notaIn;
    if (!message) return;
    if (ready() && !waiting.length) run(message);
    else {
      waiting.push(message);
      if (waiting.length === 1) flush();
    }
  });
})();
