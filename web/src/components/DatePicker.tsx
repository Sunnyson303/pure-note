// 日期选择：按钮 + 大月历。

import { useRef, useState } from "react";
import type { RefObject } from "react";
import {
  WEEK_HEADER,
  addMonths,
  dateParts,
  formatDay,
  monthGrid,
  parseDay,
  today,
  weekdayName,
} from "../lib/timeline";
import { useDismiss } from "../lib/useDismiss";
import { useEscape } from "../lib/useEscape";

export interface DatePickerProps {
  value: string;
  onChange: (value: string) => void;
  testId: string;
  label?: string;
}

export function DatePicker({ value, onChange, testId, label }: DatePickerProps) {
  const [open, setOpen] = useState(false);
  const rootRef = useRef<HTMLDivElement>(null);
  const day = value ? parseDay(value) : null;
  const display = value ? `${value}${day !== null ? ` ${weekdayName(day)}` : ""}` : "未设置";
  return (
    <div className="date-picker" ref={rootRef}>
      <button
        type="button"
        className={`date-btn ${value ? "" : "empty"}`}
        data-testid={testId}
        data-value={value}
        aria-label={label ?? "日期"}
        aria-expanded={open}
        onClick={() => setOpen((v) => !v)}
      >
        {display}
      </button>
      {open ? (
        <Calendar
          value={value}
          testId={testId}
          rootRef={rootRef}
          onPick={(next) => {
            onChange(next);
            setOpen(false);
          }}
          onClose={() => setOpen(false)}
        />
      ) : null}
    </div>
  );
}

interface CalendarProps {
  value: string;
  testId: string;
  rootRef: RefObject<HTMLDivElement | null>;
  onPick: (value: string) => void;
  onClose: () => void;
}

function Calendar({ value, testId, rootRef, onPick, onClose }: CalendarProps) {
  const ref = useRef<HTMLDivElement>(null);
  const base = (value ? parseDay(value) : null) ?? today();
  const [month, setMonth] = useState(() => addMonths(base, 0));
  const parts = dateParts(month);
  const now = today();
  const cells = monthGrid(month);
  useEscape(onClose);
  useDismiss([ref, rootRef], onClose);
  return (
    <div className="calendar" data-testid={`${testId}-calendar`} ref={ref}>
      <div className="cal-head">
        <button type="button" className="icon-btn" data-testid="cal-prev" aria-label="上个月" onClick={() => setMonth((m) => addMonths(m, -1))}>
          ‹
        </button>
        <span className="cal-title" data-testid="cal-title">
          {parts.y} 年 {parts.m} 月
        </span>
        <button type="button" className="icon-btn" data-testid="cal-next" aria-label="下个月" onClick={() => setMonth((m) => addMonths(m, 1))}>
          ›
        </button>
      </div>
      <div className="cal-week">
        {WEEK_HEADER.map((name) => (
          <span key={name}>{name}</span>
        ))}
      </div>
      <div className="cal-grid">
        {cells.map((cell) => {
          const cls = ["calendar-day"];
          if (!cell.inMonth) cls.push("other");
          if (cell.day === now) cls.push("today");
          if (cell.date === value) cls.push("on");
          return (
            <button
              key={cell.date}
              type="button"
              className={cls.join(" ")}
              data-day={cell.date}
              onClick={() => onPick(cell.date)}
            >
              {dateParts(cell.day).d}
            </button>
          );
        })}
      </div>
      <div className="cal-foot">
        <button type="button" className="btn" data-testid="cal-today" onClick={() => onPick(formatDay(today()))}>
          今天
        </button>
        <button type="button" className="btn" data-testid="cal-clear" disabled={!value} onClick={() => onPick("")}>
          清除
        </button>
      </div>
    </div>
  );
}
