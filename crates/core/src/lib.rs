//! pure-note-core：SQLite 存储、页面树、搜索、Markdown 导入导出、备份恢复。
//!
//! 纯 Rust 库，不依赖 axum 或 tauri；HTTP 层与桌面外壳都是薄适配。

pub mod attachment;
pub mod backup;
pub mod cleanup;
pub mod database;
pub mod error;
pub mod feed;
pub mod lock;
pub mod markdown;
pub mod schema;
pub mod settings;
pub mod snippet;
pub mod sortkey;
pub mod store;
pub mod tokenize;
pub mod transfer;

pub use crate::backup::{
    AutoBackupInfo, AutoBackupStatus, BackupInfo, Download, RestoreReport, Scratch,
};
pub use crate::cleanup::{CleanupResult, UnusedAttachments, UNUSED_GRACE_MS};
pub use crate::error::{Error, Result};
pub use crate::feed::{Change, ChangeFeed, ChangeKind, Subscription, MAX_SUBSCRIBERS};
pub use crate::lock::DataDirLock;
pub use crate::settings::{is_loopback_host, AutoBackup, Settings, DEFAULT_BROWSER_PORT};
pub use crate::snippet::Piece;
pub use crate::store::{
    Attachment, NewPage, Page, PageNode, PagePatch, PageRef, Position, SearchHit, SidebarPrefs,
    Store, TimelineRow, TrashItem, ACCENTS, DEFAULT_ACCENT, DEFAULT_THEME, SIDEBAR_DEFAULT_WIDTH,
    SIDEBAR_MAX_WIDTH, SIDEBAR_MIN_WIDTH, THEMES, TRASH_TTL_MS,
};
pub use crate::transfer::{Export, ImportReport};
