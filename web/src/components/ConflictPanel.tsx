// 冲突面板：查看对方版本（行级差异）、另存副本、放弃、覆盖。

import { useRef, useState } from "react";
import { api, type Page } from "../api/client";
import { diffLines, docLines, foldDiff } from "../lib/docDiff";
import type { FoldedDiffLine } from "../lib/docDiff";

export interface ConflictPanelProps {
  pageId: string;
  reopened: boolean;
  ready: boolean;
  mine(): { title: string; content: string };
  onSeen(version: number): void;
  onDiscard(): Promise<void> | void;
  onOverwrite(): Promise<void> | void;
  onSaveCopy(): Promise<void> | void;
}

type CompareState =
  | { status: "idle" }
  | { status: "loading" }
  | { status: "done"; theirs: Page; diff: FoldedDiffLine[]; titleDiff: boolean }
  | { status: "error"; message: string };

export function ConflictPanel({
  pageId,
  reopened,
  ready,
  mine,
  onSeen,
  onDiscard,
  onOverwrite,
  onSaveCopy,
}: ConflictPanelProps) {
  const [compare, setCompare] = useState<CompareState>({ status: "idle" });
  const [confirm, setConfirm] = useState<"discard" | "overwrite" | null>(null);
  const [busy, setBusy] = useState(false);
  const [expanded, setExpanded] = useState<Set<number>>(new Set());
  const compareSeq = useRef(0);

  const loadCompare = async () => {
    const seq = ++compareSeq.current;
    setCompare({ status: "loading" });
    try {
      const theirs = await api.getPage(pageId);
      if (seq !== compareSeq.current) return;
      onSeen(theirs.version);
      const current = mine();
      const lines = diffLines(docLines(theirs.content), docLines(current.content));
      setExpanded(new Set());
      setCompare({
        status: "done",
        theirs,
        diff: foldDiff(lines),
        titleDiff: theirs.title !== current.title,
      });
    } catch (e) {
      if (seq !== compareSeq.current) return;
      setCompare({ status: "error", message: e instanceof Error ? e.message : String(e) });
    }
  };

  const run = async (action: () => Promise<void> | void) => {
    if (busy) return;
    setBusy(true);
    try {
      await action();
    } finally {
      setBusy(false);
      setConfirm(null);
    }
  };

  const toggleFold = (index: number, count: number) => {
    setExpanded((prev) => {
      const next = new Set(prev);
      if (next.has(index)) next.delete(index);
      else next.add(index);
      // 展开时把折叠段展开，用负数索引占位（实际由渲染时处理）。
      void count;
      return next;
    });
  };

  return (
    <div className="conflict-banner" data-testid="conflict-banner">
      <div className="conflict-text">
        <strong>页面已在别处修改。</strong>现在屏幕上是你的版本，两边的内容都还在。
        {reopened ? " 重新打开页面时发现本地草稿基于旧版本。" : ""}
      </div>
      <div className="conflict-actions">
        <button type="button" className="btn" data-testid="conflict-view" disabled={!ready || busy} onClick={() => void loadCompare()}>
          查看对方版本
        </button>
        <button type="button" className="btn" data-testid="conflict-copy" disabled={!ready || busy} onClick={() => void run(onSaveCopy)}>
          另存我的修改为副本
        </button>
        <button type="button" className="btn danger" data-testid="conflict-discard" disabled={!ready || busy} onClick={() => setConfirm("discard")}>
          放弃我的修改
        </button>
        <button type="button" className="btn" data-testid="conflict-overwrite" disabled={!ready || busy} onClick={() => setConfirm("overwrite")}>
          用我的版本覆盖
        </button>
      </div>

      {confirm ? (
        <div className="conflict-confirm">
          <div>
            {confirm === "discard"
              ? "确定放弃你的修改？将采用对方的版本，无法恢复。"
              : "确定用你的版本覆盖对方版本？对方的修改将被替换。"}
          </div>
          <div className="conflict-confirm-actions">
            <button
              type="button"
              className="btn danger"
              data-testid="conflict-confirm-yes"
              disabled={busy}
              onClick={() => void run(confirm === "discard" ? onDiscard : onOverwrite)}
            >
              {confirm === "discard" ? "确认放弃" : "确认覆盖"}
            </button>
            <button type="button" className="btn" onClick={() => setConfirm(null)}>
              取消
            </button>
          </div>
        </div>
      ) : null}

      {compare.status === "loading" ? <div className="conflict-compare-status">正在读取对方版本…</div> : null}
      {compare.status === "error" ? (
        <div className="conflict-compare-status">
          读取失败：{compare.message}
          <button type="button" className="btn" onClick={() => void loadCompare()}>
            重试
          </button>
        </div>
      ) : null}
      {compare.status === "done" ? (
        <div className="conflict-compare">
          <div className="conflict-compare-head">
            <span>对方版本（v{compare.theirs.version}）</span>
            <button type="button" className="btn" data-testid="conflict-compare" onClick={() => void loadCompare()}>
              刷新对比
            </button>
          </div>
          {compare.titleDiff ? (
            <div className="conflict-title-diff" data-testid="conflict-title-diff">
              标题不同：对方「{compare.theirs.title || "无标题"}」，我的「{mine().title || "无标题"}」
            </div>
          ) : null}
          {compare.diff.length === 0 ? (
            <div className="conflict-same">两边的内容没有差别。</div>
          ) : (
            <div className="conflict-diff" data-testid="conflict-diff">
              {compare.diff.map((line, index) => {
                if (line.kind === "fold") {
                  if (expanded.has(index)) {
                    return (
                      <div key={index} className="diff-row same">
                        {line.lines.map((text, i) => (
                          <div key={i}>{text}</div>
                        ))}
                      </div>
                    );
                  }
                  return (
                    <button
                      key={index}
                      type="button"
                      className="diff-fold"
                      onClick={() => toggleFold(index, line.lines.length)}
                    >
                      展开 {line.lines.length} 行没有变化的内容
                    </button>
                  );
                }
                return (
                  <div key={index} className={`diff-row ${line.kind}`}>
                    {line.kind === "theirs" ? "- " : line.kind === "mine" ? "+ " : "  "}
                    {line.text}
                  </div>
                );
              })}
            </div>
          )}
        </div>
      ) : null}
    </div>
  );
}
