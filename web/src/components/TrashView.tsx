// 回收站：恢复、永久删除、清空回收站。

import { useEffect, useState } from "react";
import { Link } from "react-router-dom";
import { useStore } from "../lib/store";
import type { TrashItem } from "../api/client";
import { PageIcon } from "./PageIcon";

function formatDeletedAt(ms: number): string {
  const d = new Date(ms);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

type Confirm = { kind: "one"; item: TrashItem } | { kind: "empty" } | null;

export function TrashView({ onError }: { onError: (message: string) => void }) {
  const trash = useStore((state) => state.trash);
  const [confirm, setConfirm] = useState<Confirm>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    void useStore
      .getState()
      .refreshTrash()
      .catch((e: unknown) => onError(e instanceof Error ? e.message : String(e)));
  }, [onError]);

  const run = async (action: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    try {
      await action();
      setConfirm(null);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const totalPages = trash.reduce((sum, item) => sum + item.page_count, 0);

  return (
    <div className="trash-view">
      <div className="topbar">
        <Link to="/" className="crumb-link">
          ← 返回
        </Link>
        <span className="trash-title">回收站</span>
      </div>
      <div className="scroll">
        <div className="trash-page">
          <p className="dim">删除的页面保留 30 天，到期后自动永久删除。</p>
          {trash.length === 0 ? (
            <div className="center" data-testid="trash-empty">
              回收站是空的。
            </div>
          ) : (
            <>
              <div className="trash-head">
                <span className="grow">{trash.length} 项</span>
                <button type="button" className="btn danger" onClick={() => setConfirm({ kind: "empty" })}>
                  清空回收站
                </button>
              </div>
              {trash.map((item) => (
                <div key={item.id} className="trash-item" data-testid={`trash-${item.id}`}>
                  <div className="trash-item-main">
                    <div className="trash-item-title">
                      <PageIcon icon={item.icon} />
                      <span>{item.title || "无标题"}</span>
                    </div>
                    <div className="dim">
                      删除于 {formatDeletedAt(item.deleted_at)}
                      {item.page_count > 1 ? ` · 含 ${item.page_count} 个页面` : ""}
                    </div>
                  </div>
                  <div className="trash-item-actions">
                    <button
                      type="button"
                      className="btn"
                      disabled={busy}
                      onClick={() =>
                        void run(async () => {
                          await useStore.getState().restorePage(item.id);
                        })
                      }
                    >
                      恢复
                    </button>
                    <button type="button" className="btn danger" onClick={() => setConfirm({ kind: "one", item })}>
                      永久删除
                    </button>
                  </div>
                </div>
              ))}
            </>
          )}
        </div>
      </div>

      {confirm ? (
        <div
          className="dialog-back"
          role="presentation"
          onMouseDown={(event) => {
            if (event.target === event.currentTarget) setConfirm(null);
          }}
        >
          <div className="dialog" role="alertdialog" aria-label="确认永久删除">
            <h3>永久删除</h3>
            <p>
              {confirm.kind === "empty"
                ? `将永久删除回收站里的 ${trash.length} 项（共 ${totalPages} 个页面），无法恢复。`
                : `将永久删除「${confirm.item.title || "无标题"}」${confirm.item.page_count > 1 ? `及其 ${confirm.item.page_count} 个页面` : ""}，无法恢复。`}
            </p>
            <div className="dialog-actions">
              <button type="button" className="btn" autoFocus onClick={() => setConfirm(null)}>
                取消
              </button>
              <button
                type="button"
                className="btn danger"
                data-testid="confirm-purge"
                disabled={busy}
                onClick={() =>
                  void run(async () => {
                    if (confirm.kind === "empty") await useStore.getState().emptyTrash();
                    else await useStore.getState().purgePage(confirm.item.id);
                  })
                }
              >
                永久删除
              </button>
            </div>
          </div>
        </div>
      ) : null}
    </div>
  );
}
