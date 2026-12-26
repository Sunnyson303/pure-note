//! 中文 bigram 预分词。
//!
//! FTS5 的 unicode61 把连续汉字当成一个词，无法搜索子串。写入前把 CJK 段
//! 展开成相邻二元组（单字保持原样），查询时把词转成短语或前缀，就能做
//! 中文子串搜索。用户输入不会进入 FTS5 语法，所有词都被引号包住。

pub fn is_cjk(c: char) -> bool {
    matches!(c as u32,
        0x3040..=0x30FF
        | 0x3400..=0x4DBF
        | 0x4E00..=0x9FFF
        | 0xAC00..=0xD7AF
        | 0xF900..=0xFAFF
        | 0x20000..=0x2FA1F)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Run {
    Cjk(String),
    Word(String),
}

/// 把文本切成 CJK 段与词段；其余字符都是分隔符。
pub fn runs(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let mut cur_cjk = String::new();
    let mut cur_word = String::new();
    let flush = |out: &mut Vec<Run>, cjk: &mut String, word: &mut String| {
        if !cjk.is_empty() {
            out.push(Run::Cjk(std::mem::take(cjk)));
        }
        if !word.is_empty() {
            out.push(Run::Word(std::mem::take(word)));
        }
    };
    for c in text.chars() {
        if is_cjk(c) {
            if !cur_word.is_empty() {
                out.push(Run::Word(std::mem::take(&mut cur_word)));
            }
            cur_cjk.push(c);
        } else if c.is_alphanumeric() {
            if !cur_cjk.is_empty() {
                out.push(Run::Cjk(std::mem::take(&mut cur_cjk)));
            }
            for lc in c.to_lowercase() {
                cur_word.push(lc);
            }
        } else {
            flush(&mut out, &mut cur_cjk, &mut cur_word);
        }
    }
    flush(&mut out, &mut cur_cjk, &mut cur_word);
    out
}

pub fn bigrams(chars: &[char]) -> Vec<String> {
    if chars.is_empty() {
        Vec::new()
    } else if chars.len() == 1 {
        vec![chars[0].to_string()]
    } else {
        chars
            .windows(2)
            .map(|w| format!("{}{}", w[0], w[1]))
            .collect()
    }
}

/// 写入索引的文本：CJK 段展开为 bigram，词段小写，段之间用空格连接。
pub fn index_text(text: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for run in runs(text) {
        match run {
            Run::Cjk(s) => {
                let chars: Vec<char> = s.chars().collect();
                parts.extend(bigrams(&chars));
            }
            Run::Word(s) => parts.push(s),
        }
    }
    parts.join(" ")
}

fn quote(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// 把用户输入转成 FTS5 MATCH 表达式；没有可检索内容时返回 None。
pub fn match_query(input: &str) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for run in runs(input) {
        match run {
            Run::Cjk(s) => {
                let chars: Vec<char> = s.chars().collect();
                if chars.len() == 1 {
                    parts.push(format!("{}*", quote(&chars[0].to_string())));
                } else {
                    let phrase = bigrams(&chars).join(" ");
                    parts.push(quote(&phrase));
                }
            }
            Run::Word(s) => parts.push(format!("{}*", quote(&s))),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" AND "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chinese_is_split_into_bigrams() {
        assert_eq!(index_text("文档客户端"), "文档 档客 客户 户端");
        assert_eq!(index_text("你好，世界"), "你好 世界");
    }

    #[test]
    fn single_cjk_char_is_kept() {
        assert_eq!(index_text("中"), "中");
    }

    #[test]
    fn mixed_text() {
        assert_eq!(index_text("用 Rust 写笔记"), "用 rust 写笔 笔记");
    }

    #[test]
    fn punctuation_breaks_runs() {
        assert_eq!(index_text("hello,world!"), "hello world");
        assert_eq!(index_text("a-b"), "a b");
    }

    #[test]
    fn query_for_cjk_is_a_phrase() {
        assert_eq!(
            match_query("文档客户端").unwrap(),
            "\"文档 档客 客户 户端\""
        );
    }

    #[test]
    fn query_for_ascii_is_prefix() {
        assert_eq!(match_query("Rust").unwrap(), "\"rust\"*");
        assert_eq!(match_query("我").unwrap(), "\"我\"*");
    }

    #[test]
    fn empty_query_returns_none() {
        assert_eq!(match_query(""), None);
        assert_eq!(match_query("  ，。！ "), None);
    }

    #[test]
    fn user_input_cannot_inject_fts_syntax() {
        assert_eq!(
            match_query("a\" OR b*").unwrap(),
            "\"a\"* AND \"or\"* AND \"b\"*"
        );
        assert_eq!(match_query("AND").unwrap(), "\"and\"*");
    }
}
