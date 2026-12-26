// 搜索请求的防抖、取消与选择移动。

import type { SearchHit } from "../api/client";

export type SearchState =
  | { status: "idle" }
  | { status: "loading"; query: string; previous: SearchHit[] | null }
  | { status: "done"; query: string; hits: SearchHit[] }
  | { status: "error"; query: string; message: string };

export type SearchFn = (query: string, signal: AbortSignal) => Promise<SearchHit[]>;

export class Searcher {
  private timer: unknown = null;
  private seq = 0;
  private controller: AbortController | null = null;
  private previous: SearchHit[] | null = null;
  private disposed = false;
  private readonly delayMs: number;
  private readonly setTimer: (fn: () => void, ms: number) => unknown;
  private readonly clearTimer: (id: unknown) => void;

  constructor(
    private readonly search: SearchFn,
    private readonly onState: (state: SearchState) => void,
    opts: { delayMs?: number; setTimer?: (fn: () => void, ms: number) => unknown; clearTimer?: (id: unknown) => void } = {},
  ) {
    this.delayMs = opts.delayMs ?? 120;
    this.setTimer = opts.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
    this.clearTimer = opts.clearTimer ?? ((id) => clearTimeout(id as ReturnType<typeof setTimeout>));
  }

  input(query: string): void {
    if (this.disposed) return;
    this.seq += 1;
    const seq = this.seq;
    if (this.timer !== null) {
      this.clearTimer(this.timer);
      this.timer = null;
    }
    this.controller?.abort();
    this.controller = null;
    if (!query.trim()) {
      this.previous = null;
      this.onState({ status: "idle" });
      return;
    }
    this.onState({ status: "loading", query, previous: this.previous });
    this.timer = this.setTimer(() => {
      this.timer = null;
      void this.run(query, seq);
    }, this.delayMs);
  }

  private async run(query: string, seq: number): Promise<void> {
    if (this.disposed || seq !== this.seq) return;
    const controller = new AbortController();
    this.controller = controller;
    try {
      const hits = await this.search(query, controller.signal);
      if (this.disposed || seq !== this.seq) return;
      this.previous = hits;
      this.onState({ status: "done", query, hits });
    } catch (error) {
      if (this.disposed || seq !== this.seq) return;
      if (controller.signal.aborted) return;
      this.onState({
        status: "error",
        query,
        message: error instanceof Error ? error.message : String(error),
      });
    } finally {
      if (this.controller === controller) this.controller = null;
    }
  }

  dispose(): void {
    this.disposed = true;
    if (this.timer !== null) this.clearTimer(this.timer);
    this.timer = null;
    this.controller?.abort();
    this.controller = null;
  }
}

export function clampSelection(selected: number, length: number): number {
  if (length <= 0) return 0;
  return Math.min(Math.max(selected, 0), length - 1);
}

export function moveSelection(selected: number, delta: number, length: number): number {
  if (length <= 0) return 0;
  return (((selected + delta) % length) + length) % length;
}
