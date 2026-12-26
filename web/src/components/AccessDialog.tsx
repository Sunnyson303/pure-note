// 设置页：本机浏览器访问开关与固定端口。

import { useEffect, useRef, useState } from "react";
import { api, type AccessInfo } from "../api/client";
import { DEFAULT_PORT, accessMode, parsePort, statusText } from "../lib/access";

export function AccessPanel({ onError }: { onError: (message: string) => void }) {
  const [info, setInfo] = useState<AccessInfo | null>(null);
  const [portInput, setPortInput] = useState(String(DEFAULT_PORT));
  const [error, setError] = useState<string | null>(null);
  const [copyState, setCopyState] = useState<"idle" | "done">("idle");
  const [busy, setBusy] = useState(false);
  const copyTimer = useRef<ReturnType<typeof setTimeout> | null>(null);

  const apply = (next: AccessInfo) => {
    setInfo(next);
    setPortInput(next.port > 0 ? String(next.port) : String(DEFAULT_PORT));
  };

  const load = async () => {
    try {
      apply(await api.getAccess());
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  useEffect(() => {
    void load();
    return () => {
      if (copyTimer.current !== null) clearTimeout(copyTimer.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  if (!info) {
    return (
      <section className="settings-panel" data-testid="access-panel">
        <h3>本机浏览器访问</h3>
        <p className="dim">加载中…</p>
      </section>
    );
  }
  const mode = accessMode(info);
  const url = info.url;

  const onToggle = async () => {
    if (busy) return;
    setError(null);
    if (!info.enabled) {
      const port = parsePort(portInput);
      if (port === null) {
        setError("端口需要在 1024 到 65535 之间。");
        return;
      }
      setBusy(true);
      try {
        apply(await api.setAccess(true, port));
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
        await load();
      } finally {
        setBusy(false);
      }
    } else {
      setBusy(true);
      try {
        apply(await api.setAccess(false));
      } catch (e) {
        setError(e instanceof Error ? e.message : String(e));
        await load();
      } finally {
        setBusy(false);
      }
    }
  };

  const onCopy = async () => {
    if (!url) return;
    try {
      await navigator.clipboard.writeText(url);
      setCopyState("done");
      if (copyTimer.current !== null) clearTimeout(copyTimer.current);
      copyTimer.current = setTimeout(() => setCopyState("idle"), 1500);
    } catch {
      setError("复制失败，请手动选中复制");
    }
  };

  return (
    <section className="settings-panel" data-testid="access-panel">
      <h3>本机浏览器访问</h3>
      {mode === "unavailable" ? (
        <p className="dim" data-testid="access-unavailable">
          当前不是桌面应用，不能在这里开启浏览器访问。独立服务进程请用 --port 指定端口。
        </p>
      ) : null}
      <p data-testid="access-status">{statusText(info)}</p>
      {url ? (
        <div className="field-row">
          <input readOnly data-testid="access-url" value={url} onFocus={(event) => event.target.select()} />
          <button type="button" className="btn" data-testid="access-copy" onClick={() => void onCopy()}>
            {copyState === "done" ? "已复制" : "复制"}
          </button>
        </div>
      ) : null}
      {mode === "editable" ? (
        <div className="field-row">
          <input
            data-testid="access-port"
            inputMode="numeric"
            value={portInput}
            disabled={info.enabled}
            onChange={(event) => setPortInput(event.target.value)}
            aria-label="端口"
          />
          <button type="button" className="btn primary" data-testid="access-toggle" disabled={busy} onClick={() => void onToggle()}>
            {info.enabled ? "关闭" : "开启"}
          </button>
        </div>
      ) : null}
      {mode === "readonly" ? <p className="dim">只能在桌面应用的窗口里修改。</p> : null}
      {error ? (
        <p className="bad" data-testid="access-error" role="alert">
          {error}
        </p>
      ) : null}
      <p className="warn" data-testid="access-warning">
        注意：本机浏览器访问没有认证。本机上的其他程序或网页都能读取这份数据，请不要在公共电脑上开启。
      </p>
    </section>
  );
}
