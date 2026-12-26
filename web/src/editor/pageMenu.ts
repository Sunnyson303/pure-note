// 页面链接菜单：@、[[、【【 触发；候选来自页面树，不请求接口。

import { Extension } from "@tiptap/core";
import type { Editor, Range } from "@tiptap/core";
import { PluginKey } from "@tiptap/pm/state";
import Suggestion from "@tiptap/suggestion";
import type { SuggestionKeyDownProps, SuggestionProps } from "@tiptap/suggestion";
import { useStore } from "../lib/store";
import { DEFAULT_PAGE_ICON, iconElement } from "../lib/icons";
import { dismissOnOutside } from "./dismissSuggestion";
import { cleanLabel, filterPages, findPageMatch, isPageId } from "./pageLinks";
import type { PageCandidate } from "./pageLinks";

export const pageMenuKey = new PluginKey("pageMenu");

export function insertPageLink(editor: Editor, range: Range, page: PageCandidate): void {
  editor
    .chain()
    .focus()
    .insertContentAt(range, [
      { type: "pageLink", attrs: { id: page.id, label: cleanLabel(page.title) } },
      { type: "text", text: " " },
    ])
    .run();
}

type PageProps = SuggestionProps<PageCandidate, PageCandidate>;

export class MenuView {
  element: HTMLDivElement;
  items: PageCandidate[] = [];
  selected = 0;
  private props: PageProps | null = null;
  private lastQuery: string | null = null;

  constructor() {
    this.element = document.createElement("div");
    this.element.className = "slash-menu page-menu";
    this.element.setAttribute("role", "listbox");
    this.element.setAttribute("aria-label", "链接到页面");
    this.element.setAttribute("data-testid", "page-menu");
    this.element.addEventListener("mousedown", (event) => event.preventDefault());
  }

  update(props: PageProps): void {
    if (this.lastQuery !== props.query) {
      this.selected = 0;
      this.lastQuery = props.query;
    }
    this.props = props;
    this.items = props.items ?? [];
    if (this.selected >= this.items.length) this.selected = 0;
    this.render();
    this.position();
  }

  render(): void {
    this.element.textContent = "";
    if (this.items.length === 0) {
      const empty = document.createElement("div");
      empty.className = "slash-empty";
      empty.textContent = "没有匹配的页面";
      this.element.appendChild(empty);
      return;
    }
    this.items.forEach((item, index) => {
      const el = document.createElement("div");
      el.className = `slash-item ${index === this.selected ? "selected" : ""}`;
      el.setAttribute("role", "option");
      el.setAttribute("aria-selected", index === this.selected ? "true" : "false");
      el.setAttribute("data-id", item.id);
      const title = document.createElement("span");
      title.className = "slash-title";
      const icon = iconElement(item.icon) ?? iconElement(DEFAULT_PAGE_ICON);
      if (icon) {
        title.appendChild(icon);
        title.appendChild(document.createTextNode(" "));
      }
      title.appendChild(document.createTextNode(item.title));
      el.appendChild(title);
      if (item.path) {
        const hint = document.createElement("span");
        hint.className = "slash-hint";
        hint.textContent = item.path;
        el.appendChild(hint);
      }
      el.addEventListener("mousemove", () => {
        if (this.selected !== index) {
          this.selected = index;
          this.render();
        }
      });
      el.addEventListener("click", () => this.select(index));
      this.element.appendChild(el);
    });
    const selected = this.element.querySelector(".slash-item.selected");
    selected?.scrollIntoView?.({ block: "nearest" });
  }

  position(): void {
    const rect = this.props?.clientRect?.();
    if (!rect) return;
    const width = 280;
    const left = Math.min(Math.max(rect.left, 8), Math.max(8, window.innerWidth - width - 8));
    let top = rect.bottom + 6;
    const height = this.element.offsetHeight || 40;
    if (window.innerHeight - top < height + 8 && rect.top - height - 6 >= 8) {
      top = rect.top - height - 6;
    }
    this.element.style.position = "fixed";
    this.element.style.left = `${left}px`;
    this.element.style.top = `${top}px`;
  }

  select(index: number): void {
    const item = this.items[index];
    if (!item || !this.props) return;
    this.props.command(item);
  }

  key(event: KeyboardEvent): boolean {
    if (event.isComposing || event.keyCode === 229) return false;
    if (this.items.length === 0) return false;
    if (event.key === "ArrowDown") {
      this.selected = (this.selected + 1) % this.items.length;
      this.render();
      return true;
    }
    if (event.key === "ArrowUp") {
      this.selected = (this.selected - 1 + this.items.length) % this.items.length;
      this.render();
      return true;
    }
    if (event.key === "Enter" || event.key === "Tab") {
      this.select(this.selected);
      return true;
    }
    return false;
  }

  destroy(): void {
    this.element.remove();
    this.props = null;
  }
}

interface MatchContext {
  $position: {
    parent: { textBetween(from: number, to: number, blockSeparator?: string | null, leafText?: string): string };
    parentOffset: number;
    pos: number;
    start(): number;
  };
}

function findMatch({ $position }: MatchContext) {
  const textBefore = $position.parent.textBetween(0, $position.parentOffset, undefined, "\ufffc");
  const match = findPageMatch(textBefore);
  if (!match) return null;
  return {
    range: { from: $position.start() + match.start, to: $position.pos },
    query: match.query,
    text: match.trigger + match.query,
  };
}

export const PageMenu = Extension.create({
  name: "pageMenu",

  addProseMirrorPlugins() {
    return [
      Suggestion<PageCandidate, PageCandidate>({
        editor: this.editor,
        pluginKey: pageMenuKey,
        char: "@",
        allowedPrefixes: null,
        findSuggestionMatch: findMatch as never,
        allow: ({ state, range }) => state.doc.resolve(range.from).parent.type.name !== "codeBlock",
        items: ({ query }) => filterPages(useStore.getState().nodes, query),
        command: ({ editor, range, props }) => insertPageLink(editor, range, props),
        render: () => {
          let view: MenuView | null = null;
          let stop: (() => void) | null = null;
          return {
            onStart: (props: PageProps) => {
              view = new MenuView();
              document.body.appendChild(view.element);
              view.update(props);
              stop = dismissOnOutside(props.editor, () => view?.element ?? null, pageMenuKey);
            },
            onUpdate: (props: PageProps) => {
              view?.update(props);
            },
            onKeyDown: (props: SuggestionKeyDownProps) => view?.key(props.event) ?? false,
            onExit: () => {
              stop?.();
              stop = null;
              view?.destroy();
              view = null;
            },
          };
        },
      }),
    ];
  },
});

export function isPageLinkTarget(id: string): boolean {
  return isPageId(id);
}
