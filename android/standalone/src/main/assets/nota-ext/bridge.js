(() => {
  if (window.top !== window) return;
  const port = browser.runtime.connectNative("nota");
  port.onMessage.addListener((message) => {
    window.postMessage({ __notaIn: message }, location.origin);
  });
  window.addEventListener("message", (event) => {
    if (event.source !== window || event.origin !== location.origin) return;
    const out = event.data && event.data.__notaOut;
    if (!out) return;
    try {
      port.postMessage(JSON.parse(JSON.stringify(out)));
    } catch (_) {}
  });
})();
