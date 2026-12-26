//! 数据目录下的本机设置 settings.json（与库里 setting 表是两回事）。
//!
//! load 时严格校验：文件损坏、host 非回环、端口/取值范围不合法都返回
//! Error::Config 并拒绝启动，不回退默认值——否则一份坏文件就能绕过校验。

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

pub const DEFAULT_BROWSER_PORT: u16 = 3210;
pub const MIN_BACKUP_INTERVAL_HOURS: u32 = 1;
pub const MAX_BACKUP_INTERVAL_HOURS: u32 = 720;
pub const MIN_BACKUP_KEEP: u32 = 1;
pub const MAX_BACKUP_KEEP: u32 = 100;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AutoBackup {
    pub enabled: bool,
    pub interval_hours: u32,
    pub keep: u32,
}

impl Default for AutoBackup {
    fn default() -> Self {
        AutoBackup {
            enabled: true,
            interval_hours: 24,
            keep: 7,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub browser_access: bool,
    pub browser_port: u16,
    pub auto_backup: AutoBackup,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<String>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            browser_access: false,
            browser_port: DEFAULT_BROWSER_PORT,
            auto_backup: AutoBackup::default(),
            host: None,
        }
    }
}

pub fn settings_path(dir: &Path) -> PathBuf {
    dir.join("settings.json")
}

/// 首版只接受回环写法，为以后的局域网访问预留 host 字段。
pub fn is_loopback_host(host: &str) -> bool {
    matches!(host, "127.0.0.1" | "localhost" | "::1" | "[::1]")
}

fn validate_auto_backup(a: &AutoBackup) -> std::result::Result<(), String> {
    if !(MIN_BACKUP_INTERVAL_HOURS..=MAX_BACKUP_INTERVAL_HOURS).contains(&a.interval_hours) {
        return Err(format!(
            "自动备份间隔需要在 {MIN_BACKUP_INTERVAL_HOURS} 到 {MAX_BACKUP_INTERVAL_HOURS} 小时之间，当前为 {}",
            a.interval_hours
        ));
    }
    if !(MIN_BACKUP_KEEP..=MAX_BACKUP_KEEP).contains(&a.keep) {
        return Err(format!(
            "自动备份保留份数需要在 {MIN_BACKUP_KEEP} 到 {MAX_BACKUP_KEEP} 之间，当前为 {}",
            a.keep
        ));
    }
    Ok(())
}

impl Settings {
    pub fn validate(&self) -> std::result::Result<(), String> {
        if self.browser_port < 1024 {
            return Err(format!(
                "浏览器访问端口需要在 1024 到 65535 之间，当前为 {}",
                self.browser_port
            ));
        }
        validate_auto_backup(&self.auto_backup)?;
        if let Some(host) = &self.host {
            if !is_loopback_host(host) {
                return Err(format!(
                    "首版不支持非本机访问，host 只能是 127.0.0.1、localhost、::1 或 [::1]，收到 {host:?}"
                ));
            }
        }
        Ok(())
    }

    pub fn load(dir: &Path) -> Result<Settings> {
        let path = settings_path(dir);
        let text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Settings::default()),
            Err(e) => return Err(Error::Config(format!("{}：{e}", path.display()))),
        };
        let settings: Settings = serde_json::from_str(&text)
            .map_err(|e| Error::Config(format!("{}：{e}", path.display())))?;
        settings
            .validate()
            .map_err(|e| Error::Config(format!("{}：{e}", path.display())))?;
        Ok(settings)
    }

    pub fn save(&self, dir: &Path) -> Result<()> {
        self.validate().map_err(Error::InvalidInput)?;
        std::fs::create_dir_all(dir)?;
        let path = settings_path(dir);
        let tmp = dir.join("settings.json.tmp");
        let text = serde_json::to_string_pretty(self)
            .map_err(|e| Error::InvalidInput(format!("设置无法序列化：{e}")))?;
        std::fs::write(&tmp, text)?;
        std::fs::rename(&tmp, &path)?;
        Ok(())
    }

    /// 持进程内写锁，读 → 修改 → 校验 → 写。
    pub fn update<F>(dir: &Path, f: F) -> Result<Settings>
    where
        F: FnOnce(&mut Settings),
    {
        static WRITE_LOCK: Mutex<()> = Mutex::new(());
        let _guard = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut settings = Settings::load(dir)?;
        f(&mut settings);
        settings.save(dir)?;
        Ok(settings)
    }
}

pub fn validate_auto_backup_values(
    enabled: bool,
    interval_hours: u32,
    keep: u32,
) -> std::result::Result<AutoBackup, String> {
    let _ = enabled;
    let a = AutoBackup {
        enabled,
        interval_hours,
        keep,
    };
    validate_auto_backup(&a)?;
    Ok(a)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_file_gives_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s, Settings::default());
        assert!(!s.browser_access);
        assert_eq!(s.browser_port, 3210);
        assert!(s.auto_backup.enabled);
    }

    #[test]
    fn save_then_load_round_trips() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Settings {
            browser_access: true,
            browser_port: 4000,
            auto_backup: AutoBackup {
                enabled: false,
                interval_hours: 3,
                keep: 2,
            },
            host: Some("localhost".into()),
        };
        s.save(tmp.path()).unwrap();
        assert_eq!(Settings::load(tmp.path()).unwrap(), s);
    }

    #[test]
    fn save_leaves_no_temp_file_and_replaces_old_content() {
        let tmp = tempfile::tempdir().unwrap();
        Settings::default().save(tmp.path()).unwrap();
        assert!(!tmp.path().join("settings.json.tmp").exists());
        let s = Settings {
            browser_port: 4000,
            ..Settings::default()
        };
        s.save(tmp.path()).unwrap();
        assert_eq!(Settings::load(tmp.path()).unwrap().browser_port, 4000);
    }

    #[test]
    fn partial_file_fills_in_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("settings.json"),
            r#"{"browser_port": 4000}"#,
        )
        .unwrap();
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s.browser_port, 4000);
        assert!(s.auto_backup.enabled);
    }

    #[test]
    fn unknown_fields_are_ignored() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(
            tmp.path().join("settings.json"),
            r#"{"browser_port": 4000, "new_field": 1, "auto_backup": {"keep": 3, "future": true}}"#,
        )
        .unwrap();
        let s = Settings::load(tmp.path()).unwrap();
        assert_eq!(s.browser_port, 4000);
        assert_eq!(s.auto_backup.keep, 3);
    }

    #[test]
    fn non_loopback_host_refuses_to_start() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("settings.json"), r#"{"host":"0.0.0.0"}"#).unwrap();
        assert!(matches!(Settings::load(tmp.path()), Err(Error::Config(_))));
    }

    #[test]
    fn loopback_host_is_accepted() {
        for host in ["127.0.0.1", "localhost", "::1", "[::1]"] {
            let tmp = tempfile::tempdir().unwrap();
            std::fs::write(
                tmp.path().join("settings.json"),
                format!(r#"{{"host":"{host}"}}"#),
            )
            .unwrap();
            assert!(Settings::load(tmp.path()).is_ok());
        }
    }

    #[test]
    fn unreadable_file_is_an_error_not_silent_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::create_dir(tmp.path().join("settings.json")).unwrap();
        assert!(matches!(Settings::load(tmp.path()), Err(Error::Config(_))));
    }

    #[test]
    fn corrupt_file_is_an_error_not_silent_defaults() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join("settings.json"), "{ not json").unwrap();
        assert!(matches!(Settings::load(tmp.path()), Err(Error::Config(_))));
    }

    #[test]
    fn privileged_or_zero_port_is_rejected() {
        for port in [0u16, 1023] {
            let tmp = tempfile::tempdir().unwrap();
            std::fs::write(
                tmp.path().join("settings.json"),
                format!(r#"{{"browser_port":{port}}}"#),
            )
            .unwrap();
            assert!(matches!(Settings::load(tmp.path()), Err(Error::Config(_))));
        }
    }

    #[test]
    fn auto_backup_defaults_to_daily_keeping_seven() {
        let a = AutoBackup::default();
        assert_eq!(a.interval_hours, 24);
        assert_eq!(a.keep, 7);
    }

    #[test]
    fn auto_backup_values_are_range_checked_on_load_and_save() {
        let tmp = tempfile::tempdir().unwrap();
        for raw in [
            r#"{"auto_backup":{"enabled":true,"interval_hours":0,"keep":7}}"#,
            r#"{"auto_backup":{"enabled":true,"interval_hours":721,"keep":7}}"#,
            r#"{"auto_backup":{"enabled":true,"interval_hours":24,"keep":0}}"#,
            r#"{"auto_backup":{"enabled":true,"interval_hours":24,"keep":101}}"#,
        ] {
            std::fs::write(tmp.path().join("settings.json"), raw).unwrap();
            assert!(Settings::load(tmp.path()).is_err(), "{raw}");
        }
        let s = Settings {
            auto_backup: AutoBackup {
                enabled: false,
                interval_hours: 0,
                keep: 7,
            },
            ..Settings::default()
        };
        assert!(matches!(s.save(tmp.path()), Err(Error::InvalidInput(_))));
    }

    #[test]
    fn update_changes_one_field_and_keeps_the_others() {
        let tmp = tempfile::tempdir().unwrap();
        let base = Settings {
            browser_port: 4000,
            ..Settings::default()
        };
        base.save(tmp.path()).unwrap();
        Settings::update(tmp.path(), |s| s.browser_access = true).unwrap();
        let s = Settings::load(tmp.path()).unwrap();
        assert!(s.browser_access);
        assert_eq!(s.browser_port, 4000);
    }

    #[test]
    fn update_with_invalid_values_leaves_the_file_unchanged() {
        let tmp = tempfile::tempdir().unwrap();
        Settings::default().save(tmp.path()).unwrap();
        let before = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
        let r = Settings::update(tmp.path(), |s| s.browser_port = 80);
        assert!(r.is_err());
        let after = std::fs::read_to_string(tmp.path().join("settings.json")).unwrap();
        assert_eq!(before, after);
    }

    #[test]
    fn concurrent_updates_of_different_fields_do_not_lose_each_other() {
        let tmp = tempfile::tempdir().unwrap();
        Settings::default().save(tmp.path()).unwrap();
        let dir = tmp.path().to_path_buf();
        let a = std::thread::spawn({
            let dir = dir.clone();
            move || Settings::update(&dir, |s| s.browser_access = true).unwrap()
        });
        let b = std::thread::spawn({
            let dir = dir.clone();
            move || Settings::update(&dir, |s| s.browser_port = 4000).unwrap()
        });
        a.join().unwrap();
        b.join().unwrap();
        let s = Settings::load(&dir).unwrap();
        assert!(s.browser_access);
        assert_eq!(s.browser_port, 4000);
    }

    #[test]
    fn save_refuses_invalid_settings() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Settings {
            browser_port: 0,
            ..Settings::default()
        };
        assert!(s.save(tmp.path()).is_err());
        assert!(!tmp.path().join("settings.json").exists());
    }
}
