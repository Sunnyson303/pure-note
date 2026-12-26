// 设置页：两步清理未使用的附件。

import { useState } from "react";
import { api, type CleanupResult, type UnusedAttachments } from "../api/client";
import {
  confirmCleanupText,
  describeCleanup,
  describeUnused,
  hasCleanupWork,
} from "../lib/cleanup";

type Stage = "idle" | "checking" | "preview" | "confirm" | "cleaning" | "done";

export function AttachmentCleanupPanel() {
  const [stage, setStage] = useState<Stage>("idle");
  const [preview, setPreview] = useState<UnusedAttachments | null>(null);
  const [result, setResult] = useState<CleanupResult | null>(null);
  const [error, setError] = useState<string | null>(null);

  const check = async () => {
    setError(null);
    setStage("checking");
    try {
      const next = await api.getUnusedAttachments();
      setPreview(next);
      setStage("preview");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setStage("idle");
    }
  };

  const clean = async () => {
    setError(null);
    setStage("cleaning");
    try {
      const res = await api.cleanAttachments();
      setResult(res);
      setStage("done");
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      setStage("preview");
    }
  };

  return (
    <section className="settings-panel" data-testid="cleanup-panel">
      <h3>清理未使用的附件</h3>
      {stage === "idle" || stage === "checking" ? (
        <p className="dim">先检查再确认；回收站页面用到的附件、24 小时内上传的附件不会被清理。</p>
      ) : null}
      {stage === "idle" ? (
        <button type="button" className="btn" data-testid="cleanup-check" onClick={() => void check()}>
          检查可清理的附件
        </button>
      ) : null}
      {stage === "checking" ? <p className="dim">正在检查…</p> : null}
      {preview && stage !== "idle" && stage !== "checking" ? (
        <p data-testid="cleanup-summary">{describeUnused(preview)}</p>
      ) : null}
      {preview && stage === "preview" ? (
        preview.writable ? (
          hasCleanupWork(preview) ? (
            <button type="button" className="btn danger" data-testid="cleanup-start" onClick={() => setStage("confirm")}>
              清理…
            </button>
          ) : null
        ) : (
          <p className="dim" data-testid="cleanup-readonly">
            只能在桌面应用的窗口里清理附件。
          </p>
        )
      ) : null}
      {stage === "confirm" && preview ? (
        <div className="cleanup-confirm">
          <p data-testid="cleanup-confirm-text">{confirmCleanupText(preview)}</p>
          <div className="field-row">
            <button type="button" className="btn" data-testid="cleanup-cancel" onClick={() => setStage("preview")}>
              取消
            </button>
            <button type="button" className="btn danger" data-testid="cleanup-confirm" onClick={() => void clean()}>
              永久删除
            </button>
          </div>
        </div>
      ) : null}
      {stage === "cleaning" ? <p className="dim">正在清理…</p> : null}
      {stage === "done" && result ? (
        <>
          <p data-testid="cleanup-done">{describeCleanup(result)}</p>
          <button type="button" className="btn" data-testid="cleanup-check" onClick={() => void check()}>
            再次检查
          </button>
        </>
      ) : null}
      {error ? (
        <p className="bad" data-testid="cleanup-error" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}
