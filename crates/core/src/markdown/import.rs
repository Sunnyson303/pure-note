//! Markdown → 编辑器文档。
//!
//! 用 pulldown-cmark（CommonMark）逐个事件喂给显式栈构建器（不递归解析，
//! 恶意深层嵌套不会撑爆调用栈）。超过 MAX_DEPTH 的嵌套摊平到上一层。

use std::collections::HashSet;

use pulldown_cmark::{CodeBlockKind, Event, Options as MdOptions, Parser, Tag, TagEnd};
use serde_json::{json, Value};

use super::PAGE_LINK_PREFIX;

pub const MAX_DEPTH: usize = 24;

pub struct Imported {
    pub title: Option<String>,
    pub doc: Value,
    pub notes: Vec<String>,
    pub child_pages: Vec<String>,
}

pub struct Options<'a> {
    /// 图片回调：返回附件哈希，None 表示没导入。
    pub image: &'a mut dyn FnMut(&str) -> Option<String>,
    /// 这个页面 id 在库里是否存在（未删除）。
    pub page_exists: &'a dyn Fn(&str) -> bool,
    /// 链接是否指向同一次导入里的另一个 Markdown；返回预分配的页面 id。
    pub local_page: &'a dyn Fn(&str) -> Option<String>,
}

#[derive(Clone)]
enum BlockKind {
    Doc,
    Quote,
    List { ordered: bool, start: i64 },
    Item { task: Option<bool> },
    Details { open: bool },
    Flat,
}

struct Frame {
    kind: BlockKind,
    children: Vec<Value>,
    summary: String,
}

impl Frame {
    fn new(kind: BlockKind) -> Self {
        Frame {
            kind,
            children: Vec::new(),
            summary: String::new(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextBlock {
    Paragraph,
    Heading(usize),
}

struct ImageState {
    src: String,
    title: String,
    alt: String,
}

enum LinkState {
    Text,
    Link(String),
    Page(String),
}

#[derive(Default)]
struct TableState {
    row: Vec<String>,
}

struct Builder<'o, 'a> {
    opts: &'o mut Options<'a>,
    stack: Vec<Frame>,
    block: Option<TextBlock>,
    inline: Vec<Value>,
    bold: usize,
    italic: usize,
    strike: usize,
    underline: usize,
    links: Vec<LinkState>,
    page_label: String,
    local_ids: HashSet<String>,
    child_pages: Vec<String>,
    image: Option<ImageState>,
    code: Option<(String, Option<String>)>,
    in_yaml: bool,
    table: Option<TableState>,
    saved_inline: Option<Vec<Value>>,
    notes: Vec<String>,
}

fn node_type(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

fn note_join(notes: &mut Vec<String>, message: &str) {
    if !notes.iter().any(|n| n == message) {
        notes.push(message.to_string());
    }
}

fn valid_code_language(lang: &str) -> bool {
    !lang.is_empty()
        && lang
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"+-_#.".contains(&b))
}

fn code_lang(kind: &CodeBlockKind<'_>) -> Option<String> {
    match kind {
        CodeBlockKind::Fenced(info) => info
            .split_whitespace()
            .next()
            .filter(|s| !s.is_empty())
            .map(str::to_string),
        CodeBlockKind::Indented => None,
    }
}

fn unescape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(idx) = rest.find('&') {
        out.push_str(&rest[..idx]);
        let tail = &rest[idx..];
        let (replacement, consumed) = if tail.starts_with("&lt;") {
            ("<", 4)
        } else if tail.starts_with("&gt;") {
            (">", 4)
        } else if tail.starts_with("&quot;") {
            ("\"", 6)
        } else if tail.starts_with("&#39;") {
            ("'", 5)
        } else if tail.starts_with("&amp;") {
            ("&", 5)
        } else {
            out.push('&');
            rest = &tail[1..];
            continue;
        };
        out.push_str(replacement);
        rest = &tail[consumed..];
    }
    out.push_str(rest);
    out
}

fn strip_tags(s: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    loop {
        match rest.find('<') {
            Some(i) => {
                out.push_str(&rest[..i]);
                match rest[i..].find('>') {
                    Some(j) => rest = &rest[i + j + 1..],
                    None => break,
                }
            }
            None => {
                out.push_str(rest);
                break;
            }
        }
    }
    out
}

fn collapse_ws(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn inline_text(nodes: &[Value]) -> String {
    let mut out = String::new();
    for n in nodes {
        match node_type(n) {
            "text" => out.push_str(n.get("text").and_then(Value::as_str).unwrap_or("")),
            "hardBreak" => out.push(' '),
            "pageLink" => out.push_str(
                n.get("attrs")
                    .and_then(|a| a.get("label"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            _ => {
                if let Some(ch) = n.get("content").and_then(Value::as_array) {
                    out.push_str(&inline_text(ch));
                }
            }
        }
    }
    out
}

impl<'o, 'a> Builder<'o, 'a> {
    fn new(opts: &'o mut Options<'a>) -> Self {
        Builder {
            opts,
            stack: vec![Frame::new(BlockKind::Doc)],
            block: None,
            inline: Vec::new(),
            bold: 0,
            italic: 0,
            strike: 0,
            underline: 0,
            links: Vec::new(),
            page_label: String::new(),
            local_ids: HashSet::new(),
            child_pages: Vec::new(),
            image: None,
            code: None,
            in_yaml: false,
            table: None,
            saved_inline: None,
            notes: Vec::new(),
        }
    }

    fn note(&mut self, message: &str) {
        note_join(&mut self.notes, message);
    }

    fn push_block(&mut self, node: Value) {
        if let Some(frame) = self.stack.last_mut() {
            frame.children.push(node);
        }
    }

    fn append_text(&mut self, text: &str, marks: Vec<Value>) {
        if text.is_empty() {
            return;
        }
        if let Some(last) = self.inline.last_mut() {
            if node_type(last) == "text" {
                let existing = last
                    .get("marks")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                if existing == marks {
                    let old = last
                        .get("text")
                        .and_then(Value::as_str)
                        .unwrap_or("")
                        .to_string();
                    last["text"] = json!(format!("{old}{text}"));
                    return;
                }
            }
        }
        let mut node = json!({"type": "text", "text": text});
        if !marks.is_empty() {
            node["marks"] = Value::Array(marks);
        }
        self.inline.push(node);
    }

    fn current_marks(&self) -> Vec<Value> {
        let mut marks = Vec::new();
        for link in self.links.iter().rev() {
            if let LinkState::Link(href) = link {
                marks.push(json!({
                    "type": "link",
                    "attrs": {
                        "href": href,
                        "target": "_blank",
                        "rel": "noopener noreferrer",
                        "class": null,
                        "title": null
                    }
                }));
                break;
            }
        }
        if self.bold > 0 {
            marks.push(json!({"type": "bold"}));
        }
        if self.italic > 0 {
            marks.push(json!({"type": "italic"}));
        }
        if self.strike > 0 {
            marks.push(json!({"type": "strike"}));
        }
        if self.underline > 0 {
            marks.push(json!({"type": "underline"}));
        }
        marks
    }

    fn in_page_link(&self) -> bool {
        matches!(self.links.last(), Some(LinkState::Page(_)))
    }

    // ---------- 文本块 ----------

    fn flush_text(&mut self) {
        while matches!(self.inline.first().map(node_type), Some("hardBreak")) {
            self.inline.remove(0);
        }
        while matches!(self.inline.last().map(node_type), Some("hardBreak")) {
            self.inline.pop();
        }
        if self.inline.is_empty() {
            self.block = None;
            return;
        }
        let nodes = std::mem::take(&mut self.inline);
        let heading = match self.block.take() {
            Some(TextBlock::Heading(level)) => Some(level),
            _ => None,
        };
        if heading.is_none() {
            self.note_child_page(&nodes);
        }
        let node = match heading {
            Some(level) => json!({"type": "heading", "attrs": {"level": level}, "content": nodes}),
            None => json!({"type": "paragraph", "content": nodes}),
        };
        self.push_block(node);
    }

    fn note_child_page(&mut self, nodes: &[Value]) {
        let mut page_id: Option<String> = None;
        let mut valid = true;
        for n in nodes {
            match node_type(n) {
                "text" => {
                    let t = n.get("text").and_then(Value::as_str).unwrap_or("");
                    if !t.trim().is_empty() {
                        valid = false;
                        break;
                    }
                }
                "hardBreak" => {}
                "pageLink" => {
                    if page_id.is_some() {
                        valid = false;
                        break;
                    }
                    page_id = n
                        .get("attrs")
                        .and_then(|a| a.get("id"))
                        .and_then(Value::as_str)
                        .map(str::to_string);
                }
                _ => {
                    valid = false;
                    break;
                }
            }
        }
        if valid {
            if let Some(id) = page_id {
                if self.local_ids.contains(&id) {
                    self.child_pages.push(id);
                }
            }
        }
    }

    // ---------- 容器 ----------

    fn open(&mut self, kind: BlockKind) {
        if self.stack.len() >= MAX_DEPTH {
            self.note("嵌套层级过深的部分已被摊平");
            self.stack.push(Frame::new(BlockKind::Flat));
        } else {
            self.stack.push(Frame::new(kind));
        }
    }

    fn close_where(&mut self, pred: impl Fn(&BlockKind) -> bool) {
        self.flush_text();
        loop {
            let Some(top) = self.stack.last() else {
                return;
            };
            if pred(&top.kind) {
                self.close_top();
                return;
            }
            if matches!(top.kind, BlockKind::Details { .. } | BlockKind::Flat) {
                self.close_top();
                continue;
            }
            return;
        }
    }

    fn close_top(&mut self) {
        let Some(frame) = self.stack.pop() else {
            return;
        };
        if self.stack.is_empty() {
            // 不应该关闭 Doc。
            return;
        }
        let node = match frame.kind {
            BlockKind::Doc => return,
            BlockKind::Flat => {
                if let Some(parent) = self.stack.last_mut() {
                    parent.children.extend(frame.children);
                }
                return;
            }
            BlockKind::Quote => {
                let mut ch = frame.children;
                if ch.is_empty() {
                    ch.push(json!({"type": "paragraph"}));
                }
                json!({"type": "blockquote", "content": ch})
            }
            BlockKind::Details { open } => {
                let summary: &str = &frame.summary;
                let summary_node = if summary.is_empty() {
                    json!({"type": "detailsSummary"})
                } else {
                    json!({"type": "detailsSummary", "content": [{"type": "text", "text": summary}]})
                };
                let mut content = frame.children;
                if content.is_empty() {
                    content.push(json!({"type": "paragraph"}));
                }
                json!({
                    "type": "details",
                    "attrs": {"open": open},
                    "content": [
                        summary_node,
                        {"type": "detailsContent", "content": content}
                    ]
                })
            }
            BlockKind::Item { task } => {
                let mut ch = frame.children;
                if ch.first().map(node_type) != Some("paragraph") {
                    ch.insert(0, json!({"type": "paragraph"}));
                }
                match task {
                    Some(checked) => {
                        json!({"type": "taskItem", "attrs": {"checked": checked}, "content": ch})
                    }
                    None => json!({"type": "listItem", "content": ch}),
                }
            }
            BlockKind::List { ordered, start } => {
                let mut ch = frame.children;
                if ch.iter().any(|c| node_type(c) == "taskItem") {
                    for c in ch.iter_mut() {
                        if node_type(c) == "listItem" {
                            c["type"] = json!("taskItem");
                            if c.get("attrs").is_none() {
                                c["attrs"] = json!({"checked": false});
                            }
                        }
                    }
                    json!({"type": "taskList", "content": ch})
                } else if ordered {
                    json!({"type": "orderedList", "attrs": {"start": start, "type": null}, "content": ch})
                } else {
                    json!({"type": "bulletList", "content": ch})
                }
            }
        };
        if let Some(parent) = self.stack.last_mut() {
            parent.children.push(node);
        }
    }

    // ---------- 链接 ----------

    fn start_link(&mut self, dest: &str) {
        if let Some(rest) = dest.strip_prefix(PAGE_LINK_PREFIX) {
            if super::is_page_id(rest) && (self.opts.page_exists)(rest) {
                self.page_label.clear();
                self.links.push(LinkState::Page(rest.to_string()));
                return;
            }
            self.links.push(LinkState::Text);
            return;
        }
        if let Some(id) = (self.opts.local_page)(dest) {
            self.local_ids.insert(id.clone());
            self.page_label.clear();
            self.links.push(LinkState::Page(id));
            return;
        }
        let lower = dest.to_ascii_lowercase();
        if lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("mailto:")
        {
            self.links.push(LinkState::Link(dest.to_string()));
            return;
        }
        self.note("不支持的链接地址（相对路径、其他协议）已变成纯文字");
        self.links.push(LinkState::Text);
    }

    fn end_link(&mut self) {
        let state = self.links.pop();
        if let Some(LinkState::Page(id)) = state {
            let label = self.page_label.trim().to_string();
            self.inline
                .push(json!({"type": "pageLink", "attrs": {"id": id, "label": label}}));
        }
    }

    // ---------- 图片 ----------

    fn end_image(&mut self) {
        let Some(state) = self.image.take() else {
            return;
        };
        let hash = (self.opts.image)(&state.src);
        // 图片会把所在段落切成前后两段。
        self.flush_text();
        if let Some(hash) = hash {
            let mut attrs = json!({"src": format!("attachment://{hash}"), "alt": state.alt});
            if !state.title.is_empty() {
                attrs["caption"] = json!(state.title);
            }
            self.push_block(json!({"type": "imageBlock", "attrs": attrs}));
        } else {
            self.note("有图片没有导入（外链图片或文件缺失）");
            let lower = state.src.to_ascii_lowercase();
            if lower.starts_with("http://") || lower.starts_with("https://") {
                let text = if state.alt.is_empty() {
                    "图片".to_string()
                } else {
                    state.alt.clone()
                };
                self.inline.push(json!({
                    "type": "text",
                    "text": text,
                    "marks": [{
                        "type": "link",
                        "attrs": {
                            "href": state.src,
                            "target": "_blank",
                            "rel": "noopener noreferrer",
                            "class": null,
                            "title": null
                        }
                    }]
                }));
            } else {
                self.append_text(&format!("（图片未导入：{}）", state.alt), Vec::new());
            }
        }
    }

    // ---------- 代码块 ----------

    fn end_code(&mut self) {
        let Some((text, lang)) = self.code.take() else {
            return;
        };
        let content = text.trim_end_matches('\n').to_string();
        let mut node = json!({"type": "codeBlock"});
        if let Some(lang) = lang.filter(|l| valid_code_language(l)) {
            node["attrs"] = json!({"language": lang});
        }
        if !content.is_empty() {
            node["content"] = json!([{"type": "text", "text": content}]);
        }
        self.push_block(node);
    }

    // ---------- HTML ----------

    fn html_text(&mut self, raw: &str) {
        let t = unescape_html(strip_tags(raw).trim());
        let t = t.trim();
        if t.is_empty() {
            return;
        }
        self.push_block(json!({
            "type": "paragraph",
            "content": [{"type": "text", "text": t}]
        }));
    }

    fn handle_block_html(&mut self, html: &str) {
        let mut i = 0usize;
        while i < html.len() {
            let Some(rel) = html[i..].find('<') else {
                self.html_text(&html[i..]);
                break;
            };
            let lt = i + rel;
            if lt > i {
                self.html_text(&html[i..lt]);
            }
            let rest = &html[lt..];
            if rest.starts_with("<!--") {
                match rest.find("-->") {
                    Some(e) => {
                        i = lt + e + 3;
                        continue;
                    }
                    None => break,
                }
            }
            let Some(gt) = rest.find('>') else {
                break;
            };
            let raw_tag = &rest[1..gt];
            let lower = raw_tag.trim().to_ascii_lowercase();
            let after = lt + gt + 1;
            let tag_name: String = lower
                .chars()
                .take_while(|c| !c.is_whitespace() && *c != '/')
                .collect();
            if lower == "details"
                || lower.starts_with("details ")
                || lower.starts_with("details\t")
                || lower.starts_with("details\n")
            {
                let attrs = lower.strip_prefix("details").unwrap_or("");
                let open = attrs
                    .split_whitespace()
                    .any(|t| t == "open" || t.starts_with("open="));
                self.flush_text();
                self.open(BlockKind::Details { open });
                i = after;
                continue;
            }
            if lower == "/details" {
                if self
                    .stack
                    .iter()
                    .any(|f| matches!(f.kind, BlockKind::Details { .. }))
                {
                    self.close_where(|k| matches!(k, BlockKind::Details { .. }));
                }
                i = after;
                continue;
            }
            if tag_name == "summary" && !lower.starts_with("/") {
                if let Some((end_rel, end_len)) = find_closing_summary(&html[after..]) {
                    let content = &html[after..after + end_rel];
                    let summary = collapse_ws(&unescape_html(&strip_tags(content)));
                    if let Some(frame) = self.stack.last_mut() {
                        if matches!(frame.kind, BlockKind::Details { .. }) {
                            frame.summary = summary;
                        }
                    }
                    i = after + end_rel + end_len;
                    continue;
                }
                i = after;
                continue;
            }
            // 其他标签丢弃。
            i = after;
        }
    }

    fn inline_html(&mut self, html: &str) {
        let lower = html.trim().to_ascii_lowercase();
        if lower == "<u>" {
            self.underline += 1;
        } else if lower == "</u>" {
            self.underline = self.underline.saturating_sub(1);
        } else if lower == "<br>" || lower == "<br/>" || lower == "<br />" {
            self.hard_break();
        }
    }

    fn hard_break(&mut self) {
        if let Some(img) = &mut self.image {
            img.alt.push(' ');
            return;
        }
        if self.in_page_link() {
            self.page_label.push(' ');
            return;
        }
        self.inline.push(json!({"type": "hardBreak"}));
    }

    // ---------- 表格 ----------

    fn start_cell(&mut self) {
        self.flush_text();
        self.saved_inline = Some(std::mem::take(&mut self.inline));
        self.block = Some(TextBlock::Paragraph);
    }

    fn end_cell(&mut self) {
        let nodes = std::mem::take(&mut self.inline);
        self.note_child_page(&nodes);
        let text = inline_text(&nodes);
        if let Some(t) = self.table.as_mut() {
            t.row.push(text);
        }
        self.inline = self.saved_inline.take().unwrap_or_default();
        self.block = None;
    }

    fn end_row(&mut self) {
        let row = self
            .table
            .as_mut()
            .map(|t| std::mem::take(&mut t.row))
            .unwrap_or_default();
        if row.is_empty() {
            return;
        }
        let text = row.join(" | ");
        self.push_block(json!({
            "type": "paragraph",
            "content": [{"type": "text", "text": text}]
        }));
    }

    // ---------- 结束 ----------

    fn finish(mut self) -> Imported {
        self.flush_text();
        while self.stack.len() > 1 {
            self.close_top();
        }
        let frame = self.stack.pop().expect("Doc 帧");
        let mut blocks = frame.children;
        let mut title = None;
        let first_is_h1 = blocks.first().is_some_and(|b| {
            node_type(b) == "heading"
                && b.get("attrs")
                    .and_then(|a| a.get("level"))
                    .and_then(Value::as_u64)
                    == Some(1)
        });
        if first_is_h1 {
            let block = blocks.remove(0);
            let content = block
                .get("content")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let text = inline_text(&content).replace('\n', " ");
            let text = text.trim().to_string();
            if !text.is_empty() {
                title = Some(text);
            }
        }
        Imported {
            title,
            doc: json!({"type": "doc", "content": blocks}),
            notes: self.notes,
            child_pages: self.child_pages,
        }
    }
}

fn find_closing_summary(s: &str) -> Option<(usize, usize)> {
    let lower = s.to_ascii_lowercase();
    let idx = lower.find("</summary>")?;
    Some((idx, "</summary>".len()))
}

pub fn parse(md: &str, opts: &mut Options<'_>) -> Imported {
    let mut md_opts = MdOptions::empty();
    md_opts.insert(MdOptions::ENABLE_STRIKETHROUGH);
    md_opts.insert(MdOptions::ENABLE_TASKLISTS);
    md_opts.insert(MdOptions::ENABLE_TABLES);
    md_opts.insert(MdOptions::ENABLE_YAML_STYLE_METADATA_BLOCKS);

    let mut b = Builder::new(opts);
    let parser = Parser::new_ext(md, md_opts);
    for event in parser {
        match event {
            Event::Start(tag) => match tag {
                Tag::Paragraph => {
                    b.flush_text();
                    b.block = Some(TextBlock::Paragraph);
                }
                Tag::Heading { level, .. } => {
                    b.flush_text();
                    let lvl = match level as usize {
                        1 => 1,
                        2 => 2,
                        _ => 3,
                    };
                    if level as usize > 3 {
                        b.note("四到六级标题已并入三级标题");
                    }
                    b.block = Some(TextBlock::Heading(lvl));
                }
                Tag::BlockQuote(_) => {
                    b.flush_text();
                    b.open(BlockKind::Quote);
                }
                Tag::List(start) => {
                    b.flush_text();
                    let ordered = start.is_some();
                    let start = start.unwrap_or(1).min(999_999_999) as i64;
                    b.open(BlockKind::List { ordered, start });
                }
                Tag::Item => {
                    b.flush_text();
                    b.open(BlockKind::Item { task: None });
                }
                Tag::CodeBlock(kind) => {
                    let lang = code_lang(&kind);
                    b.code = Some((String::new(), lang));
                }
                Tag::Table(_) => {
                    b.flush_text();
                    b.note("表格已转为逐行的文字（编辑器暂不支持表格）");
                    b.table = Some(TableState::default());
                }
                Tag::TableHead | Tag::TableRow => {}
                Tag::TableCell => b.start_cell(),
                Tag::Emphasis => b.italic += 1,
                Tag::Strong => b.bold += 1,
                Tag::Strikethrough => b.strike += 1,
                Tag::Link { dest_url, .. } => b.start_link(&dest_url),
                Tag::Image {
                    dest_url, title, ..
                } => {
                    b.image = Some(ImageState {
                        src: dest_url.to_string(),
                        title: title.to_string(),
                        alt: String::new(),
                    });
                }
                Tag::MetadataBlock(_) => b.in_yaml = true,
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Paragraph => b.flush_text(),
                TagEnd::Heading(_) => b.flush_text(),
                TagEnd::BlockQuote(_) => b.close_where(|k| matches!(k, BlockKind::Quote)),
                TagEnd::List(_) => b.close_where(|k| matches!(k, BlockKind::List { .. })),
                TagEnd::Item => b.close_where(|k| matches!(k, BlockKind::Item { .. })),
                TagEnd::CodeBlock => b.end_code(),
                TagEnd::Emphasis => b.italic = b.italic.saturating_sub(1),
                TagEnd::Strong => b.bold = b.bold.saturating_sub(1),
                TagEnd::Strikethrough => b.strike = b.strike.saturating_sub(1),
                TagEnd::Link => b.end_link(),
                TagEnd::Image => b.end_image(),
                TagEnd::TableCell => b.end_cell(),
                TagEnd::TableRow | TagEnd::TableHead => b.end_row(),
                TagEnd::Table => {
                    b.table = None;
                }
                TagEnd::MetadataBlock(_) => b.in_yaml = false,
                _ => {}
            },
            Event::Text(text) => {
                if b.in_yaml {
                    continue;
                }
                if let Some(code) = &mut b.code {
                    code.0.push_str(&text);
                } else if let Some(img) = &mut b.image {
                    img.alt.push_str(&text);
                } else if b.in_page_link() {
                    b.page_label.push_str(&text);
                } else {
                    let marks = b.current_marks();
                    b.append_text(&text, marks);
                }
            }
            Event::Code(text) => {
                if b.in_yaml {
                    continue;
                }
                if let Some(code) = &mut b.code {
                    code.0.push_str(&text);
                } else if let Some(img) = &mut b.image {
                    img.alt.push_str(&text);
                } else if b.in_page_link() {
                    b.page_label.push_str(&text);
                } else {
                    b.append_text(&text, vec![json!({"type": "code"})]);
                }
            }
            Event::SoftBreak => {
                if b.in_yaml {
                    continue;
                }
                if let Some(img) = &mut b.image {
                    img.alt.push(' ');
                } else if b.in_page_link() {
                    b.page_label.push(' ');
                } else {
                    let marks = b.current_marks();
                    b.append_text(" ", marks);
                }
            }
            Event::HardBreak => {
                if !b.in_yaml {
                    b.hard_break();
                }
            }
            Event::Rule => {
                b.flush_text();
                b.push_block(json!({"type": "horizontalRule"}));
            }
            Event::InlineHtml(html) => {
                if !b.in_yaml {
                    b.inline_html(&html);
                }
            }
            Event::Html(html) => {
                if b.in_yaml {
                    continue;
                }
                b.flush_text();
                b.handle_block_html(&html);
            }
            Event::TaskListMarker(checked) => {
                for frame in b.stack.iter_mut().rev() {
                    if let BlockKind::Item { task } = &mut frame.kind {
                        *task = Some(checked);
                        break;
                    }
                    if !matches!(frame.kind, BlockKind::Flat) {
                        break;
                    }
                }
            }
            _ => {}
        }
    }
    b.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_simple(md: &str) -> Imported {
        let mut image = |_s: &str| None;
        let mut opts = Options {
            image: &mut image,
            page_exists: &|_| false,
            local_page: &|_| None,
        };
        parse(md, &mut opts)
    }

    fn blocks(imp: &Imported) -> &Vec<Value> {
        imp.doc["content"].as_array().unwrap()
    }

    #[test]
    fn leading_h1_is_the_title_and_leaves_the_body() {
        let imp = parse_simple("# 标题\n\n正文");
        assert_eq!(imp.title.as_deref(), Some("标题"));
        assert_eq!(blocks(&imp).len(), 1);
        assert_eq!(blocks(&imp)[0]["type"], "paragraph");
        let imp = parse_simple("# \n\n正文");
        assert_eq!(imp.title, None);
    }

    #[test]
    fn marks_become_editor_marks() {
        let imp = parse_simple("**粗** *斜* ~~删~~ `码`");
        let block = &blocks(&imp)[0];
        let types: Vec<_> = block["content"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|n| {
                n.get("marks")
                    .and_then(|m| m.get(0))
                    .and_then(|m| m.get("type"))
                    .and_then(Value::as_str)
            })
            .collect();
        assert!(types.contains(&"bold"));
        assert!(types.contains(&"italic"));
        assert!(types.contains(&"strike"));
        assert!(types.contains(&"code"));
    }

    #[test]
    fn nested_marks_and_adjacent_text_merge() {
        let imp = parse_simple("**粗*斜*** 文字");
        let block = &blocks(&imp)[0];
        assert!(block["content"].as_array().unwrap().len() <= 3);
    }

    #[test]
    fn headings_clamp_to_level_three_with_a_note() {
        let imp = parse_simple("#### 四级");
        assert_eq!(blocks(&imp)[0]["attrs"]["level"], 3);
        assert!(imp.notes.iter().any(|n| n.contains("三级标题")));
    }

    #[test]
    fn lists_nest_and_items_start_with_a_paragraph() {
        let imp = parse_simple("- a\n  - b\n- c");
        let list = &blocks(&imp)[0];
        assert_eq!(list["type"], "bulletList");
        assert_eq!(list["content"][0]["type"], "listItem");
        assert_eq!(list["content"][0]["content"][0]["type"], "paragraph");
        assert_eq!(list["content"][0]["content"][1]["type"], "bulletList");
    }

    #[test]
    fn task_lists() {
        let imp = parse_simple("- [x] 完成\n- [ ] 未完成");
        let list = &blocks(&imp)[0];
        assert_eq!(list["type"], "taskList");
        assert_eq!(list["content"][0]["attrs"]["checked"], true);
        assert_eq!(list["content"][1]["attrs"]["checked"], false);
    }

    #[test]
    fn quote_rule_and_code_block() {
        let imp = parse_simple("> 引文\n\n---\n\n```rust\nfn main() {}\n```");
        assert_eq!(blocks(&imp)[0]["type"], "blockquote");
        assert_eq!(blocks(&imp)[1]["type"], "horizontalRule");
        assert_eq!(blocks(&imp)[2]["type"], "codeBlock");
        assert_eq!(blocks(&imp)[2]["attrs"]["language"], "rust");
        assert_eq!(blocks(&imp)[2]["content"][0]["text"], "fn main() {}");
    }

    #[test]
    fn unsafe_code_language_is_dropped() {
        let imp = parse_simple("```js\nx\n```");
        let cb = &blocks(&imp)[0];
        assert_eq!(cb["attrs"]["language"], "js");
        let imp = parse_simple("```a$b\nx\n```");
        assert!(blocks(&imp)[0].get("attrs").is_none());
    }

    #[test]
    fn only_safe_link_schemes_survive() {
        let imp = parse_simple("[ok](https://example.com) [bad](javascript:alert(1))");
        let block = &blocks(&imp)[0];
        let arr = block["content"].as_array().unwrap();
        let has_link = arr.iter().any(|n| n.get("marks").is_some());
        assert!(has_link);
        assert!(imp.notes.iter().any(|n| n.contains("不支持的链接")));
        assert!(!blocks(&imp)[0].to_string().contains("javascript:"));
    }

    #[test]
    fn image_inside_a_paragraph_splits_it_into_blocks() {
        let mut image = |_s: &str| Some("a".repeat(64));
        let mut opts = Options {
            image: &mut image,
            page_exists: &|_| false,
            local_page: &|_| None,
        };
        let imp = parse("前 ![图](x.png) 后", &mut opts);
        let b = blocks(&imp);
        assert_eq!(b.len(), 3);
        assert_eq!(b[1]["type"], "imageBlock");
        assert_eq!(b[1]["attrs"]["alt"], "图");
    }

    #[test]
    fn details_html_becomes_a_toggle() {
        let imp = parse_simple("<details open>\n<summary>摘要</summary>\n\n内容\n\n</details>");
        let b = blocks(&imp);
        assert_eq!(b.len(), 1);
        assert_eq!(b[0]["type"], "details");
        assert_eq!(b[0]["attrs"]["open"], true);
        assert_eq!(b[0]["content"][0]["content"][0]["text"], "摘要");
        assert_eq!(
            b[0]["content"][1]["content"][0]["content"][0]["text"],
            "内容"
        );
    }

    #[test]
    fn script_and_other_html_never_reach_the_document() {
        let imp = parse_simple("<script>alert(1)</script>\n\n正文");
        let text = imp.doc.to_string();
        assert!(!text.contains("<script"));
        assert!(text.contains("正文"));
    }

    #[test]
    fn tables_become_rows_of_text() {
        let imp = parse_simple("| A | B |\n|---|---|\n| 1 | 2 |");
        let b = blocks(&imp);
        assert_eq!(b[0]["content"][0]["text"], "A | B");
        assert_eq!(b[1]["content"][0]["text"], "1 | 2");
        assert!(imp.notes.iter().any(|n| n.contains("表格")));
    }

    #[test]
    fn front_matter_is_ignored() {
        let imp = parse_simple("---\ntitle: x\n---\n\n正文");
        assert_eq!(blocks(&imp).len(), 1);
    }

    #[test]
    fn soft_breaks_join_and_hard_breaks_stay() {
        let imp = parse_simple("a\nb  \nc");
        let arr = blocks(&imp)[0]["content"].as_array().unwrap().clone();
        assert_eq!(arr[0]["text"], "a b");
        assert_eq!(arr[1]["type"], "hardBreak");
        assert_eq!(arr[2]["text"], "c");
    }

    #[test]
    fn empty_and_whitespace_input() {
        let imp = parse_simple("   \n\n ");
        assert!(blocks(&imp).is_empty());
        assert_eq!(imp.title, None);
    }

    #[test]
    fn deep_nesting_is_flattened_not_overflowed() {
        let md = "> ".repeat(100) + "深层";
        let imp = parse_simple(&md);
        assert!(imp.doc.to_string().contains("深层"));
        assert!(imp.notes.iter().any(|n| n.contains("摊平")));
    }

    #[test]
    fn special_characters_survive_a_round_trip() {
        let imp = parse_simple(r#"<script> & "引号" <b>粗</b>"#);
        let t = imp.doc.to_string();
        assert!(!t.contains("<script>"));
    }

    #[test]
    fn two_adjacent_lists_stay_two_lists() {
        let imp = parse_simple("- a\n\n<!-- -->\n\n- b");
        assert_eq!(blocks(&imp).len(), 2);
    }

    #[test]
    fn page_links_need_an_existing_target() {
        let id = "3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b";
        let md = format!("[目标](pure-note://page/{id})");
        let mut image = |_s: &str| None;
        let mut opts = Options {
            image: &mut image,
            page_exists: &|_| true,
            local_page: &|_| None,
        };
        let imp = parse(&md, &mut opts);
        assert_eq!(blocks(&imp)[0]["content"][0]["type"], "pageLink");
    }
}
