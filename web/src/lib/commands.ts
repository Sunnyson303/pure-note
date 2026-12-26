// 应用命令白名单、菜单/按键去重 gate 与快捷键判定。

export const COMMANDS = ["new-page", "search", "settings"] as const;
export type Command = (typeof COMMANDS)[number];
export type CommandSource = "key" | "menu";
export type CommandHandler = () => void;

const handlers = new Map<Command, CommandHandler>();

export function isCommand(value: unknown): value is Command {
  return typeof value === "string" && (COMMANDS as readonly string[]).includes(value);
}

export function registerCommands(next: Partial<Record<Command, CommandHandler>>): () => void {
  handlers.clear();
  for (const name of COMMANDS) {
    const fn = next[name];
    if (fn) handlers.set(name, fn);
  }
  return () => {
    handlers.clear();
  };
}

export const GATE_MS = 300;
const lastRun = new Map<string, { at: number; source: CommandSource }>();

export function gate(name: string, source: CommandSource, now: number = Date.now()): boolean {
  const last = lastRun.get(name);
  const dup = !!last && last.source !== source && now - last.at >= 0 && now - last.at < GATE_MS;
  if (dup) return false;
  lastRun.set(name, { at: now, source });
  return true;
}

export function resetGate(): void {
  lastRun.clear();
}

export function runCommand(name: string, source: CommandSource = "menu"): boolean {
  if (!isCommand(name)) return false;
  const handler = handlers.get(name);
  if (!handler) return false;
  if (!gate(name, source)) return true;
  handler();
  return true;
}

export function installCommandBridge(): void {
  window.__pureNoteCommand = (name: string) => runCommand(name, "menu");
}

export function isDesktopShell(): boolean {
  return typeof window !== "undefined" && window.__PURE_NOTE_DESKTOP__ === true;
}

interface ShortcutEvent {
  isComposing?: boolean;
  key: string;
  code?: string;
  metaKey?: boolean;
  ctrlKey?: boolean;
  altKey?: boolean;
  shiftKey?: boolean;
}

export function isNewPageShortcut(e: ShortcutEvent, desktop: boolean): boolean {
  if (e.isComposing) return false;
  if (e.shiftKey) return false;
  if (!e.metaKey && !e.ctrlKey) return false;
  const isN = e.code === "KeyN" || e.key.toLowerCase() === "n";
  if (!isN) return false;
  return desktop ? !e.altKey : !!e.altKey;
}

export function isSearchShortcut(e: ShortcutEvent): boolean {
  if (e.isComposing) return false;
  if (!e.metaKey || e.ctrlKey || e.altKey || e.shiftKey) return false;
  return e.code === "KeyK" || e.key.toLowerCase() === "k";
}
