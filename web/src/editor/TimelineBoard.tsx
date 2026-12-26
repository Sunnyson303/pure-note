// 正文里的时间线看板块（atom）：页面子页面的另一种显示方式。

import { Node } from "@tiptap/core";
import { NodeViewWrapper, ReactNodeViewRenderer } from "@tiptap/react";
import type { NodeViewProps } from "@tiptap/react";
import { Timeline } from "../components/Timeline";

export interface TimelineBoardOptions {
  pageId: string;
  onNotify: (message: string) => void;
}

export const newBoardKey = () => Math.random().toString(36).slice(2, 10);

export const TimelineBoard = Node.create<TimelineBoardOptions>({
  name: "timelineBoard",
  group: "block",
  atom: true,
  selectable: true,
  draggable: true,

  addOptions() {
    return { pageId: "", onNotify: () => undefined };
  },

  addAttributes() {
    return { key: { default: null } };
  },

  parseHTML() {
    return [
      {
        tag: "div[data-timeline-board]",
        getAttrs: () => ({ key: newBoardKey() }),
      },
    ];
  },

  renderHTML() {
    return ["div", { "data-timeline-board": "" }];
  },

  renderText() {
    return "";
  },

  renderMarkdown() {
    return "";
  },

  addNodeView() {
    const options = this.options;
    return ReactNodeViewRenderer(
      (props: NodeViewProps) => (
        <BoardView {...props} pageId={options.pageId} onNotify={options.onNotify} />
      ),
      { stopEvent: () => true },
    );
  },
});

function BoardView({
  node,
  deleteNode,
  pageId,
  onNotify,
}: NodeViewProps & TimelineBoardOptions) {
  const boardKey = typeof node.attrs.key === "string" && node.attrs.key ? node.attrs.key : "main";
  if (!pageId) {
    return (
      <NodeViewWrapper className="timeline-board" data-testid="timeline-board" contentEditable={false}>
        <div className="tl-pending">
          时间线看板：页面创建后显示它的子页面
          <button type="button" className="icon-btn" aria-label="移除看板" onClick={() => deleteNode()}>
            ✕
          </button>
        </div>
      </NodeViewWrapper>
    );
  }
  return (
    <NodeViewWrapper className="timeline-board" data-testid="timeline-board" contentEditable={false}>
      <Timeline pageId={pageId} boardKey={boardKey} onError={onNotify} onRemove={() => deleteNode()} />
    </NodeViewWrapper>
  );
}
