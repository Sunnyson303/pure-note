// TipTap 扩展清单：顺序影响快捷键与 Suggestion 插件优先级，照 build.md 排列。

import { StarterKit } from "@tiptap/starter-kit";
import CodeBlockLowlight from "@tiptap/extension-code-block-lowlight";
import { common, createLowlight } from "lowlight";
import TaskList from "@tiptap/extension-task-list";
import TaskItem from "@tiptap/extension-task-item";
import Details, { DetailsContent, DetailsSummary } from "@tiptap/extension-details";
import { TextStyle } from "@tiptap/extension-text-style";
import { Color } from "@tiptap/extension-color";
import Highlight from "@tiptap/extension-highlight";
import { Markdown } from "@tiptap/markdown";
import { ReactNodeViewRenderer } from "@tiptap/react";
import { CodeBlockView } from "./CodeBlockView";
import { ImageBlock } from "./ImageBlock";
import type { ImageBlockOptions } from "./ImageBlock";
import { PageLink } from "./PageLink";
import { PageMenu } from "./pageMenu";
import { SlashMenu } from "./slashMenu";
import type { SlashContext } from "./commands";
import { TimelineBoard } from "./TimelineBoard";
import type { TimelineBoardOptions } from "./TimelineBoard";

export const UNDO_DEPTH = 200;

const lowlight = createLowlight(common);

export interface EditorHooks extends ImageBlockOptions {
  slash: SlashContext;
  openPage: (id: string) => void;
  board: TimelineBoardOptions;
}

export function buildExtensions(hooks: EditorHooks) {
  return [
    StarterKit.configure({
      codeBlock: false,
      undoRedo: { depth: UNDO_DEPTH },
      heading: { levels: [1, 2, 3] },
      link: {
        openOnClick: false,
        autolink: true,
        isAllowedUri: (url: string) => /^(https?:|mailto:|\/|#)/i.test(url),
        HTMLAttributes: { rel: "noopener noreferrer", target: "_blank" },
      },
    }),
    CodeBlockLowlight.extend({
      addNodeView() {
        return ReactNodeViewRenderer(CodeBlockView);
      },
    }).configure({ lowlight, defaultLanguage: "plaintext" }),
    TaskList,
    TaskItem.configure({ nested: true }),
    Details.configure({ persist: true }),
    DetailsSummary,
    DetailsContent,
    TextStyle,
    Color,
    Highlight.configure({ multicolor: true }),
    ImageBlock.configure({ onRetry: hooks.onRetry, onDiscard: hooks.onDiscard }),
    SlashMenu.configure({ context: hooks.slash }),
    PageLink.configure({ onOpen: hooks.openPage }),
    TimelineBoard.configure(hooks.board),
    PageMenu,
    Markdown,
  ];
}
