//! 搜索结果的标题高亮与正文摘要。
//!
//! 输出是 `Piece { text, hit }` 片段而不是 HTML：前端用 React 文本节点渲染，
//! 原文里的 `<`、`&` 不会造成注入，也不需要转义。

use serde::{Deserialize, Serialize};

use crate::tokenize::{is_cjk, runs, Run};

pub const SNIPPET_WIDTH: usize = 80;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Piece {
    pub text: String,
    pub hit: bool,
}

impl Piece {
    fn new(text: impl Into<String>, hit: bool) -> Self {
        Piece {
            text: text.into(),
            hit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Term {
    Cjk(String),
    Word(String),
}

pub fn terms(query: &str) -> Vec<Term> {
    runs(query)
        .into_iter()
        .map(|r| match r {
            Run::Cjk(s) => Term::Cjk(s),
            Run::Word(s) => Term::Word(s),
        })
        .collect()
}

fn lower(c: char) -> char {
    c.to_lowercase().next().unwrap_or(c)
}

fn matches_at(hay: &[char], at: usize, needle: &[char]) -> bool {
    at + needle.len() <= hay.len()
        && hay[at..at + needle.len()]
            .iter()
            .zip(needle)
            .all(|(a, b)| *a == *b)
}

/// 找出所有命中区间；重叠或相接的区间会被合并。
pub fn find_ranges(chars: &[char], terms: &[Term]) -> Vec<(usize, usize)> {
    let lowered: Vec<char> = chars.iter().map(|c| lower(*c)).collect();
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for term in terms {
        match term {
            Term::Cjk(s) => {
                let needle: Vec<char> = s.chars().map(lower).collect();
                if needle.is_empty() {
                    continue;
                }
                let mut i = 0;
                while i + needle.len() <= lowered.len() {
                    if matches_at(&lowered, i, &needle) {
                        ranges.push((i, i + needle.len()));
                        i += needle.len();
                    } else {
                        i += 1;
                    }
                }
            }
            Term::Word(s) => {
                let needle: Vec<char> = s.chars().map(lower).collect();
                if needle.is_empty() {
                    continue;
                }
                let mut i = 0;
                while i + needle.len() <= lowered.len() {
                    let at_word_start =
                        i == 0 || !lowered[i - 1].is_alphanumeric() || is_cjk(lowered[i - 1]);
                    if at_word_start && matches_at(&lowered, i, &needle) {
                        ranges.push((i, i + needle.len()));
                    }
                    i += 1;
                }
            }
        }
    }
    ranges.sort();
    let mut merged: Vec<(usize, usize)> = Vec::new();
    for (s, e) in ranges {
        match merged.last_mut() {
            Some(last) if s <= last.1 => last.1 = last.1.max(e),
            _ => merged.push((s, e)),
        }
    }
    merged
}

/// 把 `[from, to)` 切成交替的普通/命中片段；跨边界的命中区间被裁剪。
pub fn slice_pieces(
    chars: &[char],
    ranges: &[(usize, usize)],
    from: usize,
    to: usize,
) -> Vec<Piece> {
    let to = to.min(chars.len());
    let from = from.min(to);
    let mut out = Vec::new();
    let mut cursor = from;
    for &(s, e) in ranges {
        let s = s.max(from);
        let e = e.min(to);
        if s >= e {
            continue;
        }
        if s > cursor {
            let text: String = chars[cursor..s].iter().collect();
            if !text.is_empty() {
                out.push(Piece::new(text, false));
            }
        }
        let text: String = chars[s..e].iter().collect();
        if !text.is_empty() {
            out.push(Piece::new(text, true));
        }
        cursor = e;
    }
    if cursor < to {
        let text: String = chars[cursor..to].iter().collect();
        if !text.is_empty() {
            out.push(Piece::new(text, false));
        }
    }
    out
}

pub fn highlight_title(title: &str, query: &str) -> Vec<Piece> {
    let chars: Vec<char> = title.chars().collect();
    let ranges = find_ranges(&chars, &terms(query));
    slice_pieces(&chars, &ranges, 0, chars.len())
}

fn collapse_ws(body: &str) -> String {
    let mut out = String::new();
    let mut pending_space = false;
    for c in body.chars() {
        if c.is_whitespace() {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        }
    }
    out
}

pub fn make_snippet(body: &str, query: &str, width: usize) -> Vec<Piece> {
    let collapsed = collapse_ws(body);
    if collapsed.is_empty() {
        return Vec::new();
    }
    let chars: Vec<char> = collapsed.chars().collect();
    let len = chars.len();
    let width = width.max(1);
    let ranges = find_ranges(&chars, &terms(query));
    let mut from = match ranges.first() {
        Some((s, _)) => s.saturating_sub(width / 3),
        None => 0,
    };
    let to = (from + width).min(len);
    if to == len {
        from = to.saturating_sub(width);
    }
    if from >= to {
        return Vec::new();
    }
    let mut pieces: Vec<Piece> = Vec::new();
    if from > 0 {
        pieces.push(Piece::new("…", false));
    }
    pieces.extend(slice_pieces(&chars, &ranges, from, to));
    if to < len {
        pieces.push(Piece::new("…", false));
    }
    pieces
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(p: &[Piece]) -> String {
        p.iter().map(|p| p.text.as_str()).collect()
    }

    #[test]
    fn terms_follow_tokenizer_rules() {
        assert_eq!(
            terms("你好 Rust"),
            vec![Term::Cjk("你好".into()), Term::Word("rust".into())]
        );
    }

    #[test]
    fn highlights_cjk_phrase_only_when_contiguous() {
        let p = highlight_title("文档客户端设计", "文档客户端");
        assert_eq!(texts(&p), "文档客户端设计");
        assert!(p[0].hit);
        let p2 = highlight_title("文档设计", "文档客户端");
        assert!(p2.iter().all(|p| !p.hit));
    }

    #[test]
    fn ascii_is_case_insensitive_prefix_at_word_start() {
        let p = highlight_title("Rust rusting trust", "rus");
        let hits: Vec<&str> = p
            .iter()
            .filter(|p| p.hit)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(hits, vec!["Rus", "rus"]);
        assert!(!p.iter().any(|p| p.hit && p.text == "tru"));
    }

    #[test]
    fn mixed_cjk_and_ascii() {
        let p = highlight_title("用 Rust 写笔记", "rust 笔记");
        let hits: Vec<&str> = p
            .iter()
            .filter(|p| p.hit)
            .map(|p| p.text.as_str())
            .collect();
        assert_eq!(hits, vec!["Rust", "笔记"]);
    }

    #[test]
    fn snippet_is_centered_with_ellipsis() {
        let body = "前面很多内容".repeat(20) + "关键词" + &"后面很多内容".repeat(20);
        let p = make_snippet(&body, "关键词", 20);
        let joined = texts(&p);
        assert!(joined.starts_with('…'));
        assert!(joined.ends_with('…'));
        assert!(p.iter().any(|x| x.hit && x.text == "关键词"));
    }

    #[test]
    fn no_ellipsis_when_whole_text_fits() {
        let p = make_snippet("短文本", "短", 80);
        assert_eq!(texts(&p), "短文本");
    }

    #[test]
    fn hit_near_end_still_fills_the_window() {
        let body = "x".repeat(100) + "目标";
        let p = make_snippet(&body, "目标", 20);
        let joined = texts(&p);
        assert!(joined.chars().count() <= 21);
        assert!(joined.ends_with("目标"));
    }

    #[test]
    fn newlines_collapse_to_spaces() {
        let p = make_snippet("a\n\n b\t c", "b", 80);
        assert_eq!(texts(&p), "a b c");
    }

    #[test]
    fn title_only_match_returns_leading_text() {
        let p = make_snippet("开头文字", "不存在", 80);
        assert_eq!(texts(&p), "开头文字");
        assert!(p.iter().all(|p| !p.hit));
    }

    #[test]
    fn empty_body_gives_empty_snippet() {
        assert!(make_snippet("   \n ", "x", 80).is_empty());
    }

    #[test]
    fn multibyte_boundaries_are_safe() {
        let body = "中".repeat(100);
        let p = make_snippet(&body, "中", 10);
        assert_eq!(texts(&p).chars().count(), 11);
    }

    #[test]
    fn markup_in_text_stays_plain_text() {
        let p = make_snippet("<script>alert(1)</script>", "script", 80);
        assert_eq!(texts(&p), "<script>alert(1)</script>");
    }

    #[test]
    fn title_highlight_covers_whole_title() {
        let p = highlight_title("搜索方案", "搜索");
        assert_eq!(texts(&p), "搜索方案");
        assert!(p[0].hit);
    }

    #[test]
    fn adjacent_hits_merge_into_one_highlight() {
        let p = highlight_title("文档客户端", "文档 客户端");
        assert_eq!(p.len(), 1);
        assert!(p[0].hit);
        assert_eq!(p[0].text, "文档客户端");
    }

    #[test]
    fn overlapping_terms_merge() {
        let p = highlight_title("文档客户端", "文档客 客户端");
        assert_eq!(p.len(), 1);
        assert_eq!(p[0].text, "文档客户端");
    }

    #[test]
    fn term_terms_are_normalized() {
        assert_eq!(
            terms("A-B"),
            vec![Term::Word("a".into()), Term::Word("b".into())]
        );
    }
}
