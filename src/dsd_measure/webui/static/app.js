"use strict";
(() => {
  const $ = (id) => document.getElementById(id);
  let csrf = "", polling = null, current = null;

  async function api(path, opts = {}) {
    const o = { credentials: "same-origin", headers: {}, ...opts };
    if (o.method === "POST") o.headers["X-DSD-CSRF"] = csrf;
    const r = await fetch(path, o);
    const body = await r.json().catch(() => ({}));
    if (!r.ok) { const err = new Error(body.error || `request failed (${r.status})`); err.body = body; throw err; }
    return body;
  }
  function el(tag, props = {}, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) k === "text" ? (e.textContent = v) : e.setAttribute(k, v);
    kids.forEach((k) => e.append(k));
    return e;
  }
  function showError(msg) { const e = $("error"); e.textContent = msg || ""; e.hidden = !msg; }

  // ---- tabs ----------------------------------------------------------------------------
  const tabs = ["conv", "files", "one"];
  function selectTab(name, focus) {
    for (const t of tabs) {
      const sel = t === name;
      $(`tab-${t}`).setAttribute("aria-selected", sel); $(`tab-${t}`).tabIndex = sel ? 0 : -1;
      $(`page-${t}`).hidden = !sel;
      if (sel && focus) $(`tab-${t}`).focus();
    }
  }
  tabs.forEach((t, i) => {
    $(`tab-${t}`).addEventListener("click", () => selectTab(t));
    $(`tab-${t}`).addEventListener("keydown", (e) => {
      const d = { ArrowRight: 1, ArrowLeft: -1 }[e.key];
      if (d) { e.preventDefault(); selectTab(tabs[(i + d + tabs.length) % tabs.length], true); }
    });
  });

  // ---- file pages ----------------------------------------------------------------------
  function makeDrop(zone, status, onUpload) {
    const input = zone.querySelector("input");
    async function send(file) {
      onUpload(null);
      if (!/\.(dsf|dff)$/i.test(file.name)) { status.textContent = "Please choose a DSF or DFF file."; return; }
      status.textContent = `Checking ${file.name} ...`;
      try {
        const info = await api(`/api/uploads?name=${encodeURIComponent(file.name)}`, { method: "POST", body: file,
          headers: { "Content-Type": "application/octet-stream" } });
        status.textContent = `${info.name}: ${info.format}, DSD${info.rate / 44100}, ${info.channels} channel(s), ${info.seconds} s.`;
        onUpload(info.id);
      } catch (e) { status.textContent = `Not accepted: ${e.message}`; }
    }
    zone.addEventListener("click", () => input.click());
    zone.addEventListener("keydown", (e) => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); input.click(); } });
    input.addEventListener("change", () => { if (input.files[0]) send(input.files[0]); input.value = ""; });
    ["dragenter", "dragover"].forEach((t) => zone.addEventListener(t, (e) => { e.preventDefault(); zone.classList.add("over"); }));
    ["dragleave", "drop"].forEach((t) => zone.addEventListener(t, (e) => { e.preventDefault(); zone.classList.remove("over"); }));
    zone.addEventListener("drop", (e) => { const f = e.dataTransfer.files[0]; if (f) send(f); });
  }
  // a file dropped outside a drop zone must not navigate away from the page
  window.addEventListener("dragover", (e) => e.preventDefault());
  window.addEventListener("drop", (e) => e.preventDefault());

  function fileTable(files) {
    const tbl = el("table");
    tbl.append(el("caption", { text: "Properties of the files (not of a converter)" }));
    const head = el("tr", {}, el("th", { scope: "col", text: "Figure" }));
    files.forEach((f) => head.append(el("th", { scope: "col", class: "v", text: f.name })));
    tbl.append(head);
    const labels = [];
    files.forEach((f) => f.rows.forEach((r) => { if (!labels.some((l) => l.label === r.label && l.section === r.section)) labels.push(r); }));
    let sec = null;
    for (const l of labels) {
      if (l.section !== sec) { sec = l.section; tbl.append(el("tr", { class: "sec" }, el("td", { colspan: files.length + 1, text: sec }))); }
      const tr = el("tr", {}, el("td", { text: l.label }));
      files.forEach((f) => { const r = f.rows.find((x) => x.label === l.label && x.section === l.section); tr.append(el("td", { class: "v", text: r ? r.value : "-" })); });
      tbl.append(tr);
    }
    return el("div", { class: "tablewrap" }, tbl);
  }

  function filePage(key, needed, uploads) {
    const go = $(`go-${key}`), cancel = $(`cancel-${key}`), box = $(`pb-${key}`), out = $(`out-${key}`), err = $(`err-${key}`);
    const ready = () => (go.disabled = uploads.some((u) => !u.id));
    let rid = null, timer = null;
    uploads.forEach((u) => makeDrop(u.zone, u.status, (id) => { u.id = id; ready(); }));
    const fail = (m) => { err.textContent = m || ""; err.hidden = !m; };
    function busy(b) { go.hidden = b; cancel.hidden = !b; box.hidden = !b && box.hidden; }
    async function poll() {
      clearTimeout(timer);
      let r;
      try { r = await api(`/api/runs/${rid}`); } catch (e) { fail(e.message); return busy(false); }
      box.querySelector("progress").value = r.steps;
      const ptext = box.querySelector(".ptext");
      if (r.status === "running" || r.status === "cancelling") { ptext.textContent = `${r.message || "Working"} (${r.steps} %)`; timer = setTimeout(poll, 1000); return; }
      busy(false);
      if (r.status === "cancelled") { ptext.textContent = "Cancelled."; return; }
      if (r.status !== "done") { ptext.textContent = ""; return fail(`The analysis failed: ${r.error || "unknown error"}`); }
      ptext.textContent = "Analysis finished.";
      const a = await api(`/api/runs/${rid}/analysis`);
      out.replaceChildren(fileTable(a.files));
      if (a.plot) out.append(el("img", { class: "fileplot", src: a.plot, alt: "Spectrum of the DSD bitstream of each file" }));
      const drs = a.files.filter((f) => f.dr !== null).map((f) => `${f.name}: DR ${f.dr}`).join("; ");
      out.append(el("p", { class: "note", text: (drs ? `Measures ${drs} ` : "") +
        "(Pleasurize Music Foundation method, dsd-measure implementation, on the file decoded to 44.1 kHz PCM). " +
        "These are properties of the files. The implementation is written from the published description and has not been checked against the original DR meter. " +
        `Measured with dsd-measure ${a.version}.` }));
      out.focus();
    }
    go.addEventListener("click", async () => {
      fail(""); out.replaceChildren();
      try {
        const r = await api("/api/analyses", { method: "POST", headers: { "Content-Type": "application/json" },
          body: JSON.stringify({ uploads: uploads.map((u) => u.id) }) });
        rid = r.id; box.hidden = false; box.querySelector("progress").value = 0; box.querySelector(".ptext").textContent = "Starting ...";
        busy(true); poll();
      } catch (e) { fail(e.message); }
    });
    cancel.addEventListener("click", async () => { try { await api(`/api/runs/${rid}/cancel`, { method: "POST" }); } catch (e) { fail(e.message); } });
  }
  filePage("files", 2, [{ zone: $("drop-a"), status: $("st-a"), id: null }, { zone: $("drop-b"), status: $("st-b"), id: null }]);
  filePage("one", 1, [{ zone: $("drop-1"), status: $("st-1"), id: null }]);

  // ---- run -----------------------------------------------------------------------------
  function setBusy(busy) {
    $("run").disabled = busy; $("cancel").hidden = !busy; $("progress-box").hidden = !busy && !current;
  }
  async function run() {
    showError("");
    const conv = document.querySelector("input[name=converter]:checked");
    const profile = document.querySelector("input[name=profile]:checked").value;
    if (!conv) return showError("No converter is available.");
    // at once, not after the answer: the finished text of the last run must not stay on the page while this one starts
    $("run").disabled = true; $("progress-box").hidden = false; $("progress").value = 0;
    $("progress-text").textContent = "Starting ..."; $("log").textContent = "";
    try {
      let r;
      const start = (confirm) => api("/api/runs", { method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ converter: conv.value, profile, confirm }) });
      try { r = await start(false); } catch (e) {
        if (!(e.body && e.body.confirm)) throw e;
        // a program that is new or has changed: nothing runs until the user agrees in words
        if (!window.confirm(`${e.message}\n\nRun it?`)) throw new Error("The measurement was not started.");
        r = await start(true);
      }
      current = r.id; $("result-sec").hidden = true;
      $("progress").value = 0; $("progress-text").textContent = "Starting ..."; $("log").textContent = "";
      setBusy(true); poll();
    } catch (e) { showError(e.message); $("run").disabled = false; $("progress-box").hidden = true; }
  }
  async function poll() {
    clearTimeout(polling);
    let r;
    try { r = await api(`/api/runs/${current}`); } catch (e) { showError(e.message); return setBusy(false); }
    const pct = Math.min(100, Math.round((100 * r.steps) / Math.max(1, r.total)));
    $("progress").value = pct;
    $("progress-text").textContent = r.status === "running" || r.status === "cancelling"
      ? `Measuring ${r.converter}: ${r.steps} of up to ${r.total} tests done.` : "";
    $("log").textContent = r.log.join("\n");
    if (r.status === "running" || r.status === "cancelling") { polling = setTimeout(poll, 1000); return; }
    setBusy(false); $("progress-box").hidden = false;
    if (r.status === "done") { $("progress-text").textContent = "Measurement finished."; showReport(r); }
    else if (r.status === "cancelled") $("progress-text").textContent = "Cancelled.";
    else showError(`The measurement failed: ${r.error || "unknown error"}`);
    loadHistory();
  }
  function showReport(r) {
    $("result-sec").hidden = false;
    $("measured-with").textContent = `Measured with dsd-measure ${r.version}, ${r.profile} profile, ${r.converter}.`;
    $("report").src = `/report/${r.id}/${r.device}/index.html`;
    $("export").href = `/api/runs/${r.id}/export`;
    $("h-result").focus?.();
  }
  $("run").addEventListener("click", run);
  $("cancel").addEventListener("click", async () => {
    try { await api(`/api/runs/${current}/cancel`, { method: "POST" }); } catch (e) { showError(e.message); }
  });

  // ---- history and compare -------------------------------------------------------------
  async function loadHistory() {
    const runs = (await api("/api/runs")).filter((r) => r.status === "done" && r.kind !== "files");
    const ul = $("history"); ul.replaceChildren();
    $("hist-empty").hidden = runs.length > 0;
    for (const r of runs) {
      const when = new Date(r.created * 1000).toLocaleString();
      const cb = el("input", { type: "checkbox", value: r.id });
      cb.addEventListener("change", updateCompare);
      const view = el("button", { type: "button", text: "View" });
      view.addEventListener("click", () => showReport(r));
      ul.append(el("li", {}, el("label", {}, cb, el("span", { text: `${r.converter}, ${r.profile}, ${when}` })), view));
    }
    updateCompare();
  }
  function updateCompare() {
    const n = document.querySelectorAll("#history input:checked").length;
    $("compare").disabled = n !== 2;
    document.querySelectorAll("#history input:not(:checked)").forEach((c) => (c.disabled = n >= 2));
  }
  $("compare").addEventListener("click", async () => {
    const [a, b] = [...document.querySelectorAll("#history input:checked")].map((c) => c.value);
    const out = $("compare-out"); out.replaceChildren();
    try {
      const [A, B] = await api(`/api/compare?a=${a}&b=${b}`);
      const tbl = el("table"); tbl.append(el("caption", { text: "Side by side (the same figures as the reports)" }));
      tbl.append(el("tr", {}, el("th", { scope: "col", text: "Metric" }), el("th", { scope: "col", class: "v", text: A.converter }),
        el("th", { scope: "col", class: "v", text: B.converter })));
      const by = (X) => Object.fromEntries(X.rows.map((r) => [r.label, r]));
      const ra = by(A), rb = by(B); let sec = null;
      for (const label of [...new Set([...A.rows, ...B.rows].map((r) => r.label))]) {
        const x = ra[label], y = rb[label], s = (x || y).section;
        if (s !== sec) { sec = s; tbl.append(el("tr", { class: "sec" }, el("td", { colspan: 3, text: s }))); }
        let best = null;
        if (x && y && x.num != null && y.num != null && x.num !== y.num && (x.better || y.better))
          best = ((x.better || y.better) === "higher") === (x.num > y.num) ? "a" : "b";
        const cell = (r, k) => el("td", { class: "v" + (best === k ? " best" : ""), text: r ? r.value : "not run" });
        tbl.append(el("tr", {}, el("td", { text: label }), cell(x, "a"), cell(y, "b")));
      }
      out.append(el("div", { class: "tablewrap" }, tbl),
        el("p", { class: "hint", text: "Green marks the better figure in a row. Figures within 6 dB of a device's reference floor may be limited by the measurement; see each report." }));
      out.focus();
      showOverlays(out, a, b);
    } catch (e) { out.append(el("p", { class: "error", text: e.message })); }
  });

  async function showOverlays(out, a, b) {
    let list = [];
    try { list = await api(`/api/compare/overlays?a=${a}&b=${b}`); } catch (e) { return; }  // older runs have no plot data
    if (!list.length) return;
    const img = (p) => el("figure", {}, el("img", { class: "overlay fileplot", alt: `Overlay of both runs: ${p.key}`,
      src: `/api/compare/overlay.svg?a=${a}&b=${b}&key=${encodeURIComponent(p.key)}` }), el("figcaption", { class: "hint", text: p.take || "" }));
    const key = list.filter((p) => p.kind === "key"), rest = list.filter((p) => p.kind !== "key");
    out.append(el("h3", { text: "Overlays of the two runs" }));
    key.forEach((p) => out.append(img(p)));
    if (rest.length) { const d = el("details", {}, el("summary", { text: "More overlays" })); rest.forEach((p) => d.append(img(p))); out.append(d); }
  }

  // ---- converters, and the ones the user adds ---------------------------------------------
  async function loadConverters(select) {
    const box = $("converters"), keep = select || (document.querySelector("input[name=converter]:checked") || {}).value;
    box.textContent = "";
    const list = await api("/api/converters");
    list.forEach((c, i) => {
      const r = el("input", { type: "radio", name: "converter", value: c.id });
      r.checked = keep ? c.id === keep : i === 0;
      const label = el("label", {}, r, el("span", { text: c.label }));
      if (c.added) {
        const rm = el("button", { type: "button", class: "small", "aria-label": `Remove ${c.label} from the list`, text: "Remove" });
        rm.addEventListener("click", async () => {
          try { await api(`/api/custom/${c.id}`, { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" }); await loadConverters(); }
          catch (e) { showError(e.message); }
        });
        label.append(" ", rm);
      }
      box.append(label);
    });
    if (!document.querySelector("input[name=converter]:checked")) { const f = box.querySelector("input"); if (f) f.checked = true; }
  }
  let picked = null;
  async function addConverter() {
    showError("");
    $("add-conv").disabled = true;
    try {
      const r = await api("/api/custom/choose", { method: "POST", headers: { "Content-Type": "application/json" }, body: "{}" });
      if (r.cancelled) return;
      picked = r.id;
      const kinds = (await api("/api/custom/kinds")).kinds, sel = $("add-kind");
      sel.textContent = "";
      kinds.forEach((k) => sel.append(el("option", { value: k.id, text: k.text })));
      $("add-shown").textContent = `Chosen program: ${r.name}`;
      $("add-name").value = r.name;
      $("add-box").hidden = false; $("add-name").focus();
    } catch (e) { showError(e.message); } finally { $("add-conv").disabled = false; }
  }
  async function saveConverter() {
    showError("");
    try {
      const r = await api("/api/custom", { method: "POST", headers: { "Content-Type": "application/json" },
        body: JSON.stringify({ pick: picked, name: $("add-name").value, kind: $("add-kind").value }) });
      picked = null; $("add-box").hidden = true;
      await loadConverters(r.id);
    } catch (e) { showError(e.message); }
  }
  $("add-conv").addEventListener("click", addConverter);
  $("add-save").addEventListener("click", saveConverter);
  $("add-cancel").addEventListener("click", () => { picked = null; $("add-box").hidden = true; });

  // ---- start ---------------------------------------------------------------------------
  (async () => {
    const s = await api("/api/session"); csrf = s.csrf;
    $("footer").textContent = `dsd-measure ${s.version}`;
    if (s.only.length) { $("limited").hidden = false; $("limited").textContent = `Limited run: only ${s.only.join(", ")}.`; }
    await loadConverters();
    loadHistory();
  })().catch((e) => showError(e.message));
})();
