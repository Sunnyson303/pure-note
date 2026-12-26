// 两个 Suggestion 菜单的"点外面关闭"：捕获阶段监听 pointerdown。

import type { Editor } from "@tiptap/core";
import type { PluginKey } from "@tiptap/pm/state";
import { exitSuggestion } from "@tiptap/suggestion";

export function dismissOnOutside(
  editor: Editor,
  menu: () => HTMLElement | null,
  key: PluginKey,
): () => void {
  const onPointerDown = (event: PointerEvent) => {
    const target = event.target;
    if (!(target instanceof Node)) return;
    const element = menu();
    if (element && element.contains(target)) return;
    if (editor.view.dom.contains(target)) return;
    if (!editor.isDestroyed) exitSuggestion(editor.view, key);
  };
  document.addEventListener("pointerdown", onPointerDown, true);
  return () => document.removeEventListener("pointerdown", onPointerDown, true);
}
