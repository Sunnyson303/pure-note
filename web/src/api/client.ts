// fetch 封装：统一 JSON 头与 X-Pure-Note-Client；ApiError / ConflictError / NetworkError。

import type { components } from "./schema";
import { CLIENT_ID } from "../lib/events";
import { isResetting } from "../lib/transfer";

export type Health = components["schemas"]["HealthResponse"];
export type Page = components["schemas"]["PageDto"];
export type PageNode = components["schemas"]["PageNodeDto"];
export type PageRef = components["schemas"]["PageRefDto"];
export type TimelineRow = components["schemas"]["TimelineRowDto"];
export type TrashItem = components["schemas"]["TrashItemDto"];
export type SearchHit = components["schemas"]["SearchHitDto"];
export type Attachment = components["schemas"]["AttachmentDto"];
export type AccessInfo = components["schemas"]["AccessDto"];
export type Preferences = components["schemas"]["PreferencesDto"];
export type ImportResult = components["schemas"]["ImportDto"];
export type RestoreResult = components["schemas"]["RestoreDto"];
export type UnusedAttachments = components["schemas"]["UnusedAttachmentsDto"];
export type CleanupResult = components["schemas"]["CleanupResultDto"];
export type SidebarPrefs = components["schemas"]["SidebarDto"];
export type AutoBackupStatus = components["schemas"]["AutoBackupStatusDto"];
export type AutoBackupSettings = components["schemas"]["AutoBackupSettingsDto"];
export type CreatePageRequest = components["schemas"]["CreatePageRequest"];
export type UpdatePageRequest = components["schemas"]["UpdatePageRequest"];
export type MovePageRequest = components["schemas"]["MovePageRequest"];
export type Place = components["schemas"]["PlaceDto"];

export class ApiError extends Error {
  readonly status: number;
  constructor(status: number, message: string) {
    super(message);
    this.name = "ApiError";
    this.status = status;
  }
}

export class ConflictError extends ApiError {
  readonly currentVersion: number;
  constructor(message: string, currentVersion: number) {
    super(409, message);
    this.name = "ConflictError";
    this.currentVersion = currentVersion;
  }
}

export class NetworkError extends Error {
  constructor(message = "无法连接服务") {
    super(message);
    this.name = "NetworkError";
  }
}

function assertWritable(method: string): void {
  if (method.toUpperCase() !== "GET" && isResetting()) {
    throw new NetworkError("数据已被恢复为备份，页面即将重新加载");
  }
}

function errorMessage(body: unknown, fallback: string): string {
  if (typeof body === "object" && body !== null && "error" in body) {
    const message = (body as { error?: unknown }).error;
    if (typeof message === "string") return message;
  }
  return fallback;
}

async function parse<T>(res: Response): Promise<T> {
  const text = await res.text();
  let body: unknown = null;
  if (text) {
    try {
      body = JSON.parse(text);
    } catch {
      body = null;
    }
  }
  if (!res.ok) {
    const message = errorMessage(body, res.statusText || `HTTP ${res.status}`);
    if (res.status === 409 && typeof body === "object" && body !== null) {
      const current = (body as { current_version?: unknown }).current_version;
      if (typeof current === "number") throw new ConflictError(message, current);
    }
    throw new ApiError(res.status, message);
  }
  return body as T;
}

export async function request<T>(path: string, init?: RequestInit): Promise<T> {
  const method = init?.method ?? "GET";
  assertWritable(method);
  let res: Response;
  try {
    res = await fetch(`/api/v1${path}`, {
      ...init,
      headers: {
        "Content-Type": "application/json",
        "X-Pure-Note-Client": CLIENT_ID,
        ...(init?.headers ?? {}),
      },
    });
  } catch {
    throw new NetworkError();
  }
  return parse<T>(res);
}

export async function uploadFile<T>(path: string, file: Blob, filename: string): Promise<T> {
  assertWritable("POST");
  let res: Response;
  try {
    res = await fetch(`/api/v1${path}`, {
      method: "POST",
      body: file,
      headers: {
        "Content-Type": "application/octet-stream",
        "X-Pure-Note-Upload": "1",
        "X-Filename": encodeURIComponent(filename),
        "X-Pure-Note-Client": CLIENT_ID,
      },
    });
  } catch {
    throw new NetworkError();
  }
  return parse<T>(res);
}

export async function uploadImage(file: Blob, filename: string): Promise<Attachment> {
  assertWritable("POST");
  let res: Response;
  try {
    res = await fetch("/api/v1/attachments", {
      method: "POST",
      body: file,
      headers: {
        "Content-Type": "application/octet-stream",
        "X-Pure-Note-Upload": "1",
        "X-Filename": encodeURIComponent(filename),
      },
    });
  } catch {
    throw new NetworkError();
  }
  return parse<Attachment>(res);
}

const enc = encodeURIComponent;

export const api = {
  health: () => request<Health>("/health"),
  tree: () => request<PageNode[]>("/tree"),
  favorites: () => request<PageNode[]>("/favorites"),
  createPage: (body: CreatePageRequest) =>
    request<Page>("/pages", { method: "POST", body: JSON.stringify(body) }),
  getPage: (id: string) => request<Page>(`/pages/${enc(id)}`),
  updatePage: (id: string, body: UpdatePageRequest) =>
    request<Page>(`/pages/${enc(id)}`, { method: "PUT", body: JSON.stringify(body) }),
  movePage: (id: string, body: MovePageRequest) =>
    request<PageNode>(`/pages/${enc(id)}/move`, { method: "POST", body: JSON.stringify(body) }),
  setFavorite: (id: string, favorite: boolean) =>
    request<PageNode>(`/pages/${enc(id)}/favorite`, {
      method: "PUT",
      body: JSON.stringify({ favorite }),
    }),
  breadcrumbs: (id: string) => request<PageRef[]>(`/pages/${enc(id)}/breadcrumbs`),
  timelineRows: (id: string) => request<TimelineRow[]>(`/pages/${enc(id)}/rows`),
  trashPage: (id: string) =>
    request<{ count: number }>(`/pages/${enc(id)}`, { method: "DELETE" }),
  listTrash: () => request<TrashItem[]>("/trash"),
  emptyTrash: () => request<{ count: number }>("/trash", { method: "DELETE" }),
  restorePage: (id: string) =>
    request<{ count: number }>(`/trash/${enc(id)}/restore`, { method: "POST" }),
  purgePage: (id: string) =>
    request<{ count: number }>(`/trash/${enc(id)}`, { method: "DELETE" }),
  search: (q: string, limit = 20, signal?: AbortSignal) =>
    request<SearchHit[]>(`/search?q=${enc(q)}&limit=${limit}`, { signal }),
  getPreferences: () => request<Preferences>("/preferences"),
  setPreferences: (body: { theme?: string; accent?: string }) =>
    request<Preferences>("/preferences", { method: "PUT", body: JSON.stringify(body) }),
  getSidebar: () => request<SidebarPrefs>("/preferences/sidebar"),
  setSidebar: (body: SidebarPrefs) =>
    request<SidebarPrefs>("/preferences/sidebar", { method: "PUT", body: JSON.stringify(body) }),
  getAccess: () => request<AccessInfo>("/access"),
  setAccess: (enabled: boolean, port?: number) =>
    request<AccessInfo>("/access", {
      method: "PUT",
      body: JSON.stringify(port === undefined ? { enabled } : { enabled, port }),
    }),
  getAutoBackup: () => request<AutoBackupStatus>("/settings/auto-backup"),
  setAutoBackup: (body: AutoBackupSettings) =>
    request<AutoBackupStatus>("/settings/auto-backup", {
      method: "PUT",
      body: JSON.stringify(body),
    }),
  autoBackupNow: () => request<AutoBackupStatus>("/backup/auto", { method: "POST" }),
  restoreBackup: (file: Blob, name: string) =>
    uploadFile<RestoreResult>("/backup/restore", file, name),
  importFile: (file: Blob, name: string, parent: string | null) =>
    uploadFile<ImportResult>(parent ? `/import?parent=${enc(parent)}` : "/import", file, name),
  getUnusedAttachments: () => request<UnusedAttachments>("/maintenance/attachments"),
  cleanAttachments: () =>
    request<CleanupResult>("/maintenance/attachments", { method: "POST" }),
  uploadImage,
};

export function exportUrl(id: string): string {
  return `/api/v1/pages/${enc(id)}/export`;
}

export const BACKUP_URL = "/api/v1/backup";
