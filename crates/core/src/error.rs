use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum Error {
    #[error("数据库错误: {0}")]
    Db(#[from] rusqlite::Error),
    #[error("IO 错误: {0}")]
    Io(#[from] std::io::Error),
    #[error("数据目录已被另一个 pure-note 进程占用: {}", .0.display())]
    Locked(PathBuf),
    #[error("页面不存在: {0}")]
    NotFound(String),
    #[error("数据库版本 {found} 高于当前程序支持的版本 {supported}，请升级程序")]
    SchemaTooNew { found: i64, supported: i64 },
    #[error("参数不合法: {0}")]
    InvalidInput(String),
    #[error("页面已在别处被修改（当前版本 {current}）")]
    Conflict { current: i64 },
    #[error("不能把页面移动到自己或它的子页面下")]
    Cycle,
    #[error("不支持的文件类型，目前只接受 PNG、JPEG、GIF、WebP、AVIF 图片")]
    UnsupportedMedia,
    #[error("设置文件有误: {0}")]
    Config(String),
    #[error("另一个备份、恢复、导入或附件清理正在进行，请稍后再试")]
    Busy,
    #[error("压缩包有误: {0}")]
    Archive(String),
    #[error("未配置附件目录")]
    NoAttachmentDir,
}

impl From<zip::result::ZipError> for Error {
    fn from(e: zip::result::ZipError) -> Self {
        match e {
            zip::result::ZipError::Io(err) => Error::Io(err),
            other => Error::Archive(other.to_string()),
        }
    }
}

pub type Result<T> = std::result::Result<T, Error>;
