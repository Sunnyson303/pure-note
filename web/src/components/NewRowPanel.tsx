// 新建时间线条目面板：右侧抽屉，可写正文。标题回车跳到正文，Cmd+Enter 创建。

import { useEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { useNavigate } from "react-router-dom";
import type { Editor, JSONContent } from "@tiptap/core";
import { api, type CreatePageRequest } from "../api/client";
import { RichEditor, plainTextOf, stripTransient } from "../editor/RichEditor";
import { IconPicker } from "./IconPicker";
import { PageIcon } from "./PageIcon";
import { RowProps } from "./RowProps";
import { DEFAULT_PAGE_ICON, newPageIcon } from "../lib/icons";
import { formatDay, serializeProps, today } from "../lib/timeline";
import type { RowProps as RowPropsValue } from "../lib/timeline";

const EMPTY_DOC: JSONContent = { type: "doc", content: [{ type: "paragraph" }] };
const INNER_POPUPS =
  ".new-row .calendar, .new-row .icon-pop, .select-pop, .slash-menu, .tb-panel";

export interface NewRowPanelProps {
  parentId: string;
  status: string | null;
  onClose: () => void;
  onCreated: (id: string) => void;
  onError: (message: string) => void;
}

export function NewRowPanel({ parentId, status, onClose, onCreated, onError }: NewRowPanelProps) {
  const navigate = useNavigate();
  const [title, setTitle] = useState("");
  const [icon, setIcon] = useState("");
  const [props, setProps] = useState<RowPropsValue>(() => {
    const date = formatDay(today());
    const initial: RowPropsValue = { start: date, end: date };
    if (status) initial.status = status;
    return initial;
  });
  const [busy, setBusy] = useState(false);
  const [editor, setEditor] = useState<Editor | null>(null);
  const [iconOpen, setIconOpen] = useState(false);
  const titleRef = useRef<HTMLInputElement>(null);
  const iconBtnRef = useRef<HTMLButtonElement>(null);

  useEffect(() => {
    titleRef.current?.focus();
  }, []);

  useEffect(() => {
    let alive = true;
    newPageIcon()
      .then((value) => {
        if (alive) setIcon((cur) => cur || value);
      })
      .catch(() => undefined);
    return () => {
      alive = false;
    };
  }, []);

  useEffect(() => {
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key !== "Escape" || event.isComposing || event.keyCode === 229) return;
      if (event.defaultPrevented) return;
      if (document.querySelector(INNER_POPUPS)) return;
      onClose();
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [onClose]);

  const create = async () => {
    if (busy) return;
    setBusy(true);
    try {
      const body: CreatePageRequest = {
        parent_id: parentId,
        title: title.trim(),
        icon: icon || null,
        props: serializeProps(props) || null,
        content: "",
        plain_text: "",
        place: null,
      };
      if (editor && !editor.isEmpty) {
        body.content = JSON.stringify(stripTransient(editor.getJSON()));
        body.plain_text = plainTextOf(editor);
      }
      const page = await api.createPage(body);
      onCreated(page.id);
    } catch (e) {
      onError(e instanceof Error ? e.message : String(e));
      setBusy(false);
    }
  };

  return createPortal(
    <>
      <div
        className="drawer-mask new-row-mask"
        data-testid="new-row-mask"
        onMouseDown={(event) => {
          if (event.target === event.currentTarget) onClose();
        }}
      />
      <aside
        className="drawer new-row"
        data-testid="new-row"
        role="dialog"
        aria-label="新建条目"
        onKeyDown={(event) => {
          if (event.key === "Enter" && event.metaKey && !event.nativeEvent.isComposing) {
            event.preventDefault();
            void create();
          }
        }}
      >
        <div className="drawer-head new-row-head">
          <div className="new-row-leading">
            <button
              ref={iconBtnRef}
              type="button"
              className="new-row-icon"
              data-testid="new-row-icon"
              data-icon={icon}
              aria-label="选择图标"
              onClick={() => setIconOpen((v) => !v)}
            >
              {icon ? <PageIcon icon={icon} fallback={DEFAULT_PAGE_ICON} /> : <PageIcon icon={DEFAULT_PAGE_ICON} />}
            </button>
            <input
              ref={titleRef}
              className="new-row-title"
              data-testid="new-row-title"
              placeholder="无标题"
              value={title}
              onChange={(event) => setTitle(event.target.value)}
              onKeyDown={(event) => {
                if (event.key === "Enter" && !event.metaKey && !event.nativeEvent.isComposing) {
                  event.preventDefault();
                  editor?.commands.focus("start");
                }
              }}
            />
          </div>
          <button type="button" className="icon-btn" data-testid="new-row-close" aria-label="关闭" onClick={onClose}>
            ✕
          </button>
        </div>
        {iconOpen ? (
          <IconPicker
            current={icon || null}
            anchor={iconBtnRef.current}
            onPick={(value) => {
              setIcon(value);
              setIconOpen(false);
            }}
            onRemove={() => {
              setIcon("");
              setIconOpen(false);
            }}
            onClose={() => setIconOpen(false)}
          />
        ) : null}
        <div className="new-row-body">
          <RowProps value={props} onChange={setProps} stacked />
          <div
            className="editor new-row-editor"
            data-testid="new-row-editor"
            onClick={(event) => {
              if (event.target === event.currentTarget) editor?.commands.focus("end");
            }}
          >
            <RichEditor
              initialContent={EMPTY_DOC}
              onChange={() => undefined}
              onNotify={onError}
              onReady={setEditor}
              onOpenPage={(id) => {
                onClose();
                navigate(`/p/${id}`);
              }}
              pageId=""
            />
          </div>
        </div>
        <div className="drawer-foot new-row-foot">
          <button type="button" className="btn" data-testid="new-row-cancel" onClick={onClose}>
            取消
          </button>
          <button type="button" className="btn primary" data-testid="new-row-create" disabled={busy} onClick={() => void create()}>
            {busy ? "创建中…" : "创建 ⌘↵"}
          </button>
        </div>
      </aside>
    </>,
    document.body,
  );
}
