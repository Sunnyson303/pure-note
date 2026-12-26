// Zustand 全局状态（页面树、收藏、回收站、展开状态、侧边栏）与服务端侧边栏同步。

import { create } from "zustand";
import { api, type PageNode, type TrashItem } from "../api/client";
import { registerSaver } from "./closeGuard";
import { newPageIcon } from "./icons";
import { clampWidth, pickSidebar, type SidebarPrefs } from "./sidebarPrefs";
import { isResetting } from "./transfer";

const EXPANDED_KEY = "pure-note:expanded";
const SIDEBAR_KEY = "pure-note:sidebar";
const PENDING_KEY = "pure-note:sidebar-pending";

function readExpanded(): Set<string> {
  try {
    const raw = localStorage.getItem(EXPANDED_KEY);
    if (!raw) return new Set();
    const value: unknown = JSON.parse(raw);
    if (!Array.isArray(value)) return new Set();
    return new Set(value.filter((v): v is string => typeof v === "string"));
  } catch {
    return new Set();
  }
}

function writeExpanded(expanded: Set<string>): void {
  try {
    localStorage.setItem(EXPANDED_KEY, JSON.stringify(Array.from(expanded)));
  } catch {
    // 存储不可用时忽略
  }
}

function readSidebar(): SidebarPrefs {
  try {
    const raw = localStorage.getItem(SIDEBAR_KEY);
    if (raw) {
      const value: unknown = JSON.parse(raw);
      if (typeof value === "object" && value !== null) {
        const record = value as Record<string, unknown>;
        const width = typeof record.width === "number" ? record.width : 260;
        return { width: clampWidth(width), collapsed: record.collapsed === true };
      }
    }
  } catch {
    // 忽略
  }
  return { width: 260, collapsed: false };
}

function writeSidebar(sidebar: SidebarPrefs): void {
  try {
    localStorage.setItem(SIDEBAR_KEY, JSON.stringify(sidebar));
  } catch {
    // 忽略
  }
}

let sidebarDirty = false;
let sidebarInflight: Promise<void> | null = null;
let sidebarTimer: ReturnType<typeof setTimeout> | null = null;

function scheduleSidebar(): void {
  if (sidebarTimer !== null) clearTimeout(sidebarTimer);
  sidebarTimer = setTimeout(() => {
    sidebarTimer = null;
    void pushSidebarNow();
  }, 400);
}

async function pushSidebarNow(): Promise<void> {
  if (!sidebarDirty || isResetting()) return;
  sidebarDirty = false;
  const width = useStore.getState().sidebar.width;
  const task = (async () => {
    try {
      await api.setSidebar({ width, collapsed: false });
      if (!sidebarDirty) {
        try {
          localStorage.removeItem(PENDING_KEY);
        } catch {
          // 忽略
        }
      }
    } catch {
      sidebarDirty = true;
    }
  })();
  sidebarInflight = task;
  try {
    await task;
  } finally {
    if (sidebarInflight === task) sidebarInflight = null;
  }
}

export function pushSidebar(): void {
  if (sidebarTimer !== null) {
    clearTimeout(sidebarTimer);
    sidebarTimer = null;
  }
  void pushSidebarNow();
}

export async function flushSidebar(): Promise<void> {
  if (sidebarTimer !== null) {
    clearTimeout(sidebarTimer);
    sidebarTimer = null;
  }
  if (sidebarInflight) await sidebarInflight;
  if (sidebarDirty) await pushSidebarNow();
  if (sidebarInflight) await sidebarInflight;
}

/** 启动时读服务端侧边栏宽度，与本地值取舍后写回。 */
export async function loadSidebarFromServer(): Promise<void> {
  let server: SidebarPrefs | null;
  try {
    server = await api.getSidebar();
  } catch {
    server = null;
  }
  const local = readSidebar();
  let pending: boolean;
  try {
    pending = localStorage.getItem(PENDING_KEY) === "1";
  } catch {
    pending = false;
  }
  const picked = pickSidebar(server, local, pending);
  writeSidebar(picked.prefs);
  useStore.setState({ sidebar: picked.prefs });
  if (picked.needsPush) {
    sidebarDirty = true;
    scheduleSidebar();
  }
}

export interface SidebarPatch {
  width?: number;
  collapsed?: boolean;
}

export interface MoveInput {
  parentId: string | null;
  place: { first?: boolean; after?: string; before?: string };
}

export interface NodePatch {
  title?: string;
  icon?: string | null;
  has_board?: boolean;
}

export interface State {
  nodes: PageNode[];
  treeSeq: number;
  favorites: PageNode[];
  trash: TrashItem[];
  expanded: Set<string>;
  sidebar: SidebarPrefs;
  loaded: boolean;
  error: string | null;
  remote: Record<string, number | "gone">;

  refresh(): Promise<void>;
  refreshTrash(): Promise<void>;
  toggleExpanded(id: string, force?: boolean): void;
  setSidebar(patch: SidebarPatch): void;
  createPage(parent: string | null): Promise<string>;
  movePage(id: string, move: MoveInput): Promise<void>;
  setFavorite(id: string, favorite: boolean): Promise<void>;
  trashPage(id: string): Promise<number>;
  restorePage(id: string): Promise<void>;
  purgePage(id: string): Promise<void>;
  emptyTrash(): Promise<void>;
  markRemote(id: string, version: number): void;
  markGone(id: string): void;
  clearRemote(id: string): void;
  patchNode(id: string, patch: NodePatch): void;
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

export const useStore = create<State>((set, get) => ({
  nodes: [],
  treeSeq: 0,
  favorites: [],
  trash: [],
  expanded: readExpanded(),
  sidebar: readSidebar(),
  loaded: false,
  error: null,
  remote: {},

  async refresh() {
    try {
      const [nodes, favorites] = await Promise.all([api.tree(), api.favorites()]);
      set((state) => ({
        nodes,
        favorites,
        loaded: true,
        error: null,
        treeSeq: state.treeSeq + 1,
      }));
    } catch (error) {
      set({ loaded: true, error: messageOf(error) });
    }
  },

  async refreshTrash() {
    const trash = await api.listTrash();
    set({ trash });
  },

  toggleExpanded(id, force) {
    const next = new Set(get().expanded);
    const shouldOpen = force === undefined ? !next.has(id) : force;
    if (shouldOpen) next.add(id);
    else next.delete(id);
    writeExpanded(next);
    set({ expanded: next });
  },

  setSidebar(patch) {
    const prev = get().sidebar;
    const next = { ...prev, ...patch };
    const widthChanged = next.width !== prev.width;
    writeSidebar(next);
    set({ sidebar: next });
    if (widthChanged) {
      sidebarDirty = true;
      try {
        localStorage.setItem(PENDING_KEY, "1");
      } catch {
        // 忽略
      }
      scheduleSidebar();
    }
  },

  async createPage(parent) {
    const icon = await newPageIcon();
    const page = await api.createPage({
      parent_id: parent,
      title: "",
      icon,
      content: "",
      plain_text: "",
      place: null,
      props: null,
    });
    if (parent) get().toggleExpanded(parent, true);
    await get().refresh();
    return page.id;
  },

  async movePage(id, move) {
    await api.movePage(id, {
      parent_id: move.parentId,
      place: {
        first: move.place.first === true,
        after: move.place.after ?? null,
        before: move.place.before ?? null,
      },
    });
    if (move.parentId) get().toggleExpanded(move.parentId, true);
    await get().refresh();
  },

  async setFavorite(id, favorite) {
    await api.setFavorite(id, favorite);
    await get().refresh();
  },

  async trashPage(id) {
    const result = await api.trashPage(id);
    await get().refresh();
    return result.count;
  },

  async restorePage(id) {
    await api.restorePage(id);
    await Promise.all([get().refresh(), get().refreshTrash()]);
  },

  async purgePage(id) {
    await api.purgePage(id);
    await get().refreshTrash();
  },

  async emptyTrash() {
    await api.emptyTrash();
    await get().refreshTrash();
  },

  markRemote(id, version) {
    const current = get().remote[id];
    if (current === "gone") return;
    if (typeof current === "number" && current >= version) return;
    set((state) => ({ remote: { ...state.remote, [id]: version } }));
  },

  markGone(id) {
    set((state) => ({ remote: { ...state.remote, [id]: "gone" } }));
  },

  clearRemote(id) {
    if (!(id in get().remote)) return;
    const next = { ...get().remote };
    delete next[id];
    set({ remote: next });
  },

  patchNode(id, patch) {
    set((state) => {
      const apply = (node: PageNode): PageNode => {
        if (node.id !== id) return node;
        const next = { ...node };
        if (patch.title !== undefined) next.title = patch.title;
        if (patch.icon !== undefined) next.icon = patch.icon;
        if (patch.has_board !== undefined) next.has_board = patch.has_board;
        return next;
      };
      return { nodes: state.nodes.map(apply), favorites: state.favorites.map(apply) };
    });
  },
}));

registerSaver({
  get hasUnsaved() {
    return sidebarDirty || sidebarInflight !== null;
  },
  flush: flushSidebar,
});
