//! 导航、外链、下载策略与启动错误文案；以及守护 Tauri 配置一致性的测试。

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nav {
    Internal,
    External,
    Block,
}

fn split_scheme(url: &str) -> Option<(&str, &str)> {
    let idx = url.find("://")?;
    Some((&url[..idx], &url[idx + 3..]))
}

fn authority_and_rest(rest: &str) -> (&str, &str) {
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    (&rest[..end], &rest[end..])
}

fn parse_host_port(authority: &str) -> (String, Option<u16>) {
    if let Some(inner) = authority.strip_prefix('[') {
        if let Some(end) = inner.find(']') {
            let host = inner[..end].to_string();
            let after = &inner[end + 1..];
            let port = after.strip_prefix(':').and_then(|p| p.parse().ok());
            return (format!("[{host}]"), port);
        }
    }
    if let Some(idx) = authority.rfind(':') {
        let tail = &authority[idx + 1..];
        if !tail.is_empty() && tail.bytes().all(|b| b.is_ascii_digit()) {
            return (authority[..idx].to_string(), tail.parse().ok());
        }
    }
    (authority.to_string(), None)
}

/// 窗口只能加载自己的 http://127.0.0.1:<port> 页面；外链交给系统浏览器。
pub fn classify(url: &str, port: u16) -> Nav {
    let trimmed = url.trim();
    if trimmed.to_ascii_lowercase().starts_with("mailto:") {
        return Nav::External;
    }
    let Some((scheme, rest)) = split_scheme(trimmed) else {
        return Nav::Block;
    };
    let scheme = scheme.to_ascii_lowercase();
    if scheme != "http" && scheme != "https" {
        return Nav::Block;
    }
    let (authority, _) = authority_and_rest(rest);
    let (userinfo, hostport) = match authority.rfind('@') {
        Some(i) => (Some(&authority[..i]), &authority[i + 1..]),
        None => (None, authority),
    };
    let (host, explicit_port) = parse_host_port(hostport);
    let effective_port = explicit_port.unwrap_or(if scheme == "https" { 443 } else { 80 });
    if scheme == "http" && host == "127.0.0.1" && effective_port == port {
        if userinfo.is_some() {
            Nav::Block
        } else {
            Nav::Internal
        }
    } else {
        Nav::External
    }
}

pub fn allow_download(url: &str, port: u16) -> bool {
    if classify(url, port) != Nav::Internal {
        return false;
    }
    let Some((_, rest)) = split_scheme(url.trim()) else {
        return false;
    };
    let (_, tail) = authority_and_rest(rest);
    let path = tail.split(['?', '#']).next().unwrap_or(tail);
    if path == "/api/v1/backup" {
        return true;
    }
    if let Some(rest) = path.strip_prefix("/api/v1/pages/") {
        if let Some(id) = rest.strip_suffix("/export") {
            return !id.is_empty() && !id.contains('/');
        }
    }
    false
}

/// 把启动错误改写成给用户看的说明。
pub fn friendly_error(text: &str) -> String {
    if text.contains("已被另一个 pure-note 进程占用") {
        return format!(
            "{text}\n\n同一份数据同一时间只能被一个 pure-note 使用；先退出另一个（桌面应用或 pure-note-server）再打开"
        );
    }
    if text.contains("设置文件有误") {
        return format!("{text}\n\n按提示修正该文件，或删除它后重新打开（会恢复默认设置）");
    }
    if text.contains("not a database") || text.contains("malformed") || text.contains("corrupt") {
        return "数据库文件无法读取，可能已损坏。建议先备份数据目录，再从备份恢复。".to_string();
    }
    if text.contains("高于当前程序支持的版本") {
        return "这份数据是更新版本创建的，请先升级程序".to_string();
    }
    if text.contains("Permission denied") || text.contains("权限") {
        return "没有权限访问数据目录；检查权限或用 PURE_NOTE_DATA 指定其他目录".to_string();
    }
    format!("启动时出错：{text}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    const PORT: u16 = 43210;

    #[test]
    fn internal_is_only_the_loopback_ipv4_window_origin() {
        assert_eq!(
            classify(&format!("http://127.0.0.1:{PORT}/p/x"), PORT),
            Nav::Internal
        );
        assert_eq!(
            classify(&format!("http://127.0.0.1:{PORT}"), PORT),
            Nav::Internal
        );
        assert_eq!(
            classify(&format!("http://127.0.0.1:{PORT}/"), PORT),
            Nav::Internal
        );
    }

    #[test]
    fn localhost_and_other_ports_are_external() {
        assert_eq!(
            classify(&format!("http://localhost:{PORT}/"), PORT),
            Nav::External
        );
        assert_eq!(
            classify(&format!("http://[::1]:{PORT}/"), PORT),
            Nav::External
        );
        assert_eq!(classify("http://127.0.0.1:1/", PORT), Nav::External);
        assert_eq!(
            classify(&format!("https://127.0.0.1:{PORT}/"), PORT),
            Nav::External
        );
        assert_eq!(classify("https://example.com/", PORT), Nav::External);
        assert_eq!(classify("mailto:a@b.c", PORT), Nav::External);
    }

    #[test]
    fn userinfo_is_blocked_or_external() {
        assert_eq!(
            classify(&format!("http://user:pw@127.0.0.1:{PORT}/"), PORT),
            Nav::Block
        );
        assert_eq!(
            classify(&format!("http://127.0.0.1:{PORT}@evil.example/"), PORT),
            Nav::External
        );
    }

    #[test]
    fn other_protocols_are_blocked() {
        for url in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "data:text/html,hi",
            "blob:http://127.0.0.1/x",
            "ftp://example.com/x",
            "tauri://localhost",
            "about:blank",
            "chrome://version",
        ] {
            assert_eq!(classify(url, PORT), Nav::Block, "{url}");
        }
    }

    #[test]
    fn downloads_only_allow_backup_and_page_export() {
        assert!(allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/backup"),
            PORT
        ));
        assert!(allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/pages/abc/export"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/backup/"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/backup/restore"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/pages//export"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/pages/a/export/x"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://127.0.0.1:{PORT}/api/v1/attachments/abc"),
            PORT
        ));
        assert!(!allow_download(
            &format!("http://localhost:{PORT}/api/v1/backup"),
            PORT
        ));
    }

    #[test]
    fn friendly_errors_explain_known_problems() {
        assert!(
            friendly_error("数据目录已被另一个 pure-note 进程占用: /x").contains("先退出另一个")
        );
        assert!(friendly_error("设置文件有误: /x").contains("按提示修正"));
        assert!(friendly_error("数据库错误: file is not a database").contains("数据库文件无法读取"));
        assert!(friendly_error("数据库版本 9 高于当前程序支持的版本 5").contains("请先升级程序"));
        assert!(friendly_error("Permission denied").contains("没有权限访问数据目录"));
        assert!(friendly_error("奇怪错误").starts_with("启动时出错："));
    }

    fn manifest_dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
    }

    fn json(path: &str) -> serde_json::Value {
        let text = std::fs::read_to_string(manifest_dir().join(path)).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn normalized(s: &str) -> String {
        s.split_whitespace().collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn capabilities_grant_only_core_default() {
        let cap = json("capabilities/default.json");
        assert_eq!(cap["permissions"], serde_json::json!(["core:default"]));
        assert_eq!(cap["windows"], serde_json::json!(["main"]));
        assert!(cap.get("remote").is_none());
    }

    #[test]
    fn config_has_strict_csp_and_no_default_window() {
        let conf = json("tauri.conf.json");
        let csp = conf["app"]["security"]["csp"].as_str().unwrap();
        assert!(csp.contains("default-src 'self'"));
        assert!(csp.contains("connect-src 'self'"));
        assert!(!csp.contains("unsafe-eval"));
        assert!(!csp.contains("http:"));
        assert!(!csp.contains("https:"));
        assert_eq!(
            normalized(csp),
            normalized(pure_note_server::guard::PAGE_CSP)
        );
        assert_eq!(conf["app"]["windows"], serde_json::json!([]));
    }

    #[test]
    fn bundle_config_matches_release_requirements() {
        let conf = json("tauri.conf.json");
        assert!(conf.get("version").is_none());
        assert_eq!(conf["bundle"]["targets"], serde_json::json!(["app", "dmg"]));
        assert!(conf["bundle"].get("windows").is_none());
        assert_eq!(conf["bundle"]["macOS"]["minimumSystemVersion"], "12.0");
        assert_eq!(conf["bundle"]["macOS"]["signingIdentity"], "-");
        let icons = conf["bundle"]["icon"].as_array().unwrap();
        assert!(icons.iter().any(|i| i.as_str().unwrap().ends_with(".icns")));
        for icon in icons {
            assert!(
                manifest_dir().join(icon.as_str().unwrap()).exists(),
                "缺少图标 {icon}"
            );
        }
    }

    #[test]
    fn release_profile_keeps_installer_small_and_unwinds() {
        let text = std::fs::read_to_string(manifest_dir().join("../../Cargo.toml")).unwrap();
        let release = text
            .split("[profile.release]")
            .nth(1)
            .expect("缺少 [profile.release]");
        assert!(release.contains("strip = true"));
        assert!(release.contains("lto = true"));
        assert!(release.contains("codegen-units = 1"));
        assert!(!release.contains("panic = \"abort\""));
        assert!(!release.contains("panic=\"abort\""));
    }
}
