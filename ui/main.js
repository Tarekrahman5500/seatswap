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

function el(tag, className, text) {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text !== undefined) node.textContent = text;
  return node;
}

/** One usage window as a bar. A window past its reset is empty again. */
function meter(label, window, threshold) {
  const known = Boolean(window);
  const used = known && window.resets_at > Date.now() / 1000 ? Math.round(window.used_percentage) : 0;
  const level = used >= 100 ? " full" : used >= threshold ? " high" : "";
  const row = el("div", "meter" + level);
  const track = el("b");
  const fill = el("i");
  fill.style.transform = `scaleX(${Math.min(used, 100) / 100})`;
  track.append(fill);
  row.append(el("span", "", label), track, el("span", "", known ? `${used}%` : "\u2013"));
  row.setAttribute("aria-label", `${label} usage ${known ? used + " percent" : "unknown"}`);
  return row;
}

function button(label, className, run) {
  const b = el("button", className, label);
  b.onclick = async () => { await run(); await refresh(); };
  return b;
}

// Removing forgets a saved login, so it takes a second click.
function removeButton(id) {
  const b = el("button", "quiet", "Remove");
  b.onclick = () => {
    if (b.className === "danger") return call("remove_account", { id }).then(refresh);
    b.className = "danger";
    b.textContent = "Confirm";
    setTimeout(() => { b.className = "quiet"; b.textContent = "Remove"; }, 4000);
  };
  return b;
}

function row(account, view) {
  const active = account.id === view.active;
  const li = el("li", active ? "active" : "");
  const who = el("div", "who");
  who.append(el("div", "email", account.email));
  if (active) who.append(el("div", "badge", "In use"));
  if (account.needs_login) who.append(el("div", "login", "Needs a new sign-in: add it again"));
  const { threshold } = view.settings;
  who.append(meter("5h", account.usage.five_hour, threshold), meter("7d", account.usage.seven_day, threshold));
  const actions = el("div", "row-actions");
  if (!active) actions.append(button("Use", "", () => call("switch_account", { id: account.id })));
  actions.append(removeButton(account.id));
  li.append(el("div", "avatar", account.email.charAt(0)), who, actions);
  return li;
}

function summary(view) {
  const current = view.accounts.find((a) => a.id === view.active);
  if (current) return `Using ${current.email}`;
  return view.accounts.length ? "The current login is not saved" : "No account saved";
}

let drawn = "";

async function refresh() {
  const view = await call("get_state");
  if (!view.signing_in) $("signin").hidden = true;
  const next = JSON.stringify(view);
  // Redrawing while nothing changed would take focus away from the user.
  if (next === drawn) return;
  drawn = next;
  $("summary").textContent = summary(view);
  $("version").textContent = `v${view.version}`;
  $("empty").hidden = view.accounts.length > 0;
  $("accounts").replaceChildren(...view.accounts.map((a) => row(a, view)));
  $("favourite").replaceChildren(
    new Option("None", ""),
    ...view.accounts.map((a) => new Option(a.email, a.id)),
  );
  $("favourite").value = view.settings.favourite ?? "";
  $("auto").checked = view.settings.auto_switch;
  $("threshold").value = view.settings.threshold;
  showThreshold();
  $("statusline").checked = view.statusline_installed;
}

function showThreshold() {
  $("threshold-value").textContent = `${$("threshold").value}% used`;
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
$("threshold").oninput = showThreshold;
$("copy").onclick = () => navigator.clipboard.writeText($("url").value);
$("cancel").onclick = () => call("add_cancel").then(refresh);
$("project").onclick = () => call("open_project_page");
$("submit").onclick = () => call("add_submit", { code: $("code").value });
$("import").onclick = () => call("import_current").then(refresh);
for (const id of ["auto", "threshold", "favourite"]) $(id).onchange = saveSettings;
$("statusline").onchange = () =>
  call("set_statusline", { on: $("statusline").checked }).finally(() => { drawn = ""; return refresh(); });

refresh();
setInterval(refresh, 2000);
