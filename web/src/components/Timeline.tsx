// 时间线看板：按状态分组，6 种刻度，今天线，翻页与条目面板入口。

import { useEffect, useLayoutEffect, useRef, useState } from "react";
import type { CSSProperties, MouseEvent as ReactMouseEvent } from "react";
import { Link } from "react-router-dom";
import { api, type TimelineRow } from "../api/client";
import { PageIcon } from "./PageIcon";
import { NewRowPanel } from "./NewRowPanel";
import { PagePeek } from "./PageView";
import { DEFAULT_PAGE_ICON } from "../lib/icons";
import { useStore } from "../lib/store";
import {
  NO_STATUS,
  SCALES,
  STATUS_OPTIONS,
  buildView,
  groupRows,
  place,
  parseProps,
  rangeText,
  shiftStart,
  startCentered,
  today,
} from "../lib/timeline";
import type { Color, Group, Placement, RowProps, View } from "../lib/timeline";

export const LEFT_WIDTH = 300;
export const LEFT_COLLAPSED = 40;

interface Prefs {
  scale: string;
  collapsed: string[];
  listHidden: boolean;
}

function prefsKey(pageId: string, boardKey: string): string {
  return `pn.timeline.${pageId}.${boardKey}`;
}

function loadPrefs(key: string): Prefs {
  const fallback: Prefs = { scale: "month", collapsed: [], listHidden: false };
  try {
    const raw = localStorage.getItem(key);
    if (!raw) return fallback;
    const value: unknown = JSON.parse(raw);
    if (typeof value !== "object" || value === null) return fallback;
    const record = value as Record<string, unknown>;
    const scale = typeof record.scale === "string" && SCALES.some((s) => s.id === record.scale) ? record.scale : "month";
    const collapsed = Array.isArray(record.collapsed)
      ? record.collapsed.filter((x): x is string => typeof x === "string")
      : [];
    return { scale, collapsed, listHidden: record.listHidden === true };
  } catch {
    return fallback;
  }
}

function colorFor(key: string): Color {
  return STATUS_OPTIONS.find((o) => o.id === key)?.color ?? "gray";
}

export interface TimelineProps {
  pageId: string;
  boardKey: string;
  onError: (message: string) => void;
  onRemove?: () => void;
}

export function Timeline({ pageId, boardKey, onError, onRemove }: TimelineProps) {
  const key = prefsKey(pageId, boardKey);
  const [prefs, setPrefs] = useState<Prefs>(() => loadPrefs(key));
  const [rows, setRows] = useState<TimelineRow[] | null>(null);
  const [anchor, setAnchor] = useState<number | null>(null);
  const [width, setWidth] = useState(0);
  const [adding, setAdding] = useState<string | null | undefined>(undefined);
  const [peek, setPeek] = useState<string | null>(null);
  const [justAdded, setJustAdded] = useState<string | null>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const errorRef = useRef(onError);
  errorRef.current = onError;
  const treeSeq = useStore((state) => state.treeSeq);

  const updatePrefs = (next: Prefs) => {
    setPrefs(next);
    try {
      localStorage.setItem(key, JSON.stringify(next));
    } catch {
      // 忽略
    }
  };

  useEffect(() => {
    let alive = true;
    api
      .timelineRows(pageId)
      .then((next) => {
        if (alive) setRows(next);
      })
      .catch((e: unknown) => {
        if (alive) errorRef.current(e instanceof Error ? e.message : String(e));
      });
    return () => {
      alive = false;
    };
  }, [pageId, treeSeq]);

  const leftWidth = prefs.listHidden ? LEFT_COLLAPSED : LEFT_WIDTH;
  // rows 加载前没有 .tl-grid 可测量；数据到达后需要重新执行这个 effect，
  // 否则 width 会一直是 0，日期区只能铺到最小宽度（7 天）。
  const gridReady = rows !== null && rows.length > 0;

  useLayoutEffect(() => {
    const el = gridRef.current;
    if (!el) return;
    const measure = () => setWidth(el.clientWidth);
    measure();
    if (typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(measure);
    observer.observe(el);
    return () => observer.disconnect();
  }, [leftWidth, gridReady]);

  useEffect(() => {
    if (!justAdded) return;
    const timer = window.setTimeout(() => setJustAdded(null), 1600);
    return () => window.clearTimeout(timer);
  }, [justAdded]);

  const todayDay = today();
  const view: View = buildView(
    anchor ?? startCentered(todayDay, width, prefs.scale),
    width,
    prefs.scale,
    todayDay,
  );
  const groups = groupRows(rows ?? [], STATUS_OPTIONS);
  const collapsedSet = new Set(prefs.collapsed);

  const toggleGroup = (groupKey: string) => {
    const next = collapsedSet.has(groupKey)
      ? prefs.collapsed.filter((k) => k !== groupKey)
      : [...prefs.collapsed, groupKey];
    updatePrefs({ ...prefs, collapsed: next });
  };

  const changeScale = (id: string) => {
    if (id === prefs.scale) return;
    const middle = anchor === null ? todayDay : view.start + Math.floor((view.end - view.start) / 2);
    if (anchor !== null) setAnchor(startCentered(middle, width, id));
    updatePrefs({ ...prefs, scale: id });
  };

  const jumpTo = (day: number) => setAnchor(startCentered(day, width, prefs.scale));

  const openPeek = (event: ReactMouseEvent, id: string) => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
    event.preventDefault();
    setPeek(id);
  };

  const makePlacement = (props: RowProps): Placement => place(props, view);

  const renderBar = (row: TimelineRow, groupKey: string) => {
    const props = parseProps(row.props);
    const placement = makePlacement(props);
    if (placement.kind === "bar") {
      const cls = ["tl-bar", `c-${groupKey === NO_STATUS ? "none" : colorFor(groupKey)}`];
      if (placement.clipStart) cls.push("clip-start");
      if (placement.clipEnd) cls.push("clip-end");
      return (
        <button
          type="button"
          className={cls.join(" ")}
          data-testid="tl-bar"
          title={rangeText(props)}
          style={{ left: placement.left, width: Math.max(placement.width, 6) }}
          onClick={(event) => openPeek(event, row.id)}
        />
      );
    }
    if (placement.kind === "before") {
      return (
        <button type="button" className="tl-jump tl-jump-before" data-testid="tl-jump-before" title={rangeText(props)} onClick={() => jumpTo(placement.day)}>
          ‹
        </button>
      );
    }
    if (placement.kind === "after") {
      return (
        <button type="button" className="tl-jump tl-jump-after" data-testid="tl-jump-after" title={rangeText(props)} onClick={() => jumpTo(placement.day)}>
          ›
        </button>
      );
    }
    return (
      <span className="tl-nodate" data-testid="tl-nodate" title="没有设置日期">
        !
      </span>
    );
  };

  const groupHead = (group: Group<TimelineRow>, aligned: boolean) => {
    const collapsed = collapsedSet.has(group.key);
    return (
      <div className="tl-group-head">
        <button
          type="button"
          className="icon-btn tl-group-toggle"
          aria-label={collapsed ? "展开分组" : "收起分组"}
          aria-expanded={!collapsed}
          onClick={() => toggleGroup(group.key)}
        >
          {collapsed ? "▸" : "▾"}
        </button>
        {!prefs.listHidden ? (
          <span className={`chip c-${group.key === NO_STATUS ? "none" : group.color}`}>{group.label}</span>
        ) : null}
        <span className="tl-count" data-testid="tl-count">
          {group.rows.length}
        </span>
        {aligned ? null : null}
        <button
          type="button"
          className="icon-btn tl-add-group"
          data-testid={`tl-add-${group.key}`}
          aria-label={`在${group.label}里新建条目`}
          onClick={() => setAdding(group.key === NO_STATUS ? null : group.key)}
        >
          ＋
        </button>
      </div>
    );
  };

  return (
    <div className="timeline" data-testid="timeline" style={{ ["--tl-left" as string]: `${leftWidth}px` } as CSSProperties}>
      <div className="tl-toolbar">
        <div className="seg">
          {SCALES.map((scale) => (
            <button
              key={scale.id}
              type="button"
              className={prefs.scale === scale.id ? "on" : ""}
              data-testid={`tl-scale-${scale.id}`}
              aria-pressed={prefs.scale === scale.id}
              onClick={() => changeScale(scale.id)}
            >
              {scale.label}
            </button>
          ))}
        </div>
        <div className="tl-toolbar-right">
          <button type="button" className="btn" data-testid="tl-today" onClick={() => setAnchor(null)}>
            今天
          </button>
          <button type="button" className="icon-btn" data-testid="tl-prev" aria-label="上一页" onClick={() => setAnchor(shiftStart(view, -1))}>
            ‹
          </button>
          <button type="button" className="icon-btn" data-testid="tl-next" aria-label="下一页" onClick={() => setAnchor(shiftStart(view, 1))}>
            ›
          </button>
          <button type="button" className="btn primary" data-testid="tl-add" onClick={() => setAdding("todo")}>
            ＋ 新建条目
          </button>
          {onRemove ? (
            <button type="button" className="icon-btn" data-testid="tl-remove" aria-label="移除看板" onClick={onRemove}>
              ✕
            </button>
          ) : null}
        </div>
      </div>

      {rows === null ? (
        <div className="center">加载中…</div>
      ) : rows.length === 0 ? (
        <div className="center tl-empty">还没有条目。点「＋ 新建条目」添加第一个条目。</div>
      ) : (
        <div className="tl-body">
          <div className="tl-left">
            <div className="tl-left-head">
              <button
                type="button"
                className="icon-btn"
                data-testid="tl-list-toggle"
                aria-label={prefs.listHidden ? "展开列表" : "收起列表"}
                onClick={() => updatePrefs({ ...prefs, listHidden: !prefs.listHidden })}
              >
                {prefs.listHidden ? "»" : "«"}
              </button>
              {!prefs.listHidden ? <span className="tl-left-title">条目</span> : null}
            </div>
            {groups.map((group) => {
              const collapsed = collapsedSet.has(group.key);
              return (
                <div key={group.key} className={`tl-left-group tl-group-${group.key}`} data-testid={`tl-group-${group.key}`}>
                  {groupHead(group, true)}
                  {!collapsed
                    ? group.rows.map((row) => (
                        <div
                          key={row.id}
                          className={`tl-row ${justAdded === row.id ? "just-added" : ""}`}
                          data-testid="tl-row"
                          data-id={row.id}
                        >
                          {!prefs.listHidden ? (
                            <Link
                              to={`/p/${row.id}`}
                              className="tl-row-title"
                              title={`标题：${rangeText(parseProps(row.props))}`}
                              onClick={(event) => openPeek(event, row.id)}
                            >
                              <PageIcon icon={row.icon} fallback={DEFAULT_PAGE_ICON} />
                              <span>{row.title.trim() === "" ? "无标题" : row.title}</span>
                            </Link>
                          ) : null}
                        </div>
                      ))
                    : null}
                </div>
              );
            })}
          </div>
          <div className="tl-grid" ref={gridRef}>
            <div className="tl-head" style={{ width: view.width }}>
              <div className="tl-months">
                {view.headers.map((header) => (
                  <span key={`${header.label}-${header.left}`} className="tl-month" style={{ left: header.left, width: header.width }}>
                    {header.label}
                  </span>
                ))}
              </div>
              <div className="tl-days">
                {view.columns.map((column) => (
                  <span
                    key={column.day}
                    className={`tl-day ${column.weekend ? "weekend" : ""} ${column.isToday ? "today" : ""}`}
                    style={{ left: column.left, width: column.width }}
                  >
                    {column.label}
                    {column.weekday ? <span className="tl-weekday">{column.weekday}</span> : null}
                  </span>
                ))}
              </div>
            </div>
            <div className="tl-canvas" style={{ width: view.width }}>
              {view.todayX !== null ? (
                <div className="tl-today" data-testid="tl-today-line" style={{ left: view.todayX }} />
              ) : null}
              {groups.map((group) => {
                const collapsed = collapsedSet.has(group.key);
                return (
                  <div key={group.key} className={`tl-grid-group tl-grid-group-${group.key}`}>
                    <div className="tl-grid-group-head" />
                    {!collapsed
                      ? group.rows.map((row) => (
                          <div key={row.id} className="tl-grid-row">
                            {renderBar(row, group.key)}
                          </div>
                        ))
                      : null}
                  </div>
                );
              })}
            </div>
          </div>
        </div>
      )}

      {adding !== undefined ? (
        <NewRowPanel
          parentId={pageId}
          status={adding}
          onClose={() => setAdding(undefined)}
          onError={onError}
          onCreated={(id) => {
            setAdding(undefined);
            setJustAdded(id);
            if (adding !== null && adding !== undefined && collapsedSet.has(adding)) {
              updatePrefs({ ...prefs, collapsed: prefs.collapsed.filter((k) => k !== adding) });
            }
            void useStore.getState().refresh();
          }}
        />
      ) : null}
      {peek ? <PagePeek id={peek} onClose={() => setPeek(null)} onError={onError} /> : null}
    </div>
  );
}
