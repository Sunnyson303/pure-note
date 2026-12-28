// 页面容器：标题、图标、封面、面包屑、编辑器、自动保存、草稿恢复、远端变更与冲突。

import { Fragment, useEffect, useRef, useState } from "react";
import type { CSSProperties } from "react";
import { createPortal } from "react-dom";
import { Link, useNavigate, useParams, useSearchParams } from "react-router-dom";
import type { Editor } from "@tiptap/core";
import { ApiError, api, type Page, type PageRef } from "../api/client";
import { loadContent } from "../editor/repair";
import { RichEditor, plainTextOf, stripTransient } from "../editor/RichEditor";
import { Autosaver } from "../lib/autosave";
import type { Draft, SaveStatus } from "../lib/autosave";
import { registerSaver } from "../lib/closeGuard";
import { foldCrumbs } from "../lib/crumbs";
import { clearDraft, draftDiffers, loadDraft, saveDraft } from "../lib/drafts";
import { newPageIcon } from "../lib/icons";
import { useStore } from "../lib/store";
import { parseProps, serializeProps } from "../lib/timeline";
import type { RowProps as RowPropsValue } from "../lib/timeline";
import { isResetting } from "../lib/transfer";
import { useDismiss } from "../lib/useDismiss";
import { ConflictPanel } from "./ConflictPanel";
import { IconPicker } from "./IconPicker";
import { PageCover } from "./PageCover";
import { PageIcon } from "./PageIcon";
import { RowProps } from "./RowProps";

const PEEK_INNER_POPUPS =
  ".peek .calendar, .peek .icon-pop, .peek .handle-menu, .peek .tb-panel, .slash-menu, .dialog-back, .select-pop";

const STATUS_TEXT: Record<SaveStatus, string> = {
  saved: "已保存",
  dirty: "未保存",
  saving: "保存中…",
  offline: "网络不通，内容已暂存在本机，恢复后自动保存",
  conflict: "页面已在别处修改",
  error: "保存失败",
};

function badStatus(status: SaveStatus): boolean {
  return status === "offline" || status === "conflict" || status === "error";
}

type PageState =
  | { id: string; state: "loading" }
  | { id: string; state: "ok"; page: Page }
  | { id: string; state: "notfound" }
  | { id: string; state: "failed"; message: string };

function usePage(id: string | undefined): PageState {
  const [result, setResult] = useState<PageState>({ id: id ?? "", state: "loading" });
  useEffect(() => {
    if (!id) return;
    let alive = true;
    api
      .getPage(id)
      .then((page) => {
        if (alive) setResult({ id: page.id, state: "ok", page });
      })
      .catch((error: unknown) => {
        if (!alive) return;
        if (error instanceof ApiError && error.status === 404) {
          setResult({ id, state: "notfound" });
        } else {
          setResult({ id, state: "failed", message: error instanceof Error ? error.message : String(error) });
        }
      });
    return () => {
      alive = false;
    };
  }, [id]);
  if (result.id !== (id ?? "")) return { id: id ?? "", state: "loading" };
  return result;
}

export function PageView({ onError }: { onError: (message: string) => void }) {
  const { id } = useParams();
  const state = usePage(id);
  if (state.state === "loading") return <div className="center">加载中…</div>;
  if (state.state === "notfound") {
    return (
      <div className="center not-found" data-testid="not-found">
        <div>页面不存在</div>
        <Link to="/trash">去回收站看看</Link>
      </div>
    );
  }
  if (state.state === "failed") return <div className="center">加载失败：{state.message}</div>;
  return <Loaded key={state.page.id} initial={state.page} onError={onError} />;
}

type Restored =
  | { kind: "none" }
  | { kind: "draft"; draft: Draft }
  | { kind: "conflict"; draft: Draft; baseVersion: number };

function restoreState(page: Page): Restored {
  const stored = loadDraft(page.id);
  if (!stored) return { kind: "none" };
  if (stored.baseVersion === page.version) return { kind: "draft", draft: stored.draft };
  if (!draftDiffers(stored.draft, page)) {
    clearDraft(page.id);
    return { kind: "none" };
  }
  return { kind: "conflict", draft: stored.draft, baseVersion: stored.baseVersion };
}

interface PeekProps {
  onClose: () => void;
  onOpenFull: () => void;
}

interface LoadedProps {
  initial: Page;
  onError: (message: string) => void;
  peek?: PeekProps;
}

function Loaded({ initial, onError, peek }: LoadedProps) {
  const navigate = useNavigate();
  const [restored] = useState(() => restoreState(initial));
  const draft = restored.kind === "none" ? null : restored.draft;
  const [title, setTitle] = useState(draft?.title ?? initial.title);
  const [icon, setIcon] = useState(draft?.icon ?? initial.icon ?? "");
  const [cover, setCover] = useState(draft?.cover ?? initial.cover ?? "");
  const [propsStr, setPropsStr] = useState(draft?.props ?? initial.props ?? "");
  const [hasBoard, setHasBoard] = useState(
    initial.has_board || initial.content.includes("timelineBoard"),
  );
  const [status, setStatus] = useState<SaveStatus>(restored.kind === "conflict" ? "conflict" : "saved");
  const [serverVersion, setServerVersion] = useState<number | null>(
    restored.kind === "conflict" ? initial.version : null,
  );
  const [iconOpen, setIconOpen] = useState(false);
  const [crumbs, setCrumbs] = useState<PageRef[]>([
    { id: initial.id, title: initial.title, icon: initial.icon },
  ]);
  const [showRestored, setShowRestored] = useState(restored.kind === "draft");
  const [propsOpen, setPropsOpen] = useState(false);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [initialContent] = useState(() => loadContent(draft?.content ?? initial.content));
  const titleRef = useRef<HTMLInputElement>(null);
  const iconBtnRef = useRef<HTMLButtonElement>(null);
  const iconRef = useRef(icon);
  iconRef.current = icon;
  const isPeek = !!peek;

  const [searchParams, setSearchParams] = useSearchParams();

  const [saver] = useState(
    () =>
      new Autosaver(initial.version, {
        save: (saveDraftValue: Draft, baseVersion: number) =>
          api.updatePage(initial.id, { base_version: baseVersion, ...saveDraftValue }),
        onStatus: (next, detail) => {
          setStatus(next);
          if (next === "conflict" && detail) setServerVersion(Number(detail));
        },
        onSaved: (page) => {
          const store = useStore.getState();
          store.patchNode(initial.id, {
            title: page.title,
            icon: page.icon,
            has_board: page.has_board,
          });
          if (isPeek) void store.refresh();
        },
        persistDraft: (draftValue, base) => saveDraft(initial.id, draftValue, base),
      }),
  );

  // 草稿恢复只做一次：当时可能是普通草稿或重开冲突。
  useEffect(() => {
    if (restored.kind === "draft") saver.edit(restored.draft);
    else if (restored.kind === "conflict") saver.restoreConflict(restored.draft, restored.baseVersion, initial.version);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => registerSaver(saver), [saver]);

  useEffect(() => {
    return () => {
      void saver.flush().finally(() => {
        saver.dispose();
        void useStore.getState().refresh();
      });
    };
  }, [saver]);

  useEffect(() => {
    const onBeforeUnload = (event: BeforeUnloadEvent) => {
      if (!isResetting() && saver.hasUnsaved) {
        void saver.flush();
        event.preventDefault();
      }
    };
    const onVisibility = () => {
      if (document.visibilityState === "hidden") void saver.flush();
    };
    window.addEventListener("beforeunload", onBeforeUnload);
    document.addEventListener("visibilitychange", onVisibility);
    return () => {
      window.removeEventListener("beforeunload", onBeforeUnload);
      document.removeEventListener("visibilitychange", onVisibility);
    };
  }, [saver]);

  useEffect(() => {
    if (!isPeek && searchParams.get("focus") === "title") {
      titleRef.current?.focus();
      const next = new URLSearchParams(searchParams);
      next.delete("focus");
      setSearchParams(next, { replace: true });
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  useEffect(() => {
    let alive = true;
    api
      .breadcrumbs(initial.id)
      .then((next) => {
        if (alive) setCrumbs(next);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, [initial.id, title, icon]);

  useEffect(() => {
    if (iconRef.current || restored.kind === "conflict") return;
    let alive = true;
    newPageIcon()
      .then((value) => {
        if (!alive || iconRef.current) return;
        setIcon(value);
        useStore.getState().patchNode(initial.id, { icon: value });
        saver.edit({ icon: value });
        void saver.flush();
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const remote = useStore((state) => state.remote[initial.id]);
  const inTree = useStore((state) =>
    state.loaded ? state.nodes.some((node) => node.id === initial.id) : true,
  );
  const parentHasBoard = useStore((state) => {
    const node = state.nodes.find((n) => n.id === initial.id);
    if (!node?.parent_id) return false;
    return state.nodes.find((n) => n.id === node.parent_id)?.has_board === true;
  });

  const staleRemote =
    typeof remote === "number" && remote > saver.baseVersion && status !== "conflict";
  const deletedElsewhere =
    remote === "gone" || (!inTree && status !== "conflict");

  const setIconValue = (value: string) => {
    setIcon(value);
  };

  const adopt = (fresh: Page) => {
    saver.discardPending(fresh);
    setTitle(fresh.title);
    setIcon(fresh.icon ?? "");
    setCover(fresh.cover ?? "");
    setPropsStr(fresh.props ?? "");
    setHasBoard(fresh.content.includes("timelineBoard"));
    editor?.commands.setContent(loadContent(fresh.content), { emitUpdate: false });
    useStore.getState().patchNode(initial.id, {
      title: fresh.title,
      icon: fresh.icon,
      has_board: fresh.has_board,
    });
    setServerVersion(null);
    useStore.getState().clearRemote(initial.id);
    setShowRestored(false);
  };

  const reloadFromServer = async () => {
    try {
      const fresh = await api.getPage(initial.id);
      if (saver.hasUnsaved) {
        saver.restoreConflict(saver.takePending() ?? {}, saver.baseVersion, fresh.version);
      } else {
        adopt(fresh);
      }
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  const resolveDiscard = async () => {
    try {
      const fresh = await api.getPage(initial.id);
      adopt(fresh);
    } catch (e) {
      onError(`读取失败，你的修改还保留着：${e instanceof Error ? e.message : String(e)}`);
    }
  };

  const resolveOverwrite = async () => {
    let content = initial.content;
    let plain = "";
    if (editor) {
      content = JSON.stringify(stripTransient(editor.getJSON()));
      plain = plainTextOf(editor);
    }
    saver.edit({ title, icon, cover, props: propsStr, content, plain_text: plain });
    await saver.resolveOverwrite(serverVersion ?? initial.version);
  };

  const resolveSaveCopy = async () => {
    try {
      let content = initial.content;
      let plain = "";
      if (editor) {
        content = JSON.stringify(stripTransient(editor.getJSON()));
        plain = plainTextOf(editor);
      }
      const copy = await api.createPage({
        parent_id: initial.parent_id,
        title: `${title || "无标题"}（我的修改）`,
        content,
        plain_text: plain,
        icon: null,
        props: null,
        place: { first: false, after: initial.id, before: null },
      });
      try {
        adopt(await api.getPage(initial.id));
      } catch {
        onError("副本已创建，但采用对方版本失败，仍停留在冲突状态");
        void useStore.getState().refresh();
        return;
      }
      await useStore.getState().refresh();
      onError("已另存为副本");
      navigate(`/p/${copy.id}`);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
    }
  };

  const changeProps = (next: RowPropsValue) => {
    const serialized = serializeProps(next);
    setPropsStr(serialized);
    saver.edit({ props: serialized });
    void saver.flush();
  };

  const changeCover = (next: string) => {
    setCover(next);
    saver.edit({ cover: next });
    void saver.flush();
  };

  const showProps = parentHasBoard && (propsOpen || propsStr !== "");
  const pageClass = `page ${hasBoard ? "wide" : ""}`;
  const displayCrumbs = crumbs.map((crumb, index) =>
    index === crumbs.length - 1 && crumb.id === initial.id
      ? { ...crumb, title, icon: icon || null }
      : crumb,
  );

  const conflictPanel =
    status === "conflict" ? (
      <ConflictPanel
        pageId={initial.id}
        reopened={restored.kind === "conflict"}
        ready={editor !== null}
        mine={() => ({
          title,
          content: editor ? JSON.stringify(stripTransient(editor.getJSON())) : initial.content,
        })}
        onSeen={(version) => setServerVersion(version)}
        onDiscard={resolveDiscard}
        onOverwrite={resolveOverwrite}
        onSaveCopy={resolveSaveCopy}
      />
    ) : null;

  const body = (
    <div className={pageClass}>
      {conflictPanel}
      {staleRemote ? (
        <div className="banner updated-banner" data-testid="updated-banner">
          页面已更新……这里没有自动刷新。
          <button type="button" className="btn" data-testid="updated-refresh" onClick={() => void reloadFromServer()}>
            刷新
          </button>
        </div>
      ) : null}
      {deletedElsewhere ? (
        <div className="banner deleted-banner" data-testid="deleted-banner">
          这个页面已在别处被删除。
          <Link to="/trash">打开回收站</Link>
        </div>
      ) : null}
      {showRestored ? <div className="banner restored-banner">已恢复上次未保存的内容。</div> : null}
      <PageCover cover={cover} onChange={changeCover} onError={onError} />
      <div className={`page-head ${cover ? "has-cover" : ""}`}>
        <button
          ref={iconBtnRef}
          type="button"
          className="page-icon"
          data-testid="page-icon"
          aria-label="选择图标"
          onClick={() => setIconOpen((v) => !v)}
        >
          {icon ? <PageIcon icon={icon} tight /> : <span className="page-icon-add">＋ 添加图标</span>}
        </button>
        {iconOpen ? (
          <IconPicker
            current={icon || null}
            anchor={iconBtnRef.current}
            onPick={(value, keepOpen) => {
              setIconValue(value);
              useStore.getState().patchNode(initial.id, { icon: value });
              saver.edit({ icon: value });
              if (!keepOpen) setIconOpen(false);
            }}
            onRemove={() => {
              setIcon("");
              setIconOpen(false);
              useStore.getState().patchNode(initial.id, { icon: null });
              saver.edit({ icon: "" });
            }}
            onClose={() => setIconOpen(false)}
          />
        ) : null}
        {parentHasBoard && !showProps ? (
          <button type="button" className="props-add" data-testid="props-add" onClick={() => setPropsOpen(true)}>
            ＋ 添加日期
          </button>
        ) : null}
      </div>
      <input
        ref={titleRef}
        className="title-input"
        data-testid="title-input"
        placeholder="无标题"
        value={title}
        onChange={(event) => {
          const value = event.target.value;
          setTitle(value);
          useStore.getState().patchNode(initial.id, { title: value });
          saver.edit({ title: value });
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter" && !event.nativeEvent.isComposing && event.keyCode !== 229) {
            event.preventDefault();
            editor?.commands.focus("start");
          }
        }}
        onBlur={() => void saver.flush()}
      />
      {showProps ? <RowProps value={parseProps(propsStr)} onChange={changeProps} /> : null}
      <div className="editor" data-testid="editor" onBlur={() => void saver.flush()}>
        <RichEditor
          initialContent={initialContent}
          onChange={(json, plain) => {
            setHasBoard(json.includes('"timelineBoard"'));
            saver.edit({ content: json, plain_text: plain });
          }}
          onNotify={onError}
          onReady={setEditor}
          onOpenPage={(id) => navigate(`/p/${id}`)}
          pageId={initial.id}
        />
      </div>
    </div>
  );

  const statusView = (
    <span
      className={`status ${badStatus(status) ? "bad" : ""}`}
      data-testid="save-status"
      role="status"
      aria-live="polite"
    >
      {STATUS_TEXT[status]}
    </span>
  );

  if (peek) {
    return (
      <>
        <div className="drawer-head peek-head">
          <button type="button" className="peek-open" data-testid="peek-open" onClick={peek.onOpenFull}>
            ↗ 打开为整页
          </button>
          {statusView}
          <button type="button" className="icon-btn peek-close" data-testid="peek-close" aria-label="关闭" onClick={peek.onClose}>
            ✕
          </button>
        </div>
        <div className="scroll">{body}</div>
      </>
    );
  }

  return (
    <>
      <div className="topbar">
        <Breadcrumbs crumbs={displayCrumbs} />
        {statusView}
      </div>
      <div className="scroll">{body}</div>
    </>
  );
}

function CrumbsMenu({ hidden, pos, onClose }: { hidden: PageRef[]; pos: { left: number; top: number }; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  useDismiss([ref], onClose);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing || event.keyCode === 229) return;
      event.preventDefault();
      onClose();
    };
    window.addEventListener("keydown", onKey);
    const onResize = () => onClose();
    window.addEventListener("resize", onResize);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("resize", onResize);
    };
  }, [onClose]);
  return createPortal(
    <div
      ref={ref}
      className="crumbs-menu"
      data-testid="crumbs-menu"
      style={{ position: "fixed", left: pos.left, top: pos.top, zIndex: 40 } as CSSProperties}
    >
      {hidden.map((crumb) => (
        <Link key={crumb.id} to={`/p/${crumb.id}`} onClick={onClose} className="crumb-item">
          <PageIcon icon={crumb.icon} />
          <span>{crumb.title || "无标题"}</span>
        </Link>
      ))}
    </div>,
    document.body,
  );
}

function Breadcrumbs({ crumbs }: { crumbs: PageRef[] }) {
  const [open, setOpen] = useState(false);
  const [pos, setPos] = useState({ left: 0, top: 0 });
  const buttonRef = useRef<HTMLButtonElement>(null);
  const items = foldCrumbs(crumbs);
  return (
    <nav className="crumbs" aria-label="面包屑">
      {items.map((item, index) => {
        const sep =
          index > 0 ? (
            <span className="crumb-sep" aria-hidden="true">
              /
            </span>
          ) : null;
        if (item.kind === "more") {
          return (
            <Fragment key="more">
              {sep}
              <span className="crumb-more-wrap">
                <button
                  ref={buttonRef}
                  type="button"
                  className="crumb-more"
                  data-testid="crumbs-more"
                  aria-label="显示更多上级页面"
                  onClick={() => {
                    const rect = buttonRef.current?.getBoundingClientRect();
                    if (rect) setPos({ left: rect.left, top: rect.bottom + 4 });
                    setOpen((v) => !v);
                  }}
                >
                  …
                </button>
                {open ? <CrumbsMenu hidden={item.hidden} pos={pos} onClose={() => setOpen(false)} /> : null}
              </span>
            </Fragment>
          );
        }
        const last = index === items.length - 1;
        return (
          <Fragment key={item.crumb.id}>
            {sep}
            {last ? (
              <span className="here" aria-current="page">
                {item.crumb.title || "无标题"}
              </span>
            ) : (
              <Link to={`/p/${item.crumb.id}`} className="crumb-link">
                {item.crumb.title || "无标题"}
              </Link>
            )}
          </Fragment>
        );
      })}
    </nav>
  );
}

export function PagePeek({
  id,
  onClose,
  onError,
}: {
  id: string;
  onClose: () => void;
  onError: (message: string) => void;
}) {
  const page = usePage(id);
  const navigate = useNavigate();
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing || event.keyCode === 229) return;
      if (event.defaultPrevented) return;
      if (document.querySelector(PEEK_INNER_POPUPS)) return;
      onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [onClose]);

  return createPortal(
    <>
      <div
        className="drawer-mask peek-mask"
        data-testid="peek-mask"
        onMouseDown={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
      />
      <aside className="drawer peek" role="dialog" data-testid="peek">
        {page.state === "ok" ? (
          <Loaded
            key={page.page.id}
            initial={page.page}
            onError={onError}
            peek={{
              onClose,
              onOpenFull: () => {
                onClose();
                navigate(`/p/${id}`);
              },
            }}
          />
        ) : (
          <>
            <div className="drawer-head peek-head">
              <button type="button" className="icon-btn peek-close" data-testid="peek-close" aria-label="关闭" onClick={onClose}>
                ✕
              </button>
            </div>
            <div className="center">
              {page.state === "loading" ? (
                "加载中…"
              ) : page.state === "notfound" ? (
                <span data-testid="not-found">页面不存在</span>
              ) : page.state === "failed" ? (
                `加载失败：${page.message}`
              ) : null}
            </div>
          </>
        )}
      </aside>
    </>,
    document.body,
  );
}
