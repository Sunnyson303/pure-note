// 侧边栏宽度服务端值与本地值的取舍。

export interface SidebarPrefs {
  width: number;
  collapsed: boolean;
}

export const SIDEBAR_MIN = 180;
export const SIDEBAR_MAX = 480;
export const SIDEBAR_DEFAULT = 260;

export function clampWidth(w: number): number {
  if (!Number.isFinite(w)) return SIDEBAR_DEFAULT;
  return Math.min(SIDEBAR_MAX, Math.max(SIDEBAR_MIN, Math.round(w)));
}

export function pickSidebar(
  server: SidebarPrefs | null,
  local: SidebarPrefs,
  localPending: boolean,
): { prefs: SidebarPrefs; needsPush: boolean } {
  if (localPending) {
    return { prefs: { width: clampWidth(local.width), collapsed: local.collapsed }, needsPush: true };
  }
  if (!server) {
    return { prefs: { width: clampWidth(local.width), collapsed: local.collapsed }, needsPush: false };
  }
  return {
    prefs: { width: clampWidth(server.width), collapsed: local.collapsed },
    needsPush: false,
  };
}
