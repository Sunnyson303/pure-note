//! 时间线看板相关的纯逻辑：看板判定、prepend 看板，以及条目属性 props。
//!
//! 看板不是页面类型，而是正文里的 `timelineBoard` 块；条目就是页面的直接
//! 子页面。这里不访问数据库，validation 失败统一是 Error::InvalidInput。

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::error::{Error, Result};

pub const BOARD_NODE: &str = "timelineBoard";
pub const STATUS_IDS: [&str; 4] = ["todo", "doing", "done", "cancel"];

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RowProps {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

fn check_status_id(s: &str) -> bool {
    (1..=32).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub fn is_date(s: &str) -> bool {
    let b = s.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return false;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
    {
        return false;
    }
    let num = |range: std::ops::Range<usize>| -> Option<u32> { s.get(range)?.parse().ok() };
    let (Some(y), Some(m), Some(d)) = (num(0..4), num(5..7), num(8..10)) else {
        return false;
    };
    if !(1900..=9999).contains(&y) || !(1..=12).contains(&m) {
        return false;
    }
    let leap = (y % 4 == 0 && y % 100 != 0) || y % 400 == 0;
    let days = match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 => {
            if leap {
                29
            } else {
                28
            }
        }
        _ => return false,
    };
    (1..=days).contains(&d)
}

fn non_empty(v: Option<String>) -> Option<String> {
    v.filter(|s| !s.is_empty())
}

/// 规范化 props：空字符串 → None（清除）；未知字段、类型不对、非法日期都报错。
pub fn normalize_props(raw: &str) -> Result<Option<String>> {
    if raw.is_empty() {
        return Ok(None);
    }
    let value: Value = serde_json::from_str(raw)
        .map_err(|e| Error::InvalidInput(format!("条目属性不是合法的 JSON：{e}")))?;
    if !value.is_object() {
        return Err(Error::InvalidInput("条目属性必须是 JSON 对象".into()));
    }
    let parsed: RowProps = serde_json::from_value(value)
        .map_err(|e| Error::InvalidInput(format!("条目属性不合法：{e}")))?;
    let props = RowProps {
        status: non_empty(parsed.status),
        start: non_empty(parsed.start),
        end: non_empty(parsed.end),
    };
    if let Some(status) = &props.status {
        if !check_status_id(status) {
            return Err(Error::InvalidInput(format!(
                "状态不合法：只能是 1 到 32 个字母、数字、- 或 _，收到 {status:?}"
            )));
        }
    }
    for (name, value) in [("start", &props.start), ("end", &props.end)] {
        if let Some(d) = value {
            if !is_date(d) {
                return Err(Error::InvalidInput(format!(
                    "{name} 不是合法的日期（YYYY-MM-DD）：{d:?}"
                )));
            }
        }
    }
    if let (Some(start), Some(end)) = (&props.start, &props.end) {
        if end < start {
            return Err(Error::InvalidInput("结束日期不能早于开始日期".into()));
        }
    }
    if props.status.is_none() && props.start.is_none() && props.end.is_none() {
        return Ok(None);
    }
    let json = serde_json::to_string(&props)
        .map_err(|e| Error::InvalidInput(format!("条目属性序列化失败：{e}")))?;
    Ok(Some(json))
}

/// 正文里是否含时间线看板块（任意深度）。
pub fn has_board(content: &str) -> bool {
    if !content.contains(BOARD_NODE) {
        return false;
    }
    let Ok(value) = serde_json::from_str::<Value>(content) else {
        return false;
    };
    fn walk(v: &Value) -> bool {
        match v {
            Value::Object(map) => {
                if map.get("type").and_then(Value::as_str) == Some(BOARD_NODE) {
                    return true;
                }
                map.get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|arr| arr.iter().any(walk))
            }
            _ => false,
        }
    }
    walk(&value)
}

/// 在正文最前面插入一个看板块（只用于 V5 迁移）。
pub fn prepend_board(content: &str) -> String {
    let mut value: Value = serde_json::from_str(content).unwrap_or(Value::Null);
    let is_doc = value.get("type").and_then(Value::as_str) == Some("doc");
    if !is_doc {
        value = serde_json::json!({
            "type": "doc",
            "content": [{"type": "paragraph"}]
        });
    }
    let board = serde_json::json!({
        "type": BOARD_NODE,
        "attrs": {"key": "main"}
    });
    let content_arr = value.get_mut("content").and_then(Value::as_array_mut);
    match content_arr {
        Some(arr) => arr.insert(0, board),
        None => {
            value["content"] = serde_json::json!([board, {"type": "paragraph"}]);
        }
    }
    value.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_must_be_real_calendar_days() {
        assert!(is_date("2024-02-29"));
        assert!(!is_date("2023-02-29"));
        assert!(!is_date("2024-13-01"));
        assert!(!is_date("2024-1-01"));
        assert!(!is_date("1899-12-31"));
        assert!(!is_date("abcd-ef-gh"));
    }

    #[test]
    fn props_are_normalized_and_validated() {
        assert_eq!(normalize_props("").unwrap(), None);
        assert_eq!(normalize_props("{}").unwrap(), None);
        assert_eq!(
            normalize_props(r#"{"end":"2026-12-20","status":"doing","start":"2026-12-15"}"#)
                .unwrap()
                .unwrap(),
            r#"{"status":"doing","start":"2026-12-15","end":"2026-12-20"}"#
        );
        assert_eq!(normalize_props(r#"{"status":""}"#).unwrap(), None);
        assert!(normalize_props(r#"{"other":1}"#).is_err());
        assert!(normalize_props(r#"[]"#).is_err());
        assert!(normalize_props(r#"{"status":"bad status"}"#).is_err());
        assert!(normalize_props(r#"{"start":"2026-12-20","end":"2026-12-15"}"#).is_err());
        // 不认识的状态值不拒绝。
        assert!(normalize_props(r#"{"status":"waiting"}"#).is_ok());
    }

    #[test]
    fn board_is_found_at_any_depth() {
        assert!(!has_board("{}"));
        assert!(!has_board(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"timelineBoard"}]}]}"#
        ));
        assert!(has_board(
            r#"{"type":"doc","content":[{"type":"timelineBoard"}]}"#
        ));
        assert!(has_board(
            r#"{"type":"doc","content":[{"type":"blockquote","content":[{"type":"timelineBoard","attrs":{"key":"x"}}]}]}"#
        ));
        assert!(!has_board("not json timelineBoard"));
    }

    #[test]
    fn prepend_board_keeps_existing_content() {
        let out = prepend_board(
            r#"{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"hi"}]}]}"#,
        );
        let v: Value = serde_json::from_str(&out).unwrap();
        let arr = v["content"].as_array().unwrap();
        assert_eq!(arr[0]["type"], "timelineBoard");
        assert_eq!(arr[0]["attrs"]["key"], "main");
        assert_eq!(arr[1]["type"], "paragraph");

        let bad = prepend_board("{}");
        let v: Value = serde_json::from_str(&bad).unwrap();
        assert_eq!(v["content"].as_array().unwrap().len(), 2);

        let empty_doc = prepend_board(r#"{"type":"doc"}"#);
        let v: Value = serde_json::from_str(&empty_doc).unwrap();
        assert_eq!(v["content"].as_array().unwrap().len(), 2);
    }
}
