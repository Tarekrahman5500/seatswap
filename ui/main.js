const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);

async function call(command, args) {
  $("error").hidden = true;
  try {
    return await invoke(command, args);
  } catch (e) {
    $("error").textContent = String(e);
    $("error").hidden = false;
    throw e;
  }
}

function used(window) {
  if (!window) return "?";
  return window.resets_at > Date.now() / 1000 ? `${Math.round(window.used_percentage)}%` : "0%";
}

function button(label, run) {
  const b = document.createElement("button");
  b.textContent = label;
  b.onclick = async () => { await run(); await refresh(); };
  return b;
}

function row(account, active) {
  const li = document.createElement("li");
  const name = document.createElement("span");
  name.textContent = account.email + (account.id === active ? " (active)" : "");
  const usage = document.createElement("small");
  usage.textContent = `5h ${used(account.usage.five_hour)} · 7d ${used(account.usage.seven_day)}`
    + (account.needs_login ? " · needs login" : "");
  name.append(usage);
  li.append(name);
  if (account.id !== active) li.append(button("Use", () => call("switch_account", { id: account.id })));
  li.append(button("Remove", () => call("remove_account", { id: account.id })));
  return li;
}

let drawn = "";

async function refresh() {
  const view = await call("get_state");
  if (!view.signing_in) $("signin").hidden = true;
  const next = JSON.stringify(view);
  // Redrawing while nothing changed would take focus away from the user.
  if (next === drawn) return;
  drawn = next;
  $("accounts").replaceChildren(...view.accounts.map((a) => row(a, view.active)));
  $("favourite").replaceChildren(
    new Option("None", ""),
    ...view.accounts.map((a) => new Option(a.email, a.id)),
  );
  $("favourite").value = view.settings.favourite ?? "";
  $("auto").checked = view.settings.auto_switch;
  $("threshold").value = view.settings.threshold;
  $("statusline").checked = view.statusline_installed;
}

function saveSettings() {
  return call("set_settings", {
    favourite: $("favourite").value || null,
    threshold: Number($("threshold").value) || 95,
    autoSwitch: $("auto").checked,
  }).then(refresh);
}

$("add").onclick = async () => {
  $("add").disabled = true;
  try {
    $("url").value = await call("add_start");
    $("code").value = "";
    $("signin").hidden = false;
  } finally {
    $("add").disabled = false;
  }
};
$("copy").onclick = () => navigator.clipboard.writeText($("url").value);
$("submit").onclick = () => call("add_submit", { code: $("code").value });
$("import").onclick = () => call("import_current").then(refresh);
for (const id of ["auto", "threshold", "favourite"]) $(id).onchange = saveSettings;
$("statusline").onchange = () =>
  call("set_statusline", { on: $("statusline").checked }).finally(() => { drawn = ""; return refresh(); });

refresh();
setInterval(refresh, 2000);
