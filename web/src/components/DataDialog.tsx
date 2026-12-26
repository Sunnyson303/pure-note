// 导入、整库备份下载、从备份恢复。

import { useEffect, useRef, useState } from "react";
import { useNavigate } from "react-router-dom";
import { api, type ImportResult, type RestoreResult } from "../api/client";
import { useEscape } from "../lib/useEscape";
import { useStore } from "../lib/store";
import {
  BACKUP_URL,
  formatSize,
  importSummary,
  isBackupFile,
  isImportable,
  limitNotes,
  prepareReset,
  startDownload,
} from "../lib/transfer";

export interface DataDialogProps {
  onClose: () => void;
  importParent: string | null;
}

export function DataDialog({ onClose, importParent }: DataDialogProps) {
  const navigate = useNavigate();
  const [canRestore, setCanRestore] = useState<boolean | null>(null);
  const [importBusy, setImportBusy] = useState(false);
  const [importResult, setImportResult] = useState<ImportResult | null>(null);
  const [importError, setImportError] = useState<string | null>(null);
  const [backupStarted, setBackupStarted] = useState(false);
  const [restoreFile, setRestoreFile] = useState<File | null>(null);
  const [restoreBusy, setRestoreBusy] = useState(false);
  const [restoreResult, setRestoreResult] = useState<RestoreResult | null>(null);
  const [restoreError, setRestoreError] = useState<string | null>(null);
  const closeRef = useRef<HTMLButtonElement>(null);
  const reloadTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  useEffect(() => {
    api
      .health()
      .then((h) => setCanRestore(h.can_restore))
      .catch(() => setCanRestore(false));
    closeRef.current?.focus();
    return () => {
      if (reloadTimer.current !== null) clearTimeout(reloadTimer.current);
    };
  }, []);

  const busy = importBusy || restoreBusy;

  const close = () => {
    if (busy) return;
    if (restoreResult) {
      location.reload();
      return;
    }
    onClose();
  };

  useEscape(close);

  const onImport = async (file: File | undefined) => {
    if (!file) return;
    setImportError(null);
    setImportResult(null);
    if (!isImportable(file.name)) {
      setImportError("只能导入 .md、.markdown 或 .zip 文件");
      return;
    }
    setImportBusy(true);
    try {
      const result = await api.importFile(file, file.name, importParent);
      setImportResult(result);
      await useStore.getState().refresh();
    } catch (e) {
      setImportError(e instanceof Error ? e.message : String(e));
    } finally {
      setImportBusy(false);
    }
  };

  const onRestoreFile = (file: File | undefined) => {
    if (!file) return;
    setRestoreError(null);
    setRestoreResult(null);
    if (!isBackupFile(file.name)) {
      setRestoreError("请选择 .zip 格式的 pure-note 备份文件");
      return;
    }
    setRestoreFile(file);
  };

  const restoreGo = async () => {
    if (!restoreFile || restoreBusy) return;
    setRestoreBusy(true);
    setRestoreError(null);
    try {
      const result = await api.restoreBackup(restoreFile, restoreFile.name);
      prepareReset();
      setRestoreResult(result);
      setRestoreFile(null);
      reloadTimer.current = setTimeout(() => location.reload(), 2500);
    } catch (e) {
      setRestoreError(e instanceof Error ? e.message : String(e));
    } finally {
      setRestoreBusy(false);
    }
  };

  const notes = importResult ? limitNotes(importResult.notes, 5) : null;

  return (
    <div
      className="dialog-back"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) close();
      }}
    >
      <div className="dialog data-dialog" data-testid="data-dialog" role="dialog" aria-label="导入与备份">
        <h2>导入与备份</h2>

        <section className="settings-panel">
          <h3>导入 Markdown</h3>
          <p className="dim">
            {importParent ? "导入到所选页面下。" : "导入为顶层页面。"}支持 .md、.markdown 或 .zip（可包含目录与图片）。
          </p>
          <label className="btn file-btn">
            {importBusy ? "导入中…" : "选择要导入的文件"}
            <input
              type="file"
              data-testid="import-input"
              accept=".md,.markdown,.zip,text/markdown,application/zip"
              disabled={importBusy || restoreBusy}
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                void onImport(file);
              }}
            />
          </label>
          {importError ? (
            <p className="bad" data-testid="import-error" role="alert">
              {importError}
            </p>
          ) : null}
          {importResult && notes ? (
            <div data-testid="import-result" className="import-result">
              <p>{importSummary(importResult)}</p>
              {importResult.notes.length > 0 ? (
                <ul data-testid="import-notes">
                  {notes.shown.map((note) => (
                    <li key={note}>{note}</li>
                  ))}
                </ul>
              ) : null}
              {notes.rest > 0 ? <p className="dim">另有 {notes.rest} 条提示</p> : null}
              {importResult.root_ids[0] ? (
                <button
                  type="button"
                  className="btn primary"
                  data-testid="import-open"
                  onClick={() => {
                    onClose();
                    navigate(`/p/${importResult.root_ids[0]}`);
                  }}
                >
                  打开导入的页面
                </button>
              ) : null}
            </div>
          ) : null}
        </section>

        <section className="settings-panel">
          <h3>整库备份</h3>
          <p className="dim">下载一个 zip，里面是数据库快照与全部附件。</p>
          <button
            type="button"
            className="btn"
            data-testid="backup-download"
            onClick={() => {
              startDownload(BACKUP_URL);
              setBackupStarted(true);
            }}
          >
            下载整库备份
          </button>
          {backupStarted ? (
            <p className="dim" data-testid="backup-started">
              已开始下载整库备份，请在浏览器的下载列表里查看。
            </p>
          ) : null}
        </section>

        <section className="settings-panel">
          <h3>从备份恢复</h3>
          {canRestore === false ? (
            <p className="dim" data-testid="restore-unavailable">
              当前端口不能恢复备份，请在桌面应用的窗口里操作。
            </p>
          ) : (
            <>
              <label className="btn file-btn">
                选择备份文件
                <input
                  type="file"
                  data-testid="restore-input"
                  accept=".zip,application/zip"
                  disabled={canRestore !== true || restoreBusy || importBusy}
                  onChange={(event) => {
                    const file = event.target.files?.[0];
                    event.target.value = "";
                    onRestoreFile(file);
                  }}
                />
              </label>
              {restoreFile && !restoreBusy && !restoreResult ? (
                <div className="restore-confirm" data-testid="restore-confirm">
                  <p>
                    将用备份「{restoreFile.name}」（{formatSize(restoreFile.size)}）替换当前全部内容。恢复前会自动备份当前数据。
                  </p>
                  <div className="field-row">
                    <button type="button" className="btn" data-testid="restore-cancel" onClick={() => setRestoreFile(null)}>
                      取消
                    </button>
                    <button type="button" className="btn danger" data-testid="restore-go" onClick={() => void restoreGo()}>
                      替换当前内容
                    </button>
                  </div>
                </div>
              ) : null}
              {restoreBusy ? (
                <p className="dim" data-testid="restore-working">
                  正在恢复，请不要关闭窗口…
                </p>
              ) : null}
              {restoreResult ? (
                <div data-testid="restore-done">
                  <p>
                    已恢复 {restoreResult.pages} 个页面、{restoreResult.attachments} 个附件。恢复前的备份保存在 backups/
                    {restoreResult.previous_backup}。
                  </p>
                  <button type="button" className="btn primary" data-testid="restore-reload" onClick={() => location.reload()}>
                    重新加载
                  </button>
                </div>
              ) : null}
            </>
          )}
          {restoreError ? (
            <p className="bad" data-testid="restore-error" role="alert">
              {restoreError}
            </p>
          ) : null}
        </section>

        <div className="dialog-actions">
          <button ref={closeRef} type="button" className="btn" data-testid="data-close" disabled={busy} onClick={close}>
            关闭
          </button>
        </div>
      </div>
    </div>
  );
}
