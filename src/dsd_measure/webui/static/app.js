"use strict";
(() => {
  const $ = (id) => document.getElementById(id);
  let csrf = "", polling = null, current = null;

  async function api(path, opts = {}) {
    const o = { credentials: "same-origin", headers: {}, ...opts };
    if (o.method === "POST") o.headers["X-DSD-CSRF"] = csrf;
    const r = await fetch(path, o);
    const body = await r.json().catch(() => ({}));
    if (!r.ok) { const e = new Error(body.error || "Something went wrong. Reload the page and try again."); e.body = body; throw e; }
    return body;
  }
  function el(tag, props = {}, ...kids) {
    const e = document.createElement(tag);
    for (const [k, v] of Object.entries(props)) k === "text" ? (e.textContent = v) : e.setAttribute(k, v);
    kids.forEach((k) => e.append(k));
    return e;
  }
  // ---- plain words ---------------------------------------------------------------------
  let timeWords = {};
  function inWords(sec) {
    if (sec < 60) return "less than a minute";
    const m = Math.round(sec / 60);
    if (m < 90) return m === 1 ? "about a minute" : `about ${m} minutes`;
    const h = Math.round(sec / 360) / 10;
    return `about ${h} hours`;
  }
  // a question the user must answer before anything is deleted; resolves to the chosen button's value
  function ask(text, choices) {
    const box = $("ask"), btns = $("ask-buttons");
    $("ask-text").textContent = text; btns.replaceChildren();
    box.hidden = false;
    return new Promise((resolve) => {
      choices.forEach((c) => {
        const b = el("button", { type: "button", text: c.label });
        if (c.primary) b.className = "primary";
        b.addEventListener("click", () => { box.hidden = true; resolve(c.value); });
        btns.append(b);
      });
      btns.firstChild.focus();
    });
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
      if (r.status !== "done") { ptext.textContent = ""; return fail(`The analysis did not finish. ${r.error_plain || ""}`); }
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
        const r = await startWithRoom("/api/analyses", { uploads: uploads.map((u) => u.id) });
        if (!r) return;
        rid = r.id; box.hidden = false; box.querySelector("progress").value = 0; box.querySelector(".ptext").textContent = "Starting ...";
        busy(true); poll();
      } catch (e) { fail(e.message); }
    });
    cancel.addEventListener("click", async () => { try { await api(`/api/runs/${rid}/cancel`, { method: "POST" }); } catch (e) { fail(e.message); } });
  }
  filePage("files", 2, [{ zone: $("drop-a"), status: $("st-a"), id: null }, { zone: $("drop-b"), status: $("st-b"), id: null }]);
  filePage("one", 1, [{ zone: $("drop-1"), status: $("st-1"), id: null }]);

  // ---- starting a run: the saved-results limit is a visible choice ---------------------
  const post = (body) => ({ method: "POST", headers: { "Content-Type": "application/json" }, body: JSON.stringify(body || {}) });
  let keepRuns = 50, keepChoices = [];
  // Nothing is deleted before the user has said yes: the server refuses with the list, this asks.
  async function startWithRoom(path, body) {
    for (let tries = 0; tries < 4; tries++) {
      try { return await api(path, post(body)); }
      catch (e) {
        if (e.body && e.body.confirm) {
          // a program that is new or has changed: nothing runs until the user agrees in words
          if (!window.confirm(`${e.message}\n\nRun it?`)) throw new Error("The measurement was not started.");
          body = { ...body, confirm: true };
          continue;
        }
        const nr = e.body && e.body.needs_room;
        if (!nr) throw e;
        const n = nr.delete.length;
        const what = nr.delete.map((d) => `${d.converter || "a result"} from ${new Date(d.created * 1000).toLocaleString()}`).join("; ");
        const bigger = keepChoices.find((c) => c > nr.limit);
        const choices = [{ label: "Do not start", value: "no" }, { label: `Delete ${n === 1 ? "it" : "them"} and start`, value: "go", primary: true }];
        if (bigger) choices.splice(1, 0, { label: `Keep up to ${bigger} results, then start`, value: "more" });
        const pick = await ask(`You keep up to ${nr.limit} saved results and that is full. To start this one, the ${n === 1 ? "oldest result" : `${n} oldest results`} ` +
          `will be deleted: ${what}. Results you have named are never deleted this way. Nothing has been deleted yet.`, choices);
        if (pick === "no") return null;
        if (pick === "more") { keepRuns = (await api("/api/settings", post({ keep_runs: bigger }))).keep_runs; $("keep").value = String(keepRuns); }
        else body = { ...body, confirm_delete: true };
      }
    }
    throw new Error("Could not make room for a new result. Delete some saved results below and try again.");
  }

  // ---- run -----------------------------------------------------------------------------
  let started = 0;
  function setBusy(busy) {
    $("run").disabled = busy; $("cancel").hidden = !busy; $("progress-box").hidden = !busy && !current;
  }
  async function run() {
    showError("");
    const conv = document.querySelector("input[name=converter]:checked");
    const profile = document.querySelector("input[name=profile]:checked").value;
    if (!conv) return showError("No converter is available. Install FFmpeg, dsd2pcm or SoX, or use the built-in reference.");
    $("run").disabled = true;
    $("progress-text").textContent = "Starting ...";  // not the last run's "Measurement finished." while the server answers
    try {
      const r = await startWithRoom("/api/runs", { converter: conv.value, profile });
      if (r) await begin(r.id); else { $("run").disabled = false; $("progress-box").hidden = true; }
    } catch (e) { showError(e.message); $("run").disabled = false; $("progress-box").hidden = true; }
  }
  async function begin(id) {
    current = id; started = Date.now(); $("result-sec").hidden = true;
    $("progress-box").hidden = false; $("progress").value = 0;
    $("progress-text").textContent = "Starting ..."; $("log").textContent = "";
    setBusy(true); poll();
  }
  async function poll() {
    clearTimeout(polling);
    let r;
    try { r = await api(`/api/runs/${current}`); } catch (e) { showError(e.message); return setBusy(false); }
    const pct = Math.min(100, Math.round((100 * r.steps) / Math.max(1, r.total)));
    $("progress").value = pct;
    if (r.status === "running" || r.status === "cancelling") {
      const left = r.steps > 0 && r.steps < r.total ? ` About ${inWords(((Date.now() - started) / 1000 / r.steps) * (r.total - r.steps))} left.` : "";
      $("progress-text").textContent = r.status === "cancelling" ? "Stopping ..." :
        `Measuring ${r.converter}. ${r.step_name ? r.step_name + ". " : ""}Test ${Math.min(r.steps + 1, r.total)} of up to ${r.total}.${left}`;
    }
    $("log").textContent = r.log.join("\n");
    if (r.status === "running" || r.status === "cancelling") { polling = setTimeout(poll, 1000); return; }
    setBusy(false); $("progress-box").hidden = false;
    if (r.status === "done") { $("progress-text").textContent = "Measurement finished."; showReport(r); }
    else if (r.status === "cancelled") $("progress-text").textContent = "Cancelled.";
    else showError(`The measurement did not finish. ${r.error_plain || ""}`);
    loadHistory();
  }
  function showReport(r) {
    $("result-sec").hidden = false;
    $("measured-with").textContent = `${r.name ? r.name + ": " : ""}Measured with dsd-measure ${r.version}, ${r.profile} profile, ${r.converter}.`;
    $("report").src = `/report/${r.id}/${r.device}/index.html`;
    $("export").href = `/api/runs/${r.id}/export`;
    $("open-folder").onclick = () => openFolder(r.id);
    $("h-result").focus?.();
  }
  async function openFolder(id) {
    try { await api(`/api/runs/${id}/open-folder`, post()); $("folder-note").textContent = "The folder is open in your file manager."; }
    catch (e) { $("folder-note").textContent = e.message; }
  }
  $("run").addEventListener("click", run);
  $("cancel").addEventListener("click", async () => {
    try { await api(`/api/runs/${current}/cancel`, { method: "POST" }); } catch (e) { showError(e.message); }
  });
  function showTime() {
    const p = document.querySelector("input[name=profile]:checked").value;
    $("time-words").textContent = timeWords[p] || "";
  }
  document.querySelectorAll("input[name=profile]").forEach((i) => i.addEventListener("change", showTime));

  // ---- saved results: name, view, run again, folder, suite file, delete, compare -------------
  const STATUS_WORDS = { failed: "did not finish", cancelled: "was cancelled" };
  async function loadHistory() {
    const runs = (await api("/api/runs")).filter((r) => r.kind !== "files" && ["done", "failed", "cancelled"].includes(r.status));
    const ul = $("history"); ul.replaceChildren();
    $("hist-empty").hidden = runs.length > 0;
    for (const r of runs) {
      const when = new Date(r.created * 1000).toLocaleString();
      const desc = `${r.converter}, ${r.profile}, ${when}`;
      const done = r.status === "done";
      const cb = el("input", { type: "checkbox", value: r.id, "aria-label": `Select ${r.name || desc} to compare` });
      if (!done) { cb.disabled = true; cb.dataset.nope = "1"; } else cb.addEventListener("change", updateCompare);
      const title = el("span", { text: `${r.name ? r.name + " - " : ""}${desc}${done ? "" : ` (${STATUS_WORDS[r.status]})`}` });
      const name = el("input", { type: "text", maxlength: "80", value: r.name || "", "aria-label": `Name for ${desc}`, placeholder: "Give it a name" });
      const save = el("button", { type: "button", text: "Save name" });
      save.addEventListener("click", async () => {
        try { await api(`/api/runs/${r.id}/name`, post({ name: name.value })); loadHistory(); } catch (e) { showError(e.message); }
      });
      const btn = (text, fn, label) => { const b = el("button", { type: "button", text, "aria-label": `${label || text}: ${r.name || desc}` }); b.addEventListener("click", fn); return b; };
      const kids = [el("label", {}, cb, title), name, save];
      if (done) kids.push(btn("View", () => showReport(r)), btn("Open report folder", () => openFolder(r.id)));
      kids.push(btn("Run again", () => runAgain(r)), btn("Suite file used", () => showSuite(r, desc)), btn("Delete", () => remove(r, desc)));
      ul.append(el("li", {}, ...kids));
    }
    updateCompare();
  }
  async function runAgain(r) {
    showError("");
    const idle = $("cancel").hidden;  // leave the display of a measurement that is still running alone
    if (idle) $("progress-text").textContent = "Starting ...";
    try {
      const x = await startWithRoom(`/api/runs/${r.id}/rerun`, {});
      if (x) { selectTab("conv"); await begin(x.id); } else if (idle) $("progress-box").hidden = true;
    } catch (e) { showError(e.message); if (idle) $("progress-box").hidden = true; }
  }
  async function showSuite(r, desc) {
    const box = $("suite-box"); box.hidden = false;
    $("suite-title").textContent = `Suite file used for ${r.name || desc} (read only)`;
    try {
      const res = await fetch(`/api/runs/${r.id}/suite`, { credentials: "same-origin" });
      $("suite-text").textContent = res.ok ? await res.text() : (await res.json().catch(() => ({}))).error || "No suite file for this result.";
    } catch (e) { $("suite-text").textContent = "The suite file could not be loaded."; }
    $("suite-title").focus();
  }
  async function remove(r, desc) {
    const yes = await ask(`Delete ${r.name ? `"${r.name}" (${desc})` : desc}? The measurement and its report are removed from this computer. This cannot be undone.`,
      [{ label: "Keep it", value: false }, { label: "Delete it", value: true, primary: true }]);
    if (!yes) return;
    try { await api(`/api/runs/${r.id}/delete`, post()); $("compare-out").replaceChildren(); loadHistory(); }
    catch (e) { showError(e.message); }
  }
  function updateCompare() {
    const n = document.querySelectorAll("#history input[type=checkbox]:checked").length;
    $("compare").disabled = n !== 2;
    document.querySelectorAll("#history input[type=checkbox]:not(:checked)").forEach((c) => (c.disabled = n >= 2 || c.dataset.nope === "1"));
  }
  $("keep").addEventListener("change", async () => {
    try { keepRuns = (await api("/api/settings", post({ keep_runs: Number($("keep").value) }))).keep_runs; $("keep-note").textContent = `Saved. Nothing is deleted until a new measurement needs the room, and you are asked first.`; }
    catch (e) { showError(e.message); }
  });
  $("intro-ok").addEventListener("click", async () => { $("intro").hidden = true; try { await api("/api/settings", post({ intro_seen: true })); } catch (e) { /* shown again next time */ } });
  $("intro-show").addEventListener("click", () => { $("intro").hidden = false; $("intro").focus(); });

  // ---- compare ------------------------------------------------------------------------
  $("compare").addEventListener("click", async () => {
    const [a, b] = [...document.querySelectorAll("#history input[type=checkbox]:checked")].map((c) => c.value);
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
      const label = el("label", { id: `conv-${c.id}` }, r, el("span", { text: c.label }));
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

  // ---- tools: version, DSF check, "not found" help (slower than the list: it runs each program briefly) ----
  async function showTools(box) {
    const info = await api("/api/tools");
    const missing = [];
    info.tools.forEach((t) => {
      if (t.state !== "found") { missing.push(t); return; }
      const lab = $(`conv-${t.id}`);
      if (!lab) return;
      if (t.version) lab.append(el("span", { class: "hint", text: ` ${t.version}` }));
      if (t.dsf === "cannot-read") lab.append(el("span", { class: "hint", text: " Warning: this build did not read a test DSF file; a run may stop with the tool's own message." }));
      else if (t.dsf === "unknown") lab.append(el("span", { class: "hint", text: " DSF reading not checked." }));
    });
    if (missing.length) {
      const d = el("details", {}, el("summary", { text: `Not found: ${missing.map((t) => t.label.replace(" (DSD to PCM)", "")).join(", ")}` }));
      missing.forEach((t) => d.append(el("p", { class: "hint", text: `${t.label.replace(" (DSD to PCM)", "")}: ${t.help || "not found"}` })));
      box.after(d);
    }
  }

  // ---- start ---------------------------------------------------------------------------
  (async () => {
    const s = await api("/api/session"); csrf = s.csrf;
    $("footer-version").textContent = `dsd-measure ${s.version}`;
    timeWords = s.time_words; keepRuns = s.keep_runs; keepChoices = s.choices;
    $("intro").hidden = s.intro_seen; showTime();
    for (const c of s.choices) $("keep").append(el("option", { value: String(c), text: String(c) }));
    $("keep").value = String(keepRuns);
    if (s.only.length) { $("limited").hidden = false; $("limited").textContent = `Limited run: only ${s.only.join(", ")}.`; }
    await loadConverters();
    showTools($("converters")).catch(() => {});
    loadHistory();
  })().catch((e) => showError(e.message));
})();
