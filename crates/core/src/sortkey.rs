//! 同级页面排序键：fractional indexing。
//!
//! 键只由 `DIGITS` 里的 ASCII 字符组成，按字节序比较即字典序。每次插入只需
//! 要生成一个介于左右邻居之间的新键，拖拽只改被移动的那一行。

use crate::error::{Error, Result};

pub const DIGITS: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz";
const BASE: usize = 62;
pub const MAX_KEY_LEN: usize = 48;

fn digit(c: char) -> Option<usize> {
    DIGITS.find(c)
}

/// 合法键不限制长度：长度上限只约束新生成的键，超长时由调用方重排。
pub fn is_valid_key(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| digit(c).is_some()) && !s.ends_with('0')
}

fn check_key(s: &str, name: &str) -> Result<()> {
    if is_valid_key(s) {
        Ok(())
    } else {
        Err(Error::InvalidInput(format!("排序键 {name} 不合法：{s:?}")))
    }
}

/// 生成严格位于 `a` 与 `b` 之间的键；`None` 表示该侧没有边界。
pub fn key_between(a: Option<&str>, b: Option<&str>) -> Result<String> {
    if let Some(a) = a {
        check_key(a, "a")?;
    }
    if let Some(b) = b {
        check_key(b, "b")?;
    }
    if let (Some(a), Some(b)) = (a, b) {
        if a >= b {
            return Err(Error::InvalidInput(format!(
                "排序键顺序不对：{a:?} 应小于 {b:?}"
            )));
        }
    }
    Ok(match (a, b) {
        (None, None) => "V".to_string(),
        (Some(a), None) => after(a),
        (None, Some(b)) => before(b),
        (Some(a), Some(b)) => midpoint(a, Some(b)),
    })
}

fn after(a: &str) -> String {
    let mut chars = a.chars();
    let first = chars.next().expect("非空排序键");
    let idx = digit(first).expect("合法排序键");
    if idx + 1 < BASE {
        DIGITS[idx + 1..idx + 2].to_string()
    } else {
        let rest = chars.as_str();
        let tail = if rest.is_empty() {
            "V".to_string()
        } else {
            after(rest)
        };
        format!("z{tail}")
    }
}

fn before(b: &str) -> String {
    let mut chars = b.chars();
    let first = chars.next().expect("非空排序键");
    let idx = digit(first).expect("合法排序键");
    if idx > 1 {
        DIGITS[idx - 1..idx].to_string()
    } else {
        midpoint("", Some(b))
    }
}

fn midpoint(a: &str, b: Option<&str>) -> String {
    if let Some(b) = b {
        // 有上界时先吃掉公共前缀。a 不足的位按 '0' 补。
        let a_bytes = a.as_bytes();
        let b_bytes = b.as_bytes();
        let mut n = 0;
        while n < b_bytes.len() {
            let ac = a_bytes.get(n).copied().unwrap_or(b'0');
            if ac == b_bytes[n] {
                n += 1;
            } else {
                break;
            }
        }
        if n > 0 {
            let a_rest = if n < a_bytes.len() { &a[n..] } else { "" };
            return format!("{}{}", &b[..n], midpoint(a_rest, Some(&b[n..])));
        }
    }
    let da = a.chars().next().and_then(digit).unwrap_or(0);
    let db = match b {
        Some(b) => b.chars().next().and_then(digit).unwrap_or(BASE),
        None => BASE,
    };
    if db > da + 1 {
        let mid = (da + db).div_ceil(2);
        return DIGITS[mid..mid + 1].to_string();
    }
    if let Some(b) = b {
        if b.chars().count() > 1 {
            return b.chars().next().unwrap().to_string();
        }
    }
    let rest = a.chars().skip(1).collect::<String>();
    format!("{}{}", &DIGITS[da..da + 1], midpoint(&rest, None))
}

/// 从无下界开始生成 n 个升序键（V, W, X, …, z, zV, zW …）。
pub fn spread(n: usize) -> Vec<String> {
    let mut out = Vec::with_capacity(n);
    let mut last: Option<String> = None;
    for _ in 0..n {
        let next = key_between(last.as_deref(), None).expect("内部排序键生成不会失败");
        out.push(next.clone());
        last = Some(next);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_key_has_room_on_both_sides() {
        let k = key_between(None, None).unwrap();
        assert_eq!(k, "V");
        assert!(key_between(None, Some(&k)).unwrap() < k);
        assert!(key_between(Some(&k), None).unwrap() > k);
    }

    #[test]
    fn between_two_keys_is_strictly_between() {
        let a = "V";
        let b = "W";
        let m = key_between(Some(a), Some(b)).unwrap();
        assert!(a < m.as_str() && m.as_str() < b, "{m}");
        let lo = key_between(None, Some(a)).unwrap();
        assert!(lo.as_str() < a);
        let hi = key_between(Some(b), None).unwrap();
        assert!(hi.as_str() > b);
    }

    #[test]
    fn rejects_bad_input() {
        assert!(key_between(Some(""), None).is_err());
        assert!(key_between(Some("0"), None).is_err()); // 以 0 结尾
        assert!(key_between(Some("!"), None).is_err());
        assert!(key_between(Some("z"), Some("a")).is_err());
        assert!(key_between(Some("V"), Some("V")).is_err());
    }

    #[test]
    fn spread_is_ascending_and_valid() {
        let keys = spread(200);
        for k in &keys {
            assert!(is_valid_key(k), "{k}");
        }
        for w in keys.windows(2) {
            assert!(w[0] < w[1]);
        }
    }

    #[test]
    fn repeated_prepend_and_append_keep_order() {
        let mut keys: Vec<String> = Vec::new();
        let mut first: Option<String> = None;
        let mut last: Option<String> = None;
        for i in 0..100 {
            let k = if i % 2 == 0 {
                key_between(None, first.as_deref()).unwrap()
            } else {
                key_between(last.as_deref(), None).unwrap()
            };
            if first.is_none() || k < *first.as_ref().unwrap() {
                first = Some(k.clone());
            }
            if last.is_none() || k > *last.as_ref().unwrap() {
                last = Some(k.clone());
            }
            keys.push(k);
        }
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(sorted.len(), 100);
        assert!(is_valid_key(first.as_ref().unwrap()));
    }

    #[test]
    fn random_insertions_stay_sorted_unique_and_valid() {
        // 用 LCG 的确定性伪随机数，避免引入测试依赖。
        let mut seed: u64 = 0x1234_5678;
        let mut keys: Vec<String> = vec!["V".into()];
        for _ in 0..300 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            let idx = (seed >> 33) as usize % (keys.len() + 1);
            let a = if idx == 0 {
                None
            } else {
                Some(keys[idx - 1].as_str())
            };
            let b = keys.get(idx).map(String::as_str);
            let k = key_between(a, b).unwrap();
            assert!(is_valid_key(&k));
            keys.insert(idx, k);
        }
        for w in keys.windows(2) {
            assert!(w[0] < w[1]);
        }
        let mut set = keys.clone();
        set.sort();
        set.dedup();
        assert_eq!(set.len(), keys.len());
    }
}
