// 块左侧手柄与菜单：上移、下移、复制、转换类型、删除。

import { useEffect, useRef, useState } from "react";
import DragHandle from "@tiptap/extension-drag-handle-react";
import type { Editor } from "@tiptap/core";
import { useDismiss } from "../lib/useDismiss";
import {
  CONVERT_KINDS,
  CONVERT_LABELS,
  convertBlock,
  deleteBlock,
  duplicateBlock,
  moveBlock,
} from "./blockOps";
import type { BlockRef, ConvertKind } from "./blockOps";

export function HandleMenu({ editor }: { editor: Editor }) {
  const [block, setBlock] = useState<BlockRef | null>(null);
  const [open, setOpen] = useState(false);
  const [convertOpen, setConvertOpen] = useState(false);
  const menuRef = useRef<HTMLDivElement>(null);
  const btnRef = useRef<HTMLButtonElement>(null);

  useDismiss([menuRef, btnRef], () => setOpen(false), open);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setOpen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open]);

  const run = (action: () => void) => {
    action();
    setOpen(false);
    setConvertOpen(false);
  };

  return (
    <DragHandle
      editor={editor}
      nested
      onNodeChange={({ node, pos }) => {
        if (node) setBlock({ pos, size: node.nodeSize });
        else setBlock(null);
      }}
    >
      <div className="block-handle" data-testid="block-handle">
        <button
          ref={btnRef}
          type="button"
          className="handle-btn"
          aria-label="块菜单"
          aria-haspopup="menu"
          aria-expanded={open}
          onClick={() => {
            setOpen((value) => !value);
            setConvertOpen(false);
          }}
        >
          ⋮⋮
        </button>
        {open && block ? (
          <div className="handle-menu" role="menu" data-testid="handle-menu" ref={menuRef}>
            <button type="button" role="menuitem" onClick={() => run(() => moveBlock(editor, block, "up"))}>
              上移
            </button>
            <button type="button" role="menuitem" onClick={() => run(() => moveBlock(editor, block, "down"))}>
              下移
            </button>
            <button type="button" role="menuitem" onClick={() => run(() => duplicateBlock(editor, block))}>
              复制
            </button>
            <button
              type="button"
              role="menuitem"
              aria-expanded={convertOpen}
              onClick={() => setConvertOpen((value) => !value)}
            >
              转换为 ▸
            </button>
            {convertOpen
              ? CONVERT_KINDS.map((kind: ConvertKind) => (
                  <button
                    key={kind}
                    type="button"
                    role="menuitem"
                    className="sub"
                    data-testid={`convert-${kind}`}
                    onClick={() => run(() => convertBlock(editor, block, kind))}
                  >
                    {CONVERT_LABELS[kind]}
                  </button>
                ))
              : null}
            <button
              type="button"
              role="menuitem"
              className="danger"
              data-testid="delete-block"
              onClick={() => run(() => deleteBlock(editor, block))}
            >
              删除
            </button>
          </div>
        ) : null}
      </div>
    </DragHandle>
  );
}
