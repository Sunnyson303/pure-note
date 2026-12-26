// 设置页：自动备份设置与立即备份。

import { useEffect, useState } from "react";
import { api, type AutoBackupStatus } from "../api/client";
import {
  MAX_INTERVAL_HOURS,
  MAX_KEEP,
  MIN_INTERVAL_HOURS,
  MIN_KEEP,
  describeInterval,
  formFromStatus,
  parseIntInRange,
  sameSettings,
  summarize,
} from "../lib/backupSettings";
import type { AutoBackupSettings } from "../api/client";

export function AutoBackupPanel({ onError }: { onError: (message: string) => void }) {
  const [status, setStatus] = useState<AutoBackupStatus | null>(null);
  const [form, setForm] = useState<AutoBackupSettings | null>(null);
  const [intervalInput, setIntervalInput] = useState("");
  const [keepInput, setKeepInput] = useState("");
  const [saved, setSaved] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  const apply = (next: AutoBackupStatus) => {
    setStatus(next);
    const fresh = formFromStatus(next);
    setForm(fresh);
    setIntervalInput(String(fresh.interval_hours));
    setKeepInput(String(fresh.keep));
  };

  const load = async () => {
    try {
      apply(await api.getAutoBackup());
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (!status || !form) {
    return (
      <section className="settings-panel" data-testid="autobackup-panel">
        <h3>自动备份</h3>
        <p className="dim">加载中…</p>
      </section>
    );
  }

  const writable = status.writable;
  const draft: AutoBackupSettings = {
    enabled: form.enabled,
    interval_hours: parseIntInRange(intervalInput, MIN_INTERVAL_HOURS, MAX_INTERVAL_HOURS) ?? -1,
    keep: parseIntInRange(keepInput, MIN_KEEP, MAX_KEEP) ?? -1,
  };
  const changed = !sameSettings(draft, formFromStatus(status));

  const onSave = async () => {
    setError(null);
    setSaved(false);
    const interval = parseIntInRange(intervalInput, MIN_INTERVAL_HOURS, MAX_INTERVAL_HOURS);
    if (interval === null) {
      setError(`自动备份间隔需要在 ${MIN_INTERVAL_HOURS} 到 ${MAX_INTERVAL_HOURS} 小时之间`);
      return;
    }
    const keep = parseIntInRange(keepInput, MIN_KEEP, MAX_KEEP);
    if (keep === null) {
      setError(`自动备份保留份数需要在 ${MIN_KEEP} 到 ${MAX_KEEP} 之间`);
      return;
    }
    setBusy(true);
    try {
      apply(await api.setAutoBackup({ enabled: form.enabled, interval_hours: interval, keep }));
      setSaved(true);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    } finally {
      setBusy(false);
    }
  };

  const onNow = async () => {
    setError(null);
    setSaved(false);
    setBusy(true);
    try {
      apply(await api.autoBackupNow());
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
      try {
        apply(await api.getAutoBackup());
      } catch {
        // 忽略刷新失败
      }
    } finally {
      setBusy(false);
    }
  };

  return (
    <section className="settings-panel" data-testid="autobackup-panel">
      <h3>自动备份</h3>
      <p data-testid="autobackup-summary">{summarize(status)}</p>
      <label className="field-row">
        <input
          type="checkbox"
          data-testid="autobackup-enabled"
          checked={form.enabled}
          disabled={!writable}
          onChange={(event) => setForm({ ...form, enabled: event.target.checked })}
        />
        <span>自动备份</span>
      </label>
      <div className="field-row">
        <label>
          间隔（小时）
          <input
            data-testid="autobackup-interval"
            inputMode="numeric"
            value={intervalInput}
            disabled={!writable}
            onChange={(event) => setIntervalInput(event.target.value)}
          />
        </label>
        <label>
          保留份数
          <input
            data-testid="autobackup-keep"
            inputMode="numeric"
            value={keepInput}
            disabled={!writable}
            onChange={(event) => setKeepInput(event.target.value)}
          />
        </label>
      </div>
      <p className="dim">
        {describeInterval(status.settings.interval_hours)}；保留最近 {status.settings.keep} 份。
      </p>
      {writable ? (
        <div className="field-row">
          <button type="button" className="btn primary" data-testid="autobackup-save" disabled={busy || !changed} onClick={() => void onSave()}>
            保存
          </button>
          <button type="button" className="btn" data-testid="autobackup-now" disabled={busy} onClick={() => void onNow()}>
            立即备份一次
          </button>
        </div>
      ) : (
        <p className="dim">只能在桌面应用的窗口里修改备份设置。</p>
      )}
      {saved ? (
        <p className="dim" data-testid="autobackup-saved">
          已保存，最多 5 分钟内按新设置生效。
        </p>
      ) : null}
      {error ? (
        <p className="bad" data-testid="autobackup-error" role="alert">
          {error}
        </p>
      ) : null}
    </section>
  );
}
