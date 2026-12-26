// Font Awesome 图标选择面板：搜索、样式与分类筛选、随机、移除。

import { useEffect, useMemo, useRef, useState } from "react";
import { useDismiss } from "../lib/useDismiss";
import { useEscape } from "../lib/useEscape";
import { entryValue, loadIndex, randomIcon, searchIcons, spriteHref } from "../lib/icons";
import type { IconIndex, IconStyle } from "../lib/icons";
import { STYLE_LABEL } from "../lib/icons";
import { Select } from "./Select";

export interface IconPickerProps {
  current: string | null;
  onPick: (icon: string, keepOpen?: boolean) => void;
  onRemove: () => void;
  onClose: () => void;
  anchor?: HTMLElement | null;
}

const PAGE = 240;
const STYLES: { value: IconStyle | "all"; label: string }[] = [
  { value: "all", label: "全部" },
  { value: "solid", label: STYLE_LABEL.solid },
  { value: "regular", label: STYLE_LABEL.regular },
  { value: "brands", label: STYLE_LABEL.brands },
];

export function IconPicker({ current, onPick, onRemove, onClose, anchor }: IconPickerProps) {
  const rootRef = useRef<HTMLDivElement>(null);
  const gridRef = useRef<HTMLDivElement>(null);
  const [index, setIndex] = useState<IconIndex | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [attempt, setAttempt] = useState(0);
  const [query, setQuery] = useState("");
  const [style, setStyle] = useState<IconStyle | "all">("all");
  const [category, setCategory] = useState("all");
  const [limit, setLimit] = useState(PAGE);

  useEffect(() => {
    let alive = true;
    setError(null);
    loadIndex()
      .then((loaded) => {
        if (alive) setIndex(loaded);
      })
      .catch((e: unknown) => {
        if (alive) setError(e instanceof Error ? e.message : String(e));
      });
    return () => {
      alive = false;
    };
  }, [attempt]);

  const categoryIndex = category === "all" ? null : Number(category);
  const results = useMemo(
    () => (index ? searchIcons(index, { query, style, category: categoryIndex }) : []),
    [index, query, style, categoryIndex],
  );

  useEffect(() => {
    setLimit(PAGE);
    if (gridRef.current) gridRef.current.scrollTop = 0;
  }, [query, style, category]);

  useEscape(onClose);
  useDismiss([rootRef, ...(anchor ? [anchor] : [])], onClose);

  const categoryOptions = [
    { value: "all", label: "所有分类" },
    ...(index?.categories ?? []).map(([, label], i) => ({ value: String(i), label })),
  ];

  const onRandom = () => {
    const picked = randomIcon(results, current);
    if (picked) onPick(entryValue(picked), true);
  };

  const onScroll = () => {
    const el = gridRef.current;
    if (!el) return;
    if (el.scrollTop + el.clientHeight >= el.scrollHeight - 80) {
      setLimit((l) => Math.min(results.length, l + PAGE));
    }
  };

  const visible = results.slice(0, limit);

  return (
    <div className="icon-pop" data-testid="icon-picker" ref={rootRef}>
      <div className="icon-tools">
        <input
          className="icon-search"
          data-testid="icon-search"
          autoFocus
          placeholder="搜索图标（英文，如 book、star）"
          value={query}
          onChange={(e) => setQuery(e.target.value)}
        />
        <button type="button" className="btn" data-testid="icon-random" disabled={results.length === 0} onClick={onRandom}>
          随机
        </button>
        {current ? (
          <button type="button" className="btn" data-testid="icon-remove" onClick={onRemove}>
            移除图标
          </button>
        ) : null}
      </div>
      <div className="icon-filters">
        <div className="seg">
          {STYLES.map((item) => (
            <button
              key={item.value}
              type="button"
              className={style === item.value ? "on" : ""}
              onClick={() => setStyle(item.value)}
            >
              {item.label}
            </button>
          ))}
        </div>
        <Select
          value={category}
          options={categoryOptions}
          onChange={setCategory}
          label="图标分类"
          testId="icon-category"
        />
      </div>
      {error ? (
        <div className="icon-error">
          加载图标失败：{error}
          <button type="button" className="btn" onClick={() => setAttempt((a) => a + 1)}>
            重试
          </button>
        </div>
      ) : (
        <div className="icon-grid" data-testid="icon-grid" ref={gridRef} onScroll={onScroll}>
          {visible.map((entry) => {
            const value = entryValue(entry);
            return (
              <button
                key={value}
                type="button"
                className={`icon-cell ${value === current ? "on" : ""}`}
                data-icon={value}
                title={entry.label}
                onClick={() => onPick(value)}
              >
                <svg className="pi fa-icon" aria-hidden="true">
                  <use href={spriteHref(entry.style, entry.name)} />
                </svg>
              </button>
            );
          })}
        </div>
      )}
      <div className="icon-foot">
        <span data-testid="icon-count">{results.length} 个图标</span>
        <span>Font Awesome Free {index?.version ?? ""} · CC BY 4.0</span>
      </div>
    </div>
  );
}
