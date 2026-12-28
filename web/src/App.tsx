// 路由、全局快捷键、SSE 订阅、命令注册、对话框挂载。

import { useCallback, useEffect, useRef, useState } from "react";
import { BrowserRouter, Navigate, Route, Routes, useNavigate } from "react-router-dom";
import { DataDialog } from "./components/DataDialog";
import { PageIcon } from "./components/PageIcon";
import { PageView } from "./components/PageView";
import { SearchPalette } from "./components/SearchPalette";
import { SettingsDialog } from "./components/SettingsDialog";
import { Sidebar } from "./components/Sidebar";
import { TrashView } from "./components/TrashView";
import {
  gate,
  isDesktopShell,
  isNewPageShortcut,
  isSearchShortcut,
  registerCommands,
  runCommand,
} from "./lib/commands";
import { subscribe } from "./lib/events";
import { useStore } from "./lib/store";
import { prepareReset } from "./lib/transfer";

function Home({ onError }: { onError: (message: string) => void }) {
  const nodes = useStore((state) => state.nodes);
  const loaded = useStore((state) => state.loaded);
  const navigate = useNavigate();
  const [busy, setBusy] = useState(false);
  if (!loaded) return <div className="center">加载中…</div>;
  if (nodes.length === 0) {
    return (
      <div className="center empty-state" data-testid="empty-state">
        <h2>还没有页面</h2>
        <p className="dim">新建第一个页面，开始记录。</p>
        <button
          type="button"
          className="btn primary"
          data-testid="create-first"
          disabled={busy}
          onClick={() => {
            setBusy(true);
            useStore
              .getState()
              .createPage(null)
              .then((id) => navigate(`/p/${id}?focus=title`))
              .catch((e: unknown) => {
                setBusy(false);
                onError(e instanceof Error ? e.message : String(e));
              });
          }}
        >
          新建第一个页面
        </button>
      </div>
    );
  }
  const first = nodes.find((node) => node.parent_id === null);
  if (!first) return <div className="center">加载中…</div>;
  return <Navigate replace to={`/p/${first.id}`} />;
}

function Shell() {
  const navigate = useNavigate();
  const [toast, setToast] = useState<string | null>(null);
  const [searching, setSearching] = useState(false);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [data, setData] = useState<{ parent: string | null } | null>(null);
  const toastTimer = useRef<ReturnType<typeof setTimeout> | null>(null);
  const loaded = useStore((state) => state.loaded);
  const error = useStore((state) => state.error);
  const sidebarCollapsed = useStore((state) => state.sidebar.collapsed);

  const notify = useCallback((message: string) => {
    setToast(message);
    if (toastTimer.current !== null) clearTimeout(toastTimer.current);
    toastTimer.current = setTimeout(() => setToast(null), 4000);
  }, []);

  useEffect(() => {
    return () => {
      if (toastTimer.current !== null) clearTimeout(toastTimer.current);
    };
  }, []);

  useEffect(() => {
    void useStore.getState().refresh();
  }, []);

  useEffect(() => {
    const onTree = () => {
      void useStore.getState().refresh();
      if (window.location.pathname === "/trash") {
        void useStore.getState().refreshTrash().catch(() => undefined);
      }
    };
    return subscribe({
      onTree,
      onPage: (id, version) => useStore.getState().markRemote(id, version),
      onTreeItem: (id) => useStore.getState().clearRemote(id),
      onReset: () => {
        prepareReset();
        window.location.reload();
      },
      onResync: onTree,
    });
  }, []);

  const newPage = useCallback(async () => {
    try {
      const id = await useStore.getState().createPage(null);
      navigate(`/p/${id}?focus=title`);
    } catch (e) {
      notify(e instanceof Error ? e.message : String(e));
    }
  }, [navigate, notify]);

  useEffect(() => {
    return registerCommands({
      "new-page": () => {
        void newPage();
      },
      search: () => setSearching((value) => !value),
      settings: () => setSettingsOpen(true),
    });
  }, [newPage]);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if ((event.metaKey || event.ctrlKey) && event.key === "\\") {
        event.preventDefault();
        const state = useStore.getState();
        state.setSidebar({ collapsed: !state.sidebar.collapsed });
        return;
      }
      if (isSearchShortcut(event)) {
        event.preventDefault();
        if (gate("search", "key")) setSearching((value) => !value);
        return;
      }
      if (isNewPageShortcut(event, isDesktopShell())) {
        event.preventDefault();
        runCommand("new-page", "key");
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, []);

  return (
    <div className="app">
      <Sidebar
        onError={notify}
        onSearch={() => setSearching(true)}
        onSettings={() => setSettingsOpen(true)}
        onData={(parent) => setData({ parent })}
      />
      <main className={`main ${sidebarCollapsed ? "sidebar-collapsed" : ""}`}>
        {sidebarCollapsed ? (
          <div className="topbar sidebar-expand-bar" style={{ position: "absolute", zIndex: 5 }}>
            <button
              type="button"
              className="icon-btn side-expand"
              aria-label="展开侧边栏"
              onClick={() => useStore.getState().setSidebar({ collapsed: false })}
            >
              <PageIcon icon="fa:solid:angles-right" />
            </button>
          </div>
        ) : null}
        {error && loaded ? (
          <div className="banner">
            <span className="grow">无法连接服务：{error}</span>
            <button type="button" className="btn" onClick={() => void useStore.getState().refresh()}>
              重试
            </button>
          </div>
        ) : null}
        <Routes>
          <Route path="/" element={<Home onError={notify} />} />
          <Route path="/p/:id" element={<PageView onError={notify} />} />
          <Route path="/trash" element={<TrashView onError={notify} />} />
          <Route path="*" element={<Navigate to="/" replace />} />
        </Routes>
        {searching ? <SearchPalette onClose={() => setSearching(false)} /> : null}
        {settingsOpen ? (
          <SettingsDialog
            onClose={() => setSettingsOpen(false)}
            onData={(parent) => {
              setSettingsOpen(false);
              setData({ parent });
            }}
            onError={notify}
          />
        ) : null}
        {data ? <DataDialog onClose={() => setData(null)} importParent={data.parent} /> : null}
        {toast ? (
          <div className="toast" role="status" data-testid="toast">
            <span>{toast}</span>
            <button type="button" className="icon-btn" onClick={() => setToast(null)}>
              关闭
            </button>
          </div>
        ) : null}
      </main>
    </div>
  );
}

export default function App() {
  return (
    <BrowserRouter>
      <Shell />
    </BrowserRouter>
  );
}
