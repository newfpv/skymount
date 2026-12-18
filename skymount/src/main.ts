import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { getVersion } from "@tauri-apps/api/app";
import { openUrl } from "@tauri-apps/plugin-opener";
import { open as openDialog, save as saveDialog } from "@tauri-apps/plugin-dialog";
import {
  BACKENDS,
  CATEGORIES,
  PRESETS,
  backendFor,
  glyphSvg,
  rtypeOf,
  type Backend,
  type Category,
  type Field,
  type Perf,
} from "./backends";

// ---------- типы ----------

type Status = { state: "unmounted" | "mounting" | "mounted" | "unmounting" | "error"; message?: string };

type Drive = {
  id: string;
  name: string;
  backend: string;
  ui: string;
  remote_path: string;
  letter: string;
  auto_mount: boolean;
  read_only: boolean;
  network_mode: boolean;
  proxy: string;
  account: string;
  perf: Perf;
};

type DriveView = Drive & { status: Status };

type Stats = {
  bytes: number;
  transferring: { name: string; size: number; bytes: number; speed: number; percentage: number }[];
  uploadsInProgress: number;
  uploadsQueued: number;
  cacheBytes: number;
  erroredFiles: number;
  upload: { total: number; done: number; failed: number; totalBytes: number; doneBytes: number; cancelling: boolean } | null;
};

type Usage = { total?: number; used?: number; free?: number };

type SystemInfo = { winfsp: boolean; rclone_found: boolean; rclone_version: string; rclone_path: string; data_dir: string; cache_dir: string; default_cache_dir: string };
type Settings = { autostart: boolean; start_minimized: boolean; close_to_tray: boolean; cache_dir: string };

// ---------- утилиты ----------

type Child = Node | string | null | undefined | false;
function h<K extends keyof HTMLElementTagNameMap>(tag: K, attrs: Record<string, any> = {}, ...children: Child[]) {
  const el = document.createElement(tag);
  for (const [k, v] of Object.entries(attrs)) {
    if (v === undefined || v === null || v === false) continue;
    if (k.startsWith("on") && typeof v === "function") el.addEventListener(k.slice(2), v);
    else if (k === "class") el.className = v;
    else if (k === "html") el.innerHTML = v;
    else if (k === "style") el.setAttribute("style", v);
    else if (k in el && typeof v !== "string") (el as any)[k] = v;
    else el.setAttribute(k, v === true ? "" : String(v));
  }
  for (const c of children) if (c !== null && c !== undefined && c !== false) el.append(c);
  return el;
}

const I = {
  plus: `<svg viewBox="0 0 20 20"><circle cx="10" cy="10" r="8.5" fill="currentColor" stroke="none"/><path d="M10 6v8M6 10h8" stroke="var(--titlebar)" stroke-width="2"/></svg>`,
  gear: `<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M19.4 13a7.6 7.6 0 0 0 0-2l2.1-1.6-2-3.5-2.5 1a7.3 7.3 0 0 0-1.7-1L15 3.3h-4l-.4 2.6a7.3 7.3 0 0 0-1.7 1l-2.5-1-2 3.5L6.6 11a7.6 7.6 0 0 0 0 2l-2.2 1.6 2 3.5 2.5-1a7.3 7.3 0 0 0 1.7 1l.4 2.6h4l.4-2.6a7.3 7.3 0 0 0 1.7-1l2.5 1 2-3.5zM13 15.5a3.5 3.5 0 1 1 0-7 3.5 3.5 0 0 1 0 7z" transform="translate(-1 0)"/></svg>`,
  min: `<svg viewBox="0 0 12 12"><path d="M2 6h8"/></svg>`,
  close: `<svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7"/></svg>`,
  play: `<svg viewBox="0 0 24 24"><path d="M9 6.5v11l9-5.5z" fill="currentColor" stroke="none"/></svg>`,
  stop: `<svg viewBox="0 0 24 24"><rect x="7" y="7" width="10" height="10" rx="1" fill="currentColor" stroke="none"/></svg>`,
  folder: `<svg viewBox="0 0 24 24"><path d="M3 7.5V18h18V9H11.5L9.5 7z" fill="currentColor" stroke="none" opacity=".35"/><path d="M3 18l2.5-6.5H23L20.5 18z" fill="currentColor" stroke="none"/></svg>`,
  trash: `<svg viewBox="0 0 24 24"><path fill="currentColor" stroke="none" d="M8 4.5h8V6h4v2H4V6h4zM6 9.5h12l-1 10.5H7z"/></svg>`,
  arrow: `<svg viewBox="0 0 24 24"><path d="M5 12h12M12 6.5l5.5 5.5-5.5 5.5" stroke-width="2.6"/></svg>`,
  clear: `<svg viewBox="0 0 12 12"><path d="M2.5 2.5l7 7M9.5 2.5l-7 7" stroke-width="1.6"/></svg>`,
  browse: `<svg viewBox="0 0 24 24"><path d="M3 18l2.5-6.5H23L20.5 18z M3 7.5V18 M3 7.5h6.5l2 1.5H21v2.5" fill="currentColor" stroke="none"/></svg>`,
  auto: `<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="6.5"/><path d="M6.5 5.5v5l4-2.5z" fill="currentColor" stroke="none"/></svg>`,
  lock: `<svg viewBox="0 0 16 16"><rect x="3.5" y="7" width="9" height="7" rx="1" fill="currentColor" stroke="none"/><path d="M5.5 7V5a2.5 2.5 0 0 1 5 0v2"/></svg>`,
  net: `<svg viewBox="0 0 16 16"><path d="M2 6.5a9 9 0 0 1 12 0M4 9a6 6 0 0 1 8 0M6 11.5a3 3 0 0 1 4 0"/><circle cx="8" cy="13.5" r=".8" fill="currentColor"/></svg>`,
  proxy: `<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="6.5"/><path d="M1.5 8h13M8 1.5c-3 3-3 10 0 13M8 1.5c3 3 3 10 0 13"/></svg>`,
  threads: `<svg viewBox="0 0 16 16"><path d="M2 4.5h12M2 8h12M2 11.5h12" stroke-width="1.6"/><path d="M11 2.5l3 2-3 2M11 9.5l3 2-3 2" /></svg>`,
};
const ico = (k: keyof typeof I, cls = "ico") => h("span", { class: cls, html: I[k] });

function fmtBytes(n: number): string {
  const neg = n < 0;
  n = Math.abs(n);
  const u = ["Б", "КБ", "МБ", "ГБ", "ТБ", "ПБ"];
  let i = 0;
  while (n >= 1000 && i < u.length - 1) {
    n /= 1024;
    i++;
  }
  const s = n.toLocaleString("ru-RU", { maximumFractionDigits: n >= 100 || i === 0 ? 0 : 2 });
  return `${neg ? "-" : ""}${s} ${u[i]}`;
}
const fmtSpeed = (n: number) => (n < 1024 ? "0 КБ/с" : fmtBytes(n) + "/с");
const errText = (e: unknown) => (typeof e === "string" ? e : (e as any)?.message ?? String(e));
const uiBackend = (d: Drive) => (d.ui ? BACKENDS.find((b) => b.id === d.ui) : null) ?? backendFor(d.backend);

// ---------- состояние ----------

const state = {
  drives: [] as DriveView[],
  stats: {} as Record<string, Stats>,
  usage: {} as Record<string, Usage>,
  speed: {} as Record<string, number>,
  prev: {} as Record<string, { bytes: number; t: number }>,
  pend: {} as Record<string, number>,
  info: null as SystemInfo | null,
  busy: new Set<string>(),
  panelOpen: false,
};

const app = document.getElementById("app")!;
const win = getCurrentWindow();

function toast(msg: string, kind: "info" | "error" = "info") {
  const host = document.getElementById("toasts")!;
  const el = h("div", { class: `toast ${kind}` }, msg);
  host.append(el);
  const t = kind === "error" ? 7000 : 3500;
  setTimeout(() => el.classList.add("hide"), t);
  setTimeout(() => el.remove(), t + 400);
}

// ---------- диалоги ----------

function dialog(title: string, body: Node, buttons: Node[], cls = ""): () => void {
  const layer = document.getElementById("modal")!;
  const close = () => {
    layer.innerHTML = "";
    layer.classList.remove("open");
  };
  layer.innerHTML = "";
  layer.append(
    h("div", { class: "scrim", onclick: close }),
    h("div", { class: "dlg " + cls }, h("h2", {}, title), h("div", { class: "dlg-body" }, body), h("div", { class: "dlg-btns" }, ...buttons)),
  );
  layer.classList.add("open");
  return close;
}

function confirmBox(title: string, text: string, okLabel: string): Promise<boolean> {
  return new Promise((resolve) => {
    let close: () => void;
    const done = (v: boolean) => (close(), resolve(v));
    close = dialog(title, h("p", {}, text), [
      h("button", { class: "fbtn primary", onclick: () => done(true) }, okLabel),
      h("button", { class: "fbtn", onclick: () => done(false) }, "Отмена"),
    ]);
  });
}

async function showLog(d: DriveView) {
  const pre = h("pre", { class: "log" }, "Загрузка…");
  const load = async () => {
    pre.textContent = (await invoke<string>("drive_log", { id: d.id })) || "Журнал пуст — диск ещё не подключали.";
    pre.scrollTop = pre.scrollHeight;
  };
  const close = dialog(`Журнал: ${d.name}`, pre, [
    h("button", { class: "fbtn", onclick: load }, "Обновить"),
    h("button", { class: "fbtn primary", onclick: () => close() }, "Закрыть"),
  ], "wide");
  load();
}

let authLinkSink: ((url: string) => void) | null = null;
function authWait(onCancel: () => void) {
  const link = h("div", { class: "auth-link" });
  authLinkSink = (url) => {
    link.innerHTML = "";
    link.append("Браузер не открылся? ", h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), openUrl(url)) }, "Открыть ссылку для входа"));
  };
  const layer = document.getElementById("auth")!;
  const close = () => {
    authLinkSink = null;
    layer.innerHTML = "";
    layer.classList.remove("open");
  };
  layer.append(
    h("div", { class: "scrim" }),
    h(
      "div",
      { class: "dlg" },
      h("h2", {}, "Вход в аккаунт"),
      h(
        "div",
        { class: "dlg-body auth-wait" },
        h("div", { class: "spinner" }),
        h("p", {}, "Войдите в аккаунт в открывшемся окне браузера и разрешите доступ."),
        h("p", { class: "dim" }, "Окно закроется само, когда вход завершится."),
        link,
      ),
      h("div", { class: "dlg-btns" }, h("button", { class: "fbtn", onclick: () => (onCancel(), close()) }, "Отмена")),
    ),
  );
  layer.classList.add("open");
  return { close };
}

// ---------- данные ----------

async function refresh() {
  try {
    state.drives = await invoke<DriveView[]>("list_drives");
  } catch (e) {
    toast(errText(e), "error");
  }
  renderList();
}

async function pollStats() {
  if (!state.drives.some((d) => d.status.state === "mounted")) {
    state.stats = {};
    return;
  }
  try {
    const s = await invoke<Record<string, Stats>>("drive_stats");
    const now = performance.now();
    for (const [id, st] of Object.entries(s)) {
      const p = state.prev[id];
      if (p && st.bytes >= p.bytes) {
        const inst = ((st.bytes - p.bytes) * 1000) / Math.max(1, now - p.t);
        state.speed[id] = (state.speed[id] ?? inst) * 0.5 + inst * 0.5;
      }
      state.prev[id] = { bytes: st.bytes, t: now };
      const pend = st.uploadsInProgress + st.uploadsQueued;
      if ((state.pend[id] ?? 0) > 0 && pend === 0) {
        const d = state.drives.find((x) => x.id === id);
        toast(`Все файлы отправлены в облако${d ? ` (${d.letter} ${d.name})` : ""}`);
      }
      state.pend[id] = pend;
    }
    state.stats = s;
  } catch {}
}

let usageBusy = false;
async function pollUsage() {
  if (usageBusy || !state.drives.some((d) => d.status.state === "mounted")) return;
  usageBusy = true;
  try {
    state.usage = { ...state.usage, ...(await invoke<Record<string, Usage>>("drive_usage")) };
    renderList();
  } catch {}
  usageBusy = false;
}

// ---------- действия ----------

async function mount(d: Drive) {
  state.busy.add(d.id);
  renderList();
  try {
    await invoke("mount_drive", { id: d.id });
  } catch (e) {
    toast(errText(e), "error");
  }
  state.busy.delete(d.id);
  await refresh();
  setTimeout(pollUsage, 2500);
}

/** Возвращает false, если пользователь передумал отключать. */
async function unmount(d: Drive): Promise<boolean> {
  state.busy.add(d.id);
  renderList();
  let done = true;
  try {
    await invoke("unmount_drive", { id: d.id, force: false });
  } catch (e) {
    const msg = errText(e);
    if (msg.startsWith("PENDING:")) {
      const ok = await confirmBox(
        "Есть незагруженные файлы",
        `${msg.split(":")[1]} файл(ов) ещё не загружены в облако. Если отключить диск сейчас, загрузка продолжится при следующем подключении.`,
        "Всё равно отключить",
      );
      if (ok) await invoke("unmount_drive", { id: d.id, force: true }).catch((e2) => toast(errText(e2), "error"));
      else done = false;
    } else toast(msg, "error");
  }
  state.busy.delete(d.id);
  delete state.prev[d.id];
  delete state.speed[d.id];
  delete state.usage[d.id];
  await refresh();
  return done;
}

async function removeDrive(d: DriveView) {
  if (!(await confirmBox("Удалить диск?", `«${d.name}» будет удалён вместе с сохранённым входом. Файлы в облаке не затрагиваются.`, "Удалить"))) return;
  try {
    await invoke("delete_drive", { id: d.id });
  } catch (e) {
    toast(errText(e), "error");
  }
  await refresh();
}

// ---------- главное окно ----------

function titlebar() {
  return h(
    "header",
    { class: "titlebar", "data-tauri-drag-region": true },
    h("div", { class: "brand", "data-tauri-drag-region": true },
      h("span", { class: "logo", html: `<svg viewBox="0 0 24 24"><rect width="24" height="24" rx="3" fill="#2b6cb0"/><path d="M7.5 16.5h9a3.2 3.2 0 0 0 .5-6.4 4.8 4.8 0 0 0-9.2-.9 3.6 3.6 0 0 0-.3 7.3z" fill="#fff"/></svg>` }),
      h("div", { class: "brand-text", "data-tauri-drag-region": true }, h("b", {}, "SkyMount"), h("small", { id: "ver" }, "")),
    ),
    h("div", { class: "tb-actions" },
      h("button", { class: "tb-btn", onclick: () => openDrivePanel(null) }, ico("plus"), "Добавить"),
      h("button", { class: "tb-btn", onclick: openSettingsPanel }, ico("gear"), "Настройки"),
      h("button", { class: "win-btn", title: "Свернуть", onclick: () => win.minimize() }, ico("min")),
      h("button", { class: "win-btn close", title: "Закрыть", onclick: () => win.close() }, ico("close")),
    ),
  );
}

function rbtn(icon: keyof typeof I, title: string, onclick: () => void, disabled = false) {
  return h("button", { class: "rbtn", title, disabled, onclick: (e: Event) => (e.stopPropagation(), onclick()) }, ico(icon));
}

function driveRow(d: DriveView) {
  const b = uiBackend(d);
  const st = state.stats[d.id];
  const u = state.usage[d.id];
  const s = d.status.state;
  const on = s === "mounted";
  const busy = s === "mounting" || s === "unmounting" || state.busy.has(d.id);

  let pct = 0;
  let over = false;
  let info: Child = "Размер диска неизвестен";
  if (s === "mounting") info = "Подключение…";
  else if (s === "unmounting") info = "Отключение…";
  else if (s === "error") info = h("span", { class: "err-text", title: d.status.message }, (d.status.message || "Ошибка").split("\n")[0]);
  else if (on && u && u.total) {
    const used = u.used ?? u.total - (u.free ?? 0);
    const free = u.total - used;
    pct = Math.min(100, (used / u.total) * 100);
    over = free < 0;
    info = over
      ? `${fmtBytes(free)} свободно из ${fmtBytes(u.total)}  (${fmtBytes(used)} используется)`
      : `${fmtBytes(free)} свободно из ${fmtBytes(u.total)}`;
  } else if (on && u && u.used != null) {
    info = `${fmtBytes(u.used)} используется`;
  } else if (on) info = "Подключён";

  const live: Child[] = [];
  if (on && st) {
    const pending = st.uploadsInProgress + st.uploadsQueued;
    if ((state.speed[d.id] ?? 0) > 1024 || st.transferring.length) live.push(h("span", { class: "spd" }, fmtSpeed(state.speed[d.id] ?? 0)));
    if (st.transferring.length) live.push(h("span", {}, `передач: ${st.transferring.length}`));
    if (pending) live.push(h("span", { class: "warn" }, `в очереди: ${pending}`));
    if (st.erroredFiles) live.push(h("span", { class: "err-text" }, `ошибок: ${st.erroredFiles}`));
    const up = st.upload;
    if (up) {
      const partial = st.transferring.reduce((a, t) => a + (t.bytes || 0), 0);
      const doneB = Math.min(up.totalBytes, up.doneBytes + partial);
      live.push(h("span", { class: "warn" }, `отправка: ${up.done} из ${up.total} · ${fmtBytes(doneB)} из ${fmtBytes(up.totalBytes)}`));
      if (up.failed) live.push(h("span", { class: "err-text" }, `не отправлено: ${up.failed}`));
      live.push(
        up.cancelling
          ? h("span", {}, "отмена…")
          : h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), invoke("cancel_upload", { id: d.id })) }, "отменить"),
      );
    }
  }

  const flags = h(
    "span",
    { class: "flags" },
    h("i", { class: d.perf.read_streams > 0 ? "on" : "", title: `Потоки: ${d.perf.transfers} файлов × ${d.perf.read_streams || 1} на файл`, html: I.threads }),
    h("i", { class: d.read_only ? "on" : "", title: d.read_only ? "Только чтение" : "Чтение и запись", html: I.lock }),
    h("i", { class: d.proxy ? "on" : "", title: d.proxy ? `Прокси: ${d.proxy}` : "Без прокси", html: I.proxy }),
    h("i", { class: d.network_mode ? "on" : "", title: d.network_mode ? "Сетевой диск" : "Локальный диск", html: I.net }),
    h("i", { class: d.auto_mount ? "on" : "", title: d.auto_mount ? "Подключать при запуске" : "Не подключать при запуске", html: I.auto }),
  );

  return h(
    "article",
    { class: `row ${on ? "is-on" : "is-off"} ${s === "error" ? "is-err" : ""}`, ondblclick: () => openDrivePanel(d) },
    h("div", { class: "row-ico", html: glyphSvg(b, 44) }),
    h(
      "div",
      { class: "row-mid" },
      h("div", { class: "row-top" }, h("span", { class: "letter" }, d.letter), h("span", { class: "name" }, d.name), h("span", { class: "acct" }, d.account)),
      h("div", { class: "bar" + (over ? " over" : "") }, h("i", { style: `width:${over ? 100 : pct}%` })),
      h("div", { class: "row-bot" }, h("span", { class: "info" }, info, ...live.map((x) => h("span", { class: "sep" }, x))), flags),
    ),
    h(
      "div",
      { class: "row-btns" },
      on || s === "unmounting"
        ? rbtn("stop", "Отключить", () => unmount(d), busy)
        : rbtn("play", "Подключить", () => mount(d), busy),
      rbtn("gear", "Настройки диска", () => openDrivePanel(d)),
      rbtn("folder", "Открыть в проводнике", () => invoke("open_path", { path: d.letter + "\\" }), !on),
      rbtn("trash", "Удалить", () => removeDrive(d), on || busy),
    ),
  );
}

function renderList() {
  const list = document.getElementById("list");
  if (!list) return;
  const banners: HTMLElement[] = [];
  const info = state.info;
  if (info && !info.winfsp) {
    const btn = h("button", { class: "fbtn primary" }, "Установить WinFsp");
    btn.onclick = async () => {
      btn.disabled = true;
      btn.textContent = "Устанавливаю…";
      try {
        await invoke("install_winfsp");
        state.info = await invoke<SystemInfo>("system_info");
        toast("WinFsp установлен");
      } catch (e) {
        toast(errText(e), "error");
      }
      renderList();
    };
    banners.push(h("div", { class: "banner" }, h("div", {}, h("b", {}, "Не установлен драйвер WinFsp. "), "Без него диски не появятся в проводнике."), btn));
  }
  list.innerHTML = "";
  list.append(
    ...banners,
    ...(state.drives.length
      ? state.drives.map(driveRow)
      : [
          h(
            "div",
            { class: "empty" },
            h("p", {}, "Нет подключённых хранилищ"),
            h("div", { class: "empty-btns" },
              h("button", { class: "fbtn primary", onclick: () => openDrivePanel(null) }, "Добавить диск"),
              h("button", { class: "fbtn", onclick: doImport }, "Восстановить из копии…"),
            ),
          ),
        ]),
  );
}

// Перетаскивание файлов в окно — быстрая отправка в облако без кэша.
async function uploadDropped(paths: string[]) {
  const mounted = state.drives.filter((d) => d.status.state === "mounted" && !d.read_only);
  if (!mounted.length) return toast("Сначала подключите диск", "error");
  const dest = await openDialog({ directory: true, title: "Куда отправить в облако", defaultPath: mounted[0].letter + "\\" });
  if (typeof dest !== "string") return;
  try {
    const n = await invoke<number>("upload_files", { sources: paths, dest });
    toast(`В очереди на отправку: ${n} файл(ов)`);
  } catch (e) {
    toast(errText(e), "error");
  }
}

function renderShell() {
  app.innerHTML = "";
  app.append(titlebar(), h("main", { id: "list", class: "list" }), h("div", { id: "panel", class: "panel" }));
  renderList();
}

// ---------- выезжающая панель ----------

function closePanel() {
  const p = document.getElementById("panel")!;
  p.classList.remove("open");
  state.panelOpen = false;
  setTimeout(() => {
    if (!state.panelOpen) p.innerHTML = "";
  }, 200);
}

function showPanel(title: string, body: Node[], buttons: Node[]) {
  const p = document.getElementById("panel")!;
  p.innerHTML = "";
  p.append(
    h("div", { class: "panel-head" }, h("button", { class: "rbtn back", title: "Закрыть", onclick: closePanel }, ico("arrow")), h("h1", {}, title)),
    h("div", { class: "panel-body" }, ...body),
    h("div", { class: "panel-foot" }, ...buttons),
  );
  state.panelOpen = true;
  requestAnimationFrame(() => p.classList.add("open"));
}

const frow = (label: string, ...content: Child[]) =>
  h("div", { class: "frow" }, h("label", { class: "flabel" }, label), h("div", { class: "fcontent" }, ...content));

function clearable(input: HTMLInputElement) {
  return h("span", { class: "inp" }, input, h("button", { type: "button", class: "clr", tabindex: -1, onclick: () => ((input.value = ""), input.dispatchEvent(new Event("input")), input.focus()) }, ico("clear")));
}

function check(label: Child, checked: boolean, extraCls = "") {
  const input = h("input", { type: "checkbox", checked });
  return { input, el: h("label", { class: "chk " + extraCls }, input, h("span", {}, label)) };
}

function defaultDrive(b: Backend, letters: string[]): Drive {
  return {
    id: "",
    name: b.name,
    backend: rtypeOf(b),
    ui: b.id,
    remote_path: "",
    letter: letters.includes("Y:") ? "Y:" : letters[letters.length - 1],
    auto_mount: true,
    read_only: false,
    network_mode: false,
    proxy: "",
    account: "",
    perf: { transfers: 16, read_streams: 16, read_chunk_mb: 32, upload_chunk_mb: 32, cache_mode: "full", cache_max_gb: 20, disable_http2: true, bwlimit: "", limit_down_mb: 0, limit_up_mb: 0 },
  };
}

let lastCategory: Category = "personal";

async function openDrivePanel(existing: DriveView | null, pick?: Backend) {
  const editing = !!existing;
  let params: Record<string, string> = {};
  if (existing) params = await invoke<Record<string, string>>("remote_params", { id: existing.id }).catch(() => ({}));
  const b: Backend = existing ? uiBackend(existing) : pick ?? BACKENDS.find((x) => x.category === lastCategory)!;
  lastCategory = b.category;
  // Новый диск: подставляем ключ приложения, который уже вводили для этого облака.
  if (!existing && b.fields.some((f) => f.key === "client_id")) {
    params = await invoke<Record<string, string>>("app_key", { backend: rtypeOf(b) }).catch(() => ({}));
  }
  const letters = await invoke<string[]>("free_letters", { exceptId: existing?.id ?? null });
  if (!letters.length) return toast("Нет свободных букв дисков", "error");
  const d: Drive = existing ? (JSON.parse(JSON.stringify({ ...existing, status: undefined })) as Drive) : defaultDrive(b, letters);

  const body: Node[] = [];

  // --- Хранилище (только при добавлении) ---
  if (!editing) {
    const tabs = h(
      "div",
      { class: "tabs" },
      ...CATEGORIES.map(([cat, label]) =>
        h("button", { type: "button", class: "tab" + (cat === b.category ? " on" : ""), onclick: () => openDrivePanel(null, BACKENDS.find((x) => x.category === cat)) }, label),
      ),
    );
    const grid = h(
      "div",
      { class: "sgrid" },
      ...BACKENDS.filter((x) => x.category === b.category).map((x) =>
        h("button", { type: "button", class: "sitem" + (x.id === b.id ? " on" : ""), onclick: () => openDrivePanel(null, x) }, h("span", { class: "sico", html: glyphSvg(x, 20) }), x.name),
      ),
    );
    body.push(frow("Хранилище", h("div", { class: "storage" }, tabs, grid)));
  }

  // --- Диск ---
  const letterSel = h("select", { class: "letter-sel" }, ...letters.map((l) => h("option", { value: l, selected: l === d.letter }, l)));
  const nameIn = h("input", { type: "text", value: d.name, spellcheck: false });
  body.push(frow("Диск", h("div", { class: "line" }, letterSel, clearable(nameIn))));

  const auto = check(h("span", {}, ico("auto", "mini"), "Подключать при запуске программы"), d.auto_mount);
  const ro = check(h("span", {}, ico("lock", "mini"), "Только чтение"), d.read_only);
  const local = check("Локальный диск", !d.network_mode);
  const proxyChk = check(h("span", {}, ico("proxy", "mini"), "Прокси"), !!d.proxy);
  const proxyIn = h("input", { type: "text", value: d.proxy, placeholder: "http://адрес:порт", spellcheck: false });
  const proxyWrap = h("div", { class: "proxy-in", hidden: !d.proxy }, clearable(proxyIn));
  proxyChk.input.addEventListener("change", () => (proxyWrap.hidden = !proxyChk.input.checked));
  body.push(frow("", h("div", { class: "opts" }, auto.el, proxyChk.el, ro.el, local.el), proxyWrap));

  // --- поля хранилища ---
  const inputs = new Map<string, HTMLInputElement | HTMLSelectElement>();
  const pathIn = h("input", { type: "text", value: d.remote_path, placeholder: b.pathPlaceholder ?? "", spellcheck: false });

  const fieldEl = (f: Field): Node => {
    const cur = params[f.key] ?? f.def ?? "";
    if (f.type === "checkbox") {
      const c = check(f.label, cur === "true");
      inputs.set(f.key, c.input);
      return c.el;
    }
    if (f.type === "select") {
      const sel = h("select", {}, ...(f.options ?? []).map(([v, l]) => h("option", { value: v, selected: v === cur }, l)));
      inputs.set(f.key, sel);
      return sel;
    }
    const isPass = f.type === "password";
    const input = h("input", {
      type: isPass ? "password" : "text",
      inputmode: f.type === "number" ? "numeric" : undefined,
      value: isPass && editing ? "" : cur,
      placeholder: isPass && editing && params[f.key] ? "сохранён" : f.label,
      spellcheck: false,
      autocomplete: "off",
      class: f.required ? "req" : "",
    });
    inputs.set(f.key, input);
    const wrapped: Node[] = [];
    if (f.prefix) wrapped.push(h("span", { class: "prefix" }, f.prefix));
    wrapped.push(clearable(input));
    if (f.file) {
      wrapped.push(
        h("button", {
          type: "button",
          class: "browse",
          title: "Выбрать файл",
          onclick: async () => {
            const p = await openDialog({ multiple: false, directory: false, title: "Приватный ключ" });
            if (p && !Array.isArray(p)) input.value = p;
          },
        }, ico("browse")),
      );
    }
    return h("span", { class: "cell", style: f.width ? `flex:0 0 ${f.width * 100}%` : "" }, ...wrapped);
  };

  const rowsOf = (list: Field[]) => {
    const order: string[] = [];
    const map = new Map<string, Field[]>();
    for (const f of list) {
      if (!map.has(f.row)) (map.set(f.row, []), order.push(f.row));
      map.get(f.row)!.push(f);
    }
    return order.map((r) => ({ row: r, fields: map.get(r)! }));
  };

  // Google Drive: Мой диск / Доступные мне / Папка
  let gmode: HTMLInputElement[] = [];
  if (b.id === "drive") {
    const mode = params.shared_with_me === "true" ? "shared" : d.remote_path ? "folder" : "my";
    const radio = (v: string, label: string) => {
      const r = h("input", { type: "radio", name: "gmode", value: v, checked: v === mode });
      gmode.push(r);
      return h("label", { class: "chk" }, r, h("span", {}, label));
    };
    const folderWrap = h("div", { class: "line", hidden: mode !== "folder" }, clearable(pathIn));
    body.push(frow("Google Drive", h("div", { class: "radios" }, radio("my", "Мой диск"), radio("shared", "Доступные мне"), radio("folder", "Папка")), folderWrap));
    gmode.forEach((r) => r.addEventListener("change", () => (folderWrap.hidden = r.value !== "folder" || !r.checked)));
    if (b.oauth && !editing) body.push(frow("", h("p", { class: "note" }, "После нажатия «Подключить» откроется браузер — войдите в аккаунт Google и разрешите доступ.")));
  }

  let pathPlaced = b.id === "drive";
  for (const { row, fields } of rowsOf(b.fields.filter((f) => !f.advanced))) {
    body.push(frow(row, h("div", { class: "line" }, ...fields.map(fieldEl))));
    if (b.pathAfter === row) {
      body.push(frow("", h("div", { class: "line" }, clearable(pathIn))));
      pathPlaced = true;
    }
  }
  if (!pathPlaced) body.push(frow(b.pathLabel || "Папка", h("div", { class: "line" }, clearable(pathIn))));
  if (b.shares) {
    // Диски и общие папки компьютера: выбираем кликом вместо ввода вручную.
    const list = h("div", { class: "shares" });
    const msg = h("div", { class: "hint" });
    const show = h("button", { type: "button", class: "fbtn" }, "Показать диски и папки");
    const mark = () => list.querySelectorAll("button").forEach((x) => x.classList.toggle("on", (x as HTMLButtonElement).value === pathIn.value.trim().split(/[\\/]/)[0]));
    pathIn.addEventListener("input", mark);
    show.onclick = async () => {
      const q: Record<string, string> = {};
      for (const k of ["host", "user", "pass", "domain"]) q[k] = (inputs.get(k)?.value ?? "").trim();
      show.disabled = true;
      msg.textContent = "Подключаюсь к компьютеру…";
      list.replaceChildren();
      try {
        const names = await invoke<string[]>("smb_shares", { params: q, id: editing ? d.id : null });
        msg.textContent = names.length ? "" : "На компьютере нет доступных дисков и общих папок для этого пользователя.";
        list.replaceChildren(
          ...names.map((n) =>
            h("button", {
              type: "button",
              value: n,
              title: n,
              onclick: () => ((pathIn.value = n), mark()),
            }, /^[A-Za-z]\$$/.test(n) ? `Диск ${n[0].toUpperCase()}:` : n),
          ),
        );
        mark();
      } catch (e) {
        msg.textContent = errText(e);
      }
      show.disabled = false;
    };
    body.push(frow("", h("div", { class: "line" }, show), list, msg));
    body.push(
      frow(
        "",
        h(
          "p",
          { class: "note" },
          "Диски целиком (C$, D$) открываются только под администратором того компьютера. Если вход не проходит, на том компьютере откройте у диска Свойства → Доступ → Расширенная настройка и включите общий доступ — тогда диск появится здесь по имени.",
        ),
      ),
    );
  }
  if (b.id === "drive") {
    const idIn = inputs.get("client_id") as HTMLInputElement;
    const warn = h("div", { class: "keynote" });
    const sync = () => {
      const own = !!idIn.value.trim();
      warn.className = "keynote" + (own ? " ok" : " warn");
      warn.replaceChildren(
        own
          ? "Используется ключ вашего проекта Google Cloud. "
          : "По умолчанию используется общий ключ rclone. Для отдельной квоты запросов укажите ключ своего проекта Google Cloud. ",
        h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), googleKeyHelp()) }, "Как получить ключ"),
      );
    };
    idIn.addEventListener("input", sync);
    sync();
    body.push(frow("", warn));
  }
  if (b.oauth && !editing && b.id !== "drive") body.push(frow("", h("p", { class: "note" }, "После нажатия «Подключить» откроется браузер — войдите в аккаунт и разрешите доступ.")));

  // --- дополнительные настройки ---
  const p = d.perf;
  const num = (v: number, w = 56) => h("input", { type: "text", inputmode: "numeric", value: String(v), class: "num", style: `width:${w}px` });
  const dnChk = check("Приём", p.limit_down_mb > 0);
  const upChk = check("Отдача", p.limit_up_mb > 0);
  const dnIn = num(p.limit_down_mb || 0);
  const upIn = num(p.limit_up_mb || 0);
  const trIn = num(p.transfers);
  const stIn = num(p.read_streams);
  const rcIn = num(p.read_chunk_mb);
  const ucIn = num(p.upload_chunk_mb);
  const h2 = check("Отдельное соединение на каждый поток (для мультивана)", p.disable_http2);
  const cacheSel = h("select", {}, ...[["full", "Как обычный диск (рекомендуется)"], ["off", "Без кэша (файлы по одному)"], ["writes", "Кэш только для записи"], ["minimal", "Минимальный кэш"]].map(([v, l]) => h("option", { value: v, selected: v === p.cache_mode }, l)));
  const cacheIn = num(p.cache_max_gb);
  const cacheHint = h("div", { class: "hint" });
  const cacheHints: Record<string, string> = {
    full: "Копируйте Проводником как на обычный диск: в облако сразу уходит столько файлов, сколько указано в «Файлов параллельно», окно копирования показывает реальную скорость отправки и закрывается, когда всё уже в облаке. «Отмена» в окне останавливает и отправку. На диске держатся только файлы, которые отправляются прямо сейчас (папка кэша — в настройках программы).",
    off: "Ничего не пишется на ваши диски, но Проводник отдаёт файлы строго по одному — параллельной отправки не будет. Редкие программы, которые правят файл на месте, так сохранить файл не смогут.",
    writes: "В кэш на диске пишется только то, что вы записываете; чтение идёт прямо из облака.",
    minimal: "В кэш попадают только файлы, которые программа открывает одновременно на чтение и запись (например, при копировании Проводником).",
  };
  const syncCache = () => {
    cacheHint.textContent = cacheHints[cacheSel.value] ?? "";
    cacheIn.disabled = cacheSel.value === "off";
  };
  cacheSel.addEventListener("change", syncCache);
  syncCache();

  const presetBtns = PRESETS.map((pr) =>
    h("button", {
      type: "button",
      class: "seg",
      onclick: () => {
        trIn.value = String(pr.perf.transfers);
        stIn.value = String(pr.perf.read_streams);
        rcIn.value = String(pr.perf.read_chunk_mb);
        ucIn.value = String(pr.perf.upload_chunk_mb);
        h2.input.checked = !!pr.perf.disable_http2;
        syncPreset();
      },
    }, pr.name),
  );
  const presetHint = h("div", { class: "hint" });
  const syncPreset = () => {
    const cur: Record<string, any> = { transfers: +trIn.value, read_streams: +stIn.value, read_chunk_mb: +rcIn.value, upload_chunk_mb: +ucIn.value, disable_http2: h2.input.checked };
    const i = PRESETS.findIndex((pr) => Object.entries(cur).every(([k, v]) => (pr.perf as any)[k] === v));
    presetBtns.forEach((btn, j) => btn.classList.toggle("on", i === j));
    presetHint.textContent = i >= 0 ? PRESETS[i].hint : "Свои настройки потоков";
  };
  [trIn, stIn, rcIn, ucIn, h2.input].forEach((el) => el.addEventListener("input", syncPreset));
  syncPreset();

  const advRows: Node[] = [
    frow("Ограничить скорость", h("div", { class: "line" }, dnChk.el, dnIn, h("span", { class: "unit" }, "MB/s"), h("span", { class: "gap" }), upChk.el, upIn, h("span", { class: "unit" }, "MB/s"))),
    frow("Потоки", h("div", { class: "segs" }, ...presetBtns), presetHint),
    frow("", h("div", { class: "line" }, h("span", { class: "lbl" }, "Файлов параллельно"), trIn, h("span", { class: "gap" }), h("span", { class: "lbl" }, "Потоков на файл"), stIn)),
    frow("", h("div", { class: "line" }, h("span", { class: "lbl" }, "Кусок чтения"), rcIn, h("span", { class: "unit" }, "МБ"), h("span", { class: "gap" }), ...(b.uploadChunk ? [h("span", { class: "lbl" }, "Кусок загрузки"), ucIn, h("span", { class: "unit" }, "МБ")] : []))),
    frow("", h2.el),
    frow("Запись файлов", h("div", { class: "line" }, cacheSel, h("span", { class: "gap" }), h("span", { class: "lbl" }, "Кэш до"), cacheIn, h("span", { class: "unit" }, "ГБ (0 — без лимита)")), cacheHint),
    ...rowsOf(b.fields.filter((f) => f.advanced)).map(({ row, fields }) =>
      frow(row, h("div", { class: "line" }, ...fields.map(fieldEl)), ...fields.filter((f) => f.help).map((f) => h("div", { class: "hint" }, f.help!))),
    ),
  ];
  const advBox = h("div", { class: "adv", hidden: true }, ...advRows);
  const advBar = h("button", { type: "button", class: "advbar", onclick: () => ((advBox.hidden = !advBox.hidden), advBar.classList.toggle("open", !advBox.hidden)) }, h("span", { class: "chev" }), "Дополнительные настройки");
  body.push(advBar, advBox);

  const errBox = h("div", { class: "form-err", hidden: true });
  body.push(errBox);

  // --- сбор значений ---
  const collect = (): { drive: Drive; params: Record<string, string> } | string => {
    const out: Record<string, string> = {};
    for (const f of b.fields) {
      const el = inputs.get(f.key);
      if (!el) continue;
      if (f.type === "checkbox") {
        const v = (el as HTMLInputElement).checked ? "true" : "false";
        if (!editing || v !== (params[f.key] ?? "false")) out[f.key] = v;
        continue;
      }
      const v = el.value.trim();
      if (f.required && !v && !(editing && f.type === "password" && params[f.key])) return `Заполните поле «${f.label}»`;
      if (editing) {
        if (f.type === "password") v && (out[f.key] = v);
        else if (v !== (params[f.key] ?? f.def ?? "")) out[f.key] = v;
      } else if (v) out[f.key] = v;
    }
    if (!editing) Object.assign(out, b.fixed ?? {});
    let remotePath = pathIn.value.trim().replace(/\\/g, "/");
    if (b.id === "drive") {
      const mode = gmode.find((r) => r.checked)?.value ?? "my";
      const shared = mode === "shared" ? "true" : "false";
      if (!editing || shared !== (params.shared_with_me ?? "false")) out.shared_with_me = shared;
      if (mode !== "folder") remotePath = "";
    }
    if (b.pathRequired && !remotePath) return `Заполните поле «${b.pathLabel || "путь"}»`;
    const n = (el: HTMLInputElement, min: number, def: number) => Math.max(min, parseInt(el.value, 10) || def);
    return {
      params: out,
      drive: {
        ...d,
        name: nameIn.value.trim() || b.name,
        letter: letterSel.value,
        remote_path: remotePath,
        auto_mount: auto.input.checked,
        read_only: ro.input.checked,
        network_mode: !local.input.checked,
        proxy: proxyChk.input.checked ? proxyIn.value.trim() : "",
        perf: {
          transfers: n(trIn, 1, 4),
          read_streams: n(stIn, 0, 0),
          read_chunk_mb: n(rcIn, 1, 16),
          upload_chunk_mb: n(ucIn, 1, 32),
          cache_mode: cacheSel.value,
          cache_max_gb: n(cacheIn, 0, 0),
          disable_http2: h2.input.checked,
          bwlimit: "",
          limit_down_mb: dnChk.input.checked ? n(dnIn, 0, 0) : 0,
          limit_up_mb: upChk.input.checked ? n(upIn, 0, 0) : 0,
        },
      },
    };
  };

  const showErr = (msg: string) => {
    errBox.textContent = msg;
    errBox.hidden = false;
    errBox.scrollIntoView({ block: "nearest" });
  };

  // --- кнопки ---
  const buttons: HTMLButtonElement[] = [];
  if (!editing) {
    const connect = h("button", { class: "fbtn primary" }, "Подключить");
    connect.onclick = async () => {
      const r = collect();
      errBox.hidden = true;
      if (typeof r === "string") return showErr(r);
      connect.disabled = true;
      const wait = b.oauth ? authWait(() => invoke("cancel_auth")) : null;
      try {
        const created = await invoke<Drive>("create_drive", { input: { drive: r.drive, params: r.params } });
        wait?.close();
        closePanel();
        await refresh();
        await mount(created);
      } catch (e) {
        wait?.close();
        showErr(errText(e));
      }
      connect.disabled = false;
    };
    buttons.push(connect, h("button", { class: "fbtn", onclick: closePanel }, "Отмена"));
  } else {
    const save = async (close: boolean) => {
      const r = collect();
      errBox.hidden = true;
      if (typeof r === "string") return showErr(r);
      try {
        await invoke("update_drive", { drive: r.drive, params: r.params });
        // Новый ключ приложения: старый токен к нему не подходит — входим заново.
        if (b.oauth && ("client_id" in r.params || "client_secret" in r.params)) {
          const wait = authWait(() => invoke("cancel_auth"));
          try {
            await invoke("reauthorize", { id: d.id });
          } finally {
            wait.close();
          }
          toast("Вход с новым ключом выполнен");
        }
        const now = state.drives.find((x) => x.id === d.id);
        if (close) closePanel();
        // Подключённый диск переподключаем, чтобы настройки вступили в силу.
        if (now?.status.state === "mounted" && (await unmount(now))) await mount(now);
        else await refresh();
        if (!close) toast("Применено");
      } catch (e) {
        showErr(errText(e));
      }
    };
    const cur = state.drives.find((x) => x.id === d.id)!;
    const isOn = cur.status.state === "mounted";
    buttons.push(
      h("button", { class: "fbtn primary", onclick: () => save(true) }, "Хорошо"),
      h("button", { class: "fbtn", onclick: closePanel }, "Отмена"),
      h("button", { class: "fbtn", onclick: () => save(false) }, "Применить"),
      h("button", { class: "fbtn", onclick: async () => (closePanel(), isOn ? await unmount(cur) : await mount(cur)) }, isOn ? "Отключить" : "Подключить"),
      h("button", { class: "fbtn", onclick: () => showLog(cur) }, "Журнал"),
    );
    if (b.oauth) {
      buttons.push(
        h("button", {
          class: "fbtn",
          onclick: async () => {
            const wait = authWait(() => invoke("cancel_auth"));
            try {
              await invoke("reauthorize", { id: d.id });
              wait.close();
              toast("Вход выполнен");
              await refresh();
            } catch (e) {
              wait.close();
              showErr(errText(e));
            }
          },
        }, "Войти заново"),
      );
    }
  }

  showPanel(editing ? b.name : "Новый диск", body, buttons);
}

// ---------- свой ключ Google ----------

function googleKeyHelp() {
  const step = (n: number, ...c: Child[]) => h("li", {}, h("b", {}, `${n}. `), ...c);
  const link = (url: string, text: string) => h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), openUrl(url)) }, text);
  const body = h(
    "div",
    { class: "keyhelp" },
    h("p", {}, "Создайте клиент OAuth в своём проекте Google Cloud. SkyMount запомнит его для следующих дисков Google Drive."),
    h(
      "ol",
      {},
      step(1, "Откройте ", link("https://console.cloud.google.com/projectcreate", "Google Cloud → Новый проект"), ", назовите как угодно и создайте."),
      step(2, "Включите ", link("https://console.cloud.google.com/apis/library/drive.googleapis.com", "Google Drive API"), " — кнопка «Enable»."),
      step(3, "Откройте ", link("https://console.cloud.google.com/auth/overview", "Google Auth Platform"), " → «Get started»: имя приложения, ваша почта, тип ", h("b", {}, "External"), "."),
      step(4, "Если проект в режиме Testing, добавьте свой аккаунт в ", link("https://console.cloud.google.com/auth/audience", "Audience"), " → Test users. В этом режиме может потребоваться повторный вход."),
      step(5, "В разделе ", link("https://console.cloud.google.com/auth/clients", "Clients"), " → «Create client» → тип ", h("b", {}, "Desktop app"), ". Скопируйте Client ID и Client Secret."),
      step(6, "Вставьте оба значения в настройки диска и нажмите «Подключить» или «Хорошо». Перед подтверждением входа проверьте название проекта и запрашиваемые разрешения."),
    ),
  );
  let close = () => {};
  close = dialog("Свой ключ Google Drive", body, [h("button", { class: "fbtn primary", onclick: () => close() }, "Понятно")], "wide");
}

// ---------- настройки программы ----------

async function doExport() {
  const path = await saveDialog({
    title: "Сохранить резервную копию",
    defaultPath: `SkyMount-backup-${new Date().toISOString().slice(0, 10)}.json`,
    filters: [{ name: "Резервная копия SkyMount", extensions: ["json"] }],
  });
  if (!path) return;
  try {
    const n = await invoke<number>("export_backup", { path });
    toast(`Сохранено дисков: ${n}. Храните файл вне диска C: — на флешке или в облаке.`);
  } catch (e) {
    toast(errText(e), "error");
  }
}

async function doImport() {
  const path = await openDialog({ title: "Восстановить из резервной копии", multiple: false, directory: false, filters: [{ name: "Резервная копия SkyMount", extensions: ["json"] }] });
  if (!path || Array.isArray(path)) return;
  if (state.drives.length && !(await confirmBox("Заменить текущие диски?", "Все текущие диски будут отключены и заменены дисками из резервной копии.", "Заменить"))) return;
  try {
    const n = await invoke<number>("import_backup", { path });
    closePanel();
    toast(`Восстановлено дисков: ${n}`);
    await refresh();
    await invoke("mount_auto");
  } catch (e) {
    toast(errText(e), "error");
  }
  await refresh();
}

async function openSettingsPanel() {
  const s = await invoke<Settings>("get_settings");
  const info = await invoke<SystemInfo>("system_info");
  const auto = check("Запускать вместе с Windows", s.autostart);
  const min = check("Запускаться свёрнутым в трей", s.start_minimized);
  const tray = check("Кнопка закрытия сворачивает в трей", s.close_to_tray);
  let cacheDir = s.cache_dir;
  const save = async () => {
    try {
      await invoke("set_settings", { settings: { autostart: auto.input.checked, start_minimized: min.input.checked, close_to_tray: tray.input.checked, cache_dir: cacheDir } });
      return true;
    } catch (e) {
      toast(errText(e), "error");
      return false;
    }
  };
  [auto, min, tray].forEach((c) => c.input.addEventListener("change", save));

  const cachePath = h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), invoke("open_path", { path: cacheDir || info.default_cache_dir })) }, info.cache_dir);
  const cacheReset = h("button", { class: "fbtn", hidden: !s.cache_dir }, "Стандартная");
  const setCache = async (dir: string) => {
    const prev = cacheDir;
    cacheDir = dir;
    if (await save()) {
      cachePath.textContent = dir || info.default_cache_dir;
      cacheReset.hidden = !dir;
      toast("Папка кэша изменена");
    } else cacheDir = prev;
  };
  cacheReset.onclick = () => setCache("");
  const cacheChange = h("button", {
    class: "fbtn",
    onclick: async () => {
      const picked = await openDialog({ directory: true, title: "Где хранить кэш SkyMount" });
      if (typeof picked !== "string") return;
      const base = picked.replace(/[\\/]+$/, "");
      await setCache(/skymount cache$/i.test(base) ? base : `${base}\\SkyMount Cache`);
    },
  }, "Изменить…");

  showPanel(
    "Настройки",
    [
      frow("Запуск", h("div", { class: "col" }, auto.el, min.el, tray.el)),
      frow(
        "Резервная копия",
        h("div", { class: "line" }, h("button", { class: "fbtn", onclick: doExport }, "Сохранить копию…"), h("button", { class: "fbtn", onclick: doImport }, "Восстановить…")),
        h("div", { class: "hint" }, "Все диски, настройки и входы в аккаунты в одном файле. Сохраните его перед переустановкой Windows (не на диск C:), потом поставьте программу и нажмите «Восстановить». Файл даёт доступ к вашим хранилищам — не передавайте его другим."),
      ),
      frow(
        "Папка кэша",
        h("div", { class: "line" }, cachePath),
        h("div", { class: "line" }, cacheChange, cacheReset),
        h("div", { class: "hint" }, "Используется дисками с режимом записи «Через кэш». Лучше выбрать не системный диск. Перед сменой отключите диски и дождитесь, пока все файлы уйдут в облако."),
      ),
      frow(
        "WinFsp",
        h("span", {}, info.winfsp ? "установлен" : "не установлен"),
        h("div", { class: "hint" }, h("a", {
          href: "https://github.com/winfsp/winfsp",
          onclick: (e: Event) => (e.preventDefault(), openUrl("https://github.com/winfsp/winfsp")),
        }, "WinFsp - Windows File System Proxy, Copyright (C) Bill Zissimopoulos")),
      ),
      frow("rclone", h("span", {}, info.rclone_found ? info.rclone_version : "не найден")),
      frow("Данные", h("a", { href: "#", onclick: (e: Event) => (e.preventDefault(), invoke("open_path", { path: info.data_dir })) }, info.data_dir)),
    ],
    [h("button", { class: "fbtn primary", onclick: closePanel }, "Хорошо")],
  );
}

// ---------- запуск ----------

document.addEventListener("keydown", (e) => {
  if (e.key !== "Escape") return;
  if (document.getElementById("auth")!.classList.contains("open")) return;
  const m = document.getElementById("modal")!;
  if (m.classList.contains("open")) (m.innerHTML = ""), m.classList.remove("open");
  else if (state.panelOpen) closePanel();
});

listen("drives-changed", () => refresh());
listen<{ id: string; done: number; failed: number; total: number; cancelled: boolean; errors: string[] }>("upload-finished", (e) => {
  const r = e.payload;
  if (r.cancelled) toast(`Отправка отменена: отправлено ${r.done} из ${r.total}`);
  else if (r.failed) toast(`Отправлено ${r.done} из ${r.total}, ошибок: ${r.failed}. ${r.errors[0] ?? ""}`, "error");
  else toast(`Отправлено в облако: ${r.done} файл(ов)`);
});
getCurrentWebview()
  .onDragDropEvent((e) => {
    if (e.payload.type === "drop" && e.payload.paths.length) uploadDropped(e.payload.paths);
  })
  .catch(() => {});
listen<string>("auth-url", (e) => authLinkSink?.(e.payload));

(async () => {
  renderShell();
  getVersion().then((v) => (document.getElementById("ver")!.textContent = v)).catch(() => {});
  state.info = await invoke<SystemInfo>("system_info");
  await refresh();
  pollUsage();
  setInterval(async () => {
    if (document.hidden) return;
    try {
      state.drives = await invoke<DriveView[]>("list_drives");
    } catch {}
    await pollStats();
    renderList();
  }, 1000);
  setInterval(pollUsage, 30000);
})();
