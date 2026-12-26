import { describe, expect, it } from "vitest";
import type { SearchHit } from "../api/client";
import { Searcher, clampSelection, moveSelection } from "./searcher";
import type { SearchState } from "./searcher";

function hit(id: string): SearchHit {
  return {
    page_id: id,
    title: id,
    icon: null,
    updated_at: 0,
    path: [],
    title_pieces: [],
    snippet: [],
  };
}

function makeClock() {
  const state = { now: 0, seq: 1, timers: new Map<number, { at: number; fn: () => void }>() };
  return {
    setTimer: (fn: () => void, ms: number) => {
      const id = state.seq++;
      state.timers.set(id, { at: state.now + ms, fn });
      return id;
    },
    clearTimer: (id: unknown) => {
      state.timers.delete(id as number);
    },
    advance(ms: number) {
      state.now += ms;
      for (const [id, timer] of [...state.timers]) {
        if (timer.at <= state.now) {
          state.timers.delete(id);
          timer.fn();
        }
      }
    },
  };
}

const flush = async () => {
  for (let i = 0; i < 20; i += 1) await Promise.resolve();
};

describe("Searcher", () => {
  it("120ms 防抖、取消旧请求、按序号丢弃迟到结果", async () => {
    const clock = makeClock();
    const states: SearchState[] = [];
    const calls: { q: string; signal: AbortSignal; resolve: (hits: SearchHit[]) => void }[] = [];
    const searcher = new Searcher(
      (q, signal) =>
        new Promise<SearchHit[]>((resolve) => {
          calls.push({ q, signal, resolve });
        }),
      (s) => states.push(s),
      { setTimer: clock.setTimer, clearTimer: clock.clearTimer },
    );
    searcher.input("a");
    clock.advance(100);
    searcher.input("ab");
    clock.advance(120);
    expect(calls).toHaveLength(1);
    expect(calls[0]!.q).toBe("ab");
    searcher.input("abc");
    expect(calls[0]!.signal.aborted).toBe(true);
    clock.advance(120);
    expect(calls).toHaveLength(2);
    calls[1]!.resolve([hit("second")]);
    await flush();
    expect(states[states.length - 1]).toEqual({ status: "done", query: "abc", hits: [hit("second")] });
    calls[0]!.resolve([hit("old")]);
    await flush();
    expect(states[states.length - 1]).toEqual({ status: "done", query: "abc", hits: [hit("second")] });
  });

  it("空输入立即回到 idle", () => {
    const states: SearchState[] = [];
    const searcher = new Searcher(async () => [], (s) => states.push(s));
    searcher.input("   ");
    expect(states[states.length - 1]).toEqual({ status: "idle" });
    searcher.dispose();
  });

  it("loading 带上次结果 previous，搜索失败进入 error", async () => {
    const clock = makeClock();
    const states: SearchState[] = [];
    let reject: ((e: Error) => void) | null = null;
    const searcher = new Searcher(
      (q) =>
        q === "bad"
          ? new Promise<SearchHit[]>((_, rej) => {
              reject = rej;
            })
          : Promise.resolve([hit("one")]),
      (s) => states.push(s),
      { setTimer: clock.setTimer, clearTimer: clock.clearTimer },
    );
    searcher.input("good");
    clock.advance(120);
    await flush();
    searcher.input("bad");
    const loading = states[states.length - 1]!;
    expect(loading.status).toBe("loading");
    if (loading.status === "loading") expect(loading.previous).toEqual([hit("one")]);
    clock.advance(120);
    reject!(new Error("搜索失败"));
    await flush();
    expect(states[states.length - 1]).toMatchObject({ status: "error", message: "搜索失败" });
  });
});

describe("选择移动", () => {
  it("clampSelection 与 moveSelection", () => {
    expect(clampSelection(5, 3)).toBe(2);
    expect(clampSelection(-1, 3)).toBe(0);
    expect(clampSelection(0, 0)).toBe(0);
    expect(moveSelection(2, 1, 3)).toBe(0);
    expect(moveSelection(0, -1, 3)).toBe(2);
    expect(moveSelection(0, 1, 0)).toBe(0);
  });
});
