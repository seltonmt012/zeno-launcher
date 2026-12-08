import "./styles/fonts.css";
import "./assets/fontawesome/css/fontawesome.min.css";
import "./assets/fontawesome/css/solid.min.css";
import "./styles/app.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getVersion } from "@tauri-apps/api/app";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { openUrl, revealItemInDir } from "@tauri-apps/plugin-opener";
import { relaunch } from "@tauri-apps/plugin-process";
import { check, type Update } from "@tauri-apps/plugin-updater";
import { LINKS } from "./config";
type Component = { installed: boolean; version: string | null; path: string | null };
type Status = { gta: { legacy: string | null; enhanced: string | null }; fivem: Component; teamspeak: Component; yaca: Component; discord: Component };
type Server = { online: boolean; players: number; maxPlayers: number };
type Key = "gta" | "fivem" | "teamspeak" | "yaca" | "discord";
type State = "ok" | "warn" | "missing" | "busy";
type Action = { label: string; icon: string; run: () => Promise<void>; disabled?: boolean; main?: boolean };
type Item = { state: State; pill: string; value: string; path?: string | null; actions: Action[] };
type Progress = { id: string; done: number; total: number };
type Level = "ok" | "warn" | "error";
type Check = { id: string; group: string; title: string; level: Level; detail: string; fix: string | null };
type Tool = { id: string; icon: string; title: string; text: string };
const STEPS: { key: Key; icon: string; title: string; text: string; optional?: boolean }[] = [
  { key: "gta", icon: "fa-car-side", title: "GTA V Legacy", text: "Du brauchst eine legale Kopie von GTA V, egal ob von Steam, Epic oder Rockstar. Wichtig ist die Legacy-Version: Mit „GTA V Enhanced“ startet FiveM nicht." },
  { key: "fivem", icon: "fa-gamepad", title: "FiveM", text: "Über FiveM verbindest du dich mit Zeno City. Ein Klick reicht: FiveM richtet sich selbst ein und lädt beim ersten Start seine Spieldaten nach. Das dauert ein paar Minuten." },
  { key: "teamspeak", icon: "fa-headset", title: "TeamSpeak 3", text: "Der Sprachchat läuft über TeamSpeak 3. Der Launcher installiert Version 3.6.2, du musst nur die Windows-Abfrage bestätigen. TeamSpeak 5 und 6 funktionieren mit YaCA nicht." },
  { key: "yaca", icon: "fa-microphone-lines", title: "YaCA-Plugin", text: "YaCA ist das Voice-Plugin für TeamSpeak. Damit hörst du Spieler in deiner Nähe, Funk und Telefon laufen auch darüber. Der Launcher holt immer die aktuelle Version von yaca.systems." },
  { key: "discord", icon: "fa-comments", title: "Discord", text: "Support, Bewerbungen und Fraktionen laufen über unseren Discord. Ohne Account kommst du nicht weit.", optional: true }
];
const TOOLS: Tool[] = [
  { id: "clear_cache", icon: "fa-broom", title: "FiveM-Cache leeren", text: "Bei „download corrupted“" },
  { id: "fix_ros", icon: "fa-key", title: "Rockstar-Login reparieren", text: "Bei ROS- oder Entitlement-Fehlern" },
  { id: "reconnect_ts", icon: "fa-tower-broadcast", title: "Mit TeamSpeak verbinden", text: "Öffnet ts.zenocity.cc" },
  { id: "open_plugins", icon: "fa-puzzle-piece", title: "TeamSpeak-Plugins", text: "Ordner mit YaCA öffnen" },
  { id: "kill_fivem", icon: "fa-power-off", title: "FiveM komplett beenden", text: "Wenn FiveM hängt" },
  { id: "open_logs", icon: "fa-file-lines", title: "FiveM-Logs", text: "Für das Support-Ticket" },
  { id: "open_crashes", icon: "fa-file-waveform", title: "Absturzberichte", text: "Crash-Dumps von FiveM" }
];
const $ = <T extends HTMLElement = HTMLElement>(id: string) => document.getElementById(id) as T;
const busy = new Map<Key, Progress | null>();
let status: Status | null = null;
let checks: Check[] = [];
let yacaLatest: string | null = null;
let selected: Key | null = null;
let players = 0;
let toastTimer = 0;
let setupRunning = false;
function el(tag: string, className = "", text = "") {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}
function icon(name: string) {
  return el("i", `fa-solid ${name}`);
}
function button(label: string, iconName: string, className = "btn") {
  const node = el("button", className) as HTMLButtonElement;
  node.append(icon(iconName), document.createTextNode(label));
  return node;
}
function mb(bytes: number) {
  return (bytes / 1048576).toLocaleString("de-DE", { minimumFractionDigits: 1, maximumFractionDigits: 1 }) + " MB";
}
function errorText(error: unknown) {
  return typeof error === "string" ? error : error instanceof Error ? error.message : "Unbekannter Fehler";
}
function sleep(ms: number) {
  return new Promise((resolve) => setTimeout(resolve, ms));
}
function toast(title: string, message = "", error = false) {
  const host = $("toast");
  host.replaceChildren();
  const box = el("div", error ? "toast is-error" : "toast");
  const circle = el("div", "toast-icon");
  circle.append(icon(error ? "fa-exclamation" : "fa-check"));
  const text = el("div", "toast-text");
  text.append(el("span", "toast-title", title));
  if (message) text.append(el("span", "toast-msg", message));
  box.append(circle, text);
  host.append(box);
  clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => host.replaceChildren(), error ? 5000 : 2800);
}
function ask(title: string, text: string, ok: string) {
  return new Promise<boolean>((resolve) => {
    $("modal-title").textContent = title;
    $("modal-text").textContent = text;
    $("modal-ok").textContent = ok;
    $("modal").hidden = false;
    const done = (value: boolean) => {
      $("modal").hidden = true;
      resolve(value);
    };
    $("modal-ok").onclick = () => done(true);
    $("modal-cancel").onclick = () => done(false);
  });
}
function tween(node: HTMLElement, from: number, to: number) {
  const start = performance.now();
  const step = (now: number) => {
    const p = Math.min(1, (now - start) / 700);
    node.textContent = Math.round(from + (to - from) * (1 - Math.pow(1 - p, 3))).toLocaleString("de-DE");
    if (p < 1) requestAnimationFrame(step);
  };
  requestAnimationFrame(step);
}
function switchTab(name: string) {
  document.querySelectorAll<HTMLElement>(".tab").forEach((tab) => tab.classList.toggle("is-active", tab.dataset.tab === name));
  document.querySelectorAll<HTMLElement>(".view").forEach((view) => view.classList.toggle("is-active", view.dataset.view === name));
  moveTabLine();
  if (name === "help") void diagnose();
}
function moveTabLine() {
  const active = document.querySelector<HTMLElement>(".tab.is-active");
  if (!active) return;
  const line = $("tab-line");
  line.style.left = `${active.offsetLeft + 12}px`;
  line.style.width = `${active.offsetWidth - 24}px`;
}
async function task(key: Key, run: () => Promise<void>) {
  if (busy.has(key)) return;
  busy.set(key, null);
  render();
  try {
    await run();
  } catch (error) {
    toast("Hat nicht geklappt", errorText(error), true);
  } finally {
    busy.delete(key);
    await refresh();
  }
}
async function installYaca(closeTeamspeak = false): Promise<void> {
  try {
    const version = await invoke<string>("install_yaca", { closeTeamspeak });
    toast("YaCA installiert", `Version ${version} ist jetzt in TeamSpeak aktiv.`);
  } catch (error) {
    if (error !== "teamspeak-running") throw error;
    const confirmed = await ask("TeamSpeak läuft noch", "Für die Installation muss TeamSpeak kurz beendet werden. Jetzt schließen und YaCA installieren?", "Schließen und installieren");
    if (confirmed) await installYaca(true);
  }
}
const installers: Partial<Record<Key, () => Promise<void>>> = {
  fivem: () => task("fivem", async () => { await invoke("install_fivem"); toast("FiveM wird eingerichtet", "Folge kurz den Schritten im FiveM-Fenster."); }),
  teamspeak: () => task("teamspeak", async () => { await invoke("install_teamspeak"); toast("TeamSpeak installiert"); }),
  yaca: () => task("yaca", () => installYaca()),
  discord: () => task("discord", async () => { await invoke("install_discord"); toast("Discord wird installiert"); })
};
function item(key: Key, s: Status): Item {
  const install = (label = "Installieren", iconName = "fa-download"): Action => ({ label, icon: iconName, run: installers[key]!, main: true });
  if (key === "gta") {
    const store: Action = { label: "Im Steam-Store ansehen", icon: "fa-store", run: () => openUrl(LINKS.gta) };
    if (s.gta.legacy) return { state: "ok", pill: "Bereit", value: s.gta.legacy, path: s.gta.legacy, actions: [] };
    if (s.gta.enhanced) return { state: "warn", pill: "Falsche Version", value: "Nur GTA V Enhanced gefunden", path: s.gta.enhanced, actions: [store] };
    return { state: "warn", pill: "Nicht gefunden", value: "Kein GTA V in Steam, Epic oder Rockstar gefunden. Liegt es woanders, fragt FiveM beim ersten Start nach dem Ordner.", actions: [store] };
  }
  if (key === "fivem") {
    if (s.fivem.installed) return { state: "ok", pill: "Bereit", value: "Installiert", path: s.fivem.path, actions: [install("Neu herunterladen", "fa-arrows-rotate")].map((a) => ({ ...a, main: false })) };
    return { state: "missing", pill: "Fehlt", value: "Nicht installiert", actions: [install()] };
  }
  if (key === "teamspeak") {
    if (s.teamspeak.installed) return { state: "ok", pill: "Bereit", value: s.teamspeak.version ? `Version ${s.teamspeak.version}` : "Installiert", path: s.teamspeak.path, actions: [] };
    return { state: "missing", pill: "Fehlt", value: "Nicht installiert", actions: [install()] };
  }
  if (key === "yaca") {
    if (!s.teamspeak.installed) return { state: "missing", pill: "Fehlt", value: "Zuerst TeamSpeak 3 installieren", actions: [{ ...install(), disabled: true }] };
    if (!s.yaca.installed) return { state: "missing", pill: "Fehlt", value: "Nicht installiert", actions: [install()] };
    if (s.yaca.version && yacaLatest && s.yaca.version !== yacaLatest) return { state: "warn", pill: "Update", value: `Version ${s.yaca.version}, neu ist ${yacaLatest}`, path: s.yaca.path, actions: [install("Aktualisieren", "fa-arrows-rotate")] };
    const value = s.yaca.version ? `Version ${s.yaca.version}` : yacaLatest ? `Installiert, aktuell ist Version ${yacaLatest}` : "Installiert";
    return { state: "ok", pill: "Bereit", value, path: s.yaca.path, actions: [{ ...install("Neu installieren", "fa-arrows-rotate"), main: false }] };
  }
  if (s.discord.installed) return { state: "ok", pill: "Bereit", value: "Installiert", path: s.discord.path, actions: [] };
  return { state: "warn", pill: "Optional", value: "Nicht installiert", actions: [install()] };
}
function stateOf(key: Key, s: Status): State {
  return busy.has(key) ? "busy" : item(key, s).state;
}
function buildParts() {
  const list = $("parts");
  STEPS.forEach((step, index) => {
    const node = el("div", "part");
    node.id = `part-${step.key}`;
    node.style.animationDelay = `${index * 60}ms`;
    const row = el("button", "part-row");
    const iconBox = el("span", "part-icon");
    iconBox.append(icon(step.icon));
    const name = el("span", "part-name");
    const title = el("span", "part-title", step.title);
    if (step.optional) title.append(el("small", "", "optional"));
    name.append(title, el("span", "part-value", "…"));
    const chevron = icon("fa-chevron-down");
    chevron.classList.add("part-chevron");
    row.append(iconBox, name, el("span", "part-side"), chevron);
    row.onclick = () => {
      selected = selected === step.key ? null : step.key;
      renderParts();
    };
    const body = el("div", "part-body");
    body.append(el("div", "part-inner"));
    node.append(row, body);
    list.append(node);
  });
}
function progressBar(progress: Progress | null | undefined) {
  const wrap = el("div", "row-progress");
  const percent = progress && progress.total ? Math.round((progress.done / progress.total) * 100) : 0;
  const bar = el("div", progress && progress.total ? "progress" : "progress is-indeterminate");
  const fill = el("div");
  fill.style.width = `${percent}%`;
  bar.append(fill);
  wrap.append(bar, el("span", "", progress ? (progress.total ? `${percent} % · ${mb(progress.done)} von ${mb(progress.total)}` : mb(progress.done)) : "Wird vorbereitet"));
  return wrap;
}
function actionButton(action: Action, small = false) {
  const node = button(action.label, action.icon, `${action.main ? "btn btn-solid" : "btn"}${small ? " btn-sm" : ""}`);
  node.disabled = !!action.disabled;
  node.onclick = (event) => {
    event.stopPropagation();
    void action.run();
  };
  return node;
}
function renderParts() {
  if (!status) return;
  const s = status;
  STEPS.forEach((step) => {
    const node = $(`part-${step.key}`);
    const state = stateOf(step.key, s);
    const data = item(step.key, s);
    node.className = `part ${state}${selected === step.key ? " is-open" : ""}`;
    (node.querySelector(".part-value") as HTMLElement).textContent = state === "busy" ? "Wird installiert …" : data.value;
    const side = node.querySelector(".part-side") as HTMLElement;
    side.replaceChildren();
    const main = data.actions.find((a) => a.main);
    if (state === "busy") side.append(progressBar(busy.get(step.key)));
    else if (main && selected !== step.key) side.append(actionButton(main, true));
    else if (state === "ok" && selected !== step.key) side.append(icon("fa-circle-check part-check"));
    else if (state !== "ok" && selected !== step.key) side.append(el("span", `pill ${state}`, data.pill));
    const inner = node.querySelector(".part-inner") as HTMLElement;
    inner.replaceChildren(el("p", "part-text", step.text));
    if (data.path) {
      const line = el("div", "part-path");
      const link = el("button", "path-link", data.path);
      link.title = "Im Explorer zeigen";
      link.append(icon("fa-arrow-up-right-from-square"));
      link.onclick = () => void revealItemInDir(data.path!).catch((e) => toast("Ordner nicht gefunden", errorText(e), true));
      line.append(icon("fa-folder-open"), link);
      inner.append(line);
    }
    if (state !== "busy" && data.actions.length) {
      const actions = el("div", "part-actions");
      data.actions.forEach((action) => actions.append(actionButton(action)));
      inner.append(actions);
    }
  });
}
function renderDock() {
  if (!status) return;
  const s = status;
  const required = STEPS.filter((step) => !step.optional);
  const open = required.filter((step) => stateOf(step.key, s) !== "ok");
  const done = required.length - open.length;
  const title = $("dock-title");
  title.replaceChildren();
  if (open.length) {
    title.append(document.createTextNode("Noch offen: "));
    title.append(el("em", "", `${STEPS.find((x) => x.key === open[0].key)!.title}${open.length > 1 ? ` +${open.length - 1}` : ""}`));
  } else {
    title.textContent = "Alles bereit, viel Spaß in der Stadt";
  }
  $("dock-icon").classList.toggle("is-warn", open.some((step) => item(step.key, s).state === "missing"));
  $("dock-bar").style.width = `${(done / required.length) * 100}%`;
  $("ring-num").textContent = String(done);
  $("ring-of").textContent = `von ${required.length}`;
  $("ring-fill").style.strokeDashoffset = String(326.7 * (1 - done / required.length));
  $("ready-title").textContent = open.length ? (done === 0 ? "Los geht's" : "Fast startklar") : "Startklar";
  $("setup-count").textContent = open.length ? `Es fehlt noch ${open.map((x) => STEPS.find((y) => y.key === x.key)!.title).join(", ")}. Ein Klick auf „Alles einrichten“ erledigt den Rest.` : "Alles ist eingerichtet. Wir sehen uns in der Stadt.";
  document.querySelector(".ready")!.classList.toggle("is-done", !open.length);
  $("setup-dot").hidden = !required.some((step) => item(step.key, s).state === "missing");
  $<HTMLButtonElement>("setup-all").disabled = setupRunning || !STEPS.some((step) => installers[step.key] && item(step.key, s).state === "missing");
  $<HTMLButtonElement>("play").disabled = !s.fivem.installed || busy.size > 0;
}
function render() {
  if (!status) return;
  renderParts();
  renderDock();
}
async function refresh(force = true) {
  const next = await invoke<Status>("status");
  const changed = JSON.stringify(next) !== JSON.stringify(status);
  status = next;
  if (force || changed) render();
}
async function setupAll() {
  if (!status || setupRunning) return;
  setupRunning = true;
  renderDock();
  for (const key of ["fivem", "teamspeak", "yaca"] as Key[]) {
    if (!status || item(key, status).state !== "missing") continue;
    selected = key;
    renderParts();
    await installers[key]!();
    if (key === "fivem") await sleep(1500);
  }
  setupRunning = false;
  await refresh();
  const missing = STEPS.filter((step) => !step.optional && status && item(step.key, status).state === "missing");
  if (missing.length) toast("Noch nicht alles fertig", `Offen: ${missing.map((step) => step.title).join(", ")}`, true);
  else toast("Alles eingerichtet", "Du kannst jetzt loslegen.");
}
async function refreshServer() {
  const server = await invoke<Server>("server_status");
  const pill = $("server-pill");
  pill.className = server.online ? "server-pill is-online" : "server-pill is-offline";
  $("server-pill-text").textContent = server.online ? `${server.players} / ${server.maxPlayers} online` : "Server offline";
  $("server-state").textContent = server.online ? "Online" : "Nicht erreichbar";
  $("server-hint").textContent = server.online ? "Einreise offen" : "Versuch es gleich noch mal";
  $("players-max").textContent = `/ ${server.maxPlayers}`;
  $("players-bar").style.width = server.maxPlayers ? `${Math.min(100, (server.players / server.maxPlayers) * 100)}%` : "0%";
  tween($("players"), players, server.players);
  players = server.players;
}
async function play() {
  if (!status) return;
  const s = status;
  if (!s.teamspeak.installed || !s.yaca.installed) {
    const go = await ask("Ohne Sprachchat starten?", "TeamSpeak oder YaCA fehlen noch. Du kannst spielen, hörst aber niemanden. Im Tab Installation richtet der Launcher beides ein.", "Trotzdem starten");
    if (!go) return;
  }
  $<HTMLButtonElement>("play").disabled = true;
  $("play-label").textContent = "Startet";
  try {
    await invoke("play", { withTeamspeak: s.teamspeak.installed });
    toast("Viel Spaß in der Stadt", s.teamspeak.installed ? "TeamSpeak und FiveM werden gestartet." : "FiveM wird gestartet.");
  } catch (error) {
    toast("Start fehlgeschlagen", errorText(error), true);
  }
  setTimeout(() => {
    $("play-label").textContent = "Los geht's";
    renderDock();
  }, 5000);
}
function renderChecks() {
  const host = $("checks");
  host.replaceChildren();
  let group = "";
  let index = 0;
  checks.forEach((c) => {
    if (c.group !== group) {
      group = c.group;
      host.append(el("span", "label check-group", group));
    }
    const row = el("div", `check ${c.level}`);
    row.style.animationDelay = `${index++ * 35}ms`;
    const circle = el("div", "check-icon");
    circle.append(icon(c.level === "ok" ? "fa-check" : c.level === "warn" ? "fa-exclamation" : "fa-xmark"));
    const text = el("div", "check-text");
    text.append(el("span", "check-title", c.title), el("span", "check-detail", c.detail));
    row.append(circle, text);
    if (c.fix) {
      const node = button(c.fix, "fa-screwdriver-wrench", "btn btn-accent");
      node.onclick = () => void fix(c, node);
      row.append(node);
    } else {
      row.append(el("span"));
    }
    host.append(row);
  });
  $("help-dot").hidden = !checks.some((c) => c.level === "error");
}
async function diagnose() {
  try {
    checks = await invoke<Check[]>("diagnose");
    renderChecks();
  } catch (error) {
    toast("Prüfung fehlgeschlagen", errorText(error), true);
  }
}
async function fix(c: Check, node: HTMLButtonElement) {
  node.disabled = true;
  try {
    const message = await invoke<string>("fix", { id: c.id });
    toast("Erledigt", message);
  } catch (error) {
    toast("Hat nicht geklappt", errorText(error), true);
  }
  await refresh();
  await diagnose();
}
function buildTools() {
  const host = $("tools");
  TOOLS.forEach((tool) => {
    const node = el("button", "tool");
    const text = el("span", "", tool.title);
    text.append(el("small", "", tool.text));
    node.append(icon(tool.icon), text);
    node.onclick = () => void runTool(tool);
    host.append(node);
  });
}
async function runTool(tool: Tool) {
  if (tool.id === "clear_cache" && !(await ask("FiveM-Cache leeren", "Hilft bei Ladefehlern wie „download corrupted“. Beim nächsten Join lädt FiveM die Server-Dateien neu.", "Cache leeren"))) return;
  if (tool.id === "fix_ros" && !(await ask("Rockstar-Login reparieren", "Löscht die gespeicherte Rockstar-Lizenz auf deinem PC. Beim nächsten Start meldet dich der Rockstar Launcher neu an. Dein Spielstand bleibt.", "Reparieren"))) return;
  try {
    const message = await invoke<string>("tool", { id: tool.id });
    if (message) toast("Erledigt", message);
  } catch (error) {
    toast("Nicht möglich", errorText(error), true);
  }
}
async function copyReport() {
  try {
    const report = await invoke<string>("support_report");
    await navigator.clipboard.writeText(report);
    toast("Bericht kopiert", "Füge ihn mit Strg+V in dein Support-Ticket ein.");
  } catch (error) {
    toast("Kopieren fehlgeschlagen", errorText(error), true);
  }
}
function showUpdate(update: Update) {
  $("update").hidden = false;
  $("update-title").textContent = `Version ${update.version} ist da`;
  const node = $<HTMLButtonElement>("update-btn");
  node.onclick = async () => {
    node.disabled = true;
    let total = 0;
    let done = 0;
    try {
      await update.downloadAndInstall((event) => {
        if (event.event === "Started") total = event.data.contentLength ?? 0;
        if (event.event === "Progress") {
          done += event.data.chunkLength;
          $("update-sub").textContent = total ? `${Math.round((done / total) * 100)} % geladen` : `${mb(done)} geladen`;
        }
        if (event.event === "Finished") $("update-sub").textContent = "Wird installiert";
      });
      await relaunch();
    } catch (error) {
      node.disabled = false;
      toast("Update fehlgeschlagen", errorText(error), true);
    }
  };
}
async function splash() {
  const bar = $("splash-bar");
  const text = $("splash-text");
  const stage = (percent: number, label: string) => {
    bar.style.width = `${percent}%`;
    text.textContent = label;
  };
  const started = performance.now();
  stage(15, "Suche GTA V");
  await sleep(250);
  stage(35, "Prüfe FiveM und TeamSpeak");
  await refresh();
  stage(65, "Frage den Server ab");
  await Promise.race([refreshServer().catch(() => undefined), sleep(2500)]);
  stage(85, "Suche nach Updates");
  await Promise.race([check().then((update) => update && showUpdate(update)).catch(() => undefined), sleep(2500)]);
  stage(100, "Fertig");
  await sleep(Math.max(250, 1400 - (performance.now() - started)));
  $("splash").classList.add("is-done");
  setTimeout(() => $("splash").remove(), 600);
}
async function init() {
  buildParts();
  buildTools();
  $("version").textContent = `v${await getVersion()}`;
  const appWindow = getCurrentWindow();
  $("minimize").onclick = () => void appWindow.minimize();
  $("close").onclick = () => void appWindow.close();
  $("refresh").onclick = () => void refresh().then(() => toast("Neu geprüft"));
  $("setup-all").onclick = () => void setupAll();
  $("play").onclick = () => void play();
  $("diagnose").onclick = () => void diagnose().then(() => toast("Neu geprüft"));
  $("report").onclick = () => void copyReport();
  document.querySelectorAll<HTMLElement>(".tab").forEach((tab) => (tab.onclick = () => switchTab(tab.dataset.tab!)));
  document.querySelectorAll<HTMLElement>("[data-goto]").forEach((node) => (node.onclick = () => switchTab(node.dataset.goto!)));
  document.querySelectorAll<HTMLElement>("[data-link]").forEach((node) => (node.onclick = () => void openUrl(LINKS[node.dataset.link as keyof typeof LINKS])));
  window.addEventListener("keydown", (event) => {
    const tab = ["play", "setup", "help"][Number(event.key) - 1];
    if (event.ctrlKey && tab) switchTab(tab);
    if (event.key === "Escape" && !$("modal").hidden) $("modal-cancel").click();
  });
  await document.fonts.ready;
  moveTabLine();
  await listen<Progress>("progress", ({ payload }) => {
    const key = payload.id as Key;
    if (!busy.has(key)) return;
    busy.set(key, payload);
    renderParts();
  });
  await splash();
  invoke<string>("yaca_latest").then((version) => { yacaLatest = version; render(); }).catch(() => undefined);
  void invoke<Check[]>("diagnose").then((result) => { checks = result; renderChecks(); }).catch(() => undefined);
  const first = STEPS.find((step) => status && item(step.key, status).state === "missing");
  if (first) selected = first.key;
  render();
  setInterval(() => void refresh(false), 5000);
  setInterval(() => void refreshServer().catch(() => undefined), 30000);
  window.addEventListener("focus", () => void refresh(false));
}
void init();
