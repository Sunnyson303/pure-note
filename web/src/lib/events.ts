// 标签页标识与 SSE 订阅：解析不可信输入、忽略自己的事件、150ms 合并树刷新、退避重连。

export const CLIENT_HEADER = "X-Pure-Note-Client";

function randomClientId(): string {
  const bytes = new Uint8Array(12);
  if (typeof crypto !== "undefined" && crypto.getRandomValues) {
    crypto.getRandomValues(bytes);
  } else {
    for (let i = 0; i < bytes.length; i += 1) bytes[i] = Math.floor(Math.random() * 256);
  }
  return Array.from(bytes, (b) => b.toString(16).padStart(2, "0")).join("");
}

export const CLIENT_ID: string = randomClientId();

export type Change =
  | { seq: number; kind: "page"; id: string; version: number; tree: boolean; origin: string | null }
  | { seq: number; kind: "tree"; id?: string; origin: string | null }
  | { seq: number; kind: "reset"; origin: string | null };

function isObject(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null;
}

export function parseChange(data: string): Change | null {
  let raw: unknown;
  try {
    raw = JSON.parse(data);
  } catch {
    return null;
  }
  if (!isObject(raw)) return null;
  const seq = raw.seq;
  if (typeof seq !== "number" || !Number.isFinite(seq)) return null;
  const origin = typeof raw.origin === "string" ? raw.origin : null;
  if (raw.kind === "page") {
    if (typeof raw.id !== "string" || typeof raw.version !== "number" || typeof raw.tree !== "boolean") return null;
    return { seq, kind: "page", id: raw.id, version: raw.version, tree: raw.tree, origin };
  }
  if (raw.kind === "tree") {
    if (raw.id !== undefined && typeof raw.id !== "string") return null;
    const out: Change = { seq, kind: "tree", origin };
    if (typeof raw.id === "string") out.id = raw.id;
    return out;
  }
  if (raw.kind === "reset") {
    return { seq, kind: "reset", origin };
  }
  return null;
}

export interface SubscribeHandlers {
  onTree(): void;
  onPage(id: string, version: number): void;
  onTreeItem(id: string): void;
  onReset(): void;
  onResync(): void;
}

export interface EventSourceLike {
  addEventListener(type: string, listener: (event: { data?: string }) => void): void;
  close(): void;
  readonly readyState: number;
}

export interface SubscribeOptions {
  debounceMs?: number;
  clientId?: string;
  create?: (url: string) => EventSourceLike;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (id: unknown) => void;
}

export function subscribe(handlers: SubscribeHandlers, opts: SubscribeOptions = {}): () => void {
  const debounceMs = opts.debounceMs ?? 150;
  const clientId = opts.clientId ?? CLIENT_ID;
  const create = opts.create ?? ((url: string) => new EventSource(url) as unknown as EventSourceLike);
  const setTimer = opts.setTimer ?? ((fn: () => void, ms: number) => setTimeout(fn, ms));
  const clearTimer = opts.clearTimer ?? ((id: unknown) => clearTimeout(id as ReturnType<typeof setTimeout>));

  let stopped = false;
  let source: EventSourceLike | null = null;
  let gotHello = false;
  let failed = false;
  let failures = 0;
  let treeTimer: unknown = null;
  let retryTimer: unknown = null;

  const scheduleTree = () => {
    if (treeTimer !== null) return;
    treeTimer = setTimer(() => {
      treeTimer = null;
      if (!stopped) handlers.onTree();
    }, debounceMs);
  };

  const connect = () => {
    if (stopped) return;
    const src = create("/api/v1/events");
    source = src;
    src.addEventListener("hello", () => {
      if (stopped || src !== source) return;
      failures = 0;
      if (gotHello && failed) handlers.onResync();
      gotHello = true;
      failed = false;
    });
    src.addEventListener("resync", () => {
      if (stopped || src !== source) return;
      handlers.onResync();
    });
    src.addEventListener("change", (event) => {
      if (stopped || src !== source) return;
      const change = parseChange(event.data ?? "");
      if (!change) return;
      if (change.origin === clientId) return;
      if (change.kind === "reset") {
        handlers.onReset();
      } else if (change.kind === "page") {
        handlers.onPage(change.id, change.version);
        if (change.tree) scheduleTree();
      } else {
        if (change.id !== undefined) handlers.onTreeItem(change.id);
        scheduleTree();
      }
    });
    src.addEventListener("error", () => {
      if (stopped || src !== source) return;
      failed = true;
      if (src.readyState === 2) {
        try {
          src.close();
        } catch {
          // 忽略
        }
        const wait = Math.min(30000, 1000 * 2 ** failures);
        failures += 1;
        retryTimer = setTimer(() => {
          retryTimer = null;
          connect();
        }, wait);
      }
    });
  };

  connect();

  return () => {
    stopped = true;
    if (treeTimer !== null) clearTimer(treeTimer);
    if (retryTimer !== null) clearTimer(retryTimer);
    treeTimer = null;
    retryTimer = null;
    if (source) {
      try {
        source.close();
      } catch {
        // 忽略
      }
      source = null;
    }
  };
}
