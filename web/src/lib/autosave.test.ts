import { describe, expect, it } from "vitest";
import { ConflictError, NetworkError, type Page } from "../api/client";
import { Autosaver } from "./autosave";
import type { Draft, SaveStatus } from "./autosave";

function makeClock() {
  const state = { now: 0, seq: 1, timers: new Map<number, { at: number; fn: () => void }>() };
  const flush = async () => {
    for (let i = 0; i < 40; i += 1) await Promise.resolve();
  };
  const setTimer = (fn: () => void, ms: number) => {
    const id = state.seq++;
    state.timers.set(id, { at: state.now + ms, fn });
    return id;
  };
  const clearTimer = (id: unknown) => {
    state.timers.delete(id as number);
  };
  const advance = async (ms: number) => {
    const target = state.now + ms;
    for (;;) {
      let next: [number, { at: number; fn: () => void }] | null = null;
      for (const entry of state.timers) {
        if (entry[1].at <= target && (!next || entry[1].at < next[1].at)) next = entry;
      }
      if (!next) break;
      state.timers.delete(next[0]);
      state.now = next[1].at;
      next[1].fn();
      await flush();
    }
    state.now = target;
  };
  return { setTimer, clearTimer, advance, flush, now: () => state.now };
}

function page(version: number): Page {
  return {
    id: "p",
    parent_id: null,
    title: "t",
    icon: null,
    cover: null,
    is_favorite: false,
    version,
    content: "{}",
    created_at: 0,
    updated_at: 0,
    has_board: false,
    props: null,
  };
}

function setup(initialVersion = 1) {
  const clock = makeClock();
  const statuses: SaveStatus[] = [];
  const drafts: (Draft | null)[] = [];
  const saves: { draft: Draft; base: number }[] = [];
  const queue: Array<(value: Page) => void> = [];
  const rejecters: Array<(reason: unknown) => void> = [];
  const saver = new Autosaver(initialVersion, {
    save: (draft, base) => {
      saves.push({ draft, base });
      return new Promise<Page>((resolve, reject) => {
        queue.push(resolve);
        rejecters.push(reject);
      });
    },
    onStatus: (status) => statuses.push(status),
    persistDraft: (draft) => drafts.push(draft),
    setTimer: clock.setTimer,
    clearTimer: clock.clearTimer,
    now: clock.now,
  });
  return { clock, saver, statuses, drafts, saves, queue, rejecters };
}

describe("Autosaver", () => {
  it("500ms 防抖：停手后保存一次，合并期间的字段", async () => {
    const { clock, saver, saves } = setup();
    saver.edit({ title: "a" });
    saver.edit({ title: "ab" });
    await clock.advance(499);
    expect(saves).toHaveLength(0);
    await clock.advance(1);
    expect(saves).toHaveLength(1);
    expect(saves[0]).toEqual({ draft: { title: "ab" }, base: 1 });
  });

  it("持续输入时 700ms 最长等待一定会发一次", async () => {
    const { clock, saver, saves } = setup();
    saver.edit({ title: "a" });
    await clock.advance(300);
    saver.edit({ title: "ab" });
    await clock.advance(399);
    expect(saves).toHaveLength(0);
    await clock.advance(1);
    expect(saves).toHaveLength(1);
  });

  it("成功以服务端版本为下次基准并清理草稿", async () => {
    const { clock, saver, queue, drafts, statuses } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    queue.shift()!(page(2));
    await clock.flush();
    expect(saver.baseVersion).toBe(2);
    expect(saver.currentStatus).toBe("saved");
    expect(saver.hasUnsaved).toBe(false);
    expect(drafts[drafts.length - 1]).toBeNull();
    expect(statuses).toContain("saving");
  });

  it("409 进入冲突，之后 edit 只累积不自动保存", async () => {
    const { clock, saver, queue, rejecters, saves } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    rejecters.shift()!(new ConflictError("conflict", 5));
    await clock.flush();
    expect(saver.currentStatus).toBe("conflict");
    saver.edit({ content: "new" });
    await clock.advance(10000);
    expect(saves).toHaveLength(1);
    expect(saver.pending).toEqual({ title: "a", content: "new" });
    queue.length = 0;
  });

  it("网络错误进入 offline 并在 3s 后重试", async () => {
    const { clock, saver, rejecters, saves } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    rejecters.shift()!(new NetworkError());
    await clock.flush();
    expect(saver.currentStatus).toBe("offline");
    await clock.advance(2999);
    expect(saves).toHaveLength(1);
    await clock.advance(1);
    expect(saves).toHaveLength(2);
  });

  it("其他错误为 error，不自动重试，下一次编辑再试", async () => {
    const { clock, saver, rejecters, saves } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    rejecters.shift()!(new Error("boom"));
    await clock.flush();
    expect(saver.currentStatus).toBe("error");
    await clock.advance(10000);
    expect(saves).toHaveLength(1);
    saver.edit({ title: "b" });
    await clock.advance(500);
    expect(saves).toHaveLength(2);
    expect(saves[1]!.draft).toEqual({ title: "b" });
  });

  it("in-flight 期间的新编辑合并到下一次", async () => {
    const { clock, saver, queue, saves } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    expect(saves).toHaveLength(1);
    saver.edit({ content: "x" });
    queue.shift()!(page(2));
    await clock.flush();
    await clock.advance(0);
    expect(saves).toHaveLength(2);
    expect(saves[1]).toEqual({ draft: { content: "x" }, base: 2 });
  });

  it("flush 会等在途保存结束并继续保存期间新增的内容", async () => {
    const { clock, saver, queue } = setup();
    saver.edit({ title: "a" });
    await clock.advance(500);
    saver.edit({ title: "b" });
    const flushed = saver.flush();
    queue.shift()!(page(2));
    await clock.flush();
    await clock.advance(0);
    expect(saver.currentStatus).toBe("saving");
    queue.shift()!(page(3));
    await flushed;
    expect(saver.baseVersion).toBe(3);
    expect(saver.hasUnsaved).toBe(false);
  });

  it("flush 在冲突时直接返回且 hasUnsaved 保持", async () => {
    const { saver } = setup();
    saver.restoreConflict({ title: "mine" }, 1, 3);
    expect(saver.currentStatus).toBe("conflict");
    await saver.flush();
    expect(saver.hasUnsaved).toBe(true);
    expect(saver.baseVersion).toBe(1);
  });

  it("restoreConflict 保持旧基准版本，resolveOverwrite 用新版本重试", async () => {
    const { clock, saver, saves, statuses, queue } = setup();
    saver.restoreConflict({ title: "mine" }, 1, 3);
    await clock.advance(5000);
    expect(saves).toHaveLength(0);
    const overwrite = saver.resolveOverwrite(3);
    await clock.flush();
    expect(saves).toHaveLength(1);
    expect(saves[0]!.base).toBe(3);
    expect(statuses).toContain("saving");
    queue.shift()!(page(4));
    await overwrite;
  });

  it("discardPending 丢弃待保存并采用服务端版本", async () => {
    const { saver } = setup();
    saver.restoreConflict({ title: "mine" }, 1, 3);
    saver.discardPending(page(3));
    expect(saver.currentStatus).toBe("saved");
    expect(saver.pending).toBeNull();
    expect(saver.baseVersion).toBe(3);
  });

  it("takePending 返回当前待保存内容", () => {
    const { saver } = setup();
    saver.edit({ title: "a" });
    expect(saver.takePending()).toEqual({ title: "a" });
  });

  it("dispose 后 edit 被忽略", () => {
    const { saver } = setup();
    saver.dispose();
    saver.edit({ title: "a" });
    expect(saver.pending).toBeNull();
  });
});
