// 粘贴 Markdown 判定与 HTML 白名单清洗（防 XSS、防外链图片追踪）。

import { isPageId, cleanLabel } from "./pageLinks";

export function looksLikeMarkdown(text: string): boolean {
  const normalized = text.replace(/\r\n/g, "\n").replace(/\r/g, "\n");
  if (!normalized.includes("\n") && normalized.length < 4) return false;
  const rules: RegExp[] = [
    /^#{1,6}\s+\S/m,
    /^\s*[-*+]\s+\S/m,
    /^\s*\d+[.)]\s+\S/m,
    /^>\s?\S/m,
    /^```/m,
    /^\s*([-*_])(\s*\1){2,}\s*$/m,
    /\[[^\]\n]+\]\((https?:\/\/|\/|pure-note:\/\/page\/)[^)\s]+\)/,
    /!\[[^\]\n]*\]\([^)\s]+\)/,
    /\*\*[^*\n]+\*\*/,
    /^\|.+\|\s*\n\|[\s:|-]+\|/m,
  ];
  return rules.some((rule) => rule.test(normalized));
}

const DROP_TAGS = new Set([
  "script",
  "style",
  "iframe",
  "object",
  "embed",
  "template",
  "noscript",
  "svg",
  "math",
  "form",
  "button",
  "select",
  "textarea",
  "link",
  "meta",
  "base",
  "title",
  "head",
]);

const ALLOWED_TAGS = new Set([
  "p",
  "br",
  "h1",
  "h2",
  "h3",
  "h4",
  "h5",
  "h6",
  "ul",
  "ol",
  "li",
  "blockquote",
  "pre",
  "code",
  "strong",
  "b",
  "em",
  "i",
  "u",
  "s",
  "del",
  "strike",
  "a",
  "hr",
  "img",
  "span",
  "div",
  "table",
  "thead",
  "tbody",
  "tr",
  "th",
  "td",
  "details",
  "summary",
  "label",
  "input",
]);

const SAFE_LINK = /^(https?:|mailto:|\/(?!\/)|#)/i;
const IMAGE_SRC = /^(?:attachment:\/\/|\/api\/v1\/attachments\/)([0-9a-f]{64})$/;
const LANGUAGE_CLASS = /language-([A-Za-z0-9_+#-]{1,30})/;

function cleanChildren(parent: Node, out: HTMLElement): void {
  for (const child of Array.from(parent.childNodes)) {
    const cleaned = cleanNode(child);
    if (cleaned) out.appendChild(cleaned);
  }
}

function cleanNode(node: Node): Node | null {
  if (node.nodeType === Node.TEXT_NODE) {
    return document.createTextNode(node.textContent ?? "");
  }
  if (node.nodeType !== Node.ELEMENT_NODE) return null;
  const el = node as Element;
  const tag = el.tagName.toLowerCase();
  if (DROP_TAGS.has(tag)) return null;
  if (tag === "input") {
    if (el.getAttribute("type") !== "checkbox") return null;
    const input = document.createElement("input");
    input.setAttribute("type", "checkbox");
    if (el.hasAttribute("checked")) input.setAttribute("checked", "");
    return input;
  }
  if (tag === "img") {
    const src = (el.getAttribute("src") ?? "").trim();
    const match = IMAGE_SRC.exec(src);
    if (!match) return null;
    const img = document.createElement("img");
    img.setAttribute("src", `attachment://${match[1] ?? ""}`);
    const alt = el.getAttribute("alt");
    if (alt) img.setAttribute("alt", alt);
    return img;
  }
  if (tag === "span" && el.hasAttribute("data-page-link")) {
    const id = el.getAttribute("data-page-link") ?? "";
    if (isPageId(id)) {
      const label = cleanLabel(el.getAttribute("data-label"));
      const span = document.createElement("span");
      span.setAttribute("data-page-link", id);
      span.setAttribute("data-label", label);
      span.textContent = label || "无标题";
      return span;
    }
  }
  if (!ALLOWED_TAGS.has(tag)) {
    const fragment = document.createDocumentFragment();
    cleanChildren(el, fragment as unknown as HTMLElement);
    return fragment;
  }
  const outTag = tag === "div" || tag === "span" || tag === "label" ? "span" : tag;
  const out = document.createElement(outTag);
  if (tag === "a") {
    const href = (el.getAttribute("href") ?? "").trim();
    if (SAFE_LINK.test(href)) {
      out.setAttribute("href", href);
      out.setAttribute("rel", "noopener noreferrer");
      out.setAttribute("target", "_blank");
    }
  } else if (tag === "code" || tag === "pre") {
    const cls = el.getAttribute("class") ?? "";
    const match = LANGUAGE_CLASS.exec(cls);
    if (match) out.setAttribute("class", `language-${match[1]}`);
  } else if (tag === "li") {
    if (el.hasAttribute("data-checked")) {
      out.setAttribute("data-checked", el.getAttribute("data-checked") === "true" ? "true" : "false");
    }
  }
  cleanChildren(el, out);
  return out;
}

export function sanitizeHtml(html: string): string {
  const doc = new DOMParser().parseFromString(html, "text/html");
  const out = document.createElement("div");
  cleanChildren(doc.body, out);
  return out.innerHTML;
}
