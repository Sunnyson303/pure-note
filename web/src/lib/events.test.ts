import { describe, expect, it } from "vitest";
import { parseChange, subscribe } from "./events";
import type { EventSourceLike, SubscribeHandlers } from "./events";

class FakeES implements EventSourceLike {
  readyState = 1;
  listeners = new Map<string, ((e: { data?: string }) => void)[]>();
  closed = false;
  addEventListener(type: string, listener: (event: { data?: string }) => void): void {
    const list = this.listeners.get(type) ?? [];
    list.push(listener);
    this.listeners.set(type, list);
  }
  close(): void {
    this.closed = true;
  }
  emit(type: string, data = ""): void {
    for (const fn of this.listeners.get(type) ?? []) fn({ data });
  }
}

function setup() {
  const sources: FakeES[] = [];
  const timers = new Map<number, { at: number; fn: () => void }>();
  let seq = 1;
  let now = 0;
  const calls = { tree: 0, page: [] as [string, number][], treeItem: [] as string[], reset: 0, resync: 0 };
  const handlers: SubscribeHandlers = {
    onTree: () => calls.tree++,
    onPage: (id, version) => calls.page.push([id, version]),
    onTreeItem: (id) => calls.treeItem.push(id),
    onReset: () => calls.reset++,
    onResync: () => calls.resync++,
  };
  const stop = subscribe(handlers, {
    clientId: "me",
    create: () => {
      const es = new FakeES();
      sources.push(es);
      return es;
    },
    setTimer: (fn, ms) => {
      const id = seq++;
      timers.set(id, { at: now + ms, fn });
      return id;
    },
    clearTimer: (id) => timers.delete(id as number),
  });
  const advance = (ms: number) => {
    now += ms;
    for (const [id, timer] of [...timers]) {
      if (timer.at <= now) {
        timers.delete(id);
        timer.fn();
      }
    }
  };
  return { sources, calls, advance, stop, timers };
}

describe("parseChange", () => {
  it("接受三种合法事件", () => {
    expect(parseChange('{"seq":1,"kind":"page","id":"x","version":2,"tree":true,"origin":null}')).toEqual({
      seq: 1, kind: "page", id: "x", version: 2, tree: true, origin: null,
    });
    expect(parseChange('{"seq":2,"kind":"tree","origin":"t"}')).toEqual({ seq: 2, kind: "tree", origin: "t" });
    expect(parseChange('{"seq":3,"kind":"reset","origin":null}')).toEqual({ seq: 3, kind: "reset", origin: null });
  });

  it("不合法结构返回 null", () => {
    for (const raw of ["", "not json", "[]", '{"seq":1,"kind":"nope"}', '{"seq":1,"kind":"page","id":"x"}', '{"seq":"1","kind":"tree"}', '{"seq":1,"kind":"tree","id":3}']) {
      expect(parseChange(raw)).toBeNull();
    }
  });
});

describe("subscribe", () => {
  it("忽略 origin 为自己的事件，自己触发的 page/tree 不处理", () => {
    const { sources, calls } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.emit("change", '{"seq":1,"kind":"page","id":"p","version":2,"tree":true,"origin":"me"}');
    sources[0]!.emit("change", '{"seq":2,"kind":"tree","id":"q","origin":"me"}');
    expect(calls.page).toEqual([]);
    expect(calls.tree).toBe(0);
  });

  it("page 事件回调 onPage，tree 为真时合并刷新树", () => {
    const { sources, calls, advance } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.emit("change", '{"seq":1,"kind":"page","id":"p","version":3,"tree":true,"origin":"other"}');
    sources[0]!.emit("change", '{"seq":2,"kind":"tree","id":"q","origin":null}');
    expect(calls.page).toEqual([["p", 3]]);
    expect(calls.treeItem).toEqual(["q"]);
    expect(calls.tree).toBe(0);
    advance(150);
    expect(calls.tree).toBe(1);
  });

  it("不合法或无关事件被丢弃", () => {
    const { sources, calls, advance } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.emit("change", "bad");
    sources[0]!.emit("change", '{"seq":1,"kind":"reset","origin":"me"}');
    advance(1000);
    expect(calls.reset).toBe(0);
    expect(calls.tree).toBe(0);
  });

  it("reset 事件触发 onReset（不是自己触发的）", () => {
    const { sources, calls } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.emit("change", '{"seq":1,"kind":"reset","origin":null}');
    expect(calls.reset).toBe(1);
  });

  it("重连后的 hello 触发 onResync，第一次不会", () => {
    const { sources, calls, advance } = setup();
    sources[0]!.emit("hello", "0");
    expect(calls.resync).toBe(0);
    sources[0]!.readyState = 2;
    sources[0]!.emit("error");
    expect(sources.length).toBe(1);
    advance(1000);
    expect(sources.length).toBe(2);
    sources[1]!.emit("hello", "9");
    expect(calls.resync).toBe(1);
  });

  it("退避重连的等待时间按 2 的幂增长，上限 30 秒", () => {
    const { sources, advance } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.readyState = 2;
    sources[0]!.emit("error");
    advance(999);
    expect(sources.length).toBe(1);
    advance(1);
    expect(sources.length).toBe(2);
    sources[1]!.readyState = 2;
    sources[1]!.emit("error");
    advance(1999);
    expect(sources.length).toBe(2);
    advance(1);
    expect(sources.length).toBe(3);
  });

  it("服务端 resync 触发 onResync", () => {
    const { sources, calls } = setup();
    sources[0]!.emit("hello", "0");
    sources[0]!.emit("resync");
    expect(calls.resync).toBe(1);
  });

  it("取消订阅会关闭连接", () => {
    const { sources, stop } = setup();
    stop();
    expect(sources[0]!.closed).toBe(true);
  });
});
