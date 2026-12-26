//! 未使用附件的预览与清理。
//!
//! 判定规则：页面（含回收站）的正文、封面、图标里引用的附件都算在用；未被
//! 引用但 24 小时内上传/重复上传/导入过的受保护；attachments 下没有记录的
//! 孤儿文件按 mtime 计算宽限期。只在用户主动触发时清理。

use std::collections::HashSet;
use std::path::Path;
use std::time::UNIX_EPOCH;

use rusqlite::{params, Connection};
use serde::Serialize;

use crate::attachment::{self, is_valid_hash};
use crate::error::{Error, Result};
use crate::store::Store;

pub const UNUSED_GRACE_MS: i64 = 24 * 3600 * 1000;

#[derive(Debug, Clone, Default, Serialize)]
pub struct UnusedAttachments {
    pub total: usize,
    pub in_use: usize,
    pub unused: usize,
    pub unused_bytes: u64,
    pub orphan_files: usize,
    pub orphan_bytes: u64,
    pub protected: usize,
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct CleanupResult {
    pub removed: usize,
    pub orphans_removed: usize,
    pub freed_bytes: u64,
    pub failed: usize,
}

/// 在文本里找 `attachment:` 后跟至少两个 `/`（中间可夹 `\`）再跟 64 位十六进制。
pub fn extract_refs(text: &str) -> HashSet<String> {
    let bytes = text.as_bytes();
    let mut refs = HashSet::new();
    let mut pos = 0;
    while pos < bytes.len() {
        let Some(rel) = text[pos..].find("attachment:") else {
            break;
        };
        let after = pos + rel + "attachment:".len();
        let mut j = after;
        let mut slashes = 0;
        let mut seen = 0;
        while j < bytes.len() && seen < 8 {
            match bytes[j] {
                b'/' => {
                    slashes += 1;
                    j += 1;
                }
                b'\\' => j += 1,
                _ => break,
            }
            seen += 1;
        }
        if slashes >= 2 && j + 64 <= bytes.len() {
            let candidate = &bytes[j..j + 64];
            let next_is_hex = j + 64 < bytes.len() && bytes[j + 64].is_ascii_hexdigit();
            if candidate.iter().all(|b| b.is_ascii_hexdigit()) && !next_is_hex {
                let lower = String::from_utf8_lossy(candidate).to_ascii_lowercase();
                if is_valid_hash(&lower) {
                    refs.insert(lower);
                }
                pos = j + 64;
                continue;
            }
        }
        pos = after;
    }
    refs
}

pub(crate) fn collect_refs(conn: &Connection) -> Result<HashSet<String>> {
    let mut refs = HashSet::new();
    let mut stmt = conn.prepare("SELECT content, cover, icon FROM page")?;
    let mut rows = stmt.query([])?;
    while let Some(row) = rows.next()? {
        let content: String = row.get(0)?;
        let cover: Option<String> = row.get(1)?;
        let icon: Option<String> = row.get(2)?;
        refs.extend(extract_refs(&content));
        if let Some(c) = cover {
            refs.extend(extract_refs(&c));
        }
        if let Some(i) = icon {
            refs.extend(extract_refs(&i));
        }
    }
    Ok(refs)
}

pub(crate) struct Plan {
    pub total: usize,
    pub in_use: usize,
    pub rec_candidates: Vec<(String, u64)>,
    pub orphan_candidates: Vec<(std::path::PathBuf, u64)>,
    pub protected: usize,
}

fn mtime_ms(meta: &std::fs::Metadata) -> Option<i64> {
    meta.modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis() as i64)
}

pub(crate) fn plan(conn: &Connection, att_dir: &Path, now: i64) -> Result<Plan> {
    let refs = collect_refs(conn)?;
    let mut total = 0usize;
    let mut in_use = 0usize;
    let mut rec_candidates = Vec::new();
    let mut protected = 0usize;
    let mut recorded: HashSet<String> = HashSet::new();
    {
        let mut stmt = conn.prepare("SELECT hash, created_at FROM attachment")?;
        let mut rows = stmt.query([])?;
        while let Some(row) = rows.next()? {
            total += 1;
            let hash: String = row.get(0)?;
            let created_at: i64 = row.get(1)?;
            if !is_valid_hash(&hash) {
                continue;
            }
            recorded.insert(hash.clone());
            if refs.contains(&hash) {
                in_use += 1;
                continue;
            }
            if now - created_at >= UNUSED_GRACE_MS {
                let path = attachment::blob_path(att_dir, &hash);
                let bytes = std::fs::symlink_metadata(&path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
                    .unwrap_or(0);
                rec_candidates.push((hash, bytes));
            } else {
                protected += 1;
            }
        }
    }
    let mut orphan_candidates = Vec::new();
    if let Ok(entries) = std::fs::read_dir(att_dir) {
        for dir_entry in entries.flatten() {
            let dir_path = dir_entry.path();
            let Some(dir_name) = dir_entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if dir_name.len() != 2 || !dir_name.bytes().all(|b| b.is_ascii_hexdigit()) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(&dir_path) else {
                continue;
            };
            if !meta.is_dir() {
                continue;
            }
            let Ok(items) = std::fs::read_dir(&dir_path) else {
                continue;
            };
            for item in items.flatten() {
                let Some(name) = item.file_name().to_str().map(str::to_string) else {
                    continue;
                };
                if !is_valid_hash(&name) || name[..2] != dir_name {
                    continue;
                }
                let path = item.path();
                let Ok(metadata) = std::fs::symlink_metadata(&path) else {
                    continue;
                };
                if !metadata.is_file() {
                    continue;
                }
                if recorded.contains(&name) || refs.contains(&name) {
                    continue;
                }
                match mtime_ms(&metadata) {
                    Some(m) if now - m >= UNUSED_GRACE_MS => {
                        orphan_candidates.push((path, metadata.len()))
                    }
                    _ => protected += 1,
                }
            }
        }
    }
    Ok(Plan {
        total,
        in_use,
        rec_candidates,
        orphan_candidates,
        protected,
    })
}

impl Store {
    pub fn unused_attachments(&self) -> Result<UnusedAttachments> {
        self.unused_attachments_at(crate::store::now_ms())
    }

    pub fn unused_attachments_at(&self, now: i64) -> Result<UnusedAttachments> {
        let att_dir = self.attachments.clone().ok_or(Error::NoAttachmentDir)?;
        let conn = self.db();
        let p = plan(&conn, &att_dir, now)?;
        let unused = p.rec_candidates.len();
        let unused_bytes = p.rec_candidates.iter().map(|(_, b)| b).sum();
        let orphan_files = p.orphan_candidates.len();
        let orphan_bytes = p.orphan_candidates.iter().map(|(_, b)| b).sum();
        Ok(UnusedAttachments {
            total: p.total,
            in_use: p.in_use,
            unused,
            unused_bytes,
            orphan_files,
            orphan_bytes,
            protected: p.protected,
        })
    }

    pub fn remove_unused_attachments(&self) -> Result<CleanupResult> {
        self.remove_unused_attachments_at(crate::store::now_ms())
    }

    pub fn remove_unused_attachments_at(&self, now: i64) -> Result<CleanupResult> {
        let _maint = self.lock_maintenance()?;
        let att_dir = self.attachments.clone().ok_or(Error::NoAttachmentDir)?;
        let mut conn = self.db();
        let p = plan(&conn, &att_dir, now)?;
        {
            let tx = conn.transaction()?;
            for (hash, _) in &p.rec_candidates {
                tx.execute("DELETE FROM attachment WHERE hash = ?1", params![hash])?;
            }
            tx.commit()?;
        }
        let mut result = CleanupResult::default();
        for (hash, bytes) in &p.rec_candidates {
            let path = attachment::blob_path(&att_dir, hash);
            match std::fs::remove_file(&path) {
                Ok(()) => {
                    result.removed += 1;
                    result.freed_bytes += bytes;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    result.removed += 1;
                }
                Err(_) => result.failed += 1,
            }
        }
        for (path, bytes) in &p.orphan_candidates {
            match std::fs::remove_file(path) {
                Ok(()) => {
                    result.orphans_removed += 1;
                    result.freed_bytes += bytes;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    result.orphans_removed += 1;
                }
                Err(_) => result.failed += 1,
            }
        }
        Ok(result)
    }

    pub fn unused_attachments_dir(&self) -> Option<&Path> {
        self.attachments.as_deref()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 7];

    fn store() -> (tempfile::TempDir, Store) {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        (tmp, s)
    }

    #[test]
    fn extract_refs_finds_exact_64_hex_and_ignores_the_rest() {
        let h = "a".repeat(64);
        let refs = extract_refs(&format!("x attachment://{h} y"));
        assert!(refs.contains(&h));
        assert!(extract_refs(&format!("attachment:{}", "b".repeat(64))).is_empty());
        assert!(extract_refs(&format!("attachment://{}", "c".repeat(63))).is_empty());
        assert!(extract_refs(&format!("attachment://{}0", "d".repeat(64))).is_empty());
        let json = format!(r#"{{"src":"attachment:\/\/{}"}}"#, "e".repeat(64));
        assert!(extract_refs(&json).contains(&"e".repeat(64)));
        let upper = format!("attachment://{}", "F".repeat(64));
        assert!(extract_refs(&upper).contains(&"f".repeat(64)));
    }

    #[test]
    fn referenced_attachments_are_kept_unreferenced_old_ones_are_removed() {
        let (_tmp, s) = store();
        let a = s.save_image("a.png", PNG).unwrap();
        let b = s
            .save_image(
                "b.png",
                &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 8],
            )
            .unwrap();
        let page = s
            .create_page(&crate::store::NewPage {
                title: "p",
                ..Default::default()
            })
            .unwrap();
        s.update_page(&page.id, 1, &crate::store::PagePatch {
            content: Some(&format!(r#"{{"type":"doc","content":[{{"type":"imageBlock","attrs":{{"src":"attachment://{}"}}}}]}}"#, a.hash)),
            ..Default::default()
        }).unwrap();
        s.db()
            .execute("UPDATE attachment SET created_at = 0", [])
            .unwrap();
        let preview = s.unused_attachments().unwrap();
        assert_eq!(preview.in_use, 1);
        assert_eq!(preview.unused, 1);
        let result = s.remove_unused_attachments().unwrap();
        assert_eq!(result.removed, 1);
        assert!(s.attachment(&a.hash).is_ok());
        assert!(s.attachment(&b.hash).is_err());
    }

    #[test]
    fn pages_in_the_trash_still_count_as_references() {
        let (_tmp, s) = store();
        let a = s.save_image("a.png", PNG).unwrap();
        let page = s
            .create_page(&crate::store::NewPage {
                title: "p",
                ..Default::default()
            })
            .unwrap();
        s.update_page(
            &page.id,
            1,
            &crate::store::PagePatch {
                content: Some(&format!(r#"{{"src":"attachment://{}"}}"#, a.hash)),
                ..Default::default()
            },
        )
        .unwrap();
        s.trash_page(&page.id).unwrap();
        s.db()
            .execute("UPDATE attachment SET created_at = 0", [])
            .unwrap();
        assert_eq!(s.unused_attachments().unwrap().in_use, 1);
    }

    #[test]
    fn cover_and_icon_references_count_too() {
        let (_tmp, s) = store();
        let a = s.save_image("a.png", PNG).unwrap();
        let page = s
            .create_page(&crate::store::NewPage {
                title: "p",
                ..Default::default()
            })
            .unwrap();
        s.update_page(
            &page.id,
            1,
            &crate::store::PagePatch {
                cover: Some(&format!("attachment://{}", a.hash)),
                ..Default::default()
            },
        )
        .unwrap();
        s.db()
            .execute("UPDATE attachment SET created_at = 0", [])
            .unwrap();
        assert_eq!(s.unused_attachments().unwrap().in_use, 1);
    }

    #[test]
    fn grace_period_protects_recent_uploads_boundaries_included() {
        let (_tmp, s) = store();
        s.save_image("a.png", PNG).unwrap();
        let now = crate::store::now_ms();
        let preview = s.unused_attachments_at(now + 1000).unwrap();
        assert_eq!(preview.unused, 0);
        assert_eq!(preview.protected, 1);
        let preview = s
            .unused_attachments_at(now + UNUSED_GRACE_MS + 1000)
            .unwrap();
        assert_eq!(preview.unused, 1);
    }

    #[test]
    fn a_record_whose_file_is_already_gone_is_cleaned_without_error() {
        let (_tmp, s) = store();
        let a = s.save_image("a.png", PNG).unwrap();
        let (_, path) = s.attachment(&a.hash).unwrap();
        std::fs::remove_file(path).unwrap();
        s.db()
            .execute("UPDATE attachment SET created_at = 0", [])
            .unwrap();
        let r = s.remove_unused_attachments().unwrap();
        assert_eq!(r.removed, 1);
        assert_eq!(r.failed, 0);
    }

    #[test]
    fn without_an_attachment_dir_cleanup_reports_it() {
        let s = Store::open_in_memory().unwrap();
        assert!(matches!(
            s.unused_attachments(),
            Err(Error::NoAttachmentDir)
        ));
        assert!(matches!(
            s.remove_unused_attachments(),
            Err(Error::NoAttachmentDir)
        ));
    }

    #[test]
    fn remove_recomputes_instead_of_trusting_an_earlier_preview() {
        let (_tmp, s) = store();
        let a = s.save_image("a.png", PNG).unwrap();
        s.db()
            .execute("UPDATE attachment SET created_at = 0", [])
            .unwrap();
        let _ = s.unused_attachments().unwrap();
        let page = s
            .create_page(&crate::store::NewPage {
                title: "p",
                ..Default::default()
            })
            .unwrap();
        s.update_page(
            &page.id,
            1,
            &crate::store::PagePatch {
                content: Some(&format!(r#"{{"src":"attachment://{}"}}"#, a.hash)),
                ..Default::default()
            },
        )
        .unwrap();
        let r = s.remove_unused_attachments().unwrap();
        assert_eq!(r.removed, 0);
        assert!(s.attachment(&a.hash).is_ok());
    }

    #[test]
    fn cleanup_is_exclusive_with_backup_and_restore() {
        let (_tmp, s) = store();
        let _guard = s.lock_maintenance().unwrap();
        assert!(matches!(s.remove_unused_attachments(), Err(Error::Busy)));
    }
}
