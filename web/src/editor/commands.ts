// 斜杠菜单命令清单与过滤打分。

import type { Editor, Range } from "@tiptap/core";
import { newBoardKey } from "./TimelineBoard";

export interface SlashContext {
  pickImage(): void;
}

export interface SlashItem {
  id: string;
  title: string;
  hint: string;
  keywords: string[];
  run: (editor: Editor, range: Range, ctx: SlashContext) => void;
}

function simple(
  id: string,
  title: string,
  hint: string,
  keywords: string[],
  apply: (chain: ReturnType<Editor["chain"]>) => void,
): SlashItem {
  return {
    id,
    title,
    hint,
    keywords,
    run: (editor, range) => {
      apply(editor.chain().focus().deleteRange(range));
    },
  };
}

export const SLASH_ITEMS: SlashItem[] = [
  simple("text", "正文", "普通段落", ["text", "paragraph", "p", "zhengwen", "正文", "段落"], (c) => c.setParagraph().run()),
  simple("h1", "标题 1", "大标题", ["h1", "heading1", "title", "biaoti", "标题"], (c) => c.setHeading({ level: 1 }).run()),
  simple("h2", "标题 2", "中标题", ["h2", "heading2", "biaoti", "标题"], (c) => c.setHeading({ level: 2 }).run()),
  simple("h3", "标题 3", "小标题", ["h3", "heading3", "biaoti", "标题"], (c) => c.setHeading({ level: 3 }).run()),
  simple("bullet", "无序列表", "项目符号列表", ["ul", "bullet", "list", "liebiao", "列表", "无序"], (c) => c.toggleBulletList().run()),
  simple(
    "ordered",
    "有序列表",
    "编号列表",
    ["ol", "ordered", "number", "list", "liebiao", "列表", "有序", "编号"],
    (c) => c.toggleOrderedList().run(),
  ),
  simple("todo", "待办", "可勾选的任务列表", ["todo", "task", "checkbox", "daiban", "待办", "任务", "清单"], (c) => c.toggleTaskList().run()),
  simple("toggle", "折叠块", "点击展开或收起内容", ["toggle", "details", "fold", "collapse", "zhedie", "折叠", "展开"], (c) => c.setDetails().run()),
  simple("quote", "引用", "引用一段文字", ["quote", "blockquote", "yinyong", "引用"], (c) => c.toggleBlockquote().run()),
  simple("code", "代码块", "带语法高亮", ["code", "codeblock", "daima", "代码"], (c) => c.toggleCodeBlock().run()),
  simple("divider", "分割线", "水平分隔", ["hr", "divider", "line", "separator", "fengexian", "分割线", "分隔"], (c) => c.setHorizontalRule().run()),
  simple(
    "timeline",
    "时间线看板",
    "按状态和日期查看子页面",
    ["timeline", "gantt", "board", "kanban", "schedule", "shijianxian", "时间线", "看板", "甘特", "日程", "计划"],
    (c) => c.insertContent([{ type: "timelineBoard", attrs: { key: newBoardKey() } }, { type: "paragraph" }]).run(),
  ),
  {
    id: "image",
    title: "图片",
    hint: "上传或粘贴图片",
    keywords: ["image", "img", "picture", "photo", "tupian", "图片", "图像"],
    run: (editor, range, ctx) => {
      editor.chain().focus().deleteRange(range).run();
      ctx.pickImage();
    },
  },
];

export function filterSlashItems(query: string, items: SlashItem[] = SLASH_ITEMS): SlashItem[] {
  const q = query.trim().toLowerCase();
  if (q === "") return items;
  const scored: { item: SlashItem; score: number }[] = [];
  for (const item of items) {
    const title = item.title.toLowerCase();
    let score: number;
    if (title.startsWith(q)) score = 3;
    else if (item.keywords.some((k) => k.toLowerCase().startsWith(q))) score = 2;
    else if (title.includes(q) || item.keywords.some((k) => k.toLowerCase().includes(q)) || item.hint.includes(q)) score = 1;
    else continue;
    scored.push({ item, score });
  }
  scored.sort((a, b) => b.score - a.score);
  return scored.map((entry) => entry.item);
}
