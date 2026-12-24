"use strict";

// The "no access" page in the browser: a pairing request with a code to be compared on the
// PC.
(() => {
  const $ = (id) => document.getElementById(id);
  const call = async (path, body) => {
    const response = await fetch(path, { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify(body) });
    const data = await response.json().catch(() => ({}));
    if (!response.ok) throw data.error || String(response.status);
    return data.data;
  };

  $("pair").addEventListener("click", async () => {
    $("pair").disabled = true;
    $("status").textContent = "";
    try {
      const { ticket, code } = await call("/api/pair", {});
      $("code").textContent = code;
      $("status").textContent = document.body.dataset.wait;
      await call("/api/pair/wait", { ticket });
      location.replace("/");
    } catch (error) {
      $("code").textContent = "";
      $("status").textContent = String(error);
      $("pair").disabled = false;
    }
  });
})();
