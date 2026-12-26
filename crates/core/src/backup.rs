//! 整库备份 zip、恢复、迁移前备份与自动备份调度用的纯逻辑。
//!
//! 备份包布局：manifest.json（Deflated）、pure-note.db（Deflated，large_file）、
//! attachments/<前两位>/<哈希>（Stored，large_file）。恢复时所有内容先解到
//! 临时目录并校验，全部通过才替换现有数据。

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use rusqlite::backup::Backup;
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

use crate::attachment;
use crate::error::{Error, Result};
use crate::schema;
use crate::store::{now_ms, Store};

pub const FORMAT: &str = "pure-note-backup";
pub const FORMAT_VERSION: i64 = 1;
pub const MAX_MANIFEST_BYTES: u64 = 64 * 1024 * 1024;
pub const MAX_DB_BYTES: u64 = 16 * 1024 * 1024 * 1024;
pub const MAX_ATTACHMENT_BYTES: u64 = 2 * 1024 * 1024 * 1024;
pub const MAX_RESTORE_BYTES: u64 = 64 * 1024 * 1024 * 1024;
pub const MAX_ENTRIES: usize = 2_000_000;

#[derive(Debug, Clone, Default, Serialize)]
pub struct AutoBackupStatus {
    pub last_ok_ms: Option<i64>,
    pub last_file: Option<String>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct AutoBackupInfo {
    pub filename: String,
    pub pages: i64,
    pub attachments: usize,
    pub removed: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct BackupInfo {
    pub pages: i64,
    pub attachments: usize,
    pub missing: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct RestoreReport {
    pub pages: i64,
    pub attachments: usize,
    pub previous_backup: String,
}

pub struct Download {
    pub file: File,
    pub len: u64,
    pub filename: String,
    pub info: BackupInfo,
}

pub type Scratch = tempfile::NamedTempFile;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestAttachment {
    pub hash: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub format: String,
    pub version: i64,
    pub created_at: i64,
    pub schema_version: i64,
    pub pages: i64,
    pub attachments: Vec<ManifestAttachment>,
}

// ---------- 时间与文件名 ----------

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let y = y + if m <= 2 { 1 } else { 0 };
    (y, m as u32, d as u32)
}

fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
    let y = y - if m <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = m as i64 + if m > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + d as i64 - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// UTC 时间戳：`YYYYMMDDTHHMMSSZ`。
pub fn timestamp(ms: i64) -> String {
    let secs = ms.div_euclid(1000);
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!(
        "{:04}{:02}{:02}T{:02}{:02}{:02}Z",
        y,
        m,
        d,
        rem / 3600,
        (rem % 3600) / 60,
        rem % 60
    )
}

pub fn parse_stamp(s: &str) -> Option<i64> {
    let b = s.as_bytes();
    if b.len() != 16 || b[8] != b'T' || b[15] != b'Z' {
        return None;
    }
    if !b
        .iter()
        .enumerate()
        .all(|(i, c)| i == 8 || i == 15 || c.is_ascii_digit())
    {
        return None;
    }
    let num = |r: std::ops::Range<usize>| s[r].parse::<i64>().ok();
    let y = num(0..4)?;
    let m = num(4..6)?;
    let d = num(6..8)?;
    let h = num(9..11)?;
    let mi = num(11..13)?;
    let se = num(13..15)?;
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) || h > 23 || mi > 59 || se > 59 {
        return None;
    }
    Some(
        days_from_civil(y, m as u32, d as u32) * 86_400_000
            + h * 3_600_000
            + mi * 60_000
            + se * 1000,
    )
}

/// `auto-<YYYYMMDDTHHMMSSZ>.zip` 的文件名转成毫秒时间戳。
pub fn auto_stamp(name: &str) -> Option<i64> {
    let mid = name.strip_prefix("auto-")?.strip_suffix(".zip")?;
    if mid.len() != 16 {
        return None;
    }
    parse_stamp(mid)
}

// ---------- 打开时的清理与迁移前备份 ----------

/// 删除数据目录下以 .backup- / .restore- / .upload- 开头的残留。
pub fn remove_stale_temp(data_dir: &Path) -> Result<()> {
    let Ok(entries) = std::fs::read_dir(data_dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with(".backup-")
            || name.starts_with(".restore-")
            || name.starts_with(".upload-"))
        {
            continue;
        }
        let path = entry.path();
        let is_dir = std::fs::symlink_metadata(&path)
            .map(|m| m.is_dir())
            .unwrap_or(false);
        if is_dir {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
    Ok(())
}

fn take_snapshot(conn: &Connection, stage: &Path) -> Result<PathBuf> {
    let dst_path = stage.join("pure-note.db");
    let mut dst = Connection::open(&dst_path)?;
    {
        let bk = Backup::new(conn, &mut dst)?;
        bk.run_to_completion(256, Duration::ZERO, None)?;
    }
    let _ = dst.close();
    Ok(dst_path)
}

/// 需要升级旧库时，先用 SQLite 在线备份把旧库写到 backups/ 下。
pub fn backup_before_migration(conn: &Connection, data_dir: &Path) -> Result<()> {
    let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if !(1..schema::SCHEMA_VERSION).contains(&found) {
        return Ok(());
    }
    let backups = data_dir.join("backups");
    let name = format!("before-migrate-v{found}-{}.db", timestamp(now_ms()));
    let result = (|| -> Result<()> {
        std::fs::create_dir_all(&backups)?;
        let part = backups.join(format!("{name}.part"));
        let mut dst = Connection::open(&part)?;
        {
            let bk = Backup::new(conn, &mut dst)?;
            bk.run_to_completion(256, Duration::ZERO, None)?;
        }
        let _ = dst.close();
        std::fs::rename(&part, backups.join(&name))?;
        Ok(())
    })();
    match result {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = std::fs::remove_file(backups.join(format!("{name}.part")));
            Err(Error::Archive(format!(
                "数据库需要从第 {found} 版升级到第 {} 版，但升级前的备份失败了（{e}），为保护数据没有继续。请检查 {} 的写入权限和磁盘空间",
                schema::SCHEMA_VERSION,
                data_dir.display()
            )))
        }
    }
}

// ---------- 打包 ----------

fn copy_reader_to_zip<R: Read, W: Write>(reader: &mut R, writer: &mut W) -> std::io::Result<u64> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut total = 0u64;
    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        total += n as u64;
    }
    Ok(total)
}

fn pack_backup(snapshot: &Path, attachments_dir: Option<&Path>, dest: &Path) -> Result<BackupInfo> {
    let part = PathBuf::from(format!("{}.part", dest.display()));
    let result = (|| -> Result<BackupInfo> {
        let conn = Connection::open(snapshot)?;
        let schema_version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        let pages: i64 = conn.query_row("SELECT COUNT(*) FROM page", [], |r| r.get(0))?;
        let hashes: Vec<String> = {
            let mut stmt = conn.prepare("SELECT hash FROM attachment ORDER BY hash")?;
            let rows = stmt.query_map([], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<String>>>()?
        };
        let mut listed: Vec<ManifestAttachment> = Vec::new();
        let mut missing = 0usize;
        for hash in hashes {
            if !attachment::is_valid_hash(&hash) {
                continue;
            }
            let Some(root) = attachments_dir else {
                missing += 1;
                continue;
            };
            let path = attachment::blob_path(root, &hash);
            match std::fs::symlink_metadata(&path) {
                Ok(m) if m.is_file() => listed.push(ManifestAttachment {
                    hash,
                    size: m.len(),
                }),
                _ => missing += 1,
            }
        }
        let manifest = Manifest {
            format: FORMAT.to_string(),
            version: FORMAT_VERSION,
            created_at: now_ms(),
            schema_version,
            pages,
            attachments: listed.clone(),
        };
        let file = File::create(&part)?;
        let mut zip = ZipWriter::new(file);
        let deflated = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644);
        zip.start_file("manifest.json", deflated)?;
        zip.write_all(
            &serde_json::to_vec_pretty(&manifest)
                .map_err(|e| Error::Archive(format!("manifest.json 序列化失败：{e}")))?,
        )?;

        let large_deflated = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Deflated)
            .unix_permissions(0o644)
            .large_file(true);
        zip.start_file("pure-note.db", large_deflated)?;
        {
            let mut f = File::open(snapshot)?;
            copy_reader_to_zip(&mut f, &mut zip)?;
        }
        let stored = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .unix_permissions(0o644)
            .large_file(true);
        for att in &listed {
            let Some(root) = attachments_dir else {
                continue;
            };
            let path = attachment::blob_path(root, &att.hash);
            zip.start_file(
                format!("attachments/{}/{}", &att.hash[..2], att.hash),
                stored,
            )?;
            let mut f = File::open(&path)?;
            copy_reader_to_zip(&mut f, &mut zip)?;
        }
        let file = zip.finish()?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&part, dest)?;
        Ok(BackupInfo {
            pages,
            attachments: listed.len(),
            missing,
        })
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

// ---------- 恢复 ----------

struct Staged {
    db_path: PathBuf,
    attachments: Vec<String>,
    pages: i64,
}

fn archive_err<E: std::fmt::Display>(e: E) -> Error {
    Error::Archive(e.to_string())
}

fn check_integrity(conn: &Connection) -> Result<()> {
    let mut stmt = conn
        .prepare("PRAGMA integrity_check")
        .map_err(archive_err)?;
    let rows = stmt
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(archive_err)?;
    let values: Vec<String> = rows.filter_map(|r| r.ok()).collect();
    if values.len() != 1 || values[0] != "ok" {
        return Err(Error::Archive("备份里的数据库完整性检查没有通过".into()));
    }
    Ok(())
}

fn table_exists(conn: &Connection, name: &str) -> bool {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type IN ('table','view') AND name = ?1)",
        [name],
        |r| r.get::<_, bool>(0),
    )
    .unwrap_or(false)
}

fn validate_snapshot(path: &Path) -> Result<(i64, i64)> {
    let conn = Connection::open(path)
        .map_err(|e| Error::Archive(format!("备份里的数据库无法打开：{e}")))?;
    check_integrity(&conn)?;
    let version: i64 = conn
        .pragma_query_value(None, "user_version", |r| r.get(0))
        .map_err(archive_err)?;
    if version == 0 {
        return Err(Error::Archive("备份里的数据库缺少版本号".into()));
    }
    if version > schema::SCHEMA_VERSION {
        return Err(Error::SchemaTooNew {
            found: version,
            supported: schema::SCHEMA_VERSION,
        });
    }
    for table in ["page", "setting", "fts_page"] {
        if !table_exists(&conn, table) {
            return Err(Error::Archive(format!(
                "备份里的数据库缺少必需的 table：{table}"
            )));
        }
    }
    if version >= 3 && !table_exists(&conn, "attachment") {
        return Err(Error::Archive(
            "备份里的数据库缺少必需的 table：attachment".into(),
        ));
    }
    let pages: i64 = conn
        .query_row("SELECT COUNT(*) FROM page", [], |r| r.get(0))
        .map_err(archive_err)?;
    Ok((version, pages))
}

fn upgrade_snapshot(path: &Path) -> Result<()> {
    let conn = Connection::open(path)
        .map_err(|e| Error::Archive(format!("备份里的数据库无法打开：{e}")))?;
    conn.execute_batch("PRAGMA journal_mode = DELETE;")
        .map_err(archive_err)?;
    if let Err(e) = schema::migrate(&conn) {
        return match e {
            Error::SchemaTooNew { .. } => Err(e),
            other => Err(Error::Archive(format!(
                "备份里的数据库无法升级到当前版本：{other}"
            ))),
        };
    }
    check_integrity(&conn)?;
    Ok(())
}

fn read_manifest(archive: &mut ZipArchive<File>) -> Result<Manifest> {
    let mut file = match archive.by_name("manifest.json") {
        Ok(f) => f,
        Err(zip::result::ZipError::FileNotFound) => {
            return Err(Error::Archive(
                "不是 pure-note 的备份文件（缺少 manifest.json）".into(),
            ))
        }
        Err(e) => return Err(Error::from(e)),
    };
    let mut buf = Vec::new();
    file.by_ref()
        .take(MAX_MANIFEST_BYTES + 1)
        .read_to_end(&mut buf)?;
    if buf.len() as u64 > MAX_MANIFEST_BYTES {
        return Err(Error::Archive("manifest.json 超过 64 MB".into()));
    }
    let manifest: Manifest = serde_json::from_slice(&buf)
        .map_err(|e| Error::Archive(format!("manifest.json 无法解析：{e}")))?;
    if manifest.format != FORMAT {
        return Err(Error::Archive("不是 pure-note 的备份文件".into()));
    }
    if manifest.version > FORMAT_VERSION {
        return Err(Error::Archive(format!(
            "备份包格式版本 {} 高于当前程序支持的版本 {FORMAT_VERSION}",
            manifest.version
        )));
    }
    if manifest.schema_version > schema::SCHEMA_VERSION {
        return Err(Error::SchemaTooNew {
            found: manifest.schema_version,
            supported: schema::SCHEMA_VERSION,
        });
    }
    let mut seen = HashSet::new();
    for a in &manifest.attachments {
        if !attachment::is_valid_hash(&a.hash) || !seen.insert(a.hash.clone()) {
            return Err(Error::Archive("manifest.json 里的附件清单不合法".into()));
        }
    }
    Ok(manifest)
}

struct CopyBudget {
    total: u64,
}

fn copy_limited<R: Read>(
    reader: &mut R,
    out: &mut dyn Write,
    limit: u64,
    budget: &mut CopyBudget,
) -> std::result::Result<u64, CopyError> {
    let mut buf = vec![0u8; 64 * 1024];
    let mut copied = 0u64;
    loop {
        let n = reader.read(&mut buf).map_err(CopyError::Io)?;
        if n == 0 {
            break;
        }
        copied += n as u64;
        budget.total += n as u64;
        if budget.total > MAX_RESTORE_BYTES {
            return Err(CopyError::Archive("备份解压后超过 64 GB，已停止".into()));
        }
        if copied > limit {
            return Err(CopyError::TooLarge);
        }
        out.write_all(&buf[..n]).map_err(CopyError::Io)?;
    }
    Ok(copied)
}

enum CopyError {
    Io(std::io::Error),
    Archive(String),
    TooLarge,
}

impl From<CopyError> for Error {
    fn from(e: CopyError) -> Self {
        match e {
            CopyError::Io(e) => Error::Io(e),
            CopyError::Archive(m) => Error::Archive(m),
            CopyError::TooLarge => Error::Archive("备份内容超过允许的大小".into()),
        }
    }
}

fn stage_backup(file: &Path, stage: &Path) -> Result<Staged> {
    let f = File::open(file)?;
    let mut archive = match ZipArchive::new(f) {
        Ok(a) => a,
        Err(_) => {
            return Err(Error::Archive(
                "不是有效的备份文件（无法按压缩包打开）".into(),
            ))
        }
    };
    if archive.len() > MAX_ENTRIES {
        return Err(Error::Archive("备份里的条目太多".into()));
    }
    let manifest = read_manifest(&mut archive)?;
    let manifest_map: HashMap<String, u64> = manifest
        .attachments
        .iter()
        .map(|a| (a.hash.clone(), a.size))
        .collect();
    let db_path = stage.join("pure-note.db");
    let att_dir = stage.join("att");
    std::fs::create_dir_all(&att_dir)?;
    let mut seen: HashSet<String> = HashSet::new();
    let mut extracted: HashSet<String> = HashSet::new();
    let mut budget = CopyBudget { total: 0 };
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        if entry.is_dir() {
            continue;
        }
        let name = entry.name()?.to_string();
        if !seen.insert(name.clone()) {
            return Err(Error::Archive(format!("备份里的条目名重复：{name}")));
        }
        if name == "pure-note.db" {
            let mut out = File::create(&db_path)?;
            match copy_limited(&mut entry, &mut out, MAX_DB_BYTES, &mut budget) {
                Ok(_) => {}
                Err(CopyError::TooLarge) => {
                    return Err(Error::Archive("备份里的数据库超过 16 GB".into()))
                }
                Err(e) => return Err(e.into()),
            }
            out.sync_all()?;
            continue;
        }
        let mut parts = name.split('/');
        let (Some("attachments"), Some(shard), Some(hash), None) =
            (parts.next(), parts.next(), parts.next(), parts.next())
        else {
            continue;
        };
        if !attachment::is_valid_hash(hash) || shard != &hash[..2] {
            continue;
        }
        let Some(declared) = manifest_map.get(hash) else {
            continue;
        };
        let limit = MAX_ATTACHMENT_BYTES.min((*declared).max(1));
        let dest = att_dir.join(hash);
        let mut out = File::create(&dest)?;
        match copy_limited(&mut entry, &mut out, limit, &mut budget) {
            Ok(copied) => {
                if copied != *declared {
                    return Err(Error::Archive(format!(
                        "附件 {hash} 的内容与它的哈希不符，备份可能已损坏"
                    )));
                }
            }
            Err(CopyError::TooLarge) => {
                return Err(Error::Archive(format!(
                    "附件 {hash} 的内容与它的哈希不符，备份可能已损坏"
                )))
            }
            Err(e) => return Err(e.into()),
        }
        out.sync_all()?;
        drop(out);
        let actual_hash = attachment::hash_file(&dest)?;
        if actual_hash != *hash {
            return Err(Error::Archive(format!(
                "附件 {hash} 的内容与它的哈希不符，备份可能已损坏"
            )));
        }
        extracted.insert(hash.to_string());
    }
    if !db_path.exists() {
        return Err(Error::Archive("备份里缺少 pure-note.db".into()));
    }
    if extracted.len() != manifest.attachments.len() {
        return Err(Error::Archive(format!(
            "备份不完整：清单里有 {} 个附件，只找到 {} 个",
            manifest.attachments.len(),
            extracted.len()
        )));
    }
    let (_, pages) = validate_snapshot(&db_path)?;
    upgrade_snapshot(&db_path)?;
    Ok(Staged {
        db_path,
        attachments: extracted.into_iter().collect(),
        pages,
    })
}

// ---------- Store 上的备份/恢复/自动备份方法 ----------

fn backups_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("backups")
}

fn list_auto(backups: &Path) -> Vec<(i64, String)> {
    let Ok(entries) = std::fs::read_dir(backups) else {
        return Vec::new();
    };
    let mut out: Vec<(i64, String)> = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let Some(stamp) = auto_stamp(&name) else {
            continue;
        };
        let Ok(meta) = std::fs::symlink_metadata(entry.path()) else {
            continue;
        };
        if meta.is_file() {
            out.push((stamp, name));
        }
    }
    out.sort();
    out
}

impl Store {
    pub fn backup_filename(&self) -> String {
        format!("pure-note-backup-{}.zip", timestamp(now_ms()))
    }

    pub fn backup_to(&self, dest: &Path) -> Result<BackupInfo> {
        let _maint = self.lock_maintenance()?;
        let data_dir = self.data_dir()?.to_path_buf();
        let stage = tempfile::Builder::new()
            .prefix(".backup-")
            .tempdir_in(&data_dir)?;
        let snapshot = {
            let conn = self.db();
            take_snapshot(&conn, stage.path())?
        };
        pack_backup(&snapshot, self.attachments.as_deref(), dest)
    }

    pub fn backup_for_download(&self) -> Result<Download> {
        let data_dir = self.data_dir()?.to_path_buf();
        let filename = self.backup_filename();
        let path = data_dir.join(format!(".backup-dl-{}.zip", uuid::Uuid::new_v4().simple()));
        let info = self.backup_to(&path)?;
        let result = (|| -> Result<Download> {
            let file = File::open(&path)?;
            let len = file.metadata()?.len();
            Ok(Download {
                file,
                len,
                filename,
                info,
            })
        })();
        // 打开（或失败）后立即删除路径；已打开的句柄仍可读。
        let _ = std::fs::remove_file(&path);
        result
    }

    pub fn restore_from(&self, file: &Path) -> Result<RestoreReport> {
        let _maint = self.lock_maintenance()?;
        let data_dir = self.data_dir()?.to_path_buf();
        let stage = tempfile::Builder::new()
            .prefix(".restore-")
            .tempdir_in(&data_dir)?;
        let staged = stage_backup(file, stage.path())?;
        let mut conn = self.db();
        let backups = backups_dir(&data_dir);
        std::fs::create_dir_all(&backups)?;
        let previous_backup = format!("before-restore-{}.zip", timestamp(now_ms()));
        let previous_path = backups.join(&previous_backup);
        let snapshot_stage = tempfile::Builder::new()
            .prefix(".backup-")
            .tempdir_in(&data_dir)?;
        {
            let snapshot = take_snapshot(&conn, snapshot_stage.path())?;
            pack_backup(&snapshot, self.attachments.as_deref(), &previous_path)?;
        }
        let att_root = self.attachments.clone().ok_or(Error::NoAttachmentDir)?;
        for hash in &staged.attachments {
            let target = attachment::blob_path(&att_root, hash);
            if target.exists() {
                continue;
            }
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent)?;
            }
            let src = stage.path().join("att").join(hash);
            std::fs::rename(&src, &target)?;
        }
        conn.restore(
            rusqlite::MAIN_DB,
            &staged.db_path,
            None::<fn(rusqlite::backup::Progress)>,
        )?;
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))?;
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
        schema::migrate(&conn)?;
        Ok(RestoreReport {
            pages: staged.pages,
            attachments: staged.attachments.len(),
            previous_backup,
        })
    }

    pub fn auto_backup_count(&self) -> usize {
        let Ok(data_dir) = self.data_dir() else {
            return 0;
        };
        list_auto(&backups_dir(data_dir)).len()
    }

    pub fn auto_backup_status(&self) -> AutoBackupStatus {
        self.auto_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn record_auto_backup_error(&self, message: &str) {
        self.auto_status
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .last_error = Some(message.to_string());
    }

    pub fn auto_backup_due(&self, interval_hours: u32, now: i64) -> bool {
        let Ok(data_dir) = self.data_dir() else {
            return true;
        };
        let list = list_auto(&backups_dir(data_dir));
        match list.last() {
            None => true,
            Some((stamp, _)) => now - *stamp >= interval_hours as i64 * 3_600_000,
        }
    }

    fn run_auto_backup_inner(&self, keep: u32) -> Result<AutoBackupInfo> {
        let data_dir = self.data_dir()?.to_path_buf();
        let backups = backups_dir(&data_dir);
        std::fs::create_dir_all(&backups)?;
        let filename = format!("auto-{}.zip", timestamp(now_ms()));
        let dest = backups.join(&filename);
        if dest.exists() {
            return Err(Error::Busy);
        }
        let info = self.backup_to(&dest)?;
        let mut files = list_auto(&backups);
        let keep = keep.max(1) as usize;
        let mut removed = 0usize;
        let mut i = 0;
        while files.len() > keep && i < files.len() {
            if files[i].1 == filename {
                i += 1;
                continue;
            }
            let path = backups.join(&files[i].1);
            if std::fs::remove_file(&path).is_ok() {
                removed += 1;
            }
            files.remove(i);
        }
        Ok(AutoBackupInfo {
            filename,
            pages: info.pages,
            attachments: info.attachments,
            removed,
        })
    }

    /// 生成一份自动备份并更新内存里的最近一次结果。
    pub fn run_auto_backup(&self, keep: u32) -> Result<AutoBackupInfo> {
        let result = self.run_auto_backup_inner(keep);
        match &result {
            Ok(info) => {
                let mut st = self.auto_status.lock().unwrap_or_else(|e| e.into_inner());
                st.last_ok_ms = Some(now_ms());
                st.last_file = Some(info.filename.clone());
                st.last_error = None;
            }
            Err(e) => {
                self.auto_status
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .last_error = Some(e.to_string());
            }
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{NewPage, PagePatch};

    fn make_store() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        (tmp, s)
    }

    const PNG: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 42];

    #[test]
    fn timestamps_are_correct_utc() {
        assert_eq!(timestamp(0), "19700101T000000Z");
        assert_eq!(timestamp(1_765_446_000_000), "20251211T094000Z");
        let t = timestamp(1_765_446_000_000);
        assert_eq!(parse_stamp(&t), Some(1_765_446_000_000));
    }

    #[test]
    fn stamps_round_trip_through_parse() {
        for ms in [0, 1_000, 1_700_000_000_000, 4_102_444_800_000] {
            let s = timestamp(ms);
            assert_eq!(parse_stamp(&s), Some(ms), "{s}");
        }
        assert_eq!(parse_stamp("nope"), None);
    }

    #[test]
    fn only_well_formed_auto_names_are_recognised() {
        let ms = parse_stamp("20261211T095722Z").unwrap();
        assert_eq!(auto_stamp("auto-20261211T095722Z.zip"), Some(ms));
        assert_eq!(auto_stamp("auto-20261211T095722X.zip"), None);
        assert_eq!(auto_stamp("before-restore-20261211T095722Z.zip"), None);
        assert_eq!(auto_stamp("auto-22.zip"), None);
    }

    #[test]
    fn backup_then_restore_into_an_empty_library_gives_back_everything() {
        let (_tmp, s) = make_store();
        let p = s
            .create_page(&NewPage {
                title: "保留",
                plain_text: "正文",
                ..Default::default()
            })
            .unwrap();
        let img = s.save_image("图.png", PNG).unwrap();
        let dest = s.data_dir().unwrap().join("test-backup.zip");
        let info = s.backup_to(&dest).unwrap();
        assert_eq!(info.pages, 1);
        assert_eq!(info.attachments, 1);
        assert_eq!(info.missing, 0);
        // 删掉页面再恢复。
        s.trash_page(&p.id).unwrap();
        s.empty_trash().unwrap();
        let report = s.restore_from(&dest).unwrap();
        assert_eq!(report.pages, 1);
        assert_eq!(report.attachments, 1);
        assert!(report.previous_backup.starts_with("before-restore-"));
        assert!(s.get_page(&p.id).is_ok());
        assert!(s.attachment(&img.hash).is_ok());
        assert_eq!(s.search("正文", 20).unwrap().len(), 1);
    }

    #[test]
    fn restore_replaces_the_current_content_and_backs_it_up_first() {
        let (_tmp, s) = make_store();
        let p = s
            .create_page(&NewPage {
                title: "原来",
                ..Default::default()
            })
            .unwrap();
        let dest = s.data_dir().unwrap().join("b.zip");
        s.backup_to(&dest).unwrap();
        s.update_page(
            &p.id,
            1,
            &PagePatch {
                title: Some("改过"),
                ..Default::default()
            },
        )
        .unwrap();
        let report = s.restore_from(&dest).unwrap();
        assert_eq!(s.get_page(&p.id).unwrap().title, "原来");
        assert!(s
            .data_dir()
            .unwrap()
            .join("backups")
            .join(&report.previous_backup)
            .exists());
    }

    #[test]
    fn missing_attachment_files_are_counted_not_fatal() {
        let (_tmp, s) = make_store();
        let img = s.save_image("图.png", PNG).unwrap();
        let (_, path) = s.attachment(&img.hash).unwrap();
        std::fs::remove_file(path).unwrap();
        let dest = s.data_dir().unwrap().join("b.zip");
        let info = s.backup_to(&dest).unwrap();
        assert_eq!(info.attachments, 0);
        assert_eq!(info.missing, 1);
    }

    #[test]
    fn rejects_files_that_are_not_backups() {
        let (_tmp, s) = make_store();
        let bogus = s.data_dir().unwrap().join("bogus.zip");
        std::fs::write(&bogus, b"not a zip").unwrap();
        assert!(matches!(s.restore_from(&bogus), Err(Error::Archive(_))));
    }

    #[test]
    fn download_has_no_path_left_on_disk_and_is_a_valid_backup() {
        let (_tmp, s) = make_store();
        s.create_page(&NewPage {
            title: "x",
            ..Default::default()
        })
        .unwrap();
        let dl = s.backup_for_download().unwrap();
        let data = std::fs::read_dir(s.data_dir().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().starts_with(".backup-dl-"))
            .count();
        assert_eq!(data, 0);
        assert!(dl.filename.starts_with("pure-note-backup-"));
        assert!(dl.len > 0);
    }

    #[test]
    fn only_one_backup_or_restore_runs_at_a_time() {
        let (_tmp, s) = make_store();
        let _guard = s.lock_maintenance().unwrap();
        let dest = s.data_dir().unwrap().join("b.zip");
        assert!(matches!(s.backup_to(&dest), Err(Error::Busy)));
    }

    #[test]
    fn leftovers_from_a_crash_are_cleaned_on_open_and_nothing_else_is_touched() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path();
        std::fs::write(dir.join(".backup-old"), b"x").unwrap();
        std::fs::create_dir(dir.join(".restore-old")).unwrap();
        std::fs::write(dir.join(".upload-old"), b"x").unwrap();
        std::fs::write(dir.join("keep.txt"), b"x").unwrap();
        let _s = Store::open(&dir.join("pure-note.db")).unwrap();
        assert!(!dir.join(".backup-old").exists());
        assert!(!dir.join(".restore-old").exists());
        assert!(!dir.join(".upload-old").exists());
        assert!(dir.join("keep.txt").exists());
    }

    #[test]
    fn scratch_files_live_in_the_data_dir_and_vanish_when_dropped() {
        let (_tmp, s) = make_store();
        let scratch = s.scratch_file().unwrap();
        let path = scratch.path().to_path_buf();
        assert_eq!(path.parent().unwrap(), s.data_dir().unwrap());
        assert!(path
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(".upload-"));
        drop(scratch);
        assert!(!path.exists());
    }

    #[test]
    fn auto_backup_writes_a_restorable_file_in_backups() {
        let (_tmp, s) = make_store();
        s.create_page(&NewPage {
            title: "x",
            ..Default::default()
        })
        .unwrap();
        let info = s.run_auto_backup(7).unwrap();
        assert!(s
            .data_dir()
            .unwrap()
            .join("backups")
            .join(&info.filename)
            .exists());
        assert!(info.filename.starts_with("auto-"));
        assert_eq!(s.auto_backup_count(), 1);
        assert_eq!(
            s.auto_backup_status().last_file.as_deref(),
            Some(info.filename.as_str())
        );
    }

    #[test]
    fn due_when_there_is_no_backup_or_the_interval_has_passed() {
        let (_tmp, s) = make_store();
        let now = now_ms();
        assert!(s.auto_backup_due(24, now));
        s.run_auto_backup(7).unwrap();
        assert!(!s.auto_backup_due(24, now));
        assert!(s.auto_backup_due(24, now + 24 * 3_600_000 + 1000));
    }

    #[test]
    fn manual_and_before_restore_backups_do_not_count_for_the_schedule() {
        let (_tmp, s) = make_store();
        let backups = s.data_dir().unwrap().join("backups");
        std::fs::create_dir_all(&backups).unwrap();
        std::fs::write(backups.join("before-restore-20261211T095722Z.zip"), b"x").unwrap();
        std::fs::write(backups.join("pure-note-backup-20261211T095722Z.zip"), b"x").unwrap();
        assert!(s.auto_backup_due(24, now_ms()));
    }

    #[test]
    fn opening_an_older_database_backs_it_up_before_migrating() {
        let tmp = tempfile::tempdir().unwrap();
        let db = tmp.path().join("pure-note.db");
        {
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(schema::MIGRATIONS[0].sql).unwrap();
            conn.pragma_update(None, "user_version", 1).unwrap();
        }
        let _s = Store::open(&db).unwrap();
        let backups = tmp.path().join("backups");
        let names: Vec<_> = std::fs::read_dir(&backups)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().to_string())
            .collect();
        assert!(names
            .iter()
            .any(|n| n.starts_with("before-migrate-v1-") && n.ends_with(".db")));
    }
}
