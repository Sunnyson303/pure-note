//! 附件：内容寻址（sha256）、按文件头嗅探类型、原子写文件、文件名清洗。

use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};
use uuid::Uuid;

pub const MAX_FILENAME_CHARS: usize = 120;

pub fn hash_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex(&hasher.finalize())
}

pub fn hash_file(path: &Path) -> io::Result<String> {
    let mut f = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn hex(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        out.push_str(&format!("{b:02x}"));
    }
    out
}

/// 哈希必须恰好是 64 位小写十六进制。
pub fn is_valid_hash(hash: &str) -> bool {
    hash.len() == 64
        && hash
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// 只按文件头识别图片类型；SVG、HTML 一律返回 None。
pub fn sniff_image(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(&[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some("image/png");
    }
    if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some("image/jpeg");
    }
    if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        return Some("image/gif");
    }
    if data.len() >= 12 && &data[0..4] == b"RIFF" && &data[8..12] == b"WEBP" {
        return Some("image/webp");
    }
    if data.len() >= 12
        && &data[4..8] == b"ftyp"
        && (&data[8..12] == b"avif" || &data[8..12] == b"avis")
    {
        return Some("image/avif");
    }
    None
}

pub fn mime_ext(mime: &str) -> Option<&'static str> {
    match mime {
        "image/png" => Some("png"),
        "image/jpeg" => Some("jpg"),
        "image/gif" => Some("gif"),
        "image/webp" => Some("webp"),
        "image/avif" => Some("avif"),
        _ => None,
    }
}

/// `<root>/<hash[0..2]>/<hash>`，没有扩展名；路径只由已校验哈希派生。
pub fn blob_path(root: &Path, hash: &str) -> PathBuf {
    root.join(&hash[..2]).join(hash)
}

/// 写同目录临时文件、sync_all、再 rename。目标已存在且长度相同则跳过。
pub fn write_blob(root: &Path, hash: &str, data: &[u8]) -> io::Result<()> {
    let target = blob_path(root, hash);
    if let Ok(meta) = std::fs::metadata(&target) {
        if meta.len() == data.len() as u64 {
            return Ok(());
        }
    }
    let dir = target.parent().expect("blob 路径有分片目录");
    std::fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{hash}.{}.tmp", Uuid::new_v4().simple()));
    let result = (|| -> io::Result<()> {
        let mut f = File::create(&tmp)?;
        f.write_all(data)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, &target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// 只保留最后一段路径、去控制字符、去首尾空白、最长 120 字符；空或 ./.. 用 image。
pub fn clean_filename(name: &str) -> String {
    let trimmed_sep = name.trim_end_matches(['/', '\\']);
    let last = trimmed_sep.rsplit(['/', '\\']).next().unwrap_or("");
    let filtered: String = last.chars().filter(|c| !c.is_control()).collect();
    let trimmed = filtered.trim();
    let truncated: String = trimmed.chars().take(MAX_FILENAME_CHARS).collect();
    let out = truncated.trim();
    if out.is_empty() || out == "." || out == ".." {
        "image".to_string()
    } else {
        out.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PNG: &[u8] = &[0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1, 2, 3];
    const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 1];

    #[test]
    fn sniffs_supported_images() {
        assert_eq!(sniff_image(PNG), Some("image/png"));
        assert_eq!(sniff_image(JPEG), Some("image/jpeg"));
        assert_eq!(sniff_image(b"GIF89a123"), Some("image/gif"));
        assert_eq!(sniff_image(b"RIFF1234WEBPmore"), Some("image/webp"));
        assert_eq!(sniff_image(b"\0\0\0\x1cftypavifxxxx"), Some("image/avif"));
    }

    #[test]
    fn rejects_svg_html_and_garbage() {
        assert_eq!(
            sniff_image(b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
            None
        );
        assert_eq!(sniff_image(b"<html>hi</html>"), None);
        assert_eq!(sniff_image(b"plain text"), None);
        assert_eq!(sniff_image(b""), None);
    }

    #[test]
    fn hash_is_sha256_hex() {
        let h = hash_hex(b"abc");
        assert_eq!(
            h,
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert!(is_valid_hash(&h));
    }

    #[test]
    fn hash_validation_blocks_traversal() {
        assert!(!is_valid_hash("../.."));
        assert!(!is_valid_hash(&"A".repeat(64)));
        assert!(!is_valid_hash(&"a".repeat(63)));
        assert!(!is_valid_hash(&"g".repeat(64)));
        let p = blob_path(Path::new("/tmp/root"), &"a".repeat(64));
        assert_eq!(p, Path::new("/tmp/root/aa").join("a".repeat(64)));
    }

    #[test]
    fn write_blob_is_atomic_and_idempotent() {
        let tmp = tempfile::tempdir().unwrap();
        let hash = hash_hex(PNG);
        write_blob(tmp.path(), &hash, PNG).unwrap();
        let p = blob_path(tmp.path(), &hash);
        assert_eq!(std::fs::read(&p).unwrap(), PNG);
        write_blob(tmp.path(), &hash, PNG).unwrap();
        // 分片目录里不应留下临时文件。
        let names: Vec<_> = std::fs::read_dir(p.parent().unwrap())
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from(&hash)]);
    }

    #[test]
    fn write_blob_repairs_truncated_file() {
        let tmp = tempfile::tempdir().unwrap();
        let hash = hash_hex(PNG);
        let p = blob_path(tmp.path(), &hash);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, &PNG[..3]).unwrap();
        write_blob(tmp.path(), &hash, PNG).unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), PNG);
    }

    #[test]
    fn filename_is_sanitized() {
        assert_eq!(clean_filename("C:\\dir\\截图.png"), "截图.png");
        assert_eq!(clean_filename("/a/b/"), "b");
        assert_eq!(clean_filename("  x  "), "x");
        assert_eq!(clean_filename(""), "image");
        assert_eq!(clean_filename(".."), "image");
        assert_eq!(clean_filename("a\nb"), "ab");
        let long = "字".repeat(200);
        assert_eq!(clean_filename(&long).chars().count(), 120);
    }
}
