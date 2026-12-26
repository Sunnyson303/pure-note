// 编辑器容器：TipTap 实例、上传编排、粘贴/拖放、BubbleMenu 与块手柄。

import { useEffect, useReducer, useRef, useState } from "react";
import { EditorContent, useEditor } from "@tiptap/react";
import { BubbleMenu } from "@tiptap/react/menus";
import type { Editor, JSONContent } from "@tiptap/core";
import type { Node as PMNode } from "@tiptap/pm/model";
import { NodeSelection } from "@tiptap/pm/state";
import type { EditorView } from "@tiptap/pm/view";
import { HandleMenu } from "./HandleMenu";
import { Toolbar } from "./Toolbar";
import { buildExtensions, type EditorHooks } from "./extensions";
import { checkImageFile, uploadImageFile } from "./imageUpload";
import { looksLikeMarkdown, sanitizeHtml } from "./paste";

export interface RichEditorProps {
  initialContent: JSONContent | string;
  onChange(json: string, plainText: string): void;
  onNotify(message: string): void;
  onReady?(editor: Editor): void;
  onOpenPage(id: string): void;
  pageId: string;
}

export function plainTextOf(editor: Editor): string {
  return editor.getText({ blockSeparator: "\n" });
}

function stripNode(node: JSONContent): JSONContent | null {
  if (node.type === "imageBlock" && (node.attrs?.uploadId || !node.attrs?.src)) return null;
  const next: JSONContent = { ...node };
  if (node.content) {
    const content = node.content
      .map((child) => stripNode(child))
      .filter((child): child is JSONContent => child !== null);
    next.content = content;
  }
  return next;
}

export function stripTransient(doc: JSONContent): JSONContent {
  const out = stripNode(doc);
  return out ?? { type: "doc", content: [] };
}

export function RichEditor(props: RichEditorProps) {
  const { initialContent, pageId } = props;
  const latest = useRef({
    onChange: props.onChange,
    onNotify: props.onNotify,
    onReady: props.onReady,
    onOpenPage: props.onOpenPage,
  });
  latest.current = {
    onChange: props.onChange,
    onNotify: props.onNotify,
    onReady: props.onReady,
    onOpenPage: props.onOpenPage,
  };
  const editorRef = useRef<Editor | null>(null);
  const pending = useRef(new Map<string, File>());
  const seq = useRef(0);
  const fileInputRef = useRef<HTMLInputElement>(null);
  const [, force] = useReducer((n: number) => n + 1, 0);

  function notifyReady(editor: Editor): void {
    editorRef.current = editor;
    latest.current.onReady?.(editor);
  }

  function findImage(uploadId: string): { pos: number; node: PMNode } | null {
    const ed = editorRef.current;
    if (!ed) return null;
    let found: { pos: number; node: PMNode } | null = null;
    ed.state.doc.descendants((node, pos) => {
      if (!found && node.type.name === "imageBlock" && node.attrs.uploadId === uploadId) {
        found = { pos, node };
      }
    });
    return found;
  }

  function setNodeAttrs(uploadId: string, attrs: Record<string, unknown>): void {
    const ed = editorRef.current;
    const found = findImage(uploadId);
    if (!ed || !found) return;
    ed.view.dispatch(
      ed.state.tr.setNodeMarkup(found.pos, undefined, { ...found.node.attrs, ...attrs }),
    );
  }

  async function upload(uploadId: string, file: File): Promise<void> {
    setNodeAttrs(uploadId, { error: null });
    try {
      const uploaded = await uploadImageFile(file);
      pending.current.delete(uploadId);
      setNodeAttrs(uploadId, { src: uploaded.src, alt: uploaded.alt, uploadId: null, error: null });
    } catch (e) {
      setNodeAttrs(uploadId, { error: e instanceof Error ? e.message : String(e) });
    }
  }

  function retryUpload(uploadId: string): void {
    const file = pending.current.get(uploadId);
    if (file) void upload(uploadId, file);
    else setNodeAttrs(uploadId, { error: "原文件已不可用，请移除后重新选择" });
  }

  function discardUpload(uploadId: string): void {
    pending.current.delete(uploadId);
    const ed = editorRef.current;
    const found = findImage(uploadId);
    if (ed && found) {
      ed.view.dispatch(ed.state.tr.delete(found.pos, found.pos + found.node.nodeSize));
    }
  }

  function insertImages(files: File[], at?: number): void {
    const ed = editorRef.current;
    if (!ed) return;
    let insertAt = at;
    for (const file of files) {
      const check = checkImageFile(file);
      if (!check.ok) {
        latest.current.onNotify(`${file.name || "图片"}：${check.reason}`);
        continue;
      }
      seq.current += 1;
      const uploadId = `up-${Date.now()}-${seq.current}`;
      pending.current.set(uploadId, file);
      const node = { type: "imageBlock", attrs: { uploadId, src: null } };
      if (insertAt !== undefined) {
        ed.chain().focus().insertContentAt(insertAt, node).run();
        insertAt = undefined;
      } else {
        ed.chain().focus().insertContent(node).run();
      }
      void upload(uploadId, file);
    }
  }

  const [hooks] = useState<EditorHooks>(() => ({
    onRetry: (id: string) => retryUpload(id),
    onDiscard: (id: string) => discardUpload(id),
    slash: { pickImage: () => fileInputRef.current?.click() },
    openPage: (id: string) => latest.current.onOpenPage(id),
    board: { pageId, onNotify: (message: string) => latest.current.onNotify(message) },
  }));

  function handlePaste(view: EditorView, event: ClipboardEvent): boolean {
    const cb = event.clipboardData;
    if (!cb) return false;
    const files = Array.from(cb.files ?? []).filter((file) => file.type.startsWith("image/"));
    if (files.length > 0) {
      event.preventDefault();
      insertImages(files);
      return true;
    }
    const ed = editorRef.current;
    if (!ed) return false;
    const { $from } = view.state.selection;
    if ($from.parent.type.name === "codeBlock") return false;
    const html = cb.getData("text/html");
    if (html) {
      event.preventDefault();
      ed.chain().focus().insertContent(sanitizeHtml(html), { parseOptions: { preserveWhitespace: false } }).run();
      return true;
    }
    const text = cb.getData("text/plain");
    if (text && looksLikeMarkdown(text)) {
      event.preventDefault();
      ed.chain().focus().insertContent(text, { contentType: "markdown" }).run();
      return true;
    }
    return false;
  }

  function handleDrop(view: EditorView, event: DragEvent): boolean {
    const files = Array.from(event.dataTransfer?.files ?? []).filter((file) =>
      file.type.startsWith("image/"),
    );
    if (files.length === 0) return false;
    event.preventDefault();
    const pos = view.posAtCoords({ left: event.clientX, top: event.clientY })?.pos;
    insertImages(files, pos);
    return true;
  }

  const editor = useEditor({
    extensions: buildExtensions(hooks),
    content: initialContent,
    contentType: typeof initialContent === "string" ? "markdown" : "json",
    onUpdate: ({ editor: e }) => {
      latest.current.onChange(JSON.stringify(stripTransient(e.getJSON())), plainTextOf(e));
      force();
    },
    onCreate: ({ editor: e }) => {
      notifyReady(e);
    },
    editorProps: {
      attributes: {
        "aria-label": "页面正文",
        "data-testid": "prosemirror",
      },
      handlePaste: (view, event) => handlePaste(view, event),
      handleDrop: (view, event) => handleDrop(view, event),
    },
  });

  useEffect(() => {
    if (editor) notifyReady(editor);
    // onReady 只在实例变化时通知；回调经 latest 取最新。
  }, [editor]);

  useEffect(() => {
    const pendingMap = pending.current;
    return () => {
      pendingMap.clear();
    };
  }, []);

  return (
    <div className="rich-editor">
      <input
        ref={fileInputRef}
        type="file"
        hidden
        multiple
        accept="image/png,image/jpeg,image/gif,image/webp,image/avif"
        data-testid="image-file-input"
        onChange={(event) => {
          const files = Array.from(event.target.files ?? []);
          event.target.value = "";
          insertImages(files);
        }}
      />
      {editor ? (
        <>
          <BubbleMenu
            editor={editor}
            options={{ placement: "top" }}
            shouldShow={({ editor: e, state }) =>
              e.isEditable &&
              !state.selection.empty &&
              !(state.selection instanceof NodeSelection && state.selection.node.isBlock) &&
              !e.isActive("codeBlock") &&
              !e.isActive("imageBlock")
            }
          >
            <Toolbar editor={editor} />
          </BubbleMenu>
          <HandleMenu editor={editor} />
        </>
      ) : null}
      <EditorContent editor={editor} />
    </div>
  );
}
