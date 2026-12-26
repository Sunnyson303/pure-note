// 时间线：日期刻度、可见范围、条目位置与分组计算。全部用 UTC 的天序号运算。

export type Color = "gray" | "brown" | "orange" | "yellow" | "green" | "blue" | "purple" | "pink" | "red";

export interface StatusOption {
  id: string;
  name: string;
  color: Color;
}

export const STATUS_OPTIONS: StatusOption[] = [
  { id: "todo", name: "待开始", color: "orange" },
  { id: "doing", name: "进行中", color: "blue" },
  { id: "done", name: "已完成", color: "green" },
  { id: "cancel", name: "取消", color: "yellow" },
];

export const NO_STATUS = "__none";
export const BOARD_NODE = "timelineBoard";
export const WEEK_HEADER = ["一", "二", "三", "四", "五", "六", "日"];
const WEEKDAY_NAMES = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const DAY_MS = 86_400_000;

export interface RowProps {
  status?: string;
  start?: string;
  end?: string;
}

export type ScaleId = "day" | "week" | "biweek" | "month" | "quarter" | "year";

export interface Scale {
  id: ScaleId;
  label: string;
  dayWidth: number;
  col: "day" | "week" | "month";
}

export const SCALES: Scale[] = [
  { id: "day", label: "日", dayWidth: 120, col: "day" },
  { id: "week", label: "周", dayWidth: 72, col: "day" },
  { id: "biweek", label: "双周", dayWidth: 48, col: "day" },
  { id: "month", label: "月", dayWidth: 36, col: "day" },
  { id: "quarter", label: "季", dayWidth: 10, col: "week" },
  { id: "year", label: "年", dayWidth: 3, col: "month" },
];

export function scaleOf(id: string): Scale {
  return SCALES.find((scale) => scale.id === id) ?? (SCALES[3] as Scale);
}

function utcDay(y: number, m: number, d: number): number {
  return Math.floor(Date.UTC(y, m - 1, d) / DAY_MS);
}

export function dateParts(day: number): { y: number; m: number; d: number } {
  const date = new Date(day * DAY_MS);
  return { y: date.getUTCFullYear(), m: date.getUTCMonth() + 1, d: date.getUTCDate() };
}

export function daysInMonth(y: number, m: number): number {
  return new Date(Date.UTC(y, m, 0)).getUTCDate();
}

export function parseDay(value: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(value);
  if (!match) return null;
  const y = Number(match[1]);
  const m = Number(match[2]);
  const d = Number(match[3]);
  if (y < 1900 || y > 9999 || m < 1 || m > 12 || d < 1 || d > 31) return null;
  const day = utcDay(y, m, d);
  const parts = dateParts(day);
  if (parts.y !== y || parts.m !== m || parts.d !== d) return null;
  return day;
}

function pad2(value: number): string {
  return String(value).padStart(2, "0");
}

export function formatDay(day: number): string {
  const { y, m, d } = dateParts(day);
  return `${String(y).padStart(4, "0")}-${pad2(m)}-${pad2(d)}`;
}

export function today(now: Date = new Date()): number {
  return utcDay(now.getFullYear(), now.getMonth() + 1, now.getDate());
}

export function addMonths(day: number, n: number): number {
  const { y, m } = dateParts(day);
  return utcDay(y, m + n, 1);
}

export function weekdayIndex(day: number): number {
  return (((day + 3) % 7) + 7) % 7;
}

export function weekdayName(day: number): string {
  return WEEKDAY_NAMES[weekdayIndex(day)] ?? "";
}

export function parseProps(raw: string | null | undefined): RowProps {
  if (!raw) return {};
  let parsed: unknown;
  try {
    parsed = JSON.parse(raw);
  } catch {
    return {};
  }
  if (typeof parsed !== "object" || parsed === null) return {};
  const obj = parsed as Record<string, unknown>;
  const out: RowProps = {};
  if (typeof obj.status === "string" && obj.status.length > 0) out.status = obj.status;
  if (typeof obj.start === "string" && parseDay(obj.start) !== null) out.start = obj.start;
  if (typeof obj.end === "string" && parseDay(obj.end) !== null) out.end = obj.end;
  return out;
}

export function serializeProps(props: RowProps): string {
  const out: RowProps = {};
  if (props.status) out.status = props.status;
  if (props.start) out.start = props.start;
  if (props.end) out.end = props.end;
  if (!out.status && !out.start && !out.end) return "";
  return JSON.stringify(out);
}

export function setDate(props: RowProps, field: "start" | "end", value: string): RowProps {
  const next: RowProps = { ...props };
  if (!value) {
    delete next[field];
    return next;
  }
  if (field === "start") next.start = value;
  else next.end = value;
  if (next.start && next.end) {
    if (next.end < next.start) {
      if (field === "start") next.end = next.start;
      else next.start = next.end;
    }
  }
  return next;
}

export function rangeText(props: RowProps): string {
  const { start, end } = props;
  if (start && end) return start === end ? start : `${start} → ${end}`;
  if (start) return start;
  if (end) return end;
  return "没有设置日期";
}

export interface Column {
  day: number;
  left: number;
  width: number;
  label: string;
  weekday?: string;
  weekend: boolean;
  isToday: boolean;
}

export interface Header {
  label: string;
  left: number;
  width: number;
}

export interface View {
  scale: Scale;
  start: number;
  end: number;
  width: number;
  columns: Column[];
  headers: Header[];
  todayX: number | null;
}

function shortDate(day: number): string {
  const { m, d } = dateParts(day);
  return `${m}/${d}`;
}

export function alignStart(day: number, scaleId: string): number {
  const scale = scaleOf(scaleId);
  if (scale.col === "week") return day - weekdayIndex(day);
  if (scale.col === "month") {
    const { y, m } = dateParts(day);
    return utcDay(y, m, 1);
  }
  return day;
}

function headerLabel(day: number, scale: Scale): string {
  const { y, m } = dateParts(day);
  if (scale.id === "year") return `${y}年`;
  return `${y}-${pad2(m)}`;
}

export function buildView(start: number, width: number, scaleId: string, now: number): View {
  const scale = scaleOf(scaleId);
  const s = alignStart(start, scale.id);
  const minWidth = Math.max(width, scale.dayWidth * 7);
  const columns: Column[] = [];
  let day = s;
  let x = 0;
  while (x < minWidth) {
    const parts = dateParts(day);
    const len =
      scale.col === "day" ? 1 : scale.col === "week" ? 7 : daysInMonth(parts.y, parts.m);
    const w = len * scale.dayWidth;
    const isDayCol = scale.col === "day";
    columns.push({
      day,
      left: x,
      width: w,
      label: isDayCol ? shortDate(day) : scale.col === "week" ? `${shortDate(day)}（${weekdayName(day)}）` : `${parts.m}月`,
      weekday: isDayCol ? weekdayName(day) : undefined,
      weekend: isDayCol && weekdayIndex(day) >= 5,
      isToday: now >= day && now < day + len,
    });
    x += w;
    day += len;
  }
  const end = day;
  const headers: Header[] = [];
  for (const column of columns) {
    const label = headerLabel(column.day, scale);
    const last = headers[headers.length - 1];
    if (last && last.label === label) last.width += column.width;
    else headers.push({ label, left: column.left, width: column.width });
  }
  const todayX = now >= s && now < end ? (now - s + 0.5) * scale.dayWidth : null;
  return { scale, start: s, end, width: x, columns, headers, todayX };
}

export function shiftStart(view: View, dir: number): number {
  if (dir > 0) return view.end;
  if (view.scale.col === "month") return addMonths(view.start, -view.columns.length);
  return view.start - (view.end - view.start);
}

export function startCentered(day: number, width: number, scaleId: string): number {
  const scale = scaleOf(scaleId);
  const visible = Math.max(7, Math.floor(width / scale.dayWidth));
  return alignStart(day - Math.floor(visible / 2), scaleId);
}

export type Placement =
  | { kind: "none" }
  | { kind: "before"; day: number }
  | { kind: "after"; day: number }
  | { kind: "bar"; left: number; width: number; clipStart: boolean; clipEnd: boolean };

export function place(props: RowProps, view: View): Placement {
  const startStr = props.start ?? props.end;
  const endStr = props.end ?? props.start;
  if (!startStr || !endStr) return { kind: "none" };
  const start = parseDay(startStr);
  const end = parseDay(endStr);
  if (start === null || end === null) return { kind: "none" };
  const lo = Math.min(start, end);
  const hi = Math.max(start, end) + 1;
  if (hi <= view.start) return { kind: "before", day: lo };
  if (lo >= view.end) return { kind: "after", day: lo };
  const from = Math.max(lo, view.start);
  const to = Math.min(hi, view.end);
  return {
    kind: "bar",
    left: (from - view.start) * view.scale.dayWidth,
    width: (to - from) * view.scale.dayWidth,
    clipStart: lo < view.start,
    clipEnd: hi > view.end,
  };
}

export interface Group<T> {
  key: string;
  label: string;
  color: Color;
  rows: T[];
}

export function groupRows<T extends { props: string | null }>(
  rows: T[],
  options: StatusOption[] = STATUS_OPTIONS,
): Group<T>[] {
  const groups: Group<T>[] = options.map((option) => ({
    key: option.id,
    label: option.name,
    color: option.color,
    rows: [],
  }));
  const none: Group<T> = { key: NO_STATUS, label: "无状态", color: "gray", rows: [] };
  groups.push(none);
  for (const row of rows) {
    const status = parseProps(row.props).status;
    const group = groups.find((g) => g.key === status) ?? none;
    group.rows.push(row);
  }
  return groups;
}

export interface MonthCell {
  day: number;
  date: string;
  inMonth: boolean;
}

export function monthGrid(day: number): MonthCell[] {
  const { y, m } = dateParts(day);
  const first = utcDay(y, m, 1);
  const start = first - weekdayIndex(first);
  const cells: MonthCell[] = [];
  for (let i = 0; i < 42; i += 1) {
    const cellDay = start + i;
    const parts = dateParts(cellDay);
    cells.push({ day: cellDay, date: formatDay(cellDay), inMonth: parts.y === y && parts.m === m });
  }
  return cells;
}
