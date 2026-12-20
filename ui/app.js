// GPU Game Mode window: dashboard, settings and updates.
// No dependency: the Tauri API is exposed through window.__TAURI__ (withGlobalTauri).
const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;
const $ = (id) => document.getElementById(id);
const $$ = (sel) => [...document.querySelectorAll(sel)];

// ---------------------------------------------------------------------------------------------
// Navigation

function openTab(name) {
  for (const a of $$("nav a")) a.classList.toggle("current", a.dataset.tab === name);
  for (const p of $$(".page")) p.hidden = p.id !== "page-" + name;
  refreshSaveBar();
  if (name === "app" && !updateChecked) checkUpdate(false);
}
for (const a of $$("nav a")) {
  a.addEventListener("click", (ev) => {
    ev.preventDefault();
    openTab(a.dataset.tab);
  });
}
listen("navigate", (ev) => openTab(ev.payload));

const currentTab = () => $$("nav a").find((a) => a.classList.contains("current"))?.dataset.tab || "dashboard";

let toastTimer;
function toast(text) {
  $("toast").textContent = text;
  $("toast").hidden = false;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => ($("toast").hidden = true), 3000);
}

// ---------------------------------------------------------------------------------------------
// Dashboard

function gb(mb) {
  const s = (mb / 1024).toFixed(1);
  return (LANG === "fr" ? s.replace(".", ",") : s) + (LANG === "fr" ? " Go" : " GB");
}

function clock(iso) {
  if (!iso) return "";
  const d = new Date(iso);
  return isNaN(d) ? "" : d.toLocaleTimeString(LANG, { hour: "2-digit", minute: "2-digit" });
}

function fillLog(ul, lines, max) {
  ul.replaceChildren();
  const l = max ? lines.slice(0, max) : lines;
  if (!l.length) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = tr("log.empty");
    ul.append(li);
  }
  for (const text of l) {
    const li = document.createElement("li");
    const i = text.indexOf("  ");
    const h = document.createElement("span");
    h.className = "h";
    h.textContent = i > 0 ? text.slice(0, i) : "";
    li.append(h, document.createTextNode(i > 0 ? text.slice(i + 2) : text));
    ul.append(li);
  }
}

let lastStatus = null;

function showStatus(s) {
  lastStatus = s;
  const c = s.color;
  $("hero").className = "hero " + c;
  $("hero-img").src = `state-${c}.png`;
  $("title").textContent = tr("st." + c);

  let sub;
  if (s.active) {
    sub = s.reason === "manual" ? tr("sub.manual") : s.game ? tr("sub.game") + s.game : tr("sub.detected");
    if (s.since) sub += tr("sub.since") + clock(s.since);
  } else if (s.mode === "force_off") {
    sub = tr("sub.off");
  } else if (c === "unknown") {
    sub = tr("sub.unknown");
  } else {
    sub = tr("sub.idle");
  }
  $("subtitle").textContent = sub;

  const mini = $("mini-status");
  mini.querySelector("img").src = `state-${c}.png`;
  mini.querySelector("span:last-child").textContent = tr("st." + c);

  for (const b of $$(".segment button")) {
    b.classList.toggle("selected", b.dataset.mode === s.mode);
    b.setAttribute("aria-checked", b.dataset.mode === s.mode);
  }

  if (s.gpu) {
    const g = s.gpu;
    $("gpu-name").textContent = g.name;
    $("gpu-vram").textContent = `${gb(g.vram_used_mb)} / ${gb(g.vram_total_mb)}`;
    $("gpu-vram-bar").style.width = (g.vram_total_mb ? (100 * g.vram_used_mb) / g.vram_total_mb : 0) + "%";
    $("gpu-load").textContent = g.load_pct + " %";
    $("gpu-load-bar").style.width = g.load_pct + "%";
  } else {
    $("gpu-name").textContent = tr("gpu.none");
    $("gpu-vram").textContent = $("gpu-load").textContent = "—";
    $("gpu-vram-bar").style.width = $("gpu-load-bar").style.width = "0";
  }

  const ul = $("models");
  ul.replaceChildren();
  if (!s.models.length) {
    const li = document.createElement("li");
    li.className = "muted";
    li.textContent = s.active ? tr("models.paused") : s.ollama_online ? tr("models.none") : tr("models.offline");
    ul.append(li);
  }
  for (const m of s.models) {
    const li = document.createElement("li");
    const a = document.createElement("span");
    a.textContent = m.name;
    const b = document.createElement("span");
    b.className = "muted";
    b.textContent = gb(m.vram_mb);
    li.append(a, b);
    ul.append(li);
  }

  $("error").hidden = !s.error;
  $("error").textContent = s.error || "";
  fillLog($("log-short"), s.log, 6);
  fillLog($("log"), s.log);
  $("source").textContent = tr("control") + s.source;
  $("script-banner").hidden = !s.script;
}

for (const b of $$(".segment button")) {
  b.addEventListener("click", () => {
    for (const x of $$(".segment button")) {
      x.classList.toggle("selected", x === b);
      x.setAttribute("aria-checked", x === b);
    }
    invoke("set_mode", { mode: b.dataset.mode });
  });
}

// ---------------------------------------------------------------------------------------------
// Settings: we edit a copy, then "Save" sends it to the app, which validates it.

let saved = null;
let current = null;
const commandText = {}; // raw text typed in the "command" fields

const clone = (o) => JSON.parse(JSON.stringify(o));
const getPath = (o, path) => path.split(".").reduce((x, k) => x?.[k], o);
function setPath(o, path, v) {
  const k = path.split(".");
  const last = k.pop();
  k.reduce((x, c) => x[c], o)[last] = v;
}

const joinCommand = (args) => (args || []).map((a) => (a === "" || /\s/.test(a) ? `"${a}"` : a)).join(" ");

function isDirty() {
  if (!saved) return false;
  if (JSON.stringify(saved) !== JSON.stringify(current)) return true;
  return Object.entries(commandText).some(([c, t]) => t !== joinCommand(getPath(saved, c)));
}

function refreshSaveBar() {
  $("save-bar").hidden = !isDirty() || currentTab() === "dashboard";
  $("save-message").textContent = tr("save.pending");
  $("save-bar").style.background = "";
}

function durationText(s) {
  if (s < 60) return s + " s";
  const m = Math.floor(s / 60), r = s % 60;
  return r ? `${m} min ${r} s` : `${m} min`;
}

function showSettings() {
  for (const el of $$("[data-field]")) {
    const v = getPath(current, el.dataset.field);
    if (el.classList.contains("list-editor")) drawList(el);
    else if (el.type === "checkbox") el.checked = !!v;
    else if (el.type === "radio") el.checked = el.value === v;
    else el.value = v ?? "";
  }
  for (const el of $$("[data-command]")) {
    const c = el.dataset.command;
    commandText[c] = joinCommand(getPath(current, c));
    el.value = commandText[c];
  }
  refreshOutputs();
  refreshMethod();
  refreshWarnings();
  refreshSaveBar();
}

function refreshWarnings() {
  $("ntfy-http").hidden = !(current.ntfy.url.startsWith("http://") && current.ntfy.token);
}

function refreshOutputs() {
  for (const o of $$("output[data-output]")) {
    const v = getPath(current, o.dataset.output);
    o.textContent = o.dataset.unit === "duration" ? durationText(v) : v + " s";
  }
}

function refreshMethod() {
  for (const d of $$(".sub-settings")) d.hidden = d.dataset.method !== current.ai.method;
}

// Simple field binding
for (const el of $$("[data-field]")) {
  if (el.classList.contains("list-editor")) continue;
  const event = el.type === "checkbox" || el.type === "radio" ? "change" : "input";
  el.addEventListener(event, () => {
    let v;
    if (el.type === "checkbox") v = el.checked;
    else if (el.type === "radio") {
      if (!el.checked) return;
      v = el.value;
    } else if ("number" in el.dataset) v = Number(el.value);
    else v = el.value.trim();
    setPath(current, el.dataset.field, v);
    refreshOutputs();
    refreshMethod();
    refreshWarnings();
    refreshSaveBar();
  });
}
for (const el of $$("[data-command]")) {
  el.addEventListener("input", () => {
    commandText[el.dataset.command] = el.value;
    refreshSaveBar();
  });
}

// List editor (chips + add field)
function drawList(box) {
  const list = getPath(current, box.dataset.field);
  box.replaceChildren();
  const items = document.createElement("div");
  items.className = "items";
  if (!list.length) {
    const e = document.createElement("span");
    e.className = "empty";
    e.textContent = tr("list.empty");
    items.append(e);
  }
  list.forEach((val, i) => {
    const chip = document.createElement("span");
    chip.className = "chip";
    chip.title = val;
    const t = document.createElement("span");
    t.textContent = val;
    const x = document.createElement("button");
    x.textContent = "×";
    x.title = tr("list.remove");
    x.addEventListener("click", () => {
      list.splice(i, 1);
      drawList(box);
      refreshSaveBar();
    });
    chip.append(t, x);
    items.append(chip);
  });
  const row = document.createElement("div");
  row.className = "add-row";
  const input = document.createElement("input");
  input.type = "text";
  input.placeholder = tr("list.example") + (box.dataset.example || "");
  input.setAttribute("aria-label", box.parentElement.querySelector("h3, h4")?.textContent || tr("list.add"));
  const button = document.createElement("button");
  button.className = "secondary";
  button.textContent = tr("list.add");
  const add = () => {
    const v = input.value.trim();
    if (!v) return;
    if (!list.includes(v)) list.push(v);
    drawList(box);
    refreshSaveBar();
    box.querySelector("input").focus();
  };
  button.addEventListener("click", add);
  input.addEventListener("keydown", (ev) => ev.key === "Enter" && add());
  row.append(input, button);
  box.append(items, row);
}

async function loadSettings() {
  try {
    saved = await invoke("load_settings");
  } catch (e) {
    toast(tr("unreadable") + e);
    saved = await invoke("default_settings");
  }
  current = clone(saved);
  showSettings();
}

$("cancel").addEventListener("click", () => {
  current = clone(saved);
  showSettings();
});

$("save").addEventListener("click", async () => {
  const toSend = clone(current);
  for (const [c, t] of Object.entries(commandText)) {
    setPath(toSend, c, await invoke("split_command", { line: t }));
  }
  try {
    await invoke("save_settings", { settings: toSend });
    const languageChanged = saved.general.language !== toSend.general.language;
    saved = clone(toSend);
    current = clone(toSend);
    if (languageChanged) {
      // the app resolves "auto" to the system language
      applyLanguage((await invoke("app_info")).language);
      refreshTexts();
    }
    showSettings();
    toast(tr("saved"));
  } catch (e) {
    $("save-message").textContent = "⚠ " + e;
    $("save-bar").style.background = "var(--red)";
  }
});

// Running program picker
let programs = [];
function fillPrograms() {
  const ul = $("program-list");
  ul.replaceChildren();
  const filter = $("program-filter").value.toLowerCase();
  for (const p of programs.filter((p) => (p.name + p.exe).toLowerCase().includes(filter))) {
    const li = document.createElement("li");
    const t = document.createElement("div");
    const b = document.createElement("b");
    b.textContent = p.name;
    const s = document.createElement("small");
    s.textContent = p.exe;
    t.append(b, s);
    const button = document.createElement("button");
    button.className = "secondary small-btn";
    button.textContent = tr("picker.add");
    button.addEventListener("click", () => {
      const l = current.detection.programs;
      if (!l.includes(p.name)) l.push(p.name);
      showSettings();
      button.textContent = tr("picker.added");
      button.disabled = true;
    });
    li.append(t, button);
    ul.append(li);
  }
}
$("pick-program").addEventListener("click", async () => {
  $("program-filter").value = "";
  $("program-list").replaceChildren();
  $("program-dialog").showModal();
  programs = await invoke("running_programs");
  fillPrograms();
});
$("program-filter").addEventListener("input", fillPrograms);
$("close-dialog").addEventListener("click", () => $("program-dialog").close());

// Connection tests
function feedback(el, ok, text) {
  el.className = "feedback " + (ok ? "ok" : "ko");
  el.textContent = text;
}
$("test-ollama").addEventListener("click", async () => {
  feedback($("ollama-feedback"), true, tr("testing"));
  try {
    const v = await invoke("test_ollama", { url: current.general.ollama_url });
    feedback($("ollama-feedback"), true, tr("ollama.ok") + v + ")");
  } catch (e) {
    feedback($("ollama-feedback"), false, "✗ " + e);
  }
});
$("test-ntfy").addEventListener("click", async () => {
  feedback($("ntfy-feedback"), true, tr("sending"));
  try {
    await invoke("test_ntfy", { url: current.ntfy.url, token: current.ntfy.token });
    feedback($("ntfy-feedback"), true, tr("ntfy.ok"));
  } catch (e) {
    feedback($("ntfy-feedback"), false, "✗ " + e);
  }
});

// ---------------------------------------------------------------------------------------------
// Application tab: updates, startup, advanced

let updateChecked = false;
let lastUpdate = null;

function showUpdate(info) {
  updateChecked = true;
  lastUpdate = info;
  $("update-page").hidden = !info.releases_page;
  $("update-notes").hidden = true;
  $("update-install").hidden = true;
  if (!info.configured) {
    $("update-text").textContent = tr("upd.manual");
    $("update-check").hidden = true;
  } else if (info.new_version) {
    $("update-text").textContent = tr("upd.available", { new: info.new_version, cur: info.current_version });
    if (info.notes) {
      $("update-notes").textContent = info.notes;
      $("update-notes").hidden = false;
    }
    $("update-install").hidden = false;
    $("update-badge").hidden = false;
  } else {
    $("update-text").textContent = tr("upd.latest", { cur: info.current_version });
    $("update-badge").hidden = true;
  }
}

async function checkUpdate(manual) {
  $("update-check").disabled = true;
  if (manual) $("update-text").textContent = tr("upd.checking");
  try {
    showUpdate(await invoke("check_update"));
  } catch (e) {
    $("update-text").textContent = "✗ " + e;
  }
  $("update-check").disabled = false;
}
$("update-check").addEventListener("click", () => checkUpdate(true));
$("update-page").addEventListener("click", () => invoke("open_releases").catch((e) => toast(String(e))));
$("update-install").addEventListener("click", async () => {
  $("update-install").disabled = $("update-check").disabled = true;
  $("update-gauge").hidden = false;
  $("update-text").textContent = tr("upd.downloading");
  try {
    await invoke("install_update");
  } catch (e) {
    $("update-text").textContent = "✗ " + e;
    $("update-install").disabled = $("update-check").disabled = false;
    $("update-gauge").hidden = true;
  }
});
listen("update-progress", (ev) => ($("update-bar").style.width = ev.payload + "%"));
listen("update-available", (ev) => showUpdate(ev.payload));

$("autostart").addEventListener("change", (ev) =>
  invoke("autostart", { enabled: ev.target.checked })
    .then((v) => (ev.target.checked = v))
    .catch((e) => toast(String(e)))
);
$("open-file").addEventListener("click", () => invoke("open_settings_file").catch((e) => toast(String(e))));
$("reset").addEventListener("click", async () => {
  const lang = current.general.language;
  current = await invoke("default_settings");
  current.general.language = lang;
  showSettings();
  toast(tr("defaults.loaded"));
});

// ---------------------------------------------------------------------------------------------
// Startup

let info = null;

/** Re-renders texts built by JavaScript after a language change. */
function refreshTexts() {
  $("version").textContent = tr("version") + info.version;
  $("os-info").textContent = tr("os") + info.os;
  if (lastStatus) showStatus(lastStatus);
  if (lastUpdate) showUpdate(lastUpdate);
}

(async () => {
  info = await invoke("app_info");
  applyLanguage(info.language);
  $("sidebar-version").textContent = "v" + info.version;
  $("settings-path").textContent = info.settings_file;
  $("script-card").hidden = !info.os.startsWith("linux");
  refreshTexts();
  await loadSettings();
  showStatus(await invoke("status"));
  invoke("autostart", {}).then((v) => ($("autostart").checked = v)).catch(() => {});
})();
listen("status", (ev) => showStatus(ev.payload));
