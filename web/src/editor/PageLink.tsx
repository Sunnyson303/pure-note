// 行内页面链接节点：只存页面 id 与插入时的标题快照，显示时按页面树取最新标题。

import { Node } from "@tiptap/core";
import type { MarkdownToken } from "@tiptap/core";
import { NodeViewWrapper, ReactNodeViewRenderer } from "@tiptap/react";
import type { NodeViewProps } from "@tiptap/react";
import { PageIcon } from "../components/PageIcon";
import { DEAD_PAGE_ICON, DEFAULT_PAGE_ICON } from "../lib/icons";
import { useStore } from "../lib/store";
import { cleanLabel, isPageId, resolveTitle } from "./pageLinks";

export interface PageLinkOptions {
  onOpen: (id: string) => void;
}

interface PageLinkToken extends MarkdownToken {
  pageId?: string;
}

export const PageLink = Node.create<PageLinkOptions>({
  name: "pageLink",
  group: "inline",
  inline: true,
  atom: true,
  selectable: true,
  draggable: false,

  addOptions() {
    return { onOpen: () => undefined };
  },

  addAttributes() {
    return {
      id: { default: null },
      label: { default: "" },
    };
  },

  parseHTML() {
    return [
      {
        tag: "span[data-page-link]",
        getAttrs: (element) => {
          const el = element as HTMLElement;
          const id = el.getAttribute("data-page-link");
          if (!id || !isPageId(id)) return false;
          return { id, label: cleanLabel(el.getAttribute("data-label")) };
        },
      },
    ];
  },

  renderHTML({ node }) {
    return [
      "span",
      { "data-page-link": node.attrs.id, "data-label": node.attrs.label },
      node.attrs.label || "无标题",
    ];
  },

  renderText({ node }) {
    return (node.attrs.label as string) || "无标题";
  },

  markdownTokenName: "pageLink",

  markdownTokenizer: {
    name: "pageLink",
    level: "inline",
    start(src: string) {
      const index = src.search(/\[(?:\\.|[^\]\\\n])*\]\(pure-note:\/\/page\//);
      return index;
    },
    tokenize(src: string) {
      const match = /^\[((?:\\.|[^\]\\\n])*)\]\(pure-note:\/\/page\/([0-9a-f-]{36})\)/.exec(src);
      if (!match) return undefined;
      const id = match[2] ?? "";
      if (!isPageId(id)) return undefined;
      const label = cleanLabel((match[1] ?? "").replace(/\\(.)/g, "$1"));
      const token: PageLinkToken = { type: "pageLink", raw: match[0], text: label, pageId: id };
      return token;
    },
  },

  parseMarkdown(token, helpers) {
    const pageId = (token as PageLinkToken).pageId ?? "";
    if (!isPageId(pageId)) return [];
    return helpers.createNode("pageLink", { id: pageId, label: cleanLabel(token.text) });
  },

  renderMarkdown(node) {
    const id = typeof node.attrs?.id === "string" ? node.attrs.id : "";
    if (!isPageId(id)) return typeof node.attrs?.label === "string" ? node.attrs.label : "";
    const label = cleanLabel(node.attrs?.label ?? "") || "无标题";
    const escaped = label.replace(/\\/g, "\\\\").replace(/\[/g, "\\[").replace(/\]/g, "\\]");
    return `[${escaped}](pure-note://page/${id})`;
  },

  addNodeView() {
    const onOpen = this.options.onOpen;
    return ReactNodeViewRenderer((props: NodeViewProps) => (
      <PageLinkView {...props} onOpen={onOpen} />
    ));
  },
});

function PageLinkView({ node, selected, onOpen }: NodeViewProps & { onOpen: (id: string) => void }) {
  const nodes = useStore((state) => state.nodes);
  const loaded = useStore((state) => state.loaded);
  const id = typeof node.attrs.id === "string" ? node.attrs.id : "";
  const label = typeof node.attrs.label === "string" ? node.attrs.label : "";
  const live = nodes.find((item) => item.id === id);
  const dead = loaded && !live;
  const title = resolveTitle(nodes, id, label);
  const aria = `页面链接：${title}${dead ? "（页面已删除）" : ""}`;
  const onClick = (event: React.MouseEvent) => {
    if (event.metaKey || event.ctrlKey || event.shiftKey || event.altKey || event.button !== 0) return;
    event.preventDefault();
    if (!dead && isPageId(id)) onOpen(id);
  };
  return (
    <NodeViewWrapper
      as="span"
      className={`page-link ${dead ? "dead" : ""} ${selected ? "selected" : ""}`}
      data-testid="page-link"
      data-page-id={id}
      data-dead={dead ? "true" : "false"}
      contentEditable={false}
      role="link"
      tabIndex={-1}
      aria-label={aria}
      title={dead ? "这个页面已被删除或在回收站里" : undefined}
      onClick={onClick}
    >
      <span className="page-link-icon">
        <PageIcon icon={dead ? DEAD_PAGE_ICON : live?.icon} fallback={DEFAULT_PAGE_ICON} />
      </span>
      <span className="page-link-title">{title}</span>
    </NodeViewWrapper>
  );
}
