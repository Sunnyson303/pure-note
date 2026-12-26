// Font Awesome 图标值解析、索引加载、搜索与随机图标。

import solidUrl from "../assets/fontawesome/solid.svg?url";
import regularUrl from "../assets/fontawesome/regular.svg?url";
import brandsUrl from "../assets/fontawesome/brands.svg?url";
import indexUrl from "../assets/fontawesome/icons.json?url";

export type IconStyle = "solid" | "regular" | "brands";
export type ParsedIcon =
  | { kind: "fa"; style: IconStyle; name: string }
  | { kind: "text"; text: string };

export const DEFAULT_PAGE_ICON = "fa:regular:file";
export const DEAD_PAGE_ICON = "fa:solid:link-slash";
export const STYLE_LABEL: Record<IconStyle, string> = {
  solid: "实心",
  regular: "线框",
  brands: "品牌",
};

const FA_RE = /^fa:(solid|regular|brands):([a-z0-9]+(?:-[a-z0-9]+)*)$/;

export function parseIcon(value: string | null | undefined): ParsedIcon | null {
  if (!value) return null;
  if (value.startsWith("fa:")) {
    const match = FA_RE.exec(value);
    if (!match) return null;
    const name = match[2] ?? "";
    if (name.length > 64) return null;
    return { kind: "fa", style: match[1] as IconStyle, name };
  }
  return { kind: "text", text: value };
}

const SPRITE_URLS: Record<IconStyle, string> = {
  solid: solidUrl,
  regular: regularUrl,
  brands: brandsUrl,
};

export function spriteHref(style: IconStyle, name: string): string {
  return `${SPRITE_URLS[style]}#${name}`;
}

export interface FaEntry {
  name: string;
  style: IconStyle;
  label: string;
  haystack: string;
  categories: number[];
}

export interface IconIndex {
  version: string;
  categories: [string, string][];
  entries: FaEntry[];
}

export interface RawIndex {
  version: string;
  categories: [string, string][];
  icons: [string, string, string, string, number[]][];
}

export const COMMON_ICONS: string[] = [
  "solid:house", "solid:file", "regular:file", "solid:folder", "regular:folder", "solid:star",
  "regular:star", "solid:heart", "regular:heart", "solid:book", "solid:bookmark", "regular:bookmark",
  "solid:calendar", "regular:calendar", "regular:clock", "solid:bolt", "solid:fire", "solid:lightbulb",
  "regular:lightbulb", "solid:check", "solid:circle-check", "regular:circle-check",
  "solid:triangle-exclamation", "solid:circle-info", "solid:question", "solid:gear", "solid:sliders",
  "solid:flask", "solid:rocket", "solid:paper-plane", "regular:paper-plane", "solid:envelope",
  "regular:envelope", "solid:phone", "solid:location-dot", "solid:map", "regular:map", "solid:camera",
  "solid:image", "regular:image", "solid:music", "solid:film", "solid:gamepad", "solid:palette",
  "solid:pen", "solid:pen-to-square", "regular:pen-to-square", "solid:trash-can", "regular:trash-can",
  "solid:box-archive", "solid:book-open", "solid:graduation-cap", "solid:briefcase", "solid:hammer",
  "solid:wrench", "solid:code", "solid:terminal", "solid:database", "solid:cloud", "solid:sun",
  "regular:sun", "solid:moon", "regular:moon", "solid:leaf", "solid:seedling", "solid:tree",
  "solid:utensils", "solid:plane", "solid:car", "solid:user", "regular:user", "solid:users",
  "solid:tag", "solid:flag", "solid:gift", "solid:trophy", "solid:medal", "solid:compass",
  "solid:globe", "solid:link", "solid:link-slash", "solid:lock", "solid:key", "solid:bug",
  "solid:cube", "solid:layer-group", "solid:list", "solid:quote-left", "solid:thumbs-up",
  "regular:thumbs-up", "solid:face-smile", "regular:face-smile", "regular:face-smile-beam",
  "solid:feather-pointed", "solid:angles-left", "solid:angles-right", "solid:circle-plus",
  "solid:circle-minus", "solid:circle-xmark", "solid:ellipsis", "solid:plus", "solid:minus",
  "solid:xmark", "solid:arrow-right", "solid:arrow-left", "solid:arrow-up", "solid:arrow-down",
  "solid:chevron-left", "solid:chevron-right", "solid:check-double", "solid:copy", "solid:paste",
  "solid:scissors", "solid:eye", "regular:eye", "solid:clock-rotate-left",
];

const LETTER_STYLE: Record<string, IconStyle> = { s: "solid", r: "regular", b: "brands" };

export function buildIndex(raw: RawIndex): IconIndex {
  const entries: FaEntry[] = [];
  for (const icon of raw.icons ?? []) {
    const [name, letters, label, terms, categories] = icon;
    for (const letter of letters ?? "") {
      const style = LETTER_STYLE[letter];
      if (!style) continue;
      entries.push({
        name,
        style,
        label: label ?? name,
        haystack: `${name} ${label ?? ""} ${terms ?? ""}`.toLowerCase(),
        categories: categories ?? [],
      });
    }
  }
  return { version: raw.version, categories: raw.categories, entries };
}

let loading: Promise<IconIndex> | null = null;

export function loadIndex(): Promise<IconIndex> {
  if (!loading) {
    loading = fetch(indexUrl)
      .then((res) => {
        if (!res.ok) throw new Error("加载图标索引失败");
        return res.json() as Promise<RawIndex>;
      })
      .then(buildIndex)
      .catch((error: unknown) => {
        loading = null;
        throw error;
      });
  }
  return loading;
}

export function resetIndexForTest(): void {
  loading = null;
}

export interface IconQuery {
  query: string;
  style: IconStyle | "all";
  category: number | null;
}

const COMMON_RANK = new Map(COMMON_ICONS.map((value, index) => [value, index]));

export function searchIcons(index: IconIndex, { query, style, category }: IconQuery): FaEntry[] {
  const q = query.trim().toLowerCase();
  const list = index.entries.filter(
    (entry) =>
      (style === "all" || entry.style === style) &&
      (category === null || entry.categories.includes(category)),
  );
  if (!q) {
    return [...list].sort((a, b) => {
      const ra = COMMON_RANK.get(`${a.style}:${a.name}`) ?? Number.MAX_SAFE_INTEGER;
      const rb = COMMON_RANK.get(`${b.style}:${b.name}`) ?? Number.MAX_SAFE_INTEGER;
      return ra - rb;
    });
  }
  const words = q.split(/\s+/).filter(Boolean);
  const phrase = words.join("-");
  const scored: { entry: FaEntry; score: number }[] = [];
  for (const entry of list) {
    if (!words.every((word) => entry.haystack.includes(word))) continue;
    let score: number;
    if (entry.name === phrase || entry.name === q) score = 0;
    else if (entry.name.startsWith(phrase)) score = 1;
    else if (entry.name.includes(phrase)) score = 2;
    else score = 3;
    scored.push({ entry, score });
  }
  scored.sort((a, b) => a.score - b.score);
  return scored.map((item) => item.entry);
}

export function randomIcon<T>(
  candidates: T[],
  current: string | null,
  random: () => number = Math.random,
): T | null {
  if (candidates.length === 0) return null;
  let pool = candidates;
  if (candidates.length > 1 && current) {
    const filtered = candidates.filter((candidate) => iconValue(candidate) !== current);
    if (filtered.length > 0) pool = filtered;
  }
  const index = Math.min(pool.length - 1, Math.floor(random() * pool.length));
  return pool[index] ?? null;
}

export function entryValue(entry: FaEntry): string {
  return `fa:${entry.style}:${entry.name}`;
}

function iconValue(candidate: unknown): string | null {
  if (typeof candidate === "string") return candidate;
  if (typeof candidate === "object" && candidate !== null && "name" in candidate && "style" in candidate) {
    return entryValue(candidate as FaEntry);
  }
  return null;
}

export async function newPageIcon(random: () => number = Math.random): Promise<string> {
  try {
    const index = await loadIndex();
    const candidates = index.entries.filter((entry) => entry.style !== "brands");
    const picked = randomIcon(candidates, null, random);
    if (picked) return entryValue(picked);
  } catch {
    // 索引加载失败时从常用图标里随机
  }
  const [style, name] = (COMMON_ICONS[Math.floor(random() * COMMON_ICONS.length)] ?? "solid:file").split(":");
  return `fa:${style ?? "solid"}:${name ?? "file"}`;
}

const SVG_NS = "http://www.w3.org/2000/svg";

export function iconElement(value: string | null | undefined): Node | null {
  const parsed = parseIcon(value);
  if (!parsed) return null;
  if (parsed.kind === "text") {
    const span = document.createElement("span");
    span.className = "pi pi-text";
    span.textContent = parsed.text;
    return span;
  }
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("class", "pi fa-icon");
  svg.setAttribute("data-icon", `${parsed.style}:${parsed.name}`);
  svg.setAttribute("aria-hidden", "true");
  const use = document.createElementNS(SVG_NS, "use");
  use.setAttribute("href", spriteHref(parsed.style, parsed.name));
  svg.appendChild(use);
  return svg;
}
