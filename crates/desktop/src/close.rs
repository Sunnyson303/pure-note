//! 关闭前保存：两段网页脚本与关闭结果解析。

use serde_json::Value;

pub const BEGIN_SCRIPT: &str =
    "(typeof window.__pureNoteBeginClose === 'function') ? (window.__pureNoteBeginClose(), true) : false";
pub const RESULT_SCRIPT: &str =
    "window.__pureNoteCloseResult === undefined ? null : window.__pureNoteCloseResult";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CloseState {
    Pending,
    Done,
    Failed(String),
}

pub fn parse_begin(raw: &str) -> bool {
    raw.trim() == "true"
}

pub fn parse_result(raw: &str) -> CloseState {
    let Ok(value) = serde_json::from_str::<Value>(raw) else {
        return CloseState::Failed("无法读取保存结果".to_string());
    };
    match value {
        Value::Null => CloseState::Pending,
        Value::Object(map) => match map.get("ok") {
            Some(Value::Bool(true)) => CloseState::Done,
            Some(Value::Bool(false)) => {
                let message = map
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
                    .unwrap_or("修改没能保存");
                CloseState::Failed(message.chars().take(200).collect())
            }
            _ => CloseState::Failed("无法读取保存结果".to_string()),
        },
        _ => CloseState::Failed("无法读取保存结果".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn null_means_still_saving() {
        assert_eq!(parse_result("null"), CloseState::Pending);
    }

    #[test]
    fn ok_true_is_the_only_success() {
        assert_eq!(parse_result(r#"{"ok":true}"#), CloseState::Done);
        assert!(matches!(
            parse_result(r#"{"ok":"true"}"#),
            CloseState::Failed(_)
        ));
        assert!(matches!(parse_result(r#"{"ok":1}"#), CloseState::Failed(_)));
    }

    #[test]
    fn failures_carry_the_reason_and_cap_its_length() {
        assert_eq!(
            parse_result(r#"{"ok":false,"message":"有 1 个页面的修改没能保存"}"#),
            CloseState::Failed("有 1 个页面的修改没能保存".to_string())
        );
        let long = "字".repeat(300);
        let raw = serde_json::json!({"ok": false, "message": long}).to_string();
        match parse_result(&raw) {
            CloseState::Failed(m) => assert_eq!(m.chars().count(), 200),
            other => panic!("期望 Failed，得到 {other:?}"),
        }
        assert_eq!(
            parse_result(r#"{"ok":false}"#),
            CloseState::Failed("修改没能保存".to_string())
        );
    }

    #[test]
    fn garbage_is_a_failure_never_a_success() {
        for raw in [
            "{}",
            "true",
            "invalid json",
            "undefined",
            "[]",
            r#"{"ok":null}"#,
        ] {
            assert!(matches!(parse_result(raw), CloseState::Failed(_)), "{raw}");
        }
    }

    #[test]
    fn begin_is_true_only_for_literal_true() {
        assert!(parse_begin("true"));
        assert!(parse_begin(" true\n"));
        assert!(!parse_begin("false"));
        assert!(!parse_begin("1"));
        assert!(!parse_begin(""));
    }
}
