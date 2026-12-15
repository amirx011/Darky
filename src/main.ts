import { Channel, invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
import { Terminal, type IDisposable, type ITheme } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import { WebLinksAddon } from "@xterm/addon-web-links";
import "@xterm/xterm/css/xterm.css";
import presets from "./presets.json";
import {
  formatNumber,
  formatPercent,
  isRtl,
  lang,
  lookLabel,
  t,
  themeLabel,
  type MessageKey,
} from "./i18n";
import "./styles.css";

interface ThemeDef {
  name: string;
  light: boolean;
  background: string;
  foreground: string;
  cursor: string;
  selectionBackground: string;
  selectionForeground: string;
  accent: string;
  secondary: string;
  palette: string[];
}

interface LookDef {
  name: string;
  opacity: number;
  description: string;
}

interface Config {
  theme: string;
  preset: string;
  opacity: number;
  fontFamily: string;
  fontSize: number;
  lineHeight: number;
  padding: number;
  cursorStyle: "block" | "bar" | "underline";
  cursorBlink: boolean;
  shell: string;
  splashSeen: boolean;
}

type PtyEvent =
  | { type: "data"; data: string }
  | { type: "exit"; code: number | null }
  | { type: "error"; message: string };

const THEMES = presets.themes as unknown as Record<string, ThemeDef>;
const LOOKS = presets.looks as unknown as Record<string, LookDef>;
const DEFAULTS = presets.defaults as unknown as Config;

const appWindow = getCurrentWindow();

function clamp(value: number, min: number, max: number): number {
  return Math.min(max, Math.max(min, value));
}

function hexToRgb(hex: string): [number, number, number] {
  const value = hex.replace("#", "");
  return [
    parseInt(value.slice(0, 2), 16),
    parseInt(value.slice(2, 4), 16),
    parseInt(value.slice(4, 6), 16),
  ];
}

function rgba(hex: string, alpha: number): string {
  const [r, g, b] = hexToRgb(hex);
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

function normalizeConfig(input: Partial<Config> | null | undefined): Config {
  const merged: Config = { ...DEFAULTS, ...(input ?? {}) };
  if (!(merged.theme in THEMES)) merged.theme = DEFAULTS.theme;
  if (!(merged.preset in LOOKS) && merged.preset !== "custom") {
    merged.preset = DEFAULTS.preset;
  }
  merged.opacity = clamp(Number(merged.opacity) || DEFAULTS.opacity, 0.5, 1);
  merged.fontSize = clamp(Math.round(Number(merged.fontSize) || DEFAULTS.fontSize), 10, 22);
  merged.lineHeight = clamp(Number(merged.lineHeight) || DEFAULTS.lineHeight, 1, 1.6);
  merged.padding = clamp(Math.round(Number(merged.padding) || DEFAULTS.padding), 0, 28);
  if (!["block", "bar", "underline"].includes(merged.cursorStyle)) {
    merged.cursorStyle = "block";
  }
  merged.cursorBlink = Boolean(merged.cursorBlink);
  merged.fontFamily = String(merged.fontFamily || DEFAULTS.fontFamily);
  merged.shell = String(merged.shell ?? "");
  merged.splashSeen = Boolean(merged.splashSeen);
  return merged;
}

let config: Config = normalizeConfig(DEFAULTS);

function xtermTheme(theme: ThemeDef): ITheme {
  const p = theme.palette;
  return {
    background: "rgba(0, 0, 0, 0)",
    foreground: theme.foreground,
    cursor: theme.cursor,
    cursorAccent: theme.background,
    selectionBackground: rgba(theme.cursor, 0.32),
    selectionForeground: theme.selectionForeground,
    black: p[0],
    red: p[1],
    green: p[2],
    yellow: p[3],
    blue: p[4],
    magenta: p[5],
    cyan: p[6],
    white: p[7],
    brightBlack: p[8],
    brightRed: p[9],
    brightGreen: p[10],
    brightYellow: p[11],
    brightBlue: p[12],
    brightMagenta: p[13],
    brightCyan: p[14],
    brightWhite: p[15],
  };
}

function decodeBase64(data: string): Uint8Array {
  const binary = atob(data);
  const bytes = new Uint8Array(binary.length);
  for (let i = 0; i < binary.length; i++) bytes[i] = binary.charCodeAt(i);
  return bytes;
}

function directoryTitle(path: string): string {
  const clean = path.replace(/[\\/]+$/, "");
  if (!clean) return "/";
  const parts = clean.split(/[\\/]/);
  return parts[parts.length - 1] || "/";
}

/* ── Styling / applying config ─────────────────── */

const root = document.documentElement;

function applyLanguage(): void {
  root.lang = lang;
  root.dir = isRtl ? "rtl" : "ltr";
  document.title = t("appTitle");
  for (const el of document.querySelectorAll<HTMLElement>("[data-i18n]")) {
    el.textContent = t(el.dataset.i18n as MessageKey);
  }
  for (const el of document.querySelectorAll<HTMLElement>("[data-i18n-title]")) {
    el.title = t(el.dataset.i18nTitle as MessageKey);
  }
  for (const el of document.querySelectorAll<HTMLElement>("[data-i18n-aria-label]")) {
    el.setAttribute("aria-label", t(el.dataset.i18nAriaLabel as MessageKey));
  }
}

function applyChrome(theme: ThemeDef): void {
  const [r, g, b] = hexToRgb(theme.background);
  const [ar, ag, ab] = hexToRgb(theme.accent);
  const light = theme.light;
  root.style.colorScheme = light ? "light" : "dark";
  root.style.setProperty("--bg-rgb", `${r}, ${g}, ${b}`);
  root.style.setProperty("--surface-rgb", `${r}, ${g}, ${b}`);
  root.style.setProperty("--fg", theme.foreground);
  const [fr, fg, fb] = hexToRgb(theme.foreground);
  root.style.setProperty("--fg-muted", `rgba(${fr}, ${fg}, ${fb}, 0.64)`);
  root.style.setProperty("--accent", theme.accent);
  root.style.setProperty("--accent-rgb", `${ar}, ${ag}, ${ab}`);
  root.style.setProperty("--secondary", theme.secondary);
  root.style.setProperty("--opacity", String(config.opacity));
  root.style.setProperty("--term-padding", `${config.padding}px`);
  root.style.setProperty(
    "--panel",
    light
      ? `rgba(${Math.max(0, r - 10)}, ${Math.max(0, g - 10)}, ${Math.max(0, b - 10)}, 0.88)`
      : `rgba(${Math.max(0, r - 6)}, ${Math.max(0, g - 6)}, ${Math.max(0, b - 6)}, 0.82)`,
  );
  root.style.setProperty(
    "--panel-border",
    light ? "rgba(0, 0, 0, 0.11)" : "rgba(255, 255, 255, 0.10)",
  );
  root.style.setProperty(
    "--window-border",
    light ? "rgba(0, 0, 0, 0.12)" : "rgba(255, 255, 255, 0.12)",
  );
  root.style.setProperty(
    "--control-bg",
    light ? "rgba(0, 0, 0, 0.045)" : "rgba(255, 255, 255, 0.04)",
  );
  root.style.setProperty(
    "--control-bg-hover",
    light ? "rgba(0, 0, 0, 0.08)" : "rgba(255, 255, 255, 0.075)",
  );
  root.style.setProperty(
    "--control-border",
    light ? "rgba(0, 0, 0, 0.13)" : "rgba(255, 255, 255, 0.11)",
  );
  root.style.setProperty(
    "--input-bg",
    light ? "rgba(255, 255, 255, 0.55)" : "rgba(0, 0, 0, 0.28)",
  );
  root.style.setProperty(
    "--track",
    light ? "rgba(0, 0, 0, 0.15)" : "rgba(255, 255, 255, 0.16)",
  );
  root.style.setProperty("--menu-bg", light ? "#eef2f8" : "#121a24");
  root.style.setProperty(
    "--shadow",
    light ? "rgba(15, 23, 42, 0.16)" : "rgba(0, 0, 0, 0.28)",
  );
}

function applyTerminalOptions(tab: TerminalTab): void {
  const theme = THEMES[config.theme] ?? THEMES[DEFAULTS.theme];
  const term = tab.term;
  term.options.theme = xtermTheme(theme);
  term.options.fontFamily = `'${config.fontFamily}', 'JetBrainsMono Nerd Font', 'JetBrains Mono', monospace`;
  term.options.fontSize = config.fontSize;
  term.options.lineHeight = config.lineHeight;
  term.options.cursorStyle = config.cursorStyle;
  term.options.cursorBlink = config.cursorBlink;
}

function applyAll(): void {
  const theme = THEMES[config.theme] ?? THEMES[DEFAULTS.theme];
  applyChrome(theme);
  for (const tab of tabs) {
    applyTerminalOptions(tab);
    tab.refitSoon();
  }
  syncSettings();
}

let saveTimer: number | undefined;

function scheduleSave(): void {
  window.clearTimeout(saveTimer);
  saveTimer = window.setTimeout(() => {
    void invoke("save_config", { configJson: JSON.stringify(config) }).catch((err) => {
      console.warn("darky: could not save config", err);
    });
  }, 250);
}

/* ── Terminal tabs ─────────────────────────────── */

const terminalsEl = document.getElementById("terminals") as HTMLElement;
const tabsEl = document.getElementById("tabs") as HTMLElement;
const tabs: TerminalTab[] = [];
let activeTab: TerminalTab | null = null;
let tabCounter = 0;

class TerminalTab {
  readonly id: string;
  readonly pane: HTMLElement;
  readonly host: HTMLElement;
  readonly tabEl: HTMLElement;
  readonly titleEl: HTMLElement;
  readonly term: Terminal;
  readonly fit: FitAddon;
  readonly resizeObserver: ResizeObserver;
  readonly disposables: IDisposable[] = [];
  ptyId: number | null = null;
  exited = false;
  title = t("defaultTab");
  cwd: string | null = null;
  private pendingInput: string[] = [];
  private refitFrame: number | undefined;

  constructor() {
    this.id = `tab-${++tabCounter}`;

    this.tabEl = document.createElement("div");
    this.tabEl.className = "tab";
    this.tabEl.setAttribute("role", "tab");
    const folder = document.createElement("span");
    folder.className = "tab-icon";
    folder.setAttribute("aria-hidden", "true");
    this.titleEl = document.createElement("span");
    this.titleEl.className = "tab-title";
    this.titleEl.textContent = this.title;
    const close = document.createElement("button");
    close.className = "tab-close";
    close.type = "button";
    close.textContent = "✕";
    close.setAttribute("aria-label", t("closeTab"));
    close.addEventListener("click", (event) => {
      event.stopPropagation();
      closeTab(this);
    });
    this.tabEl.append(folder, this.titleEl, close);
    this.tabEl.addEventListener("click", () => selectTab(this));
    this.tabEl.addEventListener("auxclick", (event) => {
      if (event.button === 1) {
        event.preventDefault();
        closeTab(this);
      }
    });

    this.pane = document.createElement("div");
    this.pane.className = "terminal-pane";
    this.host = document.createElement("div");
    this.host.className = "terminal-host";
    this.pane.appendChild(this.host);

    const theme = THEMES[config.theme] ?? THEMES[DEFAULTS.theme];
    this.term = new Terminal({
      allowTransparency: true,
      allowProposedApi: false,
      convertEol: false,
      cursorBlink: config.cursorBlink,
      cursorStyle: config.cursorStyle,
      fontFamily: `'${config.fontFamily}', 'JetBrainsMono Nerd Font', 'JetBrains Mono', monospace`,
      fontSize: config.fontSize,
      lineHeight: config.lineHeight,
      letterSpacing: 0,
      scrollback: 10000,
      theme: xtermTheme(theme),
      windowsMode: false,
    });

    this.fit = new FitAddon();
    this.term.loadAddon(this.fit);
    this.term.loadAddon(new WebLinksAddon());

    this.term.attachCustomKeyEventHandler((event) => {
      if (event.type !== "keydown") return true;
      if (event.ctrlKey && event.shiftKey && event.code === "KeyC") {
        if (this.term.hasSelection()) {
          const selection = this.term.getSelection();
          void writeText(selection).then(() => this.term.clearSelection());
        }
        return false;
      }
      if (event.ctrlKey && event.shiftKey && event.code === "KeyV") {
        void readText()
          .then((text) => {
            if (text) this.send(text);
          })
          .catch(() => undefined);
        return false;
      }
      return true;
    });

    this.disposables.push(this.term.onData((data) => this.send(data)));

    this.resizeObserver = new ResizeObserver(() => this.refitSoon());
  }

  setTitle(title: string): void {
    this.title = title;
    this.titleEl.textContent = title;
  }

  setDirectory(path: string): void {
    const name = directoryTitle(path) || t("defaultTab");
    this.cwd = path;
    this.setTitle(name);
    this.tabEl.title = path;
  }

  async refreshCwd(): Promise<void> {
    if (this.ptyId === null) return;
    const id = this.ptyId;
    try {
      const cwd = await invoke<string>("pty_cwd", { id });
      if (this.ptyId === id && cwd && cwd !== this.cwd) {
        this.setDirectory(cwd);
      }
    } catch {
      // The shell may have just exited; the next event cleans the tab up.
    }
  }

  mount(): void {
    tabsEl.appendChild(this.tabEl);
    terminalsEl.appendChild(this.pane);
    selectTab(this);
    this.term.open(this.host);
    this.resizeObserver.observe(this.host);
    this.refit();
    this.term.focus();
    void this.spawn();
  }

  refit(): void {
    if (!this.pane.classList.contains("active")) return;
    try {
      this.fit.fit();
    } catch {
      return;
    }
    this.sendResize();
  }

  refitSoon(): void {
    if (this.refitFrame !== undefined) return;
    this.refitFrame = requestAnimationFrame(() => {
      this.refitFrame = undefined;
      this.refit();
    });
  }

  private sendResize(): void {
    if (this.ptyId === null) return;
    void invoke("resize_pty", {
      id: this.ptyId,
      cols: this.term.cols,
      rows: this.term.rows,
    }).catch(() => undefined);
  }

  private send(data: string): void {
    if (this.ptyId === null) {
      if (!this.exited) this.pendingInput.push(data);
      return;
    }
    void invoke("write_pty", { id: this.ptyId, data }).catch((err) => {
      console.warn("darky: write failed", err);
    });
  }

  private async spawn(): Promise<void> {
    const channel = new Channel<PtyEvent>();
    channel.onmessage = (event) => this.handleEvent(event);
    try {
      const spawned = await invoke<{ id: number; shell: string; cwd: string }>("spawn_pty", {
        cols: this.term.cols || 80,
        rows: this.term.rows || 24,
        shell: config.shell.trim() ? config.shell.trim() : null,
        cwd: null,
        channel,
      });
      this.ptyId = spawned.id;
      if (this.pendingInput.length > 0) {
        const pending = this.pendingInput.join("");
        this.pendingInput = [];
        this.send(pending);
      }
      this.setDirectory(spawned.cwd);
      this.refitSoon();
    } catch (err) {
      this.exited = true;
      this.term.write(`\r\n\x1b[31m${t("couldNotStartShell")}${String(err)}\x1b[0m\r\n`);
    }
  }

  private handleEvent(event: PtyEvent): void {
    if (!event || typeof event !== "object") return;
    if (event.type === "data") {
      this.term.write(decodeBase64(event.data));
      return;
    }
    if (event.type === "exit") {
      this.exited = true;
      const suffix = event.code === null ? "" : ` (${formatNumber(event.code)})`;
      this.term.write(`\r\n\x1b[2m[${t("processExited")}${suffix}]\x1b[0m\r\n`);
      if (this.ptyId !== null) {
        const id = this.ptyId;
        this.ptyId = null;
        void invoke("close_pty", { id }).catch(() => undefined);
      }
      return;
    }
    if (event.type === "error") {
      this.term.write(`\r\n\x1b[31m${event.message}\x1b[0m\r\n`);
    }
  }

  dispose(): void {
    this.resizeObserver.disconnect();
    if (this.refitFrame !== undefined) cancelAnimationFrame(this.refitFrame);
    if (this.ptyId !== null) {
      void invoke("close_pty", { id: this.ptyId }).catch(() => undefined);
      this.ptyId = null;
    }
    for (const disposable of this.disposables) disposable.dispose();
    this.term.dispose();
    this.pane.remove();
    this.tabEl.remove();
  }
}

function selectTab(tab: TerminalTab): void {
  if (!tabs.includes(tab)) return;
  activeTab = tab;
  for (const item of tabs) {
    const selected = item === tab;
    item.pane.classList.toggle("active", selected);
    item.tabEl.classList.toggle("active", selected);
    item.tabEl.setAttribute("aria-selected", String(selected));
  }
  tab.refitSoon();
  tab.term.focus();
}

function addTab(): void {
  const tab = new TerminalTab();
  tabs.push(tab);
  tab.mount();
}

function closeTab(tab: TerminalTab): void {
  const index = tabs.indexOf(tab);
  if (index < 0) return;
  const wasActive = tab === activeTab;
  tabs.splice(index, 1);
  tab.dispose();
  if (tabs.length === 0) {
    activeTab = null;
    void appWindow.close().catch(() => undefined);
    return;
  }
  if (wasActive) {
    const next = tabs[Math.min(index, tabs.length - 1)];
    selectTab(next);
  }
}

/* ── Settings UI ───────────────────────────────── */

const settingsEl = document.getElementById("settings") as HTMLElement;
const splashEl = document.getElementById("splash") as HTMLElement;
const themeGrid = document.getElementById("theme-grid") as HTMLElement;
const lookGrid = document.getElementById("look-grid") as HTMLElement;
const opacityInput = document.getElementById("opacity-input") as HTMLInputElement;
const fontFamilyInput = document.getElementById("font-family") as HTMLSelectElement;
const fontSizeInput = document.getElementById("font-size") as HTMLInputElement;
const lineHeightInput = document.getElementById("line-height") as HTMLInputElement;
const paddingInput = document.getElementById("padding") as HTMLInputElement;
const cursorStyleInput = document.getElementById("cursor-style") as HTMLSelectElement;
const cursorBlinkInput = document.getElementById("cursor-blink") as HTMLInputElement;
const shellInput = document.getElementById("shell") as HTMLInputElement;
const opacityValue = document.getElementById("opacity-value") as HTMLElement;
const fontSizeValue = document.getElementById("font-size-value") as HTMLElement;
const lineHeightValue = document.getElementById("line-height-value") as HTMLElement;
const paddingValue = document.getElementById("padding-value") as HTMLElement;

function buildThemeGrid(): void {
  themeGrid.replaceChildren();
  const entries = Object.entries(THEMES);
  const dark = entries.filter(([, theme]) => !theme.light);
  const light = entries.filter(([, theme]) => theme.light);
  for (const [id, theme] of [...dark, ...light]) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "theme-card";
    button.dataset.theme = id;
    button.title = theme.name;

    const swatches = document.createElement("span");
    swatches.className = "theme-swatches";
    for (const color of [theme.background, theme.accent, theme.palette[2], theme.foreground]) {
      const swatch = document.createElement("span");
      swatch.className = "theme-swatch";
      swatch.style.background = color;
      swatches.appendChild(swatch);
    }

    const meta = document.createElement("span");
    meta.className = "theme-meta";
    const strong = document.createElement("strong");
    strong.textContent = themeLabel(id, theme.name);
    const small = document.createElement("small");
    small.textContent = theme.light ? t("themeLight") : t("themeDark");
    meta.append(strong, small);

    button.append(swatches, meta);
    button.addEventListener("click", () => {
      config.theme = id;
      applyAll();
      scheduleSave();
    });
    themeGrid.appendChild(button);
  }
}

function buildLookGrid(): void {
  lookGrid.replaceChildren();
  for (const [id, look] of Object.entries(LOOKS)) {
    const button = document.createElement("button");
    button.type = "button";
    button.className = "look-button";
    button.dataset.look = id;
    button.title = look.description;
    const strong = document.createElement("strong");
    strong.textContent = lookLabel(id, look.name);
    const small = document.createElement("small");
    small.textContent = formatPercent(look.opacity);
    button.append(strong, small);
    button.addEventListener("click", () => {
      config.preset = id;
      config.opacity = look.opacity;
      applyAll();
      scheduleSave();
    });
    lookGrid.appendChild(button);
  }
}

function setRangeFill(input: HTMLInputElement, value: number, min: number, max: number): void {
  const pct = clamp(((value - min) / (max - min)) * 100, 0, 100);
  input.style.setProperty("--fill", `${pct}%`);
}

function findLookForOpacity(opacity: number): string {
  for (const [id, look] of Object.entries(LOOKS)) {
    if (Math.abs(look.opacity - opacity) < 0.005) return id;
  }
  return "custom";
}

function syncSettings(): void {
  for (const card of themeGrid.querySelectorAll<HTMLButtonElement>(".theme-card")) {
    const active = card.dataset.theme === config.theme;
    card.classList.toggle("active", active);
    card.setAttribute("aria-pressed", String(active));
  }
  for (const button of lookGrid.querySelectorAll<HTMLButtonElement>(".look-button")) {
    const active = button.dataset.look === config.preset;
    button.classList.toggle("active", active);
    button.setAttribute("aria-pressed", String(active));
  }
  opacityInput.value = String(config.opacity);
  opacityValue.textContent = formatPercent(config.opacity);
  if (!Array.from(fontFamilyInput.options).some((option) => option.value === config.fontFamily)) {
    const option = document.createElement("option");
    option.value = config.fontFamily;
    option.textContent = config.fontFamily;
    fontFamilyInput.appendChild(option);
  }
  fontFamilyInput.value = config.fontFamily;
  fontSizeInput.value = String(config.fontSize);
  fontSizeValue.textContent = `${formatNumber(config.fontSize)}px`;
  lineHeightInput.value = String(config.lineHeight);
  lineHeightValue.textContent = formatNumber(config.lineHeight.toFixed(2));
  paddingInput.value = String(config.padding);
  paddingValue.textContent = `${formatNumber(config.padding)}px`;
  cursorStyleInput.value = config.cursorStyle;
  cursorBlinkInput.checked = config.cursorBlink;
  shellInput.value = config.shell;
  setRangeFill(opacityInput, config.opacity, 0.6, 1);
  setRangeFill(fontSizeInput, config.fontSize, 10, 22);
  setRangeFill(lineHeightInput, config.lineHeight, 1, 1.6);
  setRangeFill(paddingInput, config.padding, 0, 28);
}

function toggleSettings(force?: boolean): void {
  const open = force ?? settingsEl.hidden;
  settingsEl.hidden = !open;
  document.getElementById("settings-toggle")?.classList.toggle("active", open);
  requestAnimationFrame(() => {
    for (const tab of tabs) tab.refitSoon();
    if (!open) activeTab?.term.focus();
  });
}

function bindSettings(): void {
  buildThemeGrid();
  buildLookGrid();

  opacityInput.addEventListener("input", () => {
    config.opacity = clamp(Number(opacityInput.value), 0.5, 1);
    config.preset = findLookForOpacity(config.opacity);
    applyAll();
    scheduleSave();
  });
  fontFamilyInput.addEventListener("change", () => {
    config.fontFamily = fontFamilyInput.value;
    applyAll();
    scheduleSave();
  });
  fontSizeInput.addEventListener("input", () => {
    config.fontSize = clamp(Number(fontSizeInput.value), 10, 22);
    applyAll();
    scheduleSave();
  });
  lineHeightInput.addEventListener("input", () => {
    config.lineHeight = clamp(Number(lineHeightInput.value), 1, 1.6);
    applyAll();
    scheduleSave();
  });
  paddingInput.addEventListener("input", () => {
    config.padding = clamp(Number(paddingInput.value), 0, 28);
    applyAll();
    scheduleSave();
  });
  cursorStyleInput.addEventListener("change", () => {
    config.cursorStyle = cursorStyleInput.value as Config["cursorStyle"];
    applyAll();
    scheduleSave();
  });
  cursorBlinkInput.addEventListener("change", () => {
    config.cursorBlink = cursorBlinkInput.checked;
    applyAll();
    scheduleSave();
  });
  shellInput.addEventListener("input", () => {
    config.shell = shellInput.value.trim();
    scheduleSave();
  });
  document.getElementById("reset-settings")?.addEventListener("click", () => {
    config = normalizeConfig({ ...DEFAULTS, splashSeen: true });
    applyAll();
    scheduleSave();
  });
  document.getElementById("settings-toggle")?.addEventListener("click", () => toggleSettings());
  document.getElementById("settings-close")?.addEventListener("click", () => toggleSettings(false));
}

/* ── App wiring ────────────────────────────────── */

function bindGlobalKeys(): void {
  document.addEventListener(
    "keydown",
    (event) => {
      if (!splashEl.hidden) return;
      const mod = event.ctrlKey || event.metaKey;
      if (event.ctrlKey && event.shiftKey && event.code === "KeyT") {
        event.preventDefault();
        addTab();
        return;
      }
      if (event.ctrlKey && event.shiftKey && event.code === "KeyW") {
        event.preventDefault();
        if (activeTab) closeTab(activeTab);
        return;
      }
      if (mod && !event.shiftKey && event.code === "Comma") {
        event.preventDefault();
        toggleSettings();
        return;
      }
      if (event.ctrlKey && event.shiftKey && (event.code === "Equal" || event.code === "NumpadAdd")) {
        event.preventDefault();
        config.fontSize = clamp(config.fontSize + 1, 10, 22);
        applyAll();
        scheduleSave();
        return;
      }
      if (event.ctrlKey && event.shiftKey && (event.code === "Minus" || event.code === "NumpadSubtract")) {
        event.preventDefault();
        config.fontSize = clamp(config.fontSize - 1, 10, 22);
        applyAll();
        scheduleSave();
        return;
      }
    },
    true,
  );
}

function bindWindowControls(): void {
  document.getElementById("new-tab")?.addEventListener("click", () => addTab());
  document.getElementById("win-min")?.addEventListener("click", () => {
    void appWindow.minimize().catch(() => undefined);
  });
  document.getElementById("win-max")?.addEventListener("click", () => {
    void appWindow.toggleMaximize().catch(() => undefined);
  });
  document.getElementById("win-close")?.addEventListener("click", () => {
    void appWindow.close().catch(() => undefined);
  });
  document.querySelector(".topbar")?.addEventListener("dblclick", (event) => {
    if ((event.target as HTMLElement).closest("button, .tab")) return;
    void appWindow.toggleMaximize().catch(() => undefined);
  });
  window.addEventListener("resize", () => activeTab?.refitSoon());
}

function showSplashIfNeeded(): void {
  if (config.splashSeen) return;
  // Mark the splash as seen before it finishes so quitting early (or a crash)
  // never shows it again on the next launch.
  config.splashSeen = true;
  scheduleSave();
  splashEl.hidden = false;
  splashEl.setAttribute("aria-hidden", "false");
  requestAnimationFrame(() => splashEl.classList.add("visible"));
  let finished = false;
  const finish = (): void => {
    if (finished) return;
    finished = true;
    splashEl.classList.remove("visible");
    splashEl.classList.add("leaving");
    window.setTimeout(() => {
      splashEl.hidden = true;
      splashEl.setAttribute("aria-hidden", "true");
      splashEl.classList.remove("leaving");
      activeTab?.term.focus();
    }, 300);
  };
  const timer = window.setTimeout(finish, 1900);
  const dismiss = (event: Event): void => {
    event.preventDefault();
    window.clearTimeout(timer);
    finish();
  };
  splashEl.addEventListener("click", dismiss, { once: true });
  window.addEventListener("keydown", dismiss, { once: true, capture: true });
  window.addEventListener("pointerdown", dismiss, { once: true, capture: true });
}

function refreshAllCwd(): void {
  for (const tab of tabs) void tab.refreshCwd();
}

async function loadConfig(): Promise<void> {
  try {
    const raw = await invoke<string | null>("load_config");
    if (raw) {
      const parsed = JSON.parse(raw) as Partial<Config>;
      config = normalizeConfig(parsed);
    }
  } catch (err) {
    console.warn("darky: could not load config", err);
    config = normalizeConfig(DEFAULTS);
  }
}

async function start(): Promise<void> {
  applyLanguage();
  await loadConfig();
  bindSettings();
  bindGlobalKeys();
  bindWindowControls();
  applyAll();
  addTab();
  showSplashIfNeeded();
  window.setInterval(refreshAllCwd, 450);
  window.addEventListener("focus", refreshAllCwd);
  await document.fonts.ready.catch(() => undefined);
  for (const tab of tabs) tab.refitSoon();
}

void start();
