//! 编辑器文档 → Markdown。

use serde_json::Value;

use super::{ATTACHMENT_PREFIX, PAGE_LINK_PREFIX};

pub struct Options<'a> {
    /// 把附件哈希映射为导出包内的相对路径（如 `assets/<hash>.png`）。
    pub image_path: &'a dyn Fn(&str) -> Option<String>,
}

fn node_type(node: &Value) -> &str {
    node.get("type").and_then(Value::as_str).unwrap_or("")
}

fn children(node: &Value) -> &[Value] {
    node.get("content")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

pub fn document(title: &str, doc: &Value, opts: &Options<'_>) -> String {
    let mut out = String::new();
    let title = title.replace(['\r', '\n'], " ");
    let title = title.trim();
    if !title.is_empty() {
        out.push_str("# ");
        out.push_str(&heading_text(&escape_inline(title)));
        out.push_str("\n\n");
    }
    out.push_str(&blocks(children(doc), opts));
    let mut result = out.trim_end().to_string();
    result.push('\n');
    result
}

fn list_kind(node: &Value) -> Option<u8> {
    match node_type(node) {
        "bulletList" | "taskList" => Some(1),
        "orderedList" => Some(2),
        _ => None,
    }
}

fn blocks(nodes: &[Value], opts: &Options<'_>) -> String {
    let mut parts: Vec<String> = Vec::new();
    let mut prev_kind: Option<u8> = None;
    for node in nodes {
        let rendered = block(node, opts);
        if rendered.is_empty() {
            // 空块不打断“相邻同类列表”的判断也无所谓，但保守地不更新 prev_kind。
            continue;
        }
        let kind = list_kind(node);
        if kind.is_some() && kind == prev_kind {
            parts.push("<!-- -->".to_string());
        }
        parts.push(rendered);
        prev_kind = kind;
    }
    parts.join("\n\n")
}

fn block(node: &Value, opts: &Options<'_>) -> String {
    match node_type(node) {
        "paragraph" => {
            let text = inline(children(node), false, opts);
            if text.is_empty() {
                return String::new();
            }
            text.split('\n')
                .map(|line| escape_line_start(line.trim_start()))
                .collect::<Vec<_>>()
                .join("\n")
        }
        "heading" => {
            let level = node
                .get("attrs")
                .and_then(|a| a.get("level"))
                .and_then(Value::as_u64)
                .unwrap_or(1)
                .clamp(1, 6) as usize;
            let text = inline(children(node), true, opts);
            let text = heading_text(text.trim());
            format!("{} {}", "#".repeat(level), text)
                .trim_end()
                .to_string()
        }
        "bulletList" => {
            let mut out = String::new();
            for (i, item) in children(node).iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                out.push_str(&list_item(item, "- ", "  ", opts));
            }
            out
        }
        "taskList" => {
            let mut out = String::new();
            for (i, item) in children(node).iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                let checked = item
                    .get("attrs")
                    .and_then(|a| a.get("checked"))
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let marker = if checked { "- [x] " } else { "- [ ] " };
                out.push_str(&list_item(item, marker, "  ", opts));
            }
            out
        }
        "orderedList" => {
            let start = node
                .get("attrs")
                .and_then(|a| a.get("start"))
                .and_then(Value::as_i64)
                .filter(|s| (0..=1_000_000_000).contains(s))
                .unwrap_or(1);
            let items = children(node);
            let last = start + items.len() as i64 - 1;
            let width = last.max(1).to_string().len() + 2;
            let mut out = String::new();
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                let marker = format!("{:<width$} ", format!("{}.", start + i as i64));
                out.push_str(&list_item(item, &marker, &" ".repeat(width), opts));
            }
            out
        }
        "blockquote" => {
            let inner = blocks(children(node), opts);
            if inner.is_empty() {
                return String::new();
            }
            inner
                .split('\n')
                .map(|line| {
                    if line.is_empty() {
                        ">".to_string()
                    } else {
                        format!("> {line}")
                    }
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
        "horizontalRule" => "---".to_string(),
        "codeBlock" => {
            let content: String = children(node)
                .iter()
                .map(|c| c.get("text").and_then(Value::as_str).unwrap_or(""))
                .collect();
            code_block(
                &content,
                node.get("attrs")
                    .and_then(|a| a.get("language"))
                    .and_then(Value::as_str),
            )
        }
        "details" => details(node, opts),
        "imageBlock" => image_block(node, opts),
        "timelineBoard" => String::new(),
        _ => {
            let ch = children(node);
            if ch
                .iter()
                .all(|c| matches!(node_type(c), "text" | "hardBreak" | "pageLink"))
            {
                inline(ch, false, opts)
            } else {
                blocks(ch, opts)
            }
        }
    }
}

fn list_item(item: &Value, marker: &str, indent: &str, opts: &Options<'_>) -> String {
    let mut body = String::new();
    let mut first = true;
    for child in children(item) {
        let rendered = block(child, opts);
        if rendered.is_empty() {
            continue;
        }
        if !first {
            if list_kind(child).is_some() {
                body.push('\n');
            } else {
                body.push_str("\n\n");
            }
        }
        body.push_str(&rendered);
        first = false;
    }
    if body.is_empty() {
        return marker.trim_end().to_string();
    }
    let mut lines = body.split('\n');
    let first_line = lines.next().unwrap_or("");
    let mut out = format!("{marker}{first_line}");
    for line in lines {
        out.push('\n');
        if !line.is_empty() {
            out.push_str(indent);
            out.push_str(line);
        }
    }
    out
}

fn code_block(content: &str, language: Option<&str>) -> String {
    let lang = language
        .filter(|l| {
            !l.is_empty()
                && l.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"+-_#.".contains(&b))
        })
        .unwrap_or("");
    let fence = "`".repeat(longest_backtick_run(content).max(2) + 1);
    format!("{fence}{lang}\n{}\n{fence}", content.trim_end_matches('\n'))
}

fn longest_backtick_run(s: &str) -> usize {
    let mut best = 0usize;
    let mut cur = 0usize;
    for c in s.chars() {
        if c == '`' {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn details(node: &Value, opts: &Options<'_>) -> String {
    let open = node
        .get("attrs")
        .and_then(|a| a.get("open"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let ch = children(node);
    let summary = ch
        .iter()
        .find(|c| node_type(c) == "detailsSummary")
        .map(summary_text)
        .unwrap_or_default();
    let content = ch
        .iter()
        .find(|c| node_type(c) == "detailsContent")
        .map(|c| blocks(children(c), opts))
        .unwrap_or_default();
    let mut out = String::new();
    out.push_str(if open { "<details open>" } else { "<details>" });
    out.push('\n');
    out.push_str(&format!("<summary>{}</summary>", escape_html(&summary)));
    if !content.is_empty() {
        out.push_str("\n\n");
        out.push_str(&content);
        out.push('\n');
    }
    out.push_str("\n</details>");
    out
}

fn summary_text(node: &Value) -> String {
    fn walk(node: &Value, out: &mut String) {
        match node_type(node) {
            "text" => out.push_str(node.get("text").and_then(Value::as_str).unwrap_or("")),
            "pageLink" => out.push_str(
                node.get("attrs")
                    .and_then(|a| a.get("label"))
                    .and_then(Value::as_str)
                    .unwrap_or(""),
            ),
            "hardBreak" => out.push(' '),
            _ => {
                for c in children(node) {
                    walk(c, out);
                }
            }
        }
    }
    let mut out = String::new();
    walk(node, &mut out);
    out.replace(['\r', '\n'], " ")
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

fn image_block(node: &Value, opts: &Options<'_>) -> String {
    let attrs = node.get("attrs");
    let src = attrs
        .and_then(|a| a.get("src"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let alt = attrs
        .and_then(|a| a.get("alt"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let caption = attrs
        .and_then(|a| a.get("caption"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let hash = src.strip_prefix(ATTACHMENT_PREFIX);
    let path = hash.and_then(|h| (opts.image_path)(h));
    match path {
        Some(path) => {
            let alt_clean = alt.replace(['\r', '\n'], " ");
            let alt_escaped = escape_alt(&alt_clean);
            if caption.is_empty() {
                format!("![{}]({})", alt_escaped, encode_href(&path))
            } else {
                let cap = caption.replace(['\r', '\n'], " ");
                format!(
                    "![{}]({} \"{}\")",
                    alt_escaped,
                    encode_href(&path),
                    escape_caption(&cap)
                )
            }
        }
        None => {
            if alt.is_empty() {
                "*（图片文件缺失）*".to_string()
            } else {
                format!(
                    "*（图片文件缺失：{}）*",
                    escape_inline(&alt.replace(['\r', '\n'], " "))
                )
            }
        }
    }
}

fn escape_alt(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn escape_caption(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, '\\' | '"') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

// ---------- inline ----------

#[derive(Debug, Clone, PartialEq, Eq)]
enum Mark {
    Link(String),
    Bold,
    Italic,
    Strike,
    Underline,
}

fn marks_of(node: &Value) -> Vec<Mark> {
    let marks = node
        .get("marks")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    let has = |name: &str| {
        marks
            .iter()
            .any(|m| m.get("type").and_then(Value::as_str) == Some(name))
    };
    let mut out = Vec::new();
    if let Some(link) = marks
        .iter()
        .find(|m| m.get("type").and_then(Value::as_str) == Some("link"))
    {
        if let Some(href) = link
            .get("attrs")
            .and_then(|a| a.get("href"))
            .and_then(Value::as_str)
            .filter(|h| !h.is_empty())
        {
            out.push(Mark::Link(href.to_string()));
        }
    }
    if has("bold") {
        out.push(Mark::Bold);
    }
    if has("italic") {
        out.push(Mark::Italic);
    }
    if has("strike") {
        out.push(Mark::Strike);
    }
    if has("underline") {
        out.push(Mark::Underline);
    }
    out
}

fn has_code_mark(node: &Value) -> bool {
    node.get("marks")
        .and_then(Value::as_array)
        .map(|m| {
            m.iter()
                .any(|x| x.get("type").and_then(Value::as_str) == Some("code"))
        })
        .unwrap_or(false)
}

fn opener(mark: &Mark) -> String {
    match mark {
        Mark::Link(_) => "[".to_string(),
        Mark::Bold => "**".to_string(),
        Mark::Italic => "*".to_string(),
        Mark::Strike => "~~".to_string(),
        Mark::Underline => "<u>".to_string(),
    }
}

fn closer(mark: &Mark) -> String {
    match mark {
        Mark::Link(href) => format!("]({})", encode_href(href)),
        Mark::Bold => "**".to_string(),
        Mark::Italic => "*".to_string(),
        Mark::Strike => "~~".to_string(),
        Mark::Underline => "</u>".to_string(),
    }
}

/// 关闭到只剩 `keep` 个标记；关闭时把末尾空格、制表符挪到定界符外面。
fn close_to(out: &mut String, stack: &mut Vec<Mark>, keep: usize) {
    while stack.len() > keep {
        let mark = stack.pop().expect("stack 非空");
        let c = closer(&mark);
        let trimmed_len = out.trim_end_matches([' ', '\t']).len();
        let ws: String = out[trimmed_len..].to_string();
        out.truncate(trimmed_len);
        out.push_str(&c);
        out.push_str(&ws);
    }
}

fn sanitize_ws(s: &str) -> String {
    s.replace(['\r', '\n'], " ")
}

#[allow(clippy::only_used_in_recursion)]
fn inline(nodes: &[Value], in_heading: bool, opts: &Options<'_>) -> String {
    let mut out = String::new();
    let mut stack: Vec<Mark> = Vec::new();
    let mut pending_break = false;
    for node in nodes {
        match node_type(node) {
            "text" => {
                let text = node.get("text").and_then(Value::as_str).unwrap_or("");
                if text.is_empty() {
                    continue;
                }
                if pending_break {
                    if !out.is_empty() {
                        out.push_str(if in_heading { " " } else { "\\\n" });
                    }
                    pending_break = false;
                }
                let (lead, core, trail) = split_ws(text);
                if has_code_mark(node) {
                    close_to(&mut out, &mut stack, 0);
                    out.push_str(&sanitize_ws(lead));
                    if !core.is_empty() {
                        out.push_str(&code_span(&sanitize_ws(core)));
                    }
                    out.push_str(&sanitize_ws(trail));
                    continue;
                }
                let marks = marks_of(node);
                let common = stack
                    .iter()
                    .zip(marks.iter())
                    .take_while(|(a, b)| a == b)
                    .count();
                close_to(&mut out, &mut stack, common);
                if core.is_empty() {
                    out.push_str(&sanitize_ws(text));
                    continue;
                }
                out.push_str(&sanitize_ws(lead));
                for m in &marks[common..] {
                    out.push_str(&opener(m));
                    stack.push(m.clone());
                }
                out.push_str(&escape_inline(&sanitize_ws(core)));
                out.push_str(&sanitize_ws(trail));
            }
            "pageLink" => {
                if pending_break {
                    if !out.is_empty() {
                        out.push_str(if in_heading { " " } else { "\\\n" });
                    }
                    pending_break = false;
                }
                close_to(&mut out, &mut stack, 0);
                let attrs = node.get("attrs");
                let raw_label = attrs
                    .and_then(|a| a.get("label"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let label = raw_label.replace(['\r', '\n'], " ");
                let label = if label.trim().is_empty() {
                    "无标题".to_string()
                } else {
                    escape_inline(label.trim())
                };
                let id = attrs
                    .and_then(|a| a.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if super::is_page_id(id) {
                    out.push_str(&format!("[{label}]({PAGE_LINK_PREFIX}{id})"));
                } else {
                    out.push_str(&label);
                }
            }
            "hardBreak" => {
                pending_break = true;
            }
            _ => {
                close_to(&mut out, &mut stack, 0);
                out.push_str(&inline(children(node), in_heading, opts));
            }
        }
    }
    close_to(&mut out, &mut stack, 0);
    out
}

fn split_ws(s: &str) -> (&str, &str, &str) {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return ("", "", s);
    }
    match s.find(trimmed) {
        Some(start) => (&s[..start], trimmed, &s[start + trimmed.len()..]),
        None => ("", s, ""),
    }
}

fn code_span(s: &str) -> String {
    let fence = "`".repeat(longest_backtick_run(s) + 1);
    let needs_pad =
        s.starts_with('`') || s.ends_with('`') || (s.starts_with(' ') && s.ends_with(' '));
    if needs_pad {
        format!("{fence} {s} {fence}")
    } else {
        format!("{fence}{s}{fence}")
    }
}

pub fn escape_inline(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::new();
    for (i, &c) in chars.iter().enumerate() {
        match c {
            '\\' | '`' | '*' | '[' | ']' | '<' | '~' => {
                out.push('\\');
                out.push(c);
            }
            '_' => {
                let prev_ok = i > 0 && chars[i - 1].is_alphanumeric();
                let next_ok = i + 1 < chars.len() && chars[i + 1].is_alphanumeric();
                if !(prev_ok && next_ok) {
                    out.push('\\');
                }
                out.push('_');
            }
            '&' => {
                let mut j = i + 1;
                let mut count = 0;
                while j < chars.len()
                    && count < 12
                    && (chars[j].is_ascii_alphanumeric() || chars[j] == '#')
                {
                    j += 1;
                    count += 1;
                }
                if (1..=11).contains(&count) && chars.get(j) == Some(&';') {
                    out.push('\\');
                }
                out.push('&');
            }
            _ => out.push(c),
        }
    }
    out
}

fn escape_line_start(line: &str) -> String {
    if line.is_empty() {
        return String::new();
    }
    // 1–6 个 # 后跟空格或行尾
    let hash_count = line.chars().take_while(|c| *c == '#').count();
    if (1..=6).contains(&hash_count) {
        let rest: String = line.chars().skip(hash_count).collect();
        if rest.is_empty() || rest.starts_with(' ') {
            return format!("\\{line}");
        }
    }
    if line.starts_with('>') {
        return format!("\\{line}");
    }
    let mut ch = line.chars();
    let first = ch.next().unwrap();
    if (first == '-' || first == '+') && (ch.as_str().is_empty() || ch.as_str().starts_with(' ')) {
        return format!("\\{line}");
    }
    let digits = line.chars().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits) {
        let rest: String = line.chars().skip(digits).collect();
        let mut r = rest.chars();
        if let Some(p) = r.next() {
            if (p == '.' || p == ')') && (r.as_str().is_empty() || r.as_str().starts_with(' ')) {
                return format!("{}\\{}", &line[..digits], rest);
            }
        }
    }
    if line.chars().all(|c| matches!(c, '-' | '=' | '_' | ' '))
        && line.chars().any(|c| !c.is_whitespace())
    {
        return format!("\\{line}");
    }
    line.to_string()
}

fn heading_text(s: &str) -> String {
    match s.strip_suffix('#') {
        Some(rest) => format!("{rest}\\#"),
        None => s.to_string(),
    }
}

pub fn encode_href(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if matches!(c, ' ' | '(' | ')' | '<' | '>' | '"') || c.is_control() {
            for b in c.to_string().as_bytes() {
                out.push_str(&format!("%{b:02X}"));
            }
        } else {
            out.push(c);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn doc(blocks: Vec<Value>) -> Value {
        json!({"type":"doc","content":blocks})
    }
    fn export(title: &str, doc: &Value) -> String {
        document(
            title,
            doc,
            &Options {
                image_path: &|_| None,
            },
        )
    }
    fn text(t: &str) -> Value {
        json!({"type":"text","text":t})
    }
    fn p(content: Value) -> Value {
        json!({"type":"paragraph","content":content})
    }

    #[test]
    fn timeline_board_takes_no_space() {
        let d = doc(vec![
            p(json!([text("a")])),
            json!({"type":"timelineBoard","attrs":{"key":"k"}}),
            p(json!([text("b")])),
        ]);
        assert_eq!(export("", &d), "a\n\nb\n");
    }

    #[test]
    fn title_becomes_a_first_level_heading() {
        let d = doc(vec![p(json!([text("正文")]))]);
        assert_eq!(export("标题", &d), "# 标题\n\n正文\n");
        assert_eq!(export("", &d), "正文\n");
        assert_eq!(export("  ", &doc(vec![])), "\n");
    }

    #[test]
    fn basic_marks() {
        let d = doc(vec![p(json!([
            {"type":"text","text":"粗","marks":[{"type":"bold"}]},
            text("普通"),
            {"type":"text","text":"斜","marks":[{"type":"italic"}]},
            {"type":"text","text":"删","marks":[{"type":"strike"}]},
            {"type":"text","text":"下","marks":[{"type":"underline"}]},
            {"type":"text","text":"码","marks":[{"type":"code"}]}
        ]))]);
        assert_eq!(export("", &d), "**粗**普通*斜*~~删~~<u>下</u>`码`\n");
    }

    #[test]
    fn adjacent_marks_share_one_pair_of_delimiters_and_whitespace_moves_outside() {
        let d = doc(vec![p(json!([
            {"type":"text","text":"粗 ","marks":[{"type":"bold"}]},
            {"type":"text","text":"体","marks":[{"type":"bold"}]}
        ]))]);
        assert_eq!(export("", &d), "**粗 体**\n");
    }

    #[test]
    fn link_wraps_other_marks() {
        let d = doc(vec![p(json!([
            {"type":"text","text":"链接","marks":[
                {"type":"bold"},
                {"type":"link","attrs":{"href":"https://example.com/a b"}}
            ]}
        ]))]);
        assert_eq!(export("", &d), "[**链接**](https://example.com/a%20b)\n");
    }

    #[test]
    fn colours_are_dropped_but_text_stays() {
        let d = doc(vec![p(json!([
            {"type":"text","text":"红字","marks":[
                {"type":"textStyle","attrs":{"color":"#e03e3e"}},
                {"type":"highlight","attrs":{"color":"#fbf3db"}}
            ]}
        ]))]);
        assert_eq!(export("", &d), "红字\n");
    }

    #[test]
    fn headings_clamp_and_lists_nest() {
        let d = doc(vec![
            json!({"type":"heading","attrs":{"level":9},"content":[text("标题")]}),
            json!({"type":"bulletList","content":[{"type":"listItem","content":[
                {"type":"paragraph","content":[text("项")]},
                {"type":"bulletList","content":[{"type":"listItem","content":[{"type":"paragraph","content":[text("子项")]}]}]}
            ]}]}),
        ]);
        assert_eq!(export("", &d), "###### 标题\n\n- 项\n  - 子项\n");
    }

    #[test]
    fn two_lists_of_the_same_kind_in_a_row_stay_separate() {
        let item = |t: &str| json!({"type":"listItem","content":[{"type":"paragraph","content":[text(t)]}]});
        let d = doc(vec![
            json!({"type":"bulletList","content":[item("a")]}),
            json!({"type":"bulletList","content":[item("b")]}),
        ]);
        assert_eq!(export("", &d), "- a\n\n<!-- -->\n\n- b\n");
    }

    #[test]
    fn task_items_use_checkboxes() {
        let d = doc(vec![json!({"type":"taskList","content":[
            {"type":"taskItem","attrs":{"checked":true},"content":[{"type":"paragraph","content":[text("完成")]}]},
            {"type":"taskItem","attrs":{"checked":false},"content":[{"type":"paragraph","content":[text("未完成")]}]}
        ]})]);
        assert_eq!(export("", &d), "- [x] 完成\n- [ ] 未完成\n");
    }

    #[test]
    fn quote_rule_and_code() {
        let d = doc(vec![
            json!({"type":"blockquote","content":[{"type":"paragraph","content":[text("引文")]}]}),
            json!({"type":"horizontalRule"}),
            json!({"type":"codeBlock","attrs":{"language":"rust"},"content":[text("fn main() {}")]}),
        ]);
        assert_eq!(
            export("", &d),
            "> 引文\n\n---\n\n```rust\nfn main() {}\n```\n"
        );
    }

    #[test]
    fn hostile_code_language_cannot_break_the_fence() {
        let d = doc(vec![
            json!({"type":"codeBlock","attrs":{"language":"js\n```"},"content":[text("a ``` b")]}),
        ]);
        assert_eq!(export("", &d), "````\na ``` b\n````\n");
        let d2 = doc(vec![
            json!({"type":"codeBlock","attrs":{"language":"js\n```"},"content":[text("x")]}),
        ]);
        assert_eq!(export("", &d2), "```\nx\n```\n");
    }

    #[test]
    fn details_and_callout_content_survive() {
        let d = doc(vec![
            json!({"type":"details","attrs":{"open":true},"content":[
                {"type":"detailsSummary","content":[text("摘要")]},
                {"type":"detailsContent","content":[{"type":"paragraph","content":[text("内容")]}]}
            ]}),
        ]);
        assert_eq!(
            export("", &d),
            "<details open>\n<summary>摘要</summary>\n\n内容\n\n</details>\n"
        );
    }

    #[test]
    fn images_use_the_package_path_and_missing_ones_leave_a_note() {
        let hash = "a".repeat(64);
        let d = doc(vec![
            json!({"type":"imageBlock","attrs":{"src":format!("attachment://{hash}"),"alt":"图","caption":"说明"}}),
        ]);
        let out = document(
            "",
            &d,
            &Options {
                image_path: &|_| Some(format!("assets/{hash}.png")),
            },
        );
        assert_eq!(out, format!("![图](assets/{hash}.png \"说明\")\n"));
        assert_eq!(export("", &d), "*（图片文件缺失：图）*\n");
        let noalt = doc(vec![
            json!({"type":"imageBlock","attrs":{"src":"attachment://bad","alt":""}}),
        ]);
        assert_eq!(export("", &noalt), "*（图片文件缺失）*\n");
    }

    #[test]
    fn page_links_use_the_internal_scheme_and_invalid_ids_become_text() {
        let id = "3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b";
        let d = doc(vec![p(
            json!([{"type":"pageLink","attrs":{"id":id,"label":"目标"}}]),
        )]);
        assert_eq!(export("", &d), format!("[目标](pure-note://page/{id})\n"));
        let bad = doc(vec![p(
            json!([{"type":"pageLink","attrs":{"id":"nope","label":"目标"}}]),
        )]);
        assert_eq!(export("", &bad), "目标\n");
    }

    #[test]
    fn hard_breaks_use_a_trailing_backslash_and_trailing_ones_are_dropped() {
        let d = doc(vec![p(
            json!([text("a"),{"type":"hardBreak"},text("b"),{"type":"hardBreak"}]),
        )]);
        assert_eq!(export("", &d), "a\\\nb\n");
        let h = doc(vec![
            json!({"type":"heading","attrs":{"level":2},"content":[text("a"),{"type":"hardBreak"},text("b")]}),
        ]);
        assert_eq!(export("", &h), "## a b\n");
    }

    #[test]
    fn text_that_looks_like_markdown_is_escaped() {
        let d = doc(vec![p(json!([
            text("# 标题"), {"type":"hardBreak"}, text("- 列表"), {"type":"hardBreak"},
            text("1. 序"), {"type":"hardBreak"}, text("> 引")
        ]))]);
        assert_eq!(
            export("", &d),
            "\\# 标题\\\n\\- 列表\\\n1\\. 序\\\n\\> 引\n"
        );
    }

    #[test]
    fn heading_with_trailing_hash_keeps_it() {
        let d = doc(vec![
            json!({"type":"heading","attrs":{"level":1},"content":[text("标题#")]}),
        ]);
        assert_eq!(export("", &d), "# 标题\\#\n");
    }

    #[test]
    fn inline_code_with_backticks_and_empty_blocks() {
        let d = doc(vec![
            p(json!([{"type":"text","text":"a`b","marks":[{"type":"code"}]}])),
            json!({"type":"paragraph"}),
            p(json!([text("  ")])),
            p(json!([text("x")])),
        ]);
        assert_eq!(export("", &d), "``a`b``\n\nx\n");
    }

    #[test]
    fn unknown_blocks_keep_their_text() {
        let d = doc(vec![
            json!({"type":"callout","content":[{"type":"paragraph","content":[text("提示")]}]}),
            json!({"type":"unknownInline","content":[text("行内")]}),
        ]);
        assert_eq!(export("", &d), "提示\n\n行内\n");
    }

    #[test]
    fn empty_document_is_just_a_newline() {
        assert_eq!(export("", &doc(vec![])), "\n");
    }
}
