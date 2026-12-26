//! TipTap 文档 JSON 与 Markdown 的对应关系、页面链接协议与纯文本提取。

pub mod export;
pub mod import;

use serde_json::Value;

pub const PAGE_LINK_PREFIX: &str = "pure-note://page/";
pub const ATTACHMENT_PREFIX: &str = "attachment://";
pub const MAX_LABEL: usize = 200;

/// 页面 id：36 字节，第 8、13、18、23 位是 '-'，其余是 0-9a-f。
pub fn is_page_id(id: &str) -> bool {
    let b = id.as_bytes();
    if b.len() != 36 {
        return false;
    }
    b.iter().enumerate().all(|(i, c)| {
        if matches!(i, 8 | 13 | 18 | 23) {
            *c == b'-'
        } else {
            c.is_ascii_digit() || (b'a'..=b'f').contains(c)
        }
    })
}

/// 与编辑器 editor.getText({ blockSeparator: "\n" }) 约定一致的纯文本。
pub fn plain_text(doc: &Value) -> String {
    let mut lines: Vec<String> = Vec::new();
    if let Some(arr) = doc.get("content").and_then(Value::as_array) {
        for node in arr {
            collect_plain(node, &mut lines);
        }
    }
    let joined = lines.join("\n");
    joined.trim_end().to_string()
}

fn node_type(v: &Value) -> &str {
    v.get("type").and_then(Value::as_str).unwrap_or("")
}

fn collect_plain(node: &Value, lines: &mut Vec<String>) {
    match node_type(node) {
        "paragraph" | "heading" | "detailsSummary" | "codeBlock" => {
            lines.push(inline_plain(node));
        }
        "text" => {
            lines.push(
                node.get("text")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
            );
        }
        _ => {
            if let Some(children) = node.get("content").and_then(Value::as_array) {
                for child in children {
                    collect_plain(child, lines);
                }
            }
        }
    }
}

fn inline_plain(node: &Value) -> String {
    let mut out = String::new();
    if let Some(children) = node.get("content").and_then(Value::as_array) {
        for child in children {
            match node_type(child) {
                "text" => out.push_str(child.get("text").and_then(Value::as_str).unwrap_or("")),
                "hardBreak" => out.push('\n'),
                "pageLink" => out.push_str(
                    child
                        .get("attrs")
                        .and_then(|a| a.get("label"))
                        .and_then(Value::as_str)
                        .unwrap_or(""),
                ),
                _ => out.push_str(&inline_plain(child)),
            }
        }
    }
    out
}

/// 按出现顺序、去重收集 imageBlock 引用的合法附件哈希。
pub fn image_hashes(doc: &Value) -> Vec<String> {
    let mut out = Vec::new();
    fn walk(node: &Value, out: &mut Vec<String>) {
        if node_type(node) == "imageBlock" {
            if let Some(src) = node
                .get("attrs")
                .and_then(|a| a.get("src"))
                .and_then(Value::as_str)
            {
                if let Some(hash) = src.strip_prefix(ATTACHMENT_PREFIX) {
                    if crate::attachment::is_valid_hash(hash) && !out.iter().any(|h| h == hash) {
                        out.push(hash.to_string());
                    }
                }
            }
        }
        if let Some(children) = node.get("content").and_then(Value::as_array) {
            for child in children {
                walk(child, out);
            }
        }
    }
    walk(doc, &mut out);
    out
}

/// 单页导出 Markdown 文件的安全文件名（不带扩展名）。
pub fn safe_file_stem(title: &str) -> String {
    let mut out = String::new();
    for c in title.chars() {
        if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else if c.is_control() {
            out.push(' ');
        } else {
            out.push(c);
        }
    }
    let mut out: String = out
        .trim_matches(|c: char| c.is_whitespace() || c == '.')
        .to_string();
    if out.chars().count() > 80 {
        out = out.chars().take(80).collect();
        out = out.trim_end().to_string();
    }
    if out.is_empty() {
        out = "未命名".to_string();
    }
    let first = out.split('.').next().unwrap_or("").to_ascii_uppercase();
    let reserved = matches!(first.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || (first.len() == 4
            && (first.starts_with("COM") || first.starts_with("LPT"))
            && first.as_bytes()[3].is_ascii_digit());
    if reserved {
        out.insert(0, '_');
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn page_id_must_be_lowercase_uuid() {
        assert!(is_page_id("3f2b8c1e-5a4d-4e6f-9b1a-0c2d3e4f5a6b"));
        assert!(!is_page_id("3F2B8C1E-5A4D-4E6F-9B1A-0C2D3E4F5A6B"));
        assert!(!is_page_id("3f2b8c1e5a4d4e6f9b1a0c2d3e4f5a6b"));
        assert!(!is_page_id(""));
    }

    #[test]
    fn plain_text_matches_the_editor_convention() {
        let doc = json!({"type":"doc","content":[
            {"type":"heading","attrs":{"level":2},"content":[{"type":"text","text":"标题"}]},
            {"type":"paragraph","content":[{"type":"text","text":"a"},{"type":"hardBreak"},{"type":"text","text":"b"}]},
            {"type":"codeBlock","content":[{"type":"text","text":"fn x()"}]},
            {"type":"details","content":[
                {"type":"detailsSummary","content":[{"type":"text","text":"摘要"}]},
                {"type":"detailsContent","content":[{"type":"paragraph","content":[{"type":"text","text":"内容"}]}]}
            ]},
            {"type":"paragraph","content":[{"type":"pageLink","attrs":{"id":"x","label":"链接文字"}}]},
            {"type":"timelineBoard","attrs":{"key":"k"}}
        ]});
        assert_eq!(plain_text(&doc), "标题\na\nb\nfn x()\n摘要\n内容\n链接文字");
    }

    #[test]
    fn image_hashes_are_unique_valid_and_ordered() {
        let h1 = "a".repeat(64);
        let h2 = "b".repeat(64);
        let doc = json!({"type":"doc","content":[
            {"type":"imageBlock","attrs":{"src":format!("attachment://{h1}")}},
            {"type":"blockquote","content":[{"type":"imageBlock","attrs":{"src":format!("attachment://{h2}")}}]},
            {"type":"imageBlock","attrs":{"src":format!("attachment://{h1}")}},
            {"type":"imageBlock","attrs":{"src":"https://example.com/x.png"}},
            {"type":"imageBlock","attrs":{"src":"attachment://../../etc/passwd"}}
        ]});
        assert_eq!(image_hashes(&doc), vec![h1, h2]);
    }

    #[test]
    fn file_stems_are_safe_everywhere() {
        assert_eq!(safe_file_stem("a/b:c*d?e\"f<g>h|i"), "a_b_c_d_e_f_g_h_i");
        assert_eq!(safe_file_stem("  ..hello..  "), "hello");
        assert_eq!(safe_file_stem(""), "未命名");
        assert_eq!(safe_file_stem("CON"), "_CON");
        assert_eq!(safe_file_stem("con.txt"), "_con.txt");
        assert_eq!(safe_file_stem("COM1"), "_COM1");
        assert_eq!(safe_file_stem("COM10"), "COM10");
        assert_eq!(safe_file_stem(&"字".repeat(200)).chars().count(), 80);
        assert_eq!(safe_file_stem("a\tb"), "a b");
    }
}
