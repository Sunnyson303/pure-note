// Cmd+K 搜索面板：防抖请求、按片段高亮、键盘选择。

import { useEffect, useMemo, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, type SearchHit } from "../api/client";
import { PageIcon } from "./PageIcon";
import { DEFAULT_PAGE_ICON } from "../lib/icons";
import { Searcher, clampSelection, moveSelection } from "../lib/searcher";
import type { SearchState } from "../lib/searcher";
import { useEscape } from "../lib/useEscape";

function relativeTime(ms: number, now: number = Date.now()): string {
  const diff = Math.max(0, now - ms);
  const minute = 60_000;
  if (diff < minute) return "刚刚";
  if (diff < 60 * minute) return `${Math.floor(diff / minute)} 分钟前`;
  if (diff < 24 * 60 * minute) return `${Math.floor(diff / (60 * minute))} 小时前`;
  if (diff < 30 * 24 * 60 * minute) return `${Math.floor(diff / (24 * 60 * minute))} 天前`;
  const d = new Date(ms);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, "0")}-${String(d.getDate()).padStart(2, "0")}`;
}

function Pieces({ pieces, fallback }: { pieces: SearchHit["title_pieces"]; fallback: string }) {
  if (pieces.length === 0) return <>{fallback}</>;
  return (
    <>
      {pieces.map((piece, index) =>
        piece.hit ? <mark key={index}>{piece.text}</mark> : <span key={index}>{piece.text}</span>,
      )}
    </>
  );
}

export function SearchPalette({ onClose }: { onClose: () => void }) {
  const navigate = useNavigate();
  const [query, setQuery] = useState("");
  const [state, setState] = useState<SearchState>({ status: "idle" });
  const [selected, setSelected] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  useEscape(onClose);

  const searcher = useMemo(
    () => new Searcher((q, signal) => api.search(q, 20, signal), setState),
    [],
  );

  useEffect(() => {
    return () => searcher.dispose();
  }, [searcher]);

  useEffect(() => {
    inputRef.current?.focus();
  }, []);

  const hits = state.status === "done" ? state.hits : state.status === "loading" ? (state.previous ?? []) : [];
  const safeSelected = clampSelection(selected, hits.length);

  const doneQuery = state.status === "done" ? state.query : null;
  useEffect(() => {
    setSelected(0);
  }, [doneQuery]);

  useEffect(() => {
    const el = listRef.current?.querySelector<HTMLElement>(`[data-index="${safeSelected}"]`);
    el?.scrollIntoView({ block: "nearest" });
  }, [safeSelected, hits.length]);

  const openHit = (hit: SearchHit | undefined) => {
    if (!hit) return;
    onClose();
    navigate(`/p/${hit.page_id}`);
  };

  const onKeyDown = (event: React.KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing || event.keyCode === 229) return;
    if (event.key === "ArrowDown") {
      event.preventDefault();
      setSelected(moveSelection(safeSelected, 1, hits.length));
    } else if (event.key === "ArrowUp") {
      event.preventDefault();
      setSelected(moveSelection(safeSelected, -1, hits.length));
    } else if (event.key === "Enter") {
      event.preventDefault();
      openHit(hits[safeSelected]);
    }
  };

  return (
    <div
      className="dialog-back search-back"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="search-palette" data-testid="search-palette" role="dialog" aria-label="搜索">
        <input
          ref={inputRef}
          className="search-input"
          data-testid="search-input"
          role="combobox"
          aria-expanded="true"
          aria-controls="search-results"
          placeholder="搜索所有页面…"
          value={query}
          onChange={(event) => {
            setQuery(event.target.value);
            searcher.input(event.target.value);
          }}
          onKeyDown={onKeyDown}
        />
        <div
          ref={listRef}
          id="search-results"
          className="search-results"
          data-testid="search-results"
          role="listbox"
          data-state={state.status}
          data-query={query}
        >
          {state.status === "idle" ? (
            <div className="search-hint">输入关键词搜索所有页面的标题和正文。</div>
          ) : state.status === "error" ? (
            <div className="search-hint">搜索失败：{state.message}</div>
          ) : hits.length === 0 && state.status === "done" ? (
            <div className="search-hint" data-testid="search-empty">
              没有找到「{query}」
            </div>
          ) : (
            hits.map((hit, index) => (
              <div
                key={hit.page_id}
                role="option"
                aria-selected={index === safeSelected}
                className={`search-item ${index === safeSelected ? "selected" : ""}`}
                data-testid="search-item"
                data-index={index}
                onMouseEnter={() => setSelected(index)}
                onClick={() => openHit(hit)}
              >
                <div className="search-title-line">
                  <span className="search-title-text" data-testid="search-title-text">
                    <PageIcon icon={hit.icon} fallback={DEFAULT_PAGE_ICON} />
                    <span className="search-title-words">
                      {hit.title_pieces.length > 0 ? <Pieces pieces={hit.title_pieces} fallback="无标题" /> : hit.title || "无标题"}
                    </span>
                  </span>
                  <span className="search-time">{relativeTime(hit.updated_at)}</span>
                </div>
                {hit.snippet.length > 0 ? (
                  <div className="search-snippet">
                    <Pieces pieces={hit.snippet} fallback="" />
                  </div>
                ) : null}
                {hit.path.length > 0 ? <div className="search-path">{hit.path.join(" / ")}</div> : null}
              </div>
            ))
          )}
        </div>
        <div className="search-foot">↑↓ 选择 / 回车 打开 / Esc 关闭</div>
      </div>
    </div>
  );
}
