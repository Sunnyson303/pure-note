// 自动保存状态机：500ms 防抖、700ms 最长等待、单请求在途、409/离线处理。

import { ConflictError, NetworkError, type Page } from "../api/client";
import type { Flushable } from "./closeGuard";

export interface Draft {
  title?: string;
  content?: string;
  plain_text?: string;
  icon?: string;
  cover?: string;
  props?: string;
}

export type SaveStatus = "saved" | "dirty" | "saving" | "offline" | "conflict" | "error";

export interface AutosaverOptions {
  save(draft: Draft, baseVersion: number): Promise<Page>;
  delayMs?: number;
  maxWaitMs?: number;
  retryMs?: number;
  onStatus?(status: SaveStatus, detail?: string): void;
  onSaved?(page: Page): void;
  persistDraft?(draft: Draft | null, baseVersion: number): void;
  setTimer?(fn: () => void, ms: number): unknown;
  clearTimer?(id: unknown): void;
  now?(): number;
}

export class Autosaver implements Flushable {
  pending: Draft | null = null;
  version: number;
  private inflight = false;
  private current: Promise<void> | null = null;
  private timer: unknown = null;
  private dirtySince: number | null = null;
  private status: SaveStatus = "saved";
  private disposed = false;
  private readonly delayMs: number;
  private readonly maxWaitMs: number;
  private readonly retryMs: number;

  constructor(initialVersion: number, private readonly opts: AutosaverOptions) {
    this.version = initialVersion;
    this.delayMs = opts.delayMs ?? 500;
    this.maxWaitMs = opts.maxWaitMs ?? 700;
    this.retryMs = opts.retryMs ?? 3000;
  }

  get currentStatus(): SaveStatus {
    return this.status;
  }

  get baseVersion(): number {
    return this.version;
  }

  get hasUnsaved(): boolean {
    return this.pending !== null || this.inflight;
  }

  private now(): number {
    return this.opts.now ? this.opts.now() : Date.now();
  }

  private scheduleTimer(fn: () => void, ms: number): unknown {
    return this.opts.setTimer ? this.opts.setTimer(fn, ms) : setTimeout(fn, ms);
  }

  private cancelTimer(): void {
    if (this.timer !== null) {
      if (this.opts.clearTimer) this.opts.clearTimer(this.timer);
      else clearTimeout(this.timer as ReturnType<typeof setTimeout>);
      this.timer = null;
    }
  }

  private setStatus(status: SaveStatus, detail?: string): void {
    this.status = status;
    this.opts.onStatus?.(status, detail);
  }

  private schedule(ms: number): void {
    this.cancelTimer();
    this.timer = this.scheduleTimer(() => {
      this.timer = null;
      this.start();
    }, Math.max(0, ms));
  }

  edit(change: Draft): void {
    if (this.disposed) return;
    this.pending = { ...(this.pending ?? {}), ...change };
    this.opts.persistDraft?.(this.pending, this.version);
    if (this.status === "conflict") return;
    const now = this.now();
    if (this.dirtySince === null) this.dirtySince = now;
    this.setStatus("dirty");
    const wait = Math.min(this.delayMs, this.dirtySince + this.maxWaitMs - now);
    this.schedule(wait);
  }

  private start(): void {
    if (this.disposed || this.inflight || !this.pending || this.status === "conflict") return;
    const draft = this.pending;
    this.pending = null;
    this.dirtySince = null;
    this.inflight = true;
    this.setStatus("saving");
    const task = (async () => {
      try {
        const page = await this.opts.save(draft, this.version);
        this.version = page.version;
        this.opts.onSaved?.(page);
        if (this.pending !== null) {
          this.opts.persistDraft?.(this.pending, this.version);
          this.setStatus("dirty");
          this.schedule(0);
        } else {
          this.opts.persistDraft?.(null, this.version);
          this.setStatus("saved");
        }
      } catch (error) {
        this.pending = { ...draft, ...(this.pending ?? {}) };
        this.opts.persistDraft?.(this.pending, this.version);
        if (error instanceof ConflictError) {
          this.setStatus("conflict", String(error.currentVersion));
        } else if (error instanceof NetworkError) {
          this.setStatus("offline");
          this.schedule(this.retryMs);
        } else {
          this.setStatus("error");
        }
      } finally {
        this.inflight = false;
        this.current = null;
      }
    })();
    this.current = task;
  }

  async flush(): Promise<void> {
    this.cancelTimer();
    for (;;) {
      if (this.current) await this.current;
      if (this.disposed) return;
      if (this.status === "conflict") return;
      if (!this.pending) return;
      this.cancelTimer();
      this.start();
      if (!this.current) return;
      await this.current;
      if (["conflict", "offline", "error"].includes(this.status)) return;
      if (!this.pending) return;
    }
  }

  restoreConflict(draft: Draft, draftBase: number, serverVersion: number): void {
    this.cancelTimer();
    this.pending = { ...draft };
    this.version = draftBase;
    this.opts.persistDraft?.(this.pending, draftBase);
    this.setStatus("conflict", String(serverVersion));
  }

  async resolveOverwrite(serverVersion: number): Promise<void> {
    this.version = serverVersion;
    if (!this.pending) {
      this.setStatus("saved");
      return;
    }
    this.dirtySince = this.now();
    this.setStatus("dirty");
    await this.flush();
  }

  discardPending(serverPage: Page): void {
    this.pending = null;
    this.version = serverPage.version;
    this.opts.persistDraft?.(null, this.version);
    this.opts.onSaved?.(serverPage);
    this.setStatus("saved");
  }

  takePending(): Draft | null {
    return this.pending;
  }

  dispose(): void {
    this.disposed = true;
    this.cancelTimer();
  }
}
