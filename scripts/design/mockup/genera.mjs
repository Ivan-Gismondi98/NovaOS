// Genera i mockup statici dei tre temi a partire da token, icone e logo.
// Uso: NOVA_FONT=<Noto Sans variabile .woff2 o .ttf> node genera.mjs <cartella di uscita>
import { createRequire } from "node:module";
import { existsSync, mkdirSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const { chromium } = createRequire(import.meta.url)("playwright");
const here = dirname(fileURLToPath(import.meta.url));
const design = resolve(here, "../../../docs/design");
const read = (path) => readFileSync(join(design, path), "utf8");
const css = readFileSync(join(here, "desktop.css"), "utf8");

const output = process.argv[2];
const font = process.env.NOVA_FONT;
if (!output || !font) {
  console.error("Uso: NOVA_FONT=<file> node genera.mjs <cartella di uscita>");
  process.exit(1);
}
mkdirSync(output, { recursive: true });

// --- Token -----------------------------------------------------------------

const px = (d) => `${d.value}${d.unit}`;
const channels = (c) => c.hex.match(/\w\w/g).map((h) => parseInt(h, 16)).join(" ");

function variables(theme) {
  const v = {};
  const base = JSON.parse(read("design-system/base.tokens.json"));
  for (const [k, t] of Object.entries(theme.color)) if (t.$value) {
    v[`color-${k}`] = t.$value.hex;
    v[`rgb-${k}`] = channels(t.$value);
  }
  for (const [k, t] of Object.entries(theme.material)) if (t.$value) v[`material-${k}`] = t.$value;
  for (const [k, t] of Object.entries(theme.shadow)) if (t.$value) {
    const s = t.$value;
    v[`shadow-${k}`] = `${px(s.offsetX)} ${px(s.offsetY)} ${px(s.blur)} rgb(${channels(s.color)} / ${s.color.alpha})`;
  }
  for (const group of ["radius", "blur"]) {
    for (const [k, t] of Object.entries(base[group])) if (t.$value) v[`${group}-${k}`] = px(t.$value);
  }
  v["radius-dock"] = px(theme.radius.dock.$value);
  v.glow = theme.glow.strength.$value;
  v["font-width"] = `${base.font["ui-width"].$value}%`;
  return Object.entries(v).map(([k, x]) => `--${k}:${x}`).join(";");
}

// --- Risorse ---------------------------------------------------------------

let counter = 0;
let theme;

function svg(path, size, height) {
  const id = `i${counter++}-`;
  let text = read(path).replace(/id="/g, `id="${id}`).replace(/url\(#/g, `url(#${id}`);
  if (path.includes("/luoghi/folder")) {
    const c = theme.icon;
    text = text
      .replaceAll("#49B3FD", c["folder-top"].$value.hex)
      .replaceAll("#526CFA", c["folder-bottom"].$value.hex)
      .replaceAll("#2F8FF5", c["folder-tab"].$value.hex);
  }
  return text.replace("<svg", `<svg width="${size}" height="${height ?? size}"`);
}
const variant = (small, limit, normal, name, size) => {
  const path = `icons/${small}/${name}.svg`;
  return size <= limit && existsSync(join(design, path)) ? path : `icons/${normal}/${name}.svg`;
};
// Le varianti semplificate valgono fino alla dimensione per cui sono disegnate.
const sys = (name, size = 18) => svg(variant("sistema-16", 18, "sistema", name, size), size);
const app = (name, size = 40) => svg(variant("applicazioni-24", 28, "applicazioni", name, size), size);
const place = (name, size = 56) => svg(`icons/luoghi/${name}.svg`, size);
const logo = (name, size, height) => svg(`branding/logo/${name}.svg`, size, height);
const nova = (size) => logo("icona-applicazione", size);

// --- Componenti ------------------------------------------------------------

const at = (box) => Object.entries(box).map(([k, v]) => `${k}:${typeof v === "number" ? `${v}px` : v}`).join(";");
const item = ([icon, text], on) =>
  `<div class="row item ${on ? "on" : ""}"><span class="tint">${sys(icon)}</span><span class="cut">${text}</span></div>`;

const topbar = () => `<header class="abs row topbar">
  <div class="row" style="gap:12px">${logo("simbolo-semplificato", 34)}<span class="heading">NOVA OS</span></div>
  ${["Applicazioni", "Finestre", "Aiuto"].map((t) => `<div class="row menu label">${t}${sys("chevron-down", 14)}</div>`).join("")}
  <div class="row status">${["wifi", "bluetooth", "volume", "battery"].map((n) => sys(n, 20)).join("")}
    <div class="clock"><div class="label">16:24</div><div class="caption">sab 26 dic</div></div>
    <div class="avatar">${sys("user", 18)}</div></div></header>`;

const desktopIcons = (names, left = 26) => `<div class="abs icons desk" style="left:${left}px">${names
  .map(([icon, text]) => `<div>${icon.startsWith("folder") ? place(icon, 48) : app(icon, 48)}<span>${text}</span></div>`)
  .join("")}</div>`;

const titlebar = (icon, text) => `<div class="row titlebar">${icon}<span class="label">${text}</span>
  <div class="row controls">${["minimize", "maximize", "close"].map((n) => sys(n, 16)).join("")}</div></div>`;

const FOLDERS = [
  ["folder-desktop", "Desktop"], ["folder-documents", "Documenti"], ["folder-downloads", "Download"], ["folder-images", "Immagini"],
  ["folder-music", "Musica"], ["folder-video", "Video"], ["folder-projects", "Progetti"], ["folder", "Archivio"], ["file-text", "README.md"],
];

const fileManager = (box, preview) => `<section class="abs window glass" style="${at(box)}">
  ${titlebar(place("folder", 24), "RustyFiles")}
  <div class="row toolbar">${["arrow-left", "arrow-right", "arrow-up", "refresh"].map((n) => sys(n)).join("")}
    <div class="row field" style="flex:1.1"><span class="tint">${sys("home", 16)}</span><span class="cut">Home</span></div>
    <div class="row field search" style="flex:1">${sys("search", 16)}<span class="cut sec">Cerca in Home</span></div></div>
  <div class="body"><nav class="nav" style="width:calc(168px * var(--wide))"><h4>Preferiti</h4>
    ${[["home", "Home"], ["display", "Desktop"], ["document", "Documenti"], ["image", "Immagini"], ["music", "Musica"], ["video", "Video"], ["download", "Download"], ["trash", "Cestino"]]
      .map((x, i) => item(x, i === 0)).join("")}
    <h4>Dispositivi</h4>${item(["drive", "Volume dati"])}</nav>
  <div class="main"><div class="grid files">${FOLDERS.map(([i, t]) => `<div class="cell">${place(i)}<span>${t}</span></div>`).join("")}</div>
    <div class="statusbar caption sec cut">9 elementi di esempio</div></div>
  ${preview ? `<aside style="width:190px;padding:14px;border-left:1px solid rgb(var(--rgb-control-border)/.25)">
    <div class="card" style="display:grid;place-items:center;height:130px;margin-bottom:12px">${place("folder-desktop", 84)}</div>
    <div class="label">Desktop</div><div class="caption sec">Cartella</div>
    <div class="caption" style="margin:12px 0">Creato: esempio<br>Modificato: esempio</div><div class="button" style="width:100%">Proprietà</div></aside>` : ""}
  </div></section>`;

const settings = (box) => `<section class="abs window glass" style="${at(box)}">
  ${titlebar(app("settings", 24), "RustySettings")}
  <div class="body"><nav class="nav large" style="width:calc(178px * var(--wide))">
    ${[["display", "Sistema"], ["palette", "Aspetto"], ["volume", "Audio"], ["network", "Rete e Internet"], ["bluetooth", "Bluetooth"], ["shield-check", "Privacy e sicurezza"], ["refresh", "Aggiornamenti"], ["info", "Info su NOVA OS"]]
      .map((x, i) => item(x, i === 0)).join("")}</nav>
  <div class="main" style="padding:12px 14px;gap:10px"><div class="title">Sistema</div>
    <div class="row card" style="gap:14px">${nova(56)}<div style="min-width:0"><div class="heading">NOVA OS</div><div class="caption">Versione di esempio</div>
      <div class="caption sec">Stato non disponibile</div></div></div>
    <div class="card"><div class="label">Hardware</div><div class="caption">Processore: dato di esempio<br>Memoria: dato di esempio<br>Archiviazione: dato di esempio</div></div>
    <div style="margin-top:auto;text-align:right"><span class="button">Verifica aggiornamenti</span></div></div></div></section>`;

const TILES = [
  ["wifi", "Wi-Fi", "Attivo", 1], ["bluetooth", "Bluetooth", "Attivo", 1], ["moon", "Modalità scura", "", 0],
  ["leaf", "Risparmio energia", "", 0], ["vpn", "VPN", "Non disponibile", 0], ["airplane", "Modalità aereo", "", 0],
];

function quick(box, meta) {
  const slider = (icon, value, fill) => `<div class="row slider">${sys(icon, 20)}<div class="track" style="${fill ? `--fill:${fill}` : ""}"><i style="width:${value}%"></i><b style="left:${value}%"></b></div><span class="caption" style="width:calc(32px * var(--scale));text-align:right">${value}%</span></div>`;
  const dark = meta.mode === "dark";
  return `<section class="abs panel glass" style="${at(box)};padding:16px 18px;display:grid;gap:14px">
    <div class="row" style="justify-content:space-between"><span class="heading">Controlli rapidi</span>${sys("settings", 20)}</div>
    <div class="tiles ${meta["quick-tile"]}" style="grid-template-columns:repeat(3,minmax(0,1fr))">${TILES.map(([i, a, b, on]) => {
      const active = on || (i === "moon" && dark);
      return `<div class="tile ${active ? "on" : ""}"><div class="face">${sys(i, 24)}</div><div class="caption"><b style="font-weight:500">${a}</b>${b ? `<br>${b}` : ""}</div></div>`;
    }).join("")}</div>
    ${slider("brightness", 70, dark ? "var(--color-link)" : "")}${slider("volume", 60, meta.id === "cosmic" ? "var(--color-accent-alt)" : dark ? "var(--color-link)" : "")}</section>`;
}

const launcher = (box) => `<section class="abs panel glass" style="${at(box)};display:flex;flex-direction:column;overflow:hidden">
  <div class="row" style="padding:14px 16px;gap:14px"><div class="row field search" style="flex:1">${sys("search")}<span class="cut sec">Cerca applicazioni, file e impostazioni</span></div>${sys("power", 20)}</div>
  <div class="body"><nav class="nav large" style="width:calc(178px * var(--wide))">
    ${[["star", "Preferiti"], ["grid", "Tutte"], ["clock", "Recenti"], ["music", "Multimedia"], ["network", "Internet"], ["terminal", "Sviluppo"], ["display", "Sistema"], ["settings", "Impostazioni"]].map((x, i) => item(x, i === 0)).join("")}</nav>
  <div class="main" style="padding:10px 14px"><div class="label" style="margin-bottom:8px">Applicazioni preferite</div>
    <div class="grid" style="padding:0;gap:16px 4px">${[["browser", "RustyBrowser"], ["store", "RustyStore"], ["files", "RustyFiles"], ["settings", "RustySettings"], ["terminal", "RustyTerminal"], ["text-editor", "Editor di testo"], ["music", "Musica"], ["video", "Video"], ["photos", "Foto"]]
      .map(([i, t]) => `<div class="cell">${app(i, 44)}<span class="caption">${t}</span></div>`).join("")}</div></div></div></section>`;

const dock = (indicator) => `<nav class="abs row dock panel glass ${indicator === "line" ? "line-indicator" : ""}" style="border-radius:var(--radius-dock)">
  <div class="app">${nova(42)}</div>${[["files", 1], ["browser"], ["store"], ["terminal"], ["settings", 1], ["photos"], ["trash"]]
    .map(([n, run]) => `<div class="app ${run ? "run" : ""}">${app(n)}</div>`).join("")}</nav>`;

const sideDock = () => `<nav class="abs panel glass sidedock">${[["files", "RustyFiles"], ["browser", "RustyBrowser"], ["store", "RustyStore"], ["settings", "RustySettings"], ["music", "Musica"], ["video", "Video"], ["terminal", "RustyTerminal"]]
  .map(([i, t], n) => `<div class="cell ${n === 0 ? "on" : ""}">${app(i, 34)}<span class="caption">${t}</span></div>`).join("")}
  <div class="line" style="height:1px;margin:4px 10px"></div><div class="cell" style="flex:.7">${sys("power", 24)}</div></nav>`;

const today = (box) => `<section class="abs panel glass row" style="${at(box)};padding:12px 18px;gap:22px;align-items:stretch">
  <div><div class="row label" style="gap:8px"><span class="tint">${sys("calendar")}</span>Oggi</div><div class="caption">sabato</div><div class="display">26</div><div class="caption">dicembre</div></div>
  <div class="line" style="width:1px"></div><div style="display:grid;align-content:center;gap:8px">${["link", "accent-alt", "success"].map((c, i) => `<div class="row" style="gap:12px"><i class="dot" style="background:var(--color-${c})"></i>Evento di esempio ${i + 1}</div>`).join("")}</div></section>`;

const notifications = (box) => `<section class="abs panel glass" style="${at(box)};padding:12px 16px;display:grid;gap:10px">
  <div class="row label" style="gap:8px"><span class="tint">${sys("bell")}</span>Notifiche</div>
  ${[["check", "Notifica di esempio"], ["info", "Seconda notifica"]].map(([i, t]) => `<div class="row" style="gap:12px"><span class="tint">${sys(i, 24)}</span><div style="min-width:0"><div class="label">${t}</div><div class="caption sec">Testo dimostrativo</div></div></div>`).join("")}</section>`;

const workspaces = (left = 16) => `<nav class="abs row panel glass workspaces" style="left:${left}px">${sys("grid", 24)}<span class="on">1</span><span>2</span><span>3</span></nav>`;
const toast = () => `<section class="abs panel glass row" style="right:14px;bottom:12px;padding:12px 16px;gap:12px"><span class="tint">${sys("info", 26)}</span><div><div class="label">Notifica di esempio</div><div class="caption sec">Testo dimostrativo</div></div></section>`;
const hero = (box, name, width, height) => `<div class="abs" style="${at(box)}">${logo(name, width, height)}</div>`;

// --- Composizioni ----------------------------------------------------------

const DESK = [["computer", "Computer"], ["trash", "Cestino"], ["folder-documents", "Documenti"], ["folder-images", "Immagini"]];

const LAYOUTS = {
  pure: {
    full: (m) => desktopIcons(DESK.slice(0, 3)) + hero({ left: 168, top: 90 }, "orizzontale-fondo-chiaro", 356, 70)
      + fileManager({ left: 526, top: 237, width: 634, height: 459 }) + settings({ right: 16, top: 402, width: 446, height: 376 })
      + quick({ right: 14, top: 58, width: 332 }, m) + launcher({ left: 15, top: 361, width: 495, height: 412 }) + workspaces() + toast(),
  },
  cosmic: {
    full: (m) => desktopIcons([DESK[0], DESK[1]], 138) + sideDock() + hero({ left: 616, top: 80 }, "orizzontale-fondo-scuro", 306, 60)
      + fileManager({ left: 123, top: 252, width: 756, height: 433 }, true) + settings({ right: 20, top: 384, width: 594, height: 332 })
      + quick({ right: 20, top: 75, width: 318 }, m) + today({ left: 113, top: 706, width: 398 }) + notifications({ right: 20, bottom: 12, width: 330 }),
  },
  "deep-blue": {
    full: (m) => desktopIcons(DESK.slice(0, 3)) + hero({ left: 672, top: 84 }, "verticale-fondo-scuro", 194, 120)
      + fileManager({ left: 514, top: 273, width: 606, height: 456 }) + settings({ right: 14, top: 418, width: 391, height: 364 })
      + quick({ right: 15, top: 55, width: 307 }, m) + launcher({ left: 13, top: 347, width: 483, height: 431 }) + workspaces() + toast(),
  },
};
const compact = (m) => (m["dock-suggested"] === "side" ? sideDock() : desktopIcons(DESK.slice(0, 3)))
  + fileManager({ left: 120, top: 96, width: 700, height: 470 }) + settings({ right: 14, top: 396, width: 416, height: 340 })
  + quick({ right: 14, top: 54, width: 320 }, m) + workspaces(m["dock-suggested"] === "side" ? 112 : 16);
const enlarged = (m) => (m["dock-suggested"] === "side" ? sideDock() : "")
  + fileManager(m["dock-suggested"] === "side" ? { left: 172, top: 104, width: 792, height: 620 } : { left: 24, top: 104, width: 900, height: 620 }) + quick({ right: 16, top: 104, width: 540 }, m);

const VARIANTS = [
  { name: "1920x1080", width: 1536, height: 864, ratio: 1.25, scale: 1, body: (id, m) => LAYOUTS[id].full(m) },
  { name: "1366x768", width: 1366, height: 768, ratio: 1, scale: 1, body: (_, m) => compact(m) },
  { name: "3840x2160", width: 1536, height: 864, ratio: 2.5, scale: 1, body: (id, m) => LAYOUTS[id].full(m) },
  { name: "testo-200", width: 1536, height: 864, ratio: 1.25, scale: 2, body: (_, m) => enlarged(m) },
];

const fontData = readFileSync(font).toString("base64");
const browser = await chromium.launch();
let problems = 0;
for (const id of ["pure", "cosmic", "deep-blue"]) {
  theme = JSON.parse(read(`design-system/${id}.theme.tokens.json`));
  const meta = theme.$extensions["os.nova.theme"];
  const wallpaper = readFileSync(join(design, `wallpapers/${id}.jpg`)).toString("base64");
  for (const variant of VARIANTS) {
    const page = await browser.newPage({
      viewport: { width: variant.width, height: variant.height }, deviceScaleFactor: variant.ratio,
    });
    const wide = variant.scale === 1 ? 1 : 1.7;
    await page.setContent(`<!doctype html><html lang="it"><meta charset="utf-8"><title>Mockup ${meta.name}</title>
      <style>@font-face{font-family:"NOVA UI";src:url(data:font/woff2;base64,${fontData});font-weight:100 900;font-stretch:62.5% 100%}
      ${css}</style><body class="${meta.mode}" style="${variables(theme)};--scale:${variant.scale};--wide:${wide};background-image:url(data:image/jpeg;base64,${wallpaper})">
      ${topbar()}${variant.body(id, meta)}${meta["dock-suggested"] === "side" ? "" : dock(meta["running-indicator"])}
      <div class="abs mock caption">Mockup statico: nessuna funzione è implementata</div></body></html>`);
    await page.evaluate(() => document.fonts.ready);
    const clipped = await page.evaluate(() => [...document.querySelectorAll("section, .nav, .main, .tile, .topbar, .button, .sidedock")]
      .filter((e) => e.scrollWidth > e.clientWidth + 1 || e.scrollHeight > e.clientHeight + 1)
      .map((e) => `${e.className} ${e.scrollWidth}x${e.scrollHeight} in ${e.clientWidth}x${e.clientHeight}`));
    for (const text of clipped) console.log(`${id} ${variant.name}: contenuto oltre il bordo: ${text}`);
    problems += clipped.length;
    await page.screenshot({ path: join(output, `${id}-${variant.name}.png`) });
    await page.close();
  }
}
await browser.close();
console.log(`Contenuti oltre il bordo: ${problems}`);
