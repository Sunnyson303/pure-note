// 设置页：本机浏览器访问、自动备份、附件清理、导入与备份入口。

import { useEffect, useRef } from "react";
import { useEscape } from "../lib/useEscape";
import { AccessPanel } from "./AccessDialog";
import { AttachmentCleanupPanel } from "./AttachmentCleanupPanel";
import { AutoBackupPanel } from "./AutoBackupPanel";

export interface SettingsDialogProps {
  onClose: () => void;
  onData: (parent: string | null) => void;
  onError?: (message: string) => void;
}

export function SettingsDialog({ onClose, onData, onError }: SettingsDialogProps) {
  const closeRef = useRef<HTMLButtonElement>(null);
  useEscape(onClose);

  useEffect(() => {
    closeRef.current?.focus();
  }, []);

  const notify = onError ?? ((message: string) => window.alert(message));

  return (
    <div
      className="dialog-back"
      onMouseDown={(event) => {
        if (event.target === event.currentTarget) onClose();
      }}
    >
      <div className="dialog data-dialog" data-testid="settings-dialog" role="dialog" aria-label="设置">
        <h2>设置</h2>
        <AccessPanel onError={notify} />
        <AutoBackupPanel onError={notify} />
        <AttachmentCleanupPanel />
        <section className="settings-panel">
          <h3>导入与备份</h3>
          <p className="dim">导入 Markdown / zip、下载整库备份、从备份恢复。</p>
          <button
            type="button"
            className="btn"
            data-testid="settings-open-data"
            onClick={() => {
              onData(null);
              onClose();
            }}
          >
            打开导入与备份…
          </button>
        </section>
        <div className="dialog-actions">
          <button ref={closeRef} type="button" className="btn primary" data-testid="settings-close" onClick={onClose}>
            完成
          </button>
        </div>
      </div>
    </div>
  );
}
