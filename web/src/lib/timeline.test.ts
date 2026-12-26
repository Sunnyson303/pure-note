import { describe, expect, it } from "vitest";
import {
  NO_STATUS,
  SCALES,
  STATUS_OPTIONS,
  addMonths,
  alignStart,
  buildView,
  dateParts,
  formatDay,
  groupRows,
  monthGrid,
  parseDay,
  parseProps,
  place,
  serializeProps,
  setDate,
  shiftStart,
  startCentered,
  today,
  weekdayName,
} from "./timeline";

describe("日期工具", () => {
  it("parseDay 校验真实日期与年份范围", () => {
    expect(parseDay("2024-02-29")).not.toBeNull();
    expect(parseDay("2023-02-29")).toBeNull();
    expect(parseDay("1899-12-31")).toBeNull();
    expect(parseDay("2024-1-01")).toBeNull();
    expect(formatDay(parseDay("2024-02-29")!)).toBe("2024-02-29");
  });

  it("today 使用本地日期并转换回天序号", () => {
    const d = new Date(2026, 11, 26, 23, 30);
    expect(formatDay(today(d))).toBe("2026-12-26");
  });

  it("weekdayName 与 addMonths 正确", () => {
    expect(weekdayName(parseDay("2026-12-26")!)).toBe("周六");
    expect(formatDay(addMonths(parseDay("2026-12-15")!, 1))).toBe("2027-01-01");
    expect(formatDay(addMonths(parseDay("2026-01-31")!, -1))).toBe("2025-12-01");
  });
});

describe("props", () => {
  it("parseProps 只保留合法字段", () => {
    expect(parseProps(null)).toEqual({});
    expect(parseProps("bad json")).toEqual({});
    expect(parseProps(JSON.stringify({ status: "doing", start: "nope", end: "2026-12-20" }))).toEqual({
      status: "doing",
      end: "2026-12-20",
    });
    expect(parseProps(JSON.stringify({ status: 3 }))).toEqual({});
  });

  it("serializeProps 去掉空值，全空返回空串", () => {
    expect(serializeProps({})).toBe("");
    expect(serializeProps({ status: "", start: undefined })).toBe("");
    expect(serializeProps({ status: "todo", start: "2026-12-15", end: "2026-12-20" })).toBe(
      '{"status":"todo","start":"2026-12-15","end":"2026-12-20"}',
    );
  });

  it("setDate 保持结束不早于开始", () => {
    const base = { start: "2026-12-10", end: "2026-12-20" };
    expect(setDate(base, "start", "2026-12-25")).toEqual({
      start: "2026-12-25",
      end: "2026-12-25",
    });
    expect(setDate(base, "end", "2026-12-01")).toEqual({
      start: "2026-12-01",
      end: "2026-12-01",
    });
    expect(setDate(base, "start", "")).toEqual({ end: "2026-12-20" });
  });
});

describe("视图计算", () => {
  const now = parseDay("2026-12-26")!;

  it("有 6 种刻度且默认月", () => {
    expect(SCALES.map((s) => s.id)).toEqual(["day", "week", "biweek", "month", "quarter", "year"]);
    expect(SCALES.find((s) => s.id === "month")!.dayWidth).toBe(36);
  });

  it("alignStart 按列对齐", () => {
    const d = parseDay("2026-12-26")!; // 周六
    expect(alignStart(d, "quarter")).toBe(d - 5);
    expect(dateParts(alignStart(d, "year")).d).toBe(1);
    expect(alignStart(d, "day")).toBe(d);
    expect(alignStart(d, "week")).toBe(d);
  });

  it("buildView 生成列、页眉与今天线", () => {
    const view = buildView(now, 800, "month", now);
    expect(view.columns.length).toBeGreaterThan(0);
    expect(view.width).toBeGreaterThanOrEqual(800);
    expect(view.headers.length).toBeGreaterThan(0);
    expect(view.todayX).not.toBeNull();
    const todayCol = view.columns.find((c) => c.isToday);
    expect(todayCol).toBeDefined();
    expect(todayCol!.weekend).toBe(true);
    expect(todayCol!.weekday).toBe("周六");
    expect(view.columns.some((c) => c.weekend)).toBe(true);
  });

  it("buildView 在宽度为 0 时至少铺 7 天", () => {
    const view = buildView(now, 0, "day", now);
    expect(view.end - view.start).toBeGreaterThanOrEqual(7);
  });

  it("year 刻度按月份列", () => {
    const view = buildView(now, 500, "year", now);
    expect(view.columns.every((c) => c.label.endsWith("月"))).toBe(true);
    expect(view.headers.some((h) => h.label.endsWith("年"))).toBe(true);
  });

  it("shiftStart 前后翻页", () => {
    const view = buildView(now, 800, "month", now);
    expect(shiftStart(view, 1)).toBe(view.end);
    const back = shiftStart(view, -1);
    expect(back).toBeLessThan(view.start);
    const year = buildView(now, 500, "year", now);
    expect(shiftStart(year, -1)).toBe(addMonths(year.start, -year.columns.length));
    expect(shiftStart(year, -1)).toBeLessThan(year.start);
  });

  it("startCentered 让今天居中", () => {
    for (const scale of SCALES) {
      const start = startCentered(now, 800, scale.id);
      const view = buildView(start, 800, scale.id, now);
      expect(view.start).toBeLessThanOrEqual(now);
      expect(view.end).toBeGreaterThan(now);
    }
  });

  it("place 覆盖条、跳转与无日期", () => {
    const view = buildView(now, 800, "day", now);
    const inside = place({ start: formatDay(view.start + 1), end: formatDay(view.start + 2) }, view);
    expect(inside.kind).toBe("bar");
    if (inside.kind === "bar") {
      expect(inside.left).toBe(view.scale.dayWidth);
      expect(inside.width).toBe(2 * view.scale.dayWidth);
    }
    expect(place({ start: "2000-01-01" }, view).kind).toBe("before");
    expect(place({ start: "2099-01-01" }, view).kind).toBe("after");
    expect(place({}, view)).toEqual({ kind: "none" });
  });

  it("place 裁剪越界的条", () => {
    const view = buildView(now, 800, "day", now);
    const left = place({ start: formatDay(view.start - 3), end: formatDay(view.start) }, view);
    expect(left.kind).toBe("bar");
    if (left.kind === "bar") {
      expect(left.clipStart).toBe(true);
      expect(left.width).toBe(view.scale.dayWidth);
    }
  });
});

describe("分组", () => {
  it("groupRows 先按状态顺序，再放无状态", () => {
    const rows = [
      { id: "a", props: null },
      { id: "b", props: JSON.stringify({ status: "done" }) },
      { id: "c", props: JSON.stringify({ status: "unknown" }) },
      { id: "d", props: JSON.stringify({ status: "todo" }) },
    ];
    const groups = groupRows(rows);
    expect(groups.map((g) => g.key)).toEqual([...STATUS_OPTIONS.map((o) => o.id), NO_STATUS]);
    expect(groups[0]!.rows.map((r) => r.id)).toEqual(["d"]);
    expect(groups[2]!.rows.map((r) => r.id)).toEqual(["b"]);
    expect(groups[4]!.rows.map((r) => r.id)).toEqual(["a", "c"]);
  });
});

describe("月历", () => {
  it("monthGrid 固定 42 格并从周一开始", () => {
    const cells = monthGrid(parseDay("2026-12-15")!);
    expect(cells).toHaveLength(42);
    expect(weekdayName(cells[0]!.day)).toBe("周一");
    expect(cells.filter((c) => c.inMonth)).toHaveLength(31);
    expect(cells[0]!.date).toBe("2026-11-30");
  });
});
