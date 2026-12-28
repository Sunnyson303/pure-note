// 侧边栏：页面树、收藏、拖拽排序、键盘移动、右键/⋯菜单、宽度拖拽。

import { useEffect, useMemo, useRef, useState } from "react";
import type { KeyboardEvent as ReactKeyboardEvent, MouseEvent as ReactMouseEvent } from "react";
import { NavLink, useMatch, useNavigate } from "react-router-dom";
import {
  DndContext,
  PointerSensor,
  closestCenter,
  useDraggable,
  useDroppable,
  useSensor,
  useSensors,
} from "@dnd-kit/core";
import type { DragCancelEvent, DragEndEvent, DragMoveEvent, DragStartEvent } from "@dnd-kit/core";
import { DEFAULT_PAGE_ICON } from "../lib/icons";
import { SIDEBAR_MAX, SIDEBAR_MIN } from "../lib/sidebarPrefs";
import { useStore } from "../lib/store";
import { availableSteps, computeMove, computeStep, flatten, zoneFromOffset } from "../lib/tree";
import type { FlatRow, MoveSpec, StepKind, Zone } from "../lib/tree";
import { exportUrl, startDownload } from "../lib/transfer";
import { useDismiss } from "../lib/useDismiss";
import { PageIcon } from "./PageIcon";
import { AccentSwitch, ThemeSwitch } from "./ThemeSwitch";

export interface SidebarProps {
  onError: (message: string) => void;
  onSearch: () => void;
  onSettings: () => void;
  onData: (parent: string | null) => void;
}

interface MenuState {
  id: string;
  x: number;
  y: number;
}

export function Sidebar({ onError, onSearch, onSettings, onData }: SidebarProps) {
  const navigate = useNavigate();
  const match = useMatch("/p/:id");
  const activeId = match?.params.id ?? null;
  const nodes = useStore((state) => state.nodes);
  const favorites = useStore((state) => state.favorites);
  const expanded = useStore((state) => state.expanded);
  const sidebar = useStore((state) => state.sidebar);
  const loaded = useStore((state) => state.loaded);
  const toggleExpanded = useStore((state) => state.toggleExpanded);
  const setSidebar = useStore((state) => state.setSidebar);

  const [menu, setMenu] = useState<MenuState | null>(null);
  const [dragging, setDragging] = useState<string | null>(null);
  const [over, setOver] = useState<{ id: string; zone: Zone } | null>(null);
  const overRef = useRef<{ id: string; zone: Zone } | null>(null);
  const draggingRef = useRef<string | null>(null);
  const menuRef = useRef<HTMLDivElement>(null);

  const rows = useMemo(() => flatten(nodes, expanded), [nodes, expanded]);
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 6 } }));

  // 随当前页定位：展开祖先（每页只做一次）。
  const expandedFor = useRef<string | null>(null);
  useEffect(() => {
    if (!activeId || expandedFor.current === activeId) return;
    const byId = new Map(nodes.map((node) => [node.id, node]));
    if (!byId.has(activeId)) return;
    expandedFor.current = activeId;
    let current = byId.get(activeId)?.parent_id ?? null;
    for (let i = 0; i < 1000 && current; i += 1) {
      if (!useStore.getState().expanded.has(current)) {
        useStore.getState().toggleExpanded(current, true);
      }
      current = byId.get(current)?.parent_id ?? null;
    }
  }, [activeId, nodes]);

  // 随当前页滚动到可见（每页一次，等祖先展开、行渲染后）。
  const scrolledFor = useRef<string | null>(null);
  useEffect(() => {
    if (!activeId || scrolledFor.current === activeId) return;
    const el = document.querySelector(
      `.sidebar [data-testid="row-${typeof CSS !== "undefined" && CSS.escape ? CSS.escape(activeId) : activeId}"]`,
    );
    if (!el) return;
    el.scrollIntoView({ block: "nearest" });
    scrolledFor.current = activeId;
  }, [activeId, rows]);

  useDismiss([menuRef, menu ? `[data-menu-btn="${menu.id}"]` : ""], () => setMenu(null), menu !== null);

  useEffect(() => {
    if (!menu) return;
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") setMenu(null);
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [menu]);

  const report = (e: unknown) => onError(e instanceof Error ? e.message : String(e));

  const add = async (parent: string | null) => {
    try {
      const id = await useStore.getState().createPage(parent);
      navigate(`/p/${id}?focus=title`);
    } catch (e) {
      report(e);
    }
  };

  const runMove = async (id: string, move: MoveSpec) => {
    try {
      await useStore.getState().movePage(id, move);
    } catch (e) {
      report(e);
    }
  };

  const runStep = async (id: string, kind: StepKind) => {
    const spec = computeStep(useStore.getState().nodes, id, kind);
    if (spec) await runMove(id, spec);
  };

  const onDragStart = (event: DragStartEvent) => {
    const id = String(event.active.id);
    draggingRef.current = id;
    setDragging(id);
  };
  const onDragMove = (event: DragMoveEvent) => {
    if (!event.over) {
      overRef.current = null;
      setOver(null);
      return;
    }
    const activator = event.activatorEvent as PointerEvent | undefined;
    const pointerY = (activator?.clientY ?? 0) + event.delta.y;
    const rect = event.over.rect;
    const zone = zoneFromOffset(pointerY - rect.top, rect.height);
    const next = { id: String(event.over.id), zone };
    overRef.current = next;
    setOver(next);
  };
  const onDragEnd = (event: DragEndEvent) => {
    const dragged = String(event.active.id);
    const target = overRef.current;
    draggingRef.current = null;
    overRef.current = null;
    setDragging(null);
    setOver(null);
    if (!target) return;
    const move = computeMove(useStore.getState().nodes, dragged, target.id, target.zone);
    if (move) void runMove(dragged, move);
  };
  const onDragCancel = (_event: DragCancelEvent) => {
    draggingRef.current = null;
    overRef.current = null;
    setDragging(null);
    setOver(null);
  };

  const deletePage = async (id: string) => {
    try {
      const count = await useStore.getState().trashPage(id);
      if (activeId === id) navigate("/");
      onError(`已移入回收站（${count} 个页面）`);
    } catch (e) {
      report(e);
    }
  };

  const startResize = (event: React.PointerEvent) => {
    event.preventDefault();
    const startX = event.clientX;
    const startW = useStore.getState().sidebar.width;
    const onMove = (e: PointerEvent) => {
      const width = Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, Math.round(startW + (e.clientX - startX))));
      useStore.getState().setSidebar({ width });
    };
    const onUp = () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  const menuNode = menu ? nodes.find((node) => node.id === menu.id) : undefined;
  const menuSteps = menu ? availableSteps(nodes, menu.id) : null;

  const Row = ({ row }: { row: FlatRow }) => (
    <TreeRow
      row={row}
      active={row.node.id === activeId}
      expanded={expanded.has(row.node.id)}
      dragging={dragging === row.node.id}
      over={over && over.id === row.node.id ? over.zone : null}
      menuOpen={menu?.id === row.node.id}
      onContextMenu={(event) => {
        event.preventDefault();
        setMenu({ id: row.node.id, x: event.clientX, y: event.clientY });
      }}
      onToggle={() => toggleExpanded(row.node.id)}
      onMenuButton={(event) => {
        event.stopPropagation();
        if (menu?.id === row.node.id) {
          setMenu(null);
          return;
        }
        const rect = (event.currentTarget as HTMLElement).getBoundingClientRect();
        setMenu({ id: row.node.id, x: rect.left, y: rect.bottom });
      }}
      onAdd={() => void add(row.node.id)}
      onKeyDown={(event) => {
        if (event.target !== event.currentTarget) return;
        if (event.nativeEvent.isComposing || !event.altKey) return;
        let kind: StepKind | null = null;
        if (event.key === "ArrowUp") kind = "up";
        else if (event.key === "ArrowDown") kind = "down";
        else if (event.key === "Tab") kind = event.shiftKey ? "outdent" : "indent";
        if (!kind) return;
        event.preventDefault();
        void runStep(row.node.id, kind);
      }}
    />
  );

  return (
    <DndContext
      sensors={sensors}
      collisionDetection={closestCenter}
      onDragStart={onDragStart}
      onDragMove={onDragMove}
      onDragEnd={onDragEnd}
      onDragCancel={onDragCancel}
    >
      <aside className={`sidebar ${sidebar.collapsed ? "collapsed" : ""}`} style={{ width: sidebar.width }}>
        <div className="side-head">
          <span className="side-logo">
            <PageIcon icon="fa:solid:feather-pointed" />
            <span>pure-note</span>
          </span>
          <button
            type="button"
            className="icon-btn side-collapse"
            aria-label="收起侧边栏"
            onClick={() => setSidebar({ collapsed: true })}
          >
            <PageIcon icon="fa:solid:angles-left" />
          </button>
        </div>
        <button type="button" className="side-search" data-testid="open-search" onClick={onSearch}>
          <PageIcon icon="fa:solid:bell" />
          <span>搜索</span>
          <kbd>⌘K</kbd>
        </button>
        <div className="side-scroll" role="tree">
          {favorites.length > 0 ? (
            <>
              <div className="side-group-title">收藏</div>
              {favorites.map((node) => (
                <NavLink key={`fav-${node.id}`} to={`/p/${node.id}`} className="row fav">
                  <span className="row-icon">
                    <PageIcon icon={node.icon} fallback={DEFAULT_PAGE_ICON} />
                  </span>
                  <span className={`row-title ${node.title.trim() === "" ? "untitled" : ""}`}>
                    {node.title.trim() === "" ? "无标题" : node.title}
                  </span>
                </NavLink>
              ))}
            </>
          ) : null}
          <div className="side-group-title">
            <span>页面</span>
            <button type="button" className="icon-btn new-root" data-testid="new-root" aria-label="新建页面" onClick={() => void add(null)}>
              ＋
            </button>
          </div>
          {rows.map((row) => (
            <Row key={row.node.id} row={row} />
          ))}
          {loaded && rows.length === 0 ? <div className="empty-hint">还没有页面。点右上角的 ＋ 新建一个。</div> : null}
        </div>
        <div className="side-foot">
          <NavLink to="/trash" className="side-link">
            <PageIcon icon="fa:regular:trash-can" />
            <span>回收站</span>
          </NavLink>
          <button type="button" className="side-link" data-testid="open-data" onClick={() => onData(null)}>
            <PageIcon icon="fa:solid:box-archive" />
            <span>导入与备份</span>
          </button>
          <button type="button" className="side-link" data-testid="open-settings" onClick={onSettings}>
            <PageIcon icon="fa:solid:gear" />
            <span>设置</span>
          </button>
          <ThemeSwitch onError={onError} />
          <AccentSwitch onError={onError} />
        </div>
        <div className="sidebar-resize" onPointerDown={startResize} />
      </aside>

      {menu && menuNode ? (
        <div
          className="ctx"
          ref={menuRef}
          role="menu"
          style={{ position: "fixed", left: menu.x, top: menu.y, zIndex: 30 }}
        >
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setMenu(null);
              void useStore
                .getState()
                .setFavorite(menu.id, !menuNode.is_favorite)
                .catch(report);
            }}
          >
            {menuNode.is_favorite ? "取消收藏" : "添加到收藏"}
          </button>
          <button
            type="button"
            role="menuitem"
            onClick={() => {
              setMenu(null);
              void add(menu.id);
            }}
          >
            新建子页面
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-export"
            onClick={() => {
              setMenu(null);
              startDownload(exportUrl(menu.id));
            }}
          >
            导出为 Markdown
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-import"
            onClick={() => {
              setMenu(null);
              onData(menu.id);
            }}
          >
            导入到此页面下…
          </button>
          <hr />
          <button
            type="button"
            role="menuitem"
            data-testid="menu-up"
            disabled={!menuSteps?.up}
            style={{ opacity: menuSteps?.up ? 1 : 0.4 }}
            onClick={() => {
              setMenu(null);
              void runStep(menu.id, "up");
            }}
          >
            上移
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-down"
            disabled={!menuSteps?.down}
            style={{ opacity: menuSteps?.down ? 1 : 0.4 }}
            onClick={() => {
              setMenu(null);
              void runStep(menu.id, "down");
            }}
          >
            下移
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-indent"
            disabled={!menuSteps?.indent}
            style={{ opacity: menuSteps?.indent ? 1 : 0.4 }}
            onClick={() => {
              setMenu(null);
              void runStep(menu.id, "indent");
            }}
          >
            缩进
          </button>
          <button
            type="button"
            role="menuitem"
            data-testid="menu-outdent"
            disabled={!menuSteps?.outdent}
            style={{ opacity: menuSteps?.outdent ? 1 : 0.4 }}
            onClick={() => {
              setMenu(null);
              void runStep(menu.id, "outdent");
            }}
          >
            取消缩进
          </button>
          <hr />
          <button
            type="button"
            role="menuitem"
            className="danger"
            onClick={() => {
              setMenu(null);
              void deletePage(menu.id);
            }}
          >
            删除
          </button>
        </div>
      ) : null}
    </DndContext>
  );
}

interface TreeRowProps {
  row: FlatRow;
  active: boolean;
  expanded: boolean;
  dragging: boolean;
  over: Zone | null;
  menuOpen: boolean;
  onContextMenu: (event: ReactMouseEvent) => void;
  onToggle: () => void;
  onMenuButton: (event: ReactMouseEvent<HTMLButtonElement>) => void;
  onAdd: () => void;
  onKeyDown: (event: ReactKeyboardEvent<HTMLDivElement>) => void;
}

function TreeRow({
  row,
  active,
  expanded,
  dragging,
  over,
  menuOpen,
  onContextMenu,
  onToggle,
  onMenuButton,
  onAdd,
  onKeyDown,
}: TreeRowProps) {
  const { node, depth, hasChildren } = row;
  const { listeners, setNodeRef: setDragRef, isDragging } = useDraggable({ id: node.id });
  const { setNodeRef: setDropRef } = useDroppable({ id: node.id });
  const setRef = (el: HTMLDivElement | null) => {
    setDragRef(el);
    setDropRef(el);
  };
  const cls = ["row"];
  if (active) cls.push("active");
  if (dragging || isDragging) cls.push("dragging");
  if (over === "before") cls.push("drop-before");
  if (over === "after") cls.push("drop-after");
  if (over === "inside") cls.push("drop-inside");
  return (
    <div
      ref={setRef}
      {...(listeners ?? {})}
      role="treeitem"
      tabIndex={0}
      aria-level={depth + 1}
      aria-expanded={hasChildren ? expanded : undefined}
      aria-selected={active}
      className={cls.join(" ")}
      data-testid={`row-${node.id}`}
      data-title={node.title}
      style={{ paddingLeft: 4 + depth * 14 }}
      onContextMenu={onContextMenu}
      onKeyDown={onKeyDown}
    >
      <button
        type="button"
        className={`caret ${hasChildren ? "" : "empty"}`}
        aria-label={expanded ? "收起" : "展开"}
        aria-hidden={!hasChildren}
        tabIndex={-1}
        onPointerDown={(event) => event.stopPropagation()}
        onClick={(event) => {
          event.stopPropagation();
          if (hasChildren) onToggle();
        }}
      >
        <svg viewBox="0 0 8 10" aria-hidden="true">
          <path d="M1 1l6 4-6 4z" fill="currentColor" />
        </svg>
      </button>
      <NavLink
        to={`/p/${node.id}`}
        className="label"
        draggable={false}
        onClick={(event) => {
          if (active) event.preventDefault();
        }}
      >
        <span className="row-icon">
          <PageIcon icon={node.icon} fallback={DEFAULT_PAGE_ICON} />
        </span>
        <span className={`row-title ${node.title.trim() === "" ? "untitled" : ""}`}>
          {node.title.trim() === "" ? "无标题" : node.title}
        </span>
      </NavLink>
      <div className="actions">
        <button
          type="button"
          className="icon-btn"
          data-menu-btn={node.id}
          aria-label="页面菜单"
          aria-haspopup="menu"
          aria-expanded={menuOpen}
          onClick={onMenuButton}
        >
          ⋯
        </button>
        <button type="button" className="icon-btn" aria-label="新建子页面" onClick={onAdd}>
          ＋
        </button>
      </div>
    </div>
  );
}
