// 斜杠菜单：Suggestion + 纯 DOM 浮层。/ 后按中英文或拼音关键字筛选块命令。

import { Extension } from "@tiptap/core";
import { PluginKey } from "@tiptap/pm/state";
import Suggestion from "@tiptap/suggestion";
import type { SuggestionKeyDownProps, SuggestionProps } from "@tiptap/suggestion";
import { filterSlashItems } from "./commands";
import type { SlashContext, SlashItem } from "./commands";
import { dismissOnOutside } from "./dismissSuggestion";

export const slashMenuKey = new PluginKey("slashMenu");

type SlashProps = SuggestionProps<SlashItem, SlashItem>;

export class MenuView {
  element: HTMLDivElement;
  items: SlashItem[] = [];
  selected = 0;
  private props: SlashProps | null = null;
  private lastQuery: string | null = null;

  constructor() {
    this.element = document.createElement("div");
    this.element.className = "slash-menu";
    this.element.setAttribute("role", "listbox");
    this.element.setAttribute("aria-label", "插入块");
    this.element.setAttribute("data-testid", "slash-menu");
    this.element.addEventListener("mousedown", (event) => event.preventDefault());
  }

  update(props: SlashProps): void {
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
      empty.textContent = "没有匹配的块";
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
      title.textContent = item.title;
      const hint = document.createElement("span");
      hint.className = "slash-hint";
      hint.textContent = item.hint;
      el.append(title, hint);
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

export interface SlashMenuOptions {
  context: SlashContext;
}

export const SlashMenu = Extension.create<SlashMenuOptions>({
  name: "slashMenu",

  addOptions() {
    return { context: { pickImage: () => undefined } };
  },

  addProseMirrorPlugins() {
    const context = this.options.context;
    return [
      Suggestion<SlashItem, SlashItem>({
        editor: this.editor,
        pluginKey: slashMenuKey,
        char: "/",
        allowedPrefixes: [" "],
        startOfLine: false,
        items: ({ query }) => filterSlashItems(query),
        command: ({ editor, range, props }) => props.run(editor, range, context),
        render: () => {
          let view: MenuView | null = null;
          let stop: (() => void) | null = null;
          return {
            onStart: (props: SlashProps) => {
              view = new MenuView();
              document.body.appendChild(view.element);
              view.update(props);
              stop = dismissOnOutside(props.editor, () => view?.element ?? null, slashMenuKey);
            },
            onUpdate: (props: SlashProps) => {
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
