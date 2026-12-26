// 桌面关闭前保存的网页端：登记保存器、flushAll、installCloseGuard。

export interface Flushable {
  readonly hasUnsaved: boolean;
  flush(): Promise<void>;
}

const live = new Set<Flushable>();

export function registerSaver(saver: Flushable): () => void {
  live.add(saver);
  return () => {
    live.delete(saver);
  };
}

export type CloseResult = { ok: true } | { ok: false; message: string };

export async function flushAll(timeoutMs = 8000): Promise<CloseResult> {
  const pending = Array.from(live).filter((s) => s.hasUnsaved);
  let timer: ReturnType<typeof setTimeout> | null = null;
  const timeout = new Promise<"timeout">((resolve) => {
    timer = setTimeout(() => resolve("timeout"), timeoutMs);
  });
  const done = Promise.allSettled(pending.map((s) => s.flush())).then(() => "done" as const);
  const result = await Promise.race([done, timeout]);
  if (timer !== null) clearTimeout(timer);
  if (result === "timeout") {
    return { ok: false, message: "保存超时，内容还没有写入" };
  }
  const remaining = Array.from(live).filter((s) => s.hasUnsaved).length;
  if (remaining > 0) {
    return {
      ok: false,
      message: `有 ${remaining} 个页面的修改没能保存（服务没有响应，或页面处于冲突状态）`,
    };
  }
  return { ok: true };
}

export function installCloseGuard(target: Window = window): void {
  target.__pureNoteCloseResult = null;
  target.__pureNoteBeginClose = () => {
    target.__pureNoteCloseResult = null;
    flushAll()
      .then((result) => {
        target.__pureNoteCloseResult = result;
      })
      .catch((e: unknown) => {
        target.__pureNoteCloseResult = {
          ok: false,
          message: e instanceof Error ? e.message : String(e),
        };
      });
  };
}

export function resetForTest(): void {
  live.clear();
}
