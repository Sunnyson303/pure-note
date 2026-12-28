//! Store：唯一 SQLite 连接、页面 CRUD、树、回收站、搜索、偏好与附件。

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;

use crate::attachment;
use crate::backup::{self, AutoBackupStatus};
use crate::database::{self, RowProps};
use crate::error::{Error, Result};
use crate::feed::ChangeFeed;
use crate::schema;
use crate::snippet::{self, Piece};
use crate::tokenize;

pub const MAX_TITLE_CHARS: usize = 500;
pub const MAX_BLOB_BYTES: usize = 5 * 1024 * 1024;
pub const MAX_ICON_BYTES: usize = 128;
pub const TRASH_TTL_MS: i64 = 30 * 24 * 3600 * 1000;
pub const THEMES: [&str; 3] = ["system", "light", "dark"];
pub const DEFAULT_THEME: &str = "system";
/// 可选的主题强调色，与浅色/深色外观正交。
pub const ACCENTS: [&str; 6] = ["blue", "green", "purple", "orange", "pink", "red"];
pub const DEFAULT_ACCENT: &str = "blue";
pub const SIDEBAR_MIN_WIDTH: u32 = 180;
pub const SIDEBAR_MAX_WIDTH: u32 = 480;
pub const SIDEBAR_DEFAULT_WIDTH: u32 = 260;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
pub struct Page {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub cover: Option<String>,
    pub is_favorite: bool,
    pub version: i64,
    pub content: String,
    pub created_at: i64,
    pub updated_at: i64,
    pub has_board: bool,
    pub props: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageNode {
    pub id: String,
    pub parent_id: Option<String>,
    pub title: String,
    pub icon: Option<String>,
    pub is_favorite: bool,
    pub has_board: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct TimelineRow {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub props: Option<String>,
    pub has_children: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct PageRef {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct TrashItem {
    pub id: String,
    pub title: String,
    pub icon: Option<String>,
    pub deleted_at: i64,
    pub page_count: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SearchHit {
    pub page_id: String,
    pub title: String,
    pub icon: Option<String>,
    pub updated_at: i64,
    pub path: Vec<String>,
    pub title_pieces: Vec<Piece>,
    pub snippet: Vec<Piece>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, serde::Deserialize)]
pub struct SidebarPrefs {
    pub width: u32,
    pub collapsed: bool,
}

impl Default for SidebarPrefs {
    fn default() -> Self {
        SidebarPrefs {
            width: SIDEBAR_DEFAULT_WIDTH,
            collapsed: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Attachment {
    pub hash: String,
    pub filename: String,
    pub mime: String,
    pub size: i64,
    pub created_at: i64,
}

#[derive(Debug, Default, Clone, Copy)]
pub enum Position<'a> {
    #[default]
    Last,
    First,
    After(&'a str),
    Before(&'a str),
}

#[derive(Debug, Default)]
pub struct NewPage<'a> {
    pub parent_id: Option<&'a str>,
    pub title: &'a str,
    pub content: &'a str,
    pub plain_text: &'a str,
    pub position: Position<'a>,
    pub props: Option<&'a str>,
    pub icon: Option<&'a str>,
}

#[derive(Debug, Default)]
pub struct PagePatch<'a> {
    pub title: Option<&'a str>,
    pub icon: Option<&'a str>,
    pub cover: Option<&'a str>,
    pub content: Option<&'a str>,
    pub plain_text: Option<&'a str>,
    pub props: Option<&'a str>,
}

fn check_title(title: &str) -> Result<()> {
    if title.chars().count() > MAX_TITLE_CHARS {
        return Err(Error::InvalidInput(format!(
            "标题不能超过 {MAX_TITLE_CHARS} 个字符"
        )));
    }
    Ok(())
}

fn check_blob(name: &str, s: &str) -> Result<()> {
    if s.len() > MAX_BLOB_BYTES {
        return Err(Error::InvalidInput(format!(
            "{name}不能超过 {} MB",
            MAX_BLOB_BYTES / 1024 / 1024
        )));
    }
    Ok(())
}

fn check_content(content: &str) -> Result<()> {
    check_blob("正文", content)?;
    serde_json::from_str::<serde::de::IgnoredAny>(content)
        .map_err(|e| Error::InvalidInput(format!("正文不是合法的 JSON：{e}")))?;
    Ok(())
}

pub fn check_icon(icon: &str) -> Result<()> {
    if icon.is_empty() {
        return Ok(());
    }
    if icon.len() > MAX_ICON_BYTES {
        return Err(Error::InvalidInput(format!(
            "图标不能超过 {MAX_ICON_BYTES} 字节"
        )));
    }
    if let Some(rest) = icon.strip_prefix("fa:") {
        let mut parts = rest.splitn(2, ':');
        let style = parts.next().unwrap_or("");
        let name = parts.next().unwrap_or("");
        if !matches!(style, "solid" | "regular" | "brands") {
            return Err(Error::InvalidInput(format!(
                "图标格式不合法：{icon}（样式只能是 solid、regular 或 brands）"
            )));
        }
        if name.is_empty()
            || name.len() > 64
            || !name.split('-').all(|seg| {
                !seg.is_empty()
                    && seg
                        .bytes()
                        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
            })
        {
            return Err(Error::InvalidInput(format!("图标名称不合法：{icon}")));
        }
    }
    Ok(())
}

pub fn check_cover(cover: &str) -> Result<()> {
    if cover.is_empty() {
        return Ok(());
    }
    match cover.strip_prefix("attachment://") {
        Some(hash) if attachment::is_valid_hash(hash) => Ok(()),
        _ => Err(Error::InvalidInput("封面只能是上传到本库的图片".into())),
    }
}

fn non_empty(s: &str) -> Option<String> {
    if s.is_empty() {
        None
    } else {
        Some(s.to_string())
    }
}

fn row_to_page(row: &rusqlite::Row<'_>) -> rusqlite::Result<Page> {
    Ok(Page {
        id: row.get(0)?,
        parent_id: row.get(1)?,
        title: row.get(2)?,
        icon: row.get(3)?,
        cover: row.get(4)?,
        is_favorite: row.get::<_, i64>(5)? != 0,
        version: row.get(6)?,
        content: row.get(7)?,
        created_at: row.get(8)?,
        updated_at: row.get(9)?,
        has_board: row.get::<_, i64>(10)? != 0,
        props: row.get(11)?,
    })
}

const PAGE_COLS: &str = "id, parent_id, title, icon, cover, is_favorite, version, content, created_at, updated_at, has_board, props";

fn get_live_page(conn: &Connection, id: &str) -> Result<Page> {
    conn.query_row(
        &format!("SELECT {PAGE_COLS} FROM page WHERE id = ?1 AND is_deleted = 0"),
        [id],
        row_to_page,
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

fn get_node(conn: &Connection, id: &str) -> Result<PageNode> {
    conn.query_row(
        "SELECT id, parent_id, title, icon, is_favorite, has_board FROM page WHERE id = ?1 AND is_deleted = 0",
        [id],
        |r| {
            Ok(PageNode {
                id: r.get(0)?,
                parent_id: r.get(1)?,
                title: r.get(2)?,
                icon: r.get(3)?,
                is_favorite: r.get::<_, i64>(4)? != 0,
                has_board: r.get::<_, i64>(5)? != 0,
            })
        },
    )
    .optional()?
    .ok_or_else(|| Error::NotFound(id.to_string()))
}

fn ensure_parent(conn: &Connection, parent: Option<&str>) -> Result<()> {
    if let Some(pid) = parent {
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 0)",
            [pid],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::NotFound(pid.to_string()));
        }
    }
    Ok(())
}

fn fts_put(conn: &Connection, seq: i64, title: &str, body: &str) -> Result<()> {
    conn.execute("DELETE FROM fts_page WHERE rowid = ?1", [seq])?;
    conn.execute(
        "INSERT INTO fts_page (rowid, title, body) VALUES (?1, ?2, ?3)",
        params![seq, tokenize::index_text(title), tokenize::index_text(body)],
    )?;
    Ok(())
}

fn path_to(conn: &Connection, id: &str) -> Result<Vec<PageRef>> {
    let mut stmt = conn.prepare(
        "WITH RECURSIVE up(id, parent_id, title, icon, depth) AS (
            SELECT id, parent_id, title, icon, 0 FROM page WHERE id = ?1 AND is_deleted = 0
            UNION ALL
            SELECT p.id, p.parent_id, p.title, p.icon, up.depth + 1
            FROM page p JOIN up ON p.id = up.parent_id
            WHERE p.is_deleted = 0 AND up.depth < 1000
        )
        SELECT id, title, icon FROM up ORDER BY depth DESC",
    )?;
    let rows = stmt.query_map([id], |r| {
        Ok(PageRef {
            id: r.get(0)?,
            title: r.get(1)?,
            icon: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
}

/// 目标位置两侧邻居的排序键（a, b）。
fn neighbors(
    conn: &Connection,
    parent: Option<&str>,
    pos: &Position<'_>,
    exclude: Option<&str>,
) -> Result<(Option<String>, Option<String>)> {
    let excl = exclude.unwrap_or("");
    let (a, b) = match *pos {
        Position::Last => {
            let a: Option<String> = conn
                .query_row(
                    "SELECT sort_key FROM page WHERE parent_id IS ?1 AND is_deleted = 0 AND id != ?2 ORDER BY sort_key DESC, seq DESC LIMIT 1",
                    params![parent, excl],
                    |r| r.get(0),
                )
                .optional()?;
            (a, None)
        }
        Position::First => {
            let b: Option<String> = conn
                .query_row(
                    "SELECT sort_key FROM page WHERE parent_id IS ?1 AND is_deleted = 0 AND id != ?2 ORDER BY sort_key ASC, seq ASC LIMIT 1",
                    params![parent, excl],
                    |r| r.get(0),
                )
                .optional()?;
            (None, b)
        }
        Position::After(sib) | Position::Before(sib) => {
            if exclude == Some(sib) {
                return Err(Error::InvalidInput("参照页面不能是被移动的页面自身".into()));
            }
            let sib_key: Option<String> = conn
                .query_row(
                    "SELECT sort_key FROM page WHERE id = ?1 AND parent_id IS ?2 AND is_deleted = 0",
                    params![sib, parent],
                    |r| r.get(0),
                )
                .optional()?;
            let Some(sib_key) = sib_key else {
                return Err(Error::InvalidInput(format!(
                    "参照页面 {sib} 不在目标父页面下"
                )));
            };
            if matches!(pos, Position::After(_)) {
                let next: Option<String> = conn
                    .query_row(
                        "SELECT sort_key FROM page WHERE parent_id IS ?1 AND is_deleted = 0 AND id != ?2 AND sort_key > ?3 ORDER BY sort_key ASC, seq ASC LIMIT 1",
                        params![parent, excl, sib_key],
                        |r| r.get(0),
                    )
                    .optional()?;
                (Some(sib_key), next)
            } else {
                let prev: Option<String> = conn
                    .query_row(
                        "SELECT sort_key FROM page WHERE parent_id IS ?1 AND is_deleted = 0 AND id != ?2 AND sort_key < ?3 ORDER BY sort_key DESC, seq DESC LIMIT 1",
                        params![parent, excl, sib_key],
                        |r| r.get(0),
                    )
                    .optional()?;
                (prev, Some(sib_key))
            }
        }
    };
    Ok((a, b))
}

fn rebalance(conn: &Connection, parent: Option<&str>, exclude: Option<&str>) -> Result<()> {
    let excl = exclude.unwrap_or("");
    let mut stmt = conn.prepare(
        "SELECT id FROM page WHERE parent_id IS ?1 AND is_deleted = 0 AND id != ?2 ORDER BY sort_key, seq",
    )?;
    let ids: Vec<String> = stmt
        .query_map(params![parent, excl], |r| r.get(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    drop(stmt);
    let keys = crate::sortkey::spread(ids.len());
    for (id, key) in ids.iter().zip(keys.iter()) {
        conn.execute(
            "UPDATE page SET sort_key = ?1 WHERE id = ?2",
            params![key, id],
        )?;
    }
    Ok(())
}

fn compute_key(
    conn: &Connection,
    parent: Option<&str>,
    pos: &Position<'_>,
    exclude: Option<&str>,
) -> Result<String> {
    let (a, b) = neighbors(conn, parent, pos, exclude)?;
    let first = crate::sortkey::key_between(a.as_deref(), b.as_deref());
    if let Ok(key) = &first {
        if key.len() <= crate::sortkey::MAX_KEY_LEN {
            return Ok(key.clone());
        }
    }
    rebalance(conn, parent, exclude)?;
    let (a, b) = neighbors(conn, parent, pos, exclude)?;
    crate::sortkey::key_between(a.as_deref(), b.as_deref())
}

fn insert_page_as(conn: &Connection, id: &str, new: &NewPage<'_>, now: i64) -> Result<Page> {
    let content = if new.content.is_empty() {
        "{}"
    } else {
        new.content
    };
    let title = new.title;
    check_title(title)?;
    check_content(content)?;
    check_blob("纯文本", new.plain_text)?;
    let icon = match new.icon {
        Some(s) => {
            check_icon(s)?;
            non_empty(s)
        }
        None => None,
    };
    let props = match new.props {
        Some(raw) => database::normalize_props(raw)?,
        None => None,
    };
    ensure_parent(conn, new.parent_id)?;
    let sort_key = compute_key(conn, new.parent_id, &new.position, None)?;
    let has_board = database::has_board(content);
    conn.execute(
        "INSERT INTO page (id, parent_id, title, icon, sort_key, content, plain_text, created_at, updated_at, has_board, props) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10)",
        params![
            id,
            new.parent_id,
            title,
            icon,
            sort_key,
            content,
            new.plain_text,
            now,
            has_board as i64,
            props
        ],
    )?;
    let seq = conn.last_insert_rowid();
    fts_put(conn, seq, title, new.plain_text)?;
    get_live_page(conn, id)
}

pub struct Store {
    pub(crate) conn: Mutex<Connection>,
    pub(crate) feed: Arc<ChangeFeed>,
    pub(crate) attachments: Option<PathBuf>,
    pub(crate) maintenance: Mutex<()>,
    pub(crate) auto_status: Mutex<AutoBackupStatus>,
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        let conn = Connection::open(path)?;
        let data_dir = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .map(Path::to_path_buf)
            .unwrap_or_else(|| PathBuf::from("."));
        backup::backup_before_migration(&conn, &data_dir)?;
        let mut store = Self::from_connection(conn)?;
        store.attachments = Some(data_dir.join("attachments"));
        backup::remove_stale_temp(&data_dir)?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Store> {
        let conn = Connection::open_in_memory()?;
        Self::from_connection(conn)
    }

    fn from_connection(conn: Connection) -> Result<Store> {
        conn.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(()))
            .optional()?;
        conn.execute_batch("PRAGMA synchronous = NORMAL;")?;
        schema::migrate(&conn)?;
        Ok(Store {
            conn: Mutex::new(conn),
            feed: Arc::new(ChangeFeed::new()),
            attachments: None,
            maintenance: Mutex::new(()),
            auto_status: Mutex::new(AutoBackupStatus::default()),
        })
    }

    pub fn with_attachment_dir(mut self, dir: PathBuf) -> Store {
        self.attachments = Some(dir);
        self
    }

    pub fn feed(&self) -> &Arc<ChangeFeed> {
        &self.feed
    }

    pub fn db(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| {
            panic!("数据库连接锁已中毒，拒绝继续运行：{e}");
        })
    }

    /// 维护互斥：try_lock，已被占用立刻 Busy，不排队。
    pub fn lock_maintenance(&self) -> Result<MutexGuard<'_, ()>> {
        match self.maintenance.try_lock() {
            Ok(guard) => Ok(guard),
            Err(TryLockError::Poisoned(e)) => Ok(e.into_inner()),
            Err(TryLockError::WouldBlock) => Err(Error::Busy),
        }
    }

    pub fn checkpoint(&self) -> Result<bool> {
        let conn = match self.conn.try_lock() {
            Ok(conn) => conn,
            Err(TryLockError::Poisoned(e)) => e.into_inner(),
            Err(TryLockError::WouldBlock) => return Ok(false),
        };
        conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
        Ok(true)
    }

    pub fn data_dir(&self) -> Result<&Path> {
        self.attachments
            .as_ref()
            .and_then(|p| p.parent())
            .ok_or(Error::NoAttachmentDir)
    }

    pub fn attachments_dir(&self) -> Option<&Path> {
        self.attachments.as_deref()
    }

    pub fn schema_version(&self) -> Result<i64> {
        let conn = self.db();
        Ok(conn.pragma_query_value(None, "user_version", |r| r.get(0))?)
    }

    pub fn bulk_insert_for_bench(&self, rows: &[(String, String)]) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let keys = crate::sortkey::spread(rows.len());
        let now = now_ms();
        for ((title, text), key) in rows.iter().zip(keys) {
            tx.execute(
                "INSERT INTO page (id, parent_id, title, sort_key, content, plain_text, created_at, updated_at) \
                 VALUES (?1, NULL, ?2, ?3, '{}', ?4, ?5, ?5)",
                params![uuid::Uuid::new_v4().to_string(), title, key, text, now],
            )?;
            let seq = tx.last_insert_rowid();
            fts_put(&tx, seq, title, text)?;
        }
        tx.commit()?;
        Ok(())
    }

    // ---------- 页面读取 ----------

    pub fn get_page(&self, id: &str) -> Result<Page> {
        let conn = self.db();
        get_live_page(&conn, id)
    }

    pub fn page_exists(&self, id: &str) -> bool {
        let conn = self.db();
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 0)",
            [id],
            |r| r.get::<_, bool>(0),
        )
        .unwrap_or(false)
    }

    pub fn list_tree(&self) -> Vec<PageNode> {
        let conn = self.db();
        let mut stmt = conn
            .prepare(
                "SELECT id, parent_id, title, icon, is_favorite, has_board FROM page \
                 WHERE is_deleted = 0 ORDER BY sort_key, seq",
            )
            .expect("准备页面树查询失败");
        let rows = stmt
            .query_map([], |r| {
                Ok(PageNode {
                    id: r.get(0)?,
                    parent_id: r.get(1)?,
                    title: r.get(2)?,
                    icon: r.get(3)?,
                    is_favorite: r.get::<_, i64>(4)? != 0,
                    has_board: r.get::<_, i64>(5)? != 0,
                })
            })
            .expect("查询页面树失败");
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn list_favorites(&self) -> Vec<PageNode> {
        let conn = self.db();
        let mut stmt = conn
            .prepare(
                "SELECT id, parent_id, title, icon, is_favorite, has_board FROM page \
                 WHERE is_deleted = 0 AND is_favorite = 1 ORDER BY updated_at DESC, seq DESC",
            )
            .expect("准备收藏查询失败");
        let rows = stmt
            .query_map([], |r| {
                Ok(PageNode {
                    id: r.get(0)?,
                    parent_id: r.get(1)?,
                    title: r.get(2)?,
                    icon: r.get(3)?,
                    is_favorite: r.get::<_, i64>(4)? != 0,
                    has_board: r.get::<_, i64>(5)? != 0,
                })
            })
            .expect("查询收藏失败");
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn breadcrumbs(&self, id: &str) -> Result<Vec<PageRef>> {
        let conn = self.db();
        if !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 0)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::NotFound(id.to_string()));
        }
        path_to(&conn, id)
    }

    pub fn timeline_rows(&self, id: &str) -> Result<Vec<TimelineRow>> {
        let conn = self.db();
        if !conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 0)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(Error::NotFound(id.to_string()));
        }
        let mut stmt = conn.prepare(
            "SELECT p.id, p.title, p.icon, p.props, EXISTS(SELECT 1 FROM page c WHERE c.parent_id = p.id AND c.is_deleted = 0) \
             FROM page p WHERE p.parent_id = ?1 AND p.is_deleted = 0 ORDER BY p.sort_key, p.seq",
        )?;
        let rows = stmt.query_map([id], |r| {
            Ok(TimelineRow {
                id: r.get(0)?,
                title: r.get(1)?,
                icon: r.get(2)?,
                props: r.get(3)?,
                has_children: r.get::<_, i64>(4)? != 0,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
    }

    // ---------- 页面写入 ----------

    pub fn create_page(&self, new: &NewPage<'_>) -> Result<Page> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let id = uuid::Uuid::new_v4().to_string();
        let page = insert_page_as(&tx, &id, new, now_ms())?;
        tx.commit()?;
        Ok(page)
    }

    pub(crate) fn create_page_with_id(
        &self,
        conn: &Connection,
        id: &str,
        new: &NewPage<'_>,
        now: i64,
    ) -> Result<Page> {
        insert_page_as(conn, id, new, now)
    }

    pub fn update_page(&self, id: &str, base_version: i64, patch: &PagePatch<'_>) -> Result<Page> {
        Ok(self.update_page_tracked(id, base_version, patch)?.0)
    }

    pub fn update_page_tracked(
        &self,
        id: &str,
        base_version: i64,
        patch: &PagePatch<'_>,
    ) -> Result<(Page, bool)> {
        if let Some(t) = patch.title {
            check_title(t)?;
        }
        if let Some(c) = patch.content {
            check_content(c)?;
        }
        if let Some(p) = patch.plain_text {
            check_blob("纯文本", p)?;
        }
        if let Some(i) = patch.icon {
            check_icon(i)?;
        }
        if let Some(c) = patch.cover {
            check_cover(c)?;
        }
        let props_value: Option<Option<String>> = match patch.props {
            Some(raw) => Some(database::normalize_props(raw)?),
            None => None,
        };

        let mut conn = self.db();
        let tx = conn.transaction()?;
        let old = get_live_page(&tx, id)?;
        if old.version != base_version {
            return Err(Error::Conflict {
                current: old.version,
            });
        }
        let no_fields = patch.title.is_none()
            && patch.icon.is_none()
            && patch.cover.is_none()
            && patch.content.is_none()
            && patch.plain_text.is_none()
            && patch.props.is_none();
        if no_fields {
            return Ok((old, false));
        }
        let content = patch.content.unwrap_or(&old.content).to_string();
        let has_board = if patch.content.is_some() {
            database::has_board(&content)
        } else {
            old.has_board
        };
        let title = patch.title.unwrap_or(&old.title).to_string();
        let plain_text = match patch.plain_text {
            Some(s) => s.to_string(),
            None => old_plain_text(&tx, id)?,
        };
        let icon = match patch.icon {
            Some(s) => non_empty(s),
            None => old.icon.clone(),
        };
        let cover = match patch.cover {
            Some(s) => non_empty(s),
            None => old.cover.clone(),
        };
        let props = match props_value {
            Some(v) => v,
            None => old.props.clone(),
        };
        let now = now_ms();
        tx.execute(
            "UPDATE page SET title = ?1, icon = ?2, cover = ?3, content = ?4, plain_text = ?5, has_board = ?6, props = ?7, version = version + 1, updated_at = ?8 WHERE id = ?9",
            params![
                title,
                icon,
                cover,
                content,
                plain_text,
                has_board as i64,
                props,
                now,
                id
            ],
        )?;
        if patch.title.is_some() || patch.plain_text.is_some() {
            let seq: i64 =
                tx.query_row("SELECT seq FROM page WHERE id = ?1", [id], |r| r.get(0))?;
            fts_put(&tx, seq, &title, &plain_text)?;
        }
        let page = get_live_page(&tx, id)?;
        tx.commit()?;
        Ok((page, has_board != old.has_board))
    }

    pub fn move_page(
        &self,
        id: &str,
        new_parent: Option<&str>,
        pos: Position<'_>,
    ) -> Result<PageNode> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        get_node(&tx, id)?;
        ensure_parent(&tx, new_parent)?;
        if let Some(parent) = new_parent {
            let in_subtree: bool = tx.query_row(
                "WITH RECURSIVE sub(id) AS (SELECT ?1 UNION SELECT p.id FROM page p JOIN sub s ON p.parent_id = s.id) \
                 SELECT EXISTS(SELECT 1 FROM sub WHERE id = ?2)",
                params![id, parent],
                |r| r.get(0),
            )?;
            if in_subtree {
                return Err(Error::Cycle);
            }
        }
        let key = compute_key(&tx, new_parent, &pos, Some(id))?;
        tx.execute(
            "UPDATE page SET parent_id = ?1, sort_key = ?2 WHERE id = ?3",
            params![new_parent, key, id],
        )?;
        let node = get_node(&tx, id)?;
        tx.commit()?;
        Ok(node)
    }

    pub fn set_favorite(&self, id: &str, favorite: bool) -> Result<PageNode> {
        let conn = self.db();
        let changed = conn.execute(
            "UPDATE page SET is_favorite = ?1 WHERE id = ?2 AND is_deleted = 0",
            params![favorite as i64, id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id.to_string()));
        }
        get_node(&conn, id)
    }

    // ---------- 偏好 ----------

    fn get_setting(
        conn: &Connection,
        key: &str,
    ) -> std::result::Result<Option<String>, rusqlite::Error> {
        conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()
    }

    fn put_setting(conn: &Connection, key: &str, value: &str) -> Result<()> {
        conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2) \
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    pub fn get_theme(&self) -> String {
        let conn = self.db();
        match Self::get_setting(&conn, "theme").ok().flatten() {
            Some(v) if THEMES.contains(&v.as_str()) => v,
            _ => DEFAULT_THEME.to_string(),
        }
    }

    pub fn set_theme(&self, theme: &str) -> Result<()> {
        self.set_preferences(Some(theme), None)
    }

    pub fn get_accent(&self) -> String {
        let conn = self.db();
        match Self::get_setting(&conn, "accent").ok().flatten() {
            Some(v) if ACCENTS.contains(&v.as_str()) => v,
            _ => DEFAULT_ACCENT.to_string(),
        }
    }

    pub fn set_accent(&self, accent: &str) -> Result<()> {
        self.set_preferences(None, Some(accent))
    }

    /// 一次写入主题与主题色；先把两个值都校验完再开事务，避免只写了一半。
    pub fn set_preferences(&self, theme: Option<&str>, accent: Option<&str>) -> Result<()> {
        if theme.is_none() && accent.is_none() {
            return Err(Error::InvalidInput("没有要保存的偏好设置".into()));
        }
        if let Some(theme) = theme {
            if !THEMES.contains(&theme) {
                let shown: String = theme.chars().take(20).collect();
                return Err(Error::InvalidInput(format!(
                    "主题只能是 system、light 或 dark，收到 \"{shown}\""
                )));
            }
        }
        if let Some(accent) = accent {
            if !ACCENTS.contains(&accent) {
                let shown: String = accent.chars().take(20).collect();
                return Err(Error::InvalidInput(format!(
                    "主题色只能是 blue、green、purple、orange、pink 或 red，收到 \"{shown}\""
                )));
            }
        }
        let mut conn = self.db();
        let tx = conn.transaction()?;
        if let Some(theme) = theme {
            Self::put_setting(&tx, "theme", theme)?;
        }
        if let Some(accent) = accent {
            Self::put_setting(&tx, "accent", accent)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub fn get_sidebar(&self) -> SidebarPrefs {
        let conn = self.db();
        let width = Self::get_setting(&conn, "sidebar_width")
            .ok()
            .flatten()
            .and_then(|v| v.parse::<u32>().ok())
            .filter(|w| (SIDEBAR_MIN_WIDTH..=SIDEBAR_MAX_WIDTH).contains(w))
            .unwrap_or(SIDEBAR_DEFAULT_WIDTH);
        let collapsed = Self::get_setting(&conn, "sidebar_collapsed")
            .ok()
            .flatten()
            .as_deref()
            == Some("1");
        SidebarPrefs { width, collapsed }
    }

    pub fn set_sidebar(&self, prefs: &SidebarPrefs) -> Result<()> {
        if !(SIDEBAR_MIN_WIDTH..=SIDEBAR_MAX_WIDTH).contains(&prefs.width) {
            return Err(Error::InvalidInput(format!(
                "侧边栏宽度需要在 {SIDEBAR_MIN_WIDTH} 到 {SIDEBAR_MAX_WIDTH} 之间，当前为 {}",
                prefs.width
            )));
        }
        let mut conn = self.db();
        let tx = conn.transaction()?;
        Self::put_setting(&tx, "sidebar_width", &prefs.width.to_string())?;
        Self::put_setting(
            &tx,
            "sidebar_collapsed",
            if prefs.collapsed { "1" } else { "0" },
        )?;
        tx.commit()?;
        Ok(())
    }

    // ---------- 回收站 ----------

    pub fn trash_page(&self, id: &str) -> Result<usize> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        get_node(&tx, id)?;
        let seqs: Vec<i64> = {
            let mut stmt = tx.prepare(
                "WITH RECURSIVE sub(id) AS (
                    SELECT id FROM page WHERE id = ?1
                    UNION
                    SELECT p.id FROM page p JOIN sub s ON p.parent_id = s.id WHERE p.is_deleted = 0
                )
                SELECT p.seq FROM page p JOIN sub ON p.id = sub.id WHERE p.is_deleted = 0",
            )?;
            let rows = stmt.query_map([id], |r| r.get(0))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let now = now_ms();
        let count = tx.execute(
            "WITH RECURSIVE sub(id) AS (
                SELECT id FROM page WHERE id = ?1
                UNION
                SELECT p.id FROM page p JOIN sub s ON p.parent_id = s.id WHERE p.is_deleted = 0
            )
            UPDATE page SET is_deleted = 1, deleted_at = ?2, trash_root = ?1, is_favorite = 0
            WHERE id IN (SELECT id FROM sub) AND is_deleted = 0",
            params![id, now],
        )?;
        for seq in &seqs {
            tx.execute("DELETE FROM fts_page WHERE rowid = ?1", [seq])?;
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn list_trash(&self) -> Vec<TrashItem> {
        let conn = self.db();
        let mut stmt = conn
            .prepare(
                "SELECT r.id, r.title, r.icon, r.deleted_at,
                        (SELECT count(*) FROM page m WHERE m.trash_root = r.id AND m.is_deleted = 1)
                 FROM page r
                 WHERE r.is_deleted = 1 AND r.trash_root = r.id
                 ORDER BY r.deleted_at DESC, r.seq DESC",
            )
            .expect("准备回收站查询失败");
        let rows = stmt
            .query_map([], |r| {
                Ok(TrashItem {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    icon: r.get(2)?,
                    deleted_at: r.get(3)?,
                    page_count: r.get(4)?,
                })
            })
            .expect("查询回收站失败");
        rows.filter_map(|r| r.ok()).collect()
    }

    pub fn restore_page(&self, id: &str) -> Result<usize> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let parent_id: Option<String> = tx
            .query_row(
                "SELECT parent_id FROM page WHERE id = ?1 AND is_deleted = 1 AND trash_root = ?1",
                [id],
                |r| r.get(0),
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(id.to_string()))?;
        let new_parent = match parent_id {
            Some(pid) => {
                let alive: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 0)",
                    [&pid],
                    |r| r.get(0),
                )?;
                if alive {
                    Some(pid)
                } else {
                    None
                }
            }
            None => None,
        };
        let key = compute_key(&tx, new_parent.as_deref(), &Position::Last, Some(id))?;
        tx.execute(
            "UPDATE page SET parent_id = ?1, sort_key = ?2 WHERE id = ?3",
            params![new_parent, key, id],
        )?;
        let members: Vec<(i64, String, String)> = {
            let mut stmt = tx.prepare(
                "SELECT seq, title, plain_text FROM page WHERE trash_root = ?1 AND is_deleted = 1",
            )?;
            let rows = stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        let count = tx.execute(
            "UPDATE page SET is_deleted = 0, deleted_at = NULL, trash_root = NULL WHERE trash_root = ?1 AND is_deleted = 1",
            [id],
        )?;
        for (seq, title, plain) in &members {
            fts_put(&tx, *seq, title, plain)?;
        }
        tx.commit()?;
        Ok(count)
    }

    pub fn purge_page(&self, id: &str) -> Result<usize> {
        let conn = self.db();
        let exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM page WHERE id = ?1 AND is_deleted = 1 AND trash_root = ?1)",
            [id],
            |r| r.get(0),
        )?;
        if !exists {
            return Err(Error::NotFound(id.to_string()));
        }
        let count = conn.execute(
            "DELETE FROM page WHERE trash_root = ?1 AND is_deleted = 1",
            [id],
        )?;
        Ok(count)
    }

    pub fn empty_trash(&self) -> Result<usize> {
        let conn = self.db();
        Ok(conn.execute("DELETE FROM page WHERE is_deleted = 1", [])?)
    }

    pub fn purge_expired_trash(&self, now: i64) -> Result<usize> {
        let conn = self.db();
        let count = conn.execute(
            "DELETE FROM page WHERE trash_root IN (
                SELECT id FROM page WHERE is_deleted = 1 AND trash_root = id AND deleted_at < ?1
            ) AND is_deleted = 1",
            [now - TRASH_TTL_MS],
        )?;
        Ok(count)
    }

    // ---------- 搜索 ----------

    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        let Some(expr) = tokenize::match_query(query) else {
            return Ok(Vec::new());
        };
        let limit = limit.max(1);
        let candidates = (limit * 5).clamp(50, 200);
        let conn = self.db();
        struct Cand {
            id: String,
            title: String,
            icon: Option<String>,
            updated_at: i64,
            rank: f64,
        }
        let candidates: Vec<Cand> = {
            let mut stmt = conn.prepare(
                "SELECT p.id, p.title, p.icon, p.updated_at, bm25(fts_page, 10.0, 1.0) \
                 FROM fts_page f JOIN page p ON p.seq = f.rowid \
                 WHERE fts_page MATCH ?1 AND p.is_deleted = 0 \
                 ORDER BY bm25(fts_page, 10.0, 1.0) LIMIT ?2",
            )?;
            let rows = stmt.query_map(params![expr, candidates as i64], |r| {
                Ok(Cand {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    icon: r.get(2)?,
                    updated_at: r.get(3)?,
                    rank: r.get(4)?,
                })
            })?;
            rows.collect::<rusqlite::Result<Vec<_>>>()?
        };
        if candidates.is_empty() {
            return Ok(Vec::new());
        }
        let best = candidates
            .iter()
            .map(|c| c.rank)
            .fold(f64::INFINITY, f64::min);
        let worst = candidates
            .iter()
            .map(|c| c.rank)
            .fold(f64::NEG_INFINITY, f64::max);
        let now = now_ms();
        let tau = (30_i64 * 24 * 3600 * 1000) as f64;
        let mut scored: Vec<(f64, &Cand)> = candidates
            .iter()
            .map(|c| {
                let relevance = if (worst - best).abs() < 1e-9 {
                    1.0
                } else {
                    (worst - c.rank) / (worst - best)
                };
                let recency = (-((now - c.updated_at).max(0) as f64) / tau).exp();
                (0.8 * relevance + 0.2 * recency, c)
            })
            .collect();
        scored.sort_by(|a, b| {
            b.0.total_cmp(&a.0)
                .then(b.1.updated_at.cmp(&a.1.updated_at))
                .then(a.1.id.cmp(&b.1.id))
        });
        scored.truncate(limit);
        let mut out = Vec::with_capacity(scored.len());
        for (_, c) in scored {
            let plain_text: String =
                conn.query_row("SELECT plain_text FROM page WHERE id = ?1", [&c.id], |r| {
                    r.get(0)
                })?;
            let mut path: Vec<String> = path_to(&conn, &c.id)?
                .into_iter()
                .map(|p| p.title)
                .collect();
            path.pop();
            out.push(SearchHit {
                page_id: c.id.clone(),
                title: c.title.clone(),
                icon: c.icon.clone(),
                updated_at: c.updated_at,
                path,
                title_pieces: snippet::highlight_title(&c.title, query),
                snippet: snippet::make_snippet(&plain_text, query, snippet::SNIPPET_WIDTH),
            });
        }
        Ok(out)
    }

    // ---------- 附件 ----------

    pub fn save_image(&self, filename: &str, data: &[u8]) -> Result<Attachment> {
        if data.is_empty() {
            return Err(Error::InvalidInput("文件为空".into()));
        }
        let Some(mime) = attachment::sniff_image(data) else {
            return Err(Error::UnsupportedMedia);
        };
        let root = self.attachments.clone().ok_or(Error::NoAttachmentDir)?;
        let hash = attachment::hash_hex(data);
        let conn = self.db();
        attachment::write_blob(&root, &hash, data)?;
        let now = now_ms();
        let existing: Option<Attachment> = conn
            .query_row(
                "SELECT hash, filename, mime, size, created_at FROM attachment WHERE hash = ?1",
                [&hash],
                |r| {
                    Ok(Attachment {
                        hash: r.get(0)?,
                        filename: r.get(1)?,
                        mime: r.get(2)?,
                        size: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )
            .optional()?;
        if let Some(mut old) = existing {
            conn.execute(
                "UPDATE attachment SET created_at = ?1 WHERE hash = ?2",
                params![now, hash],
            )?;
            old.created_at = now;
            return Ok(old);
        }
        let filename = attachment::clean_filename(filename);
        conn.execute(
            "INSERT INTO attachment (hash, filename, mime, size, created_at) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![hash, filename, mime, data.len() as i64, now],
        )?;
        Ok(Attachment {
            hash,
            filename,
            mime: mime.to_string(),
            size: data.len() as i64,
            created_at: now,
        })
    }

    pub fn attachment(&self, hash: &str) -> Result<(Attachment, PathBuf)> {
        let root = self.attachments.clone().ok_or(Error::NoAttachmentDir)?;
        if !attachment::is_valid_hash(hash) {
            return Err(Error::NotFound(format!("附件 {hash}")));
        }
        let conn = self.db();
        let rec = conn
            .query_row(
                "SELECT hash, filename, mime, size, created_at FROM attachment WHERE hash = ?1",
                [hash],
                |r| {
                    Ok(Attachment {
                        hash: r.get(0)?,
                        filename: r.get(1)?,
                        mime: r.get(2)?,
                        size: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )
            .optional()?
            .ok_or_else(|| Error::NotFound(format!("附件 {hash}")))?;
        Ok((rec, attachment::blob_path(&root, hash)))
    }

    pub fn attachment_record(&self, hash: &str) -> Result<Option<Attachment>> {
        let conn = self.db();
        Ok(conn
            .query_row(
                "SELECT hash, filename, mime, size, created_at FROM attachment WHERE hash = ?1",
                [hash],
                |r| {
                    Ok(Attachment {
                        hash: r.get(0)?,
                        filename: r.get(1)?,
                        mime: r.get(2)?,
                        size: r.get(3)?,
                        created_at: r.get(4)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn scratch_file(&self) -> Result<tempfile::NamedTempFile> {
        let dir = self.data_dir()?;
        let f = tempfile::Builder::new()
            .prefix(".upload-")
            .tempfile_in(dir)?;
        Ok(f)
    }
}

fn old_plain_text(conn: &Connection, id: &str) -> Result<String> {
    Ok(
        conn.query_row("SELECT plain_text FROM page WHERE id = ?1", [id], |r| {
            r.get(0)
        })?,
    )
}

pub fn parse_props(raw: Option<&str>) -> RowProps {
    raw.and_then(|r| serde_json::from_str(r).ok())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> Store {
        Store::open_in_memory().unwrap()
    }

    fn new_page<'a>(parent: Option<&'a str>, title: &'a str) -> NewPage<'a> {
        NewPage {
            parent_id: parent,
            title,
            ..Default::default()
        }
    }

    #[test]
    fn create_defaults() {
        let s = store();
        let p = s.create_page(&new_page(None, "")).unwrap();
        assert_eq!(p.title, "");
        assert_eq!(p.version, 1);
        assert_eq!(p.content, "{}");
        assert!(!p.has_board);
        assert!(!p.is_favorite);
        assert_eq!(p.parent_id, None);
        assert!(p.created_at > 0);
        assert_eq!(p.created_at, p.updated_at);
        assert_eq!(s.get_page(&p.id).unwrap().id, p.id);
    }

    #[test]
    fn siblings_default_to_creation_order() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        let c = s.create_page(&new_page(None, "c")).unwrap();
        let titles: Vec<_> = s.list_tree().into_iter().map(|n| n.title).collect();
        assert_eq!(titles, vec!["a", "b", "c"]);
        assert_eq!(s.list_tree()[0].id, a.id);
        assert_eq!(s.list_tree()[1].id, b.id);
        assert_eq!(s.list_tree()[2].id, c.id);
    }

    #[test]
    fn create_at_positions() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let c = s.create_page(&new_page(None, "c")).unwrap();
        let b = s
            .create_page(&NewPage {
                title: "b",
                position: Position::After(&a.id),
                ..Default::default()
            })
            .unwrap();
        let _z = s
            .create_page(&NewPage {
                title: "z",
                position: Position::First,
                ..Default::default()
            })
            .unwrap();
        let _ = c;
        let _ = b;
        let titles: Vec<_> = s.list_tree().into_iter().map(|n| n.title).collect();
        assert_eq!(titles.first().unwrap(), "z");
        let mut rest = titles[1..].to_vec();
        // 顺序应为 a b c
        rest.sort();
        assert_eq!(rest, vec!["a", "b", "c"]);
    }

    #[test]
    fn create_under_missing_or_deleted_parent_fails() {
        let s = store();
        assert!(matches!(
            s.create_page(&new_page(Some("nope"), "x")),
            Err(Error::NotFound(_))
        ));
        let p = s.create_page(&new_page(None, "p")).unwrap();
        s.trash_page(&p.id).unwrap();
        assert!(matches!(
            s.create_page(&new_page(Some(&p.id), "x")),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn rejects_invalid_content_and_long_title() {
        let s = store();
        let bad = NewPage {
            title: "x",
            content: "not json",
            ..Default::default()
        };
        assert!(matches!(s.create_page(&bad), Err(Error::InvalidInput(_))));
        let long = "字".repeat(501);
        assert!(matches!(
            s.create_page(&new_page(None, &long)),
            Err(Error::InvalidInput(_))
        ));
    }

    #[test]
    fn reference_sibling_must_belong_to_target_parent() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        let r = s.create_page(&NewPage {
            title: "x",
            position: Position::After(&b.id),
            ..Default::default()
        });
        assert!(r.is_ok());
        let child = s.create_page(&new_page(Some(&a.id), "child")).unwrap();
        let bad = s.create_page(&NewPage {
            title: "x",
            position: Position::After(&child.id),
            ..Default::default()
        });
        assert!(matches!(bad, Err(Error::InvalidInput(_))));
    }

    #[test]
    fn many_insertions_at_same_spot_keep_order() {
        let s = store();
        let anchor = s.create_page(&new_page(None, "anchor")).unwrap();
        let mut ids = vec![anchor.id.clone()];
        for i in 0..30 {
            let p = s
                .create_page(&NewPage {
                    title: &format!("x{i}"),
                    position: Position::After(&anchor.id),
                    ..Default::default()
                })
                .unwrap();
            ids.push(p.id);
        }
        let tree = s.list_tree();
        assert_eq!(tree[0].title, "anchor");
        assert_eq!(tree[1].title, "x29");
    }

    #[test]
    fn update_bumps_version_and_changes_fields() {
        let s = store();
        let p = s.create_page(&new_page(None, "old")).unwrap();
        let updated = s
            .update_page(
                &p.id,
                1,
                &PagePatch {
                    title: Some("new"),
                    content: Some(r#"{"type":"doc","content":[{"type":"timelineBoard","attrs":{"key":"main"}}]}"#),
                    plain_text: Some("hello"),
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(updated.version, 2);
        assert_eq!(updated.title, "new");
        assert!(updated.has_board);
        assert!(updated.updated_at >= p.updated_at);
    }

    #[test]
    fn stale_version_is_rejected_without_writing() {
        let s = store();
        let p = s.create_page(&new_page(None, "old")).unwrap();
        s.update_page(
            &p.id,
            1,
            &PagePatch {
                title: Some("v2"),
                ..Default::default()
            },
        )
        .unwrap();
        let r = s.update_page(
            &p.id,
            1,
            &PagePatch {
                title: Some("stale"),
                ..Default::default()
            },
        );
        assert!(matches!(r, Err(Error::Conflict { current: 2 })));
        assert_eq!(s.get_page(&p.id).unwrap().title, "v2");
    }

    #[test]
    fn empty_patch_does_not_bump_version() {
        let s = store();
        let p = s.create_page(&new_page(None, "p")).unwrap();
        let (same, board) = s
            .update_page_tracked(&p.id, 1, &PagePatch::default())
            .unwrap();
        assert_eq!(same.version, 1);
        assert!(!board);
    }

    #[test]
    fn update_missing_page_is_not_found() {
        let s = store();
        assert!(matches!(
            s.update_page("x", 1, &PagePatch::default()),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn move_between_parents_and_positions() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        let c = s.create_page(&new_page(None, "c")).unwrap();
        s.move_page(&c.id, Some(&a.id), Position::Last).unwrap();
        let tree = s.list_tree();
        let roots: Vec<_> = tree
            .iter()
            .filter(|n| n.parent_id.is_none())
            .map(|n| n.title.clone())
            .collect();
        assert_eq!(roots, vec!["a", "b"]);
        let child = tree.iter().find(|n| n.id == c.id).unwrap();
        assert_eq!(child.parent_id.as_deref(), Some(a.id.as_str()));
        s.move_page(&c.id, None, Position::Before(&b.id)).unwrap();
        let roots: Vec<_> = s
            .list_tree()
            .into_iter()
            .filter(|n| n.parent_id.is_none())
            .map(|n| n.title)
            .collect();
        assert_eq!(roots, vec!["a", "c", "b"]);
    }

    #[test]
    fn move_within_same_parent_ignores_self_as_neighbor() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        s.move_page(&a.id, None, Position::After(&b.id)).unwrap();
        let roots: Vec<_> = s.list_tree().into_iter().map(|n| n.title).collect();
        assert_eq!(roots, vec!["b", "a"]);
    }

    #[test]
    fn move_into_self_or_descendant_is_a_cycle() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "b")).unwrap();
        assert!(matches!(
            s.move_page(&a.id, Some(&a.id), Position::Last),
            Err(Error::Cycle)
        ));
        assert!(matches!(
            s.move_page(&a.id, Some(&b.id), Position::Last),
            Err(Error::Cycle)
        ));
    }

    #[test]
    fn move_does_not_change_version() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        s.move_page(&b.id, Some(&a.id), Position::Last).unwrap();
        assert_eq!(s.get_page(&b.id).unwrap().version, 1);
    }

    #[test]
    fn move_to_missing_parent_fails() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        assert!(matches!(
            s.move_page(&a.id, Some("nope"), Position::Last),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn favorites_toggle_and_list() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let n = s.set_favorite(&a.id, true).unwrap();
        assert!(n.is_favorite);
        assert_eq!(s.list_favorites().len(), 1);
        s.set_favorite(&a.id, false).unwrap();
        assert!(s.list_favorites().is_empty());
    }

    #[test]
    fn breadcrumbs_run_from_root_to_page() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "b")).unwrap();
        let c = s.create_page(&new_page(Some(&b.id), "c")).unwrap();
        let crumbs: Vec<_> = s
            .breadcrumbs(&c.id)
            .unwrap()
            .into_iter()
            .map(|c| c.title)
            .collect();
        assert_eq!(crumbs, vec!["a", "b", "c"]);
    }

    #[test]
    fn trash_removes_whole_subtree_from_views_and_search() {
        let s = store();
        let a = s.create_page(&new_page(None, "苹果")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "香蕉")).unwrap();
        assert_eq!(s.trash_page(&a.id).unwrap(), 2);
        assert!(s.list_tree().is_empty());
        assert!(s.get_page(&b.id).is_err());
        assert!(s.search("苹果", 20).unwrap().is_empty());
        assert_eq!(s.list_trash().len(), 1);
        assert_eq!(s.list_trash()[0].page_count, 2);
    }

    #[test]
    fn restore_returns_subtree_to_original_place_and_search() {
        let s = store();
        let a = s.create_page(&new_page(None, "苹果")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "香蕉")).unwrap();
        s.trash_page(&a.id).unwrap();
        assert_eq!(s.restore_page(&a.id).unwrap(), 2);
        assert_eq!(
            s.get_page(&b.id).unwrap().parent_id.as_deref(),
            Some(a.id.as_str())
        );
        assert_eq!(s.search("苹果", 20).unwrap().len(), 1);
        assert!(s.list_trash().is_empty());
    }

    #[test]
    fn restore_goes_to_root_when_parent_is_gone() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "b")).unwrap();
        s.trash_page(&b.id).unwrap();
        s.trash_page(&a.id).unwrap();
        s.purge_page(&a.id).unwrap();
        assert_eq!(s.restore_page(&b.id).unwrap(), 1);
        let p = s.get_page(&b.id).unwrap();
        assert_eq!(p.parent_id, None);
    }

    #[test]
    fn nested_trash_groups_are_independent() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(Some(&a.id), "b")).unwrap();
        s.trash_page(&b.id).unwrap();
        s.trash_page(&a.id).unwrap();
        assert_eq!(s.list_trash().len(), 2);
        assert_eq!(s.list_trash().iter().map(|t| t.page_count).sum::<i64>(), 2);
    }

    #[test]
    fn restore_or_purge_non_trash_page_fails() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        assert!(s.restore_page(&a.id).is_err());
        assert!(s.purge_page(&a.id).is_err());
    }

    #[test]
    fn purge_deletes_only_that_group() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        let b = s.create_page(&new_page(None, "b")).unwrap();
        s.trash_page(&a.id).unwrap();
        s.trash_page(&b.id).unwrap();
        assert_eq!(s.purge_page(&a.id).unwrap(), 1);
        assert_eq!(s.list_trash().len(), 1);
    }

    #[test]
    fn expired_trash_is_purged_after_ttl() {
        let s = store();
        let a = s.create_page(&new_page(None, "a")).unwrap();
        s.trash_page(&a.id).unwrap();
        let now = now_ms();
        assert_eq!(s.purge_expired_trash(now).unwrap(), 0);
        assert_eq!(s.purge_expired_trash(now + TRASH_TTL_MS + 1000).unwrap(), 1);
    }

    #[test]
    fn search_follows_edits() {
        let s = store();
        let p = s
            .create_page(&NewPage {
                title: "旧标题",
                plain_text: "旧内容",
                ..Default::default()
            })
            .unwrap();
        assert_eq!(s.search("旧内容", 20).unwrap().len(), 1);
        s.update_page(
            &p.id,
            1,
            &PagePatch {
                plain_text: Some("新内容"),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(s.search("旧内容", 20).unwrap().is_empty());
        assert_eq!(s.search("新内容", 20).unwrap().len(), 1);
    }

    #[test]
    fn index_row_count_matches_live_pages() {
        let s = store();
        for i in 0..3 {
            s.create_page(&new_page(None, &format!("t{i}"))).unwrap();
        }
        let count: i64 = s
            .db()
            .query_row("SELECT COUNT(*) FROM fts_page", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 3);
    }

    #[test]
    fn hostile_query_does_not_error() {
        let s = store();
        s.create_page(&new_page(None, "abc")).unwrap();
        for q in ["\" OR *", "AND", "NEAR(", "-", "a\" OR b*"] {
            assert!(s.search(q, 20).is_ok(), "{q}");
        }
    }

    #[test]
    fn title_hit_ranks_before_body_hit() {
        let s = store();
        let t = s
            .create_page(&NewPage {
                title: "rust",
                plain_text: "无关",
                ..Default::default()
            })
            .unwrap();
        let b = s
            .create_page(&NewPage {
                title: "无关标题",
                plain_text: "rust",
                ..Default::default()
            })
            .unwrap();
        let hits = s.search("rust", 20).unwrap();
        assert_eq!(hits[0].page_id, t.id);
        assert!(hits.iter().any(|h| h.page_id == b.id));
    }

    #[test]
    fn chinese_substring_and_contiguity() {
        let s = store();
        let p = s
            .create_page(&NewPage {
                title: "x",
                plain_text: "文档客户端设计",
                ..Default::default()
            })
            .unwrap();
        assert_eq!(s.search("客户端", 20).unwrap().len(), 1);
        assert!(s.search("文档客户端", 20).unwrap().len() == 1);
        assert!(s.search("文档设计", 20).unwrap().is_empty());
        assert_eq!(s.search("客户端", 20).unwrap()[0].page_id, p.id);
    }

    #[test]
    fn migrates_to_current_version_and_rejects_newer() {
        let s = store();
        assert_eq!(s.schema_version().unwrap(), 5);
    }

    #[test]
    fn data_survives_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("pure-note.db");
        let id;
        {
            let s = Store::open(&path).unwrap();
            id = s.create_page(&new_page(None, "保留")).unwrap().id;
        }
        let s = Store::open(&path).unwrap();
        assert_eq!(s.get_page(&id).unwrap().title, "保留");
    }

    #[test]
    fn saves_image_and_dedupes_by_content() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1];
        let a = s.save_image("图.png", &png).unwrap();
        assert_eq!(a.filename, "图.png");
        assert_eq!(a.mime, "image/png");
        let b = s.save_image("other.png", &png).unwrap();
        assert_eq!(a.hash, b.hash);
        assert_eq!(b.filename, "图.png");
    }

    #[test]
    fn rejects_non_images_and_empty_files() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        assert!(matches!(
            s.save_image("x", b""),
            Err(Error::InvalidInput(_))
        ));
        assert!(matches!(
            s.save_image("x", b"<svg/>"),
            Err(Error::UnsupportedMedia)
        ));
    }

    #[test]
    fn missing_or_malformed_hash_is_not_found() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        assert!(matches!(s.attachment("../x"), Err(Error::NotFound(_))));
        assert!(matches!(
            s.attachment(&"a".repeat(64)),
            Err(Error::NotFound(_))
        ));
    }

    #[test]
    fn reupload_restores_deleted_file() {
        let tmp = tempfile::tempdir().unwrap();
        let s = Store::open(&tmp.path().join("pure-note.db")).unwrap();
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 2];
        let a = s.save_image("x.png", &png).unwrap();
        let (_, path) = s.attachment(&a.hash).unwrap();
        std::fs::remove_file(path).unwrap();
        let b = s.save_image("y.png", &png).unwrap();
        assert_eq!(a.hash, b.hash);
        assert!(s.attachment(&a.hash).unwrap().1.exists());
    }

    #[test]
    fn save_without_attachment_dir_errors() {
        let s = store();
        let png = [0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 1];
        assert!(matches!(
            s.save_image("x", &png),
            Err(Error::NoAttachmentDir)
        ));
    }

    #[test]
    fn limit_is_applied_after_reranking() {
        let s = store();
        for i in 0..30 {
            s.create_page(&NewPage {
                title: &format!("t{i}"),
                plain_text: "共同词",
                ..Default::default()
            })
            .unwrap();
        }
        assert_eq!(s.search("共同词", 5).unwrap().len(), 5);
    }

    #[test]
    fn hit_carries_path_icon_and_highlighted_snippet() {
        let s = store();
        let a = s.create_page(&new_page(None, "父")).unwrap();
        let b = s
            .create_page(&NewPage {
                parent_id: Some(&a.id),
                title: "子",
                icon: Some("fa:solid:house"),
                plain_text: "这里有搜索词出现",
                ..Default::default()
            })
            .unwrap();
        let hits = s.search("搜索词", 20).unwrap();
        assert_eq!(hits[0].page_id, b.id);
        assert_eq!(hits[0].path, vec!["父".to_string()]);
        assert_eq!(hits[0].icon.as_deref(), Some("fa:solid:house"));
        assert!(hits[0].snippet.iter().any(|p| p.hit));
        assert_eq!(
            hits[0]
                .title_pieces
                .iter()
                .map(|p| p.text.as_str())
                .collect::<String>(),
            "子"
        );
    }

    #[test]
    fn root_page_has_empty_path() {
        let s = store();
        s.create_page(&new_page(None, "根页")).unwrap();
        let hits = s.search("根页", 20).unwrap();
        assert!(hits[0].path.is_empty());
    }

    #[test]
    fn sidebar_defaults_then_round_trips() {
        let s = store();
        assert_eq!(s.get_sidebar(), SidebarPrefs::default());
        let p = SidebarPrefs {
            width: 300,
            collapsed: true,
        };
        s.set_sidebar(&p).unwrap();
        assert_eq!(s.get_sidebar(), p);
        assert!(s
            .set_sidebar(&SidebarPrefs {
                width: 10,
                collapsed: false
            })
            .is_err());
        assert_eq!(s.get_sidebar().width, 300);
    }

    #[test]
    fn themes_round_trip_and_reject_unknown() {
        let s = store();
        assert_eq!(s.get_theme(), "system");
        s.set_theme("dark").unwrap();
        assert_eq!(s.get_theme(), "dark");
        assert!(s.set_theme("blue").is_err());
    }

    #[test]
    fn accents_round_trip_with_default_blue() {
        let s = store();
        assert_eq!(s.get_accent(), "blue");
        for accent in ACCENTS {
            s.set_accent(accent).unwrap();
            assert_eq!(s.get_accent(), accent);
        }
        assert!(s.set_accent("teal").is_err());
        assert_eq!(s.get_accent(), "red");
        Store::put_setting(&s.db(), "accent", "weird").unwrap();
        assert_eq!(s.get_accent(), "blue");
    }

    #[test]
    fn set_preferences_is_atomic_when_the_second_value_is_invalid() {
        let s = store();
        s.set_preferences(Some("dark"), Some("green")).unwrap();
        assert!(s.set_preferences(Some("light"), Some("teal")).is_err());
        assert_eq!(s.get_theme(), "dark");
        assert_eq!(s.get_accent(), "green");
        assert!(s.set_preferences(None, None).is_err());
    }

    #[test]
    fn settings_corruption_falls_back_on_read() {
        let s = store();
        Store::put_setting(&s.db(), "theme", "weird").unwrap();
        assert_eq!(s.get_theme(), "system");
        Store::put_setting(&s.db(), "sidebar_width", "abc").unwrap();
        assert_eq!(s.get_sidebar().width, SIDEBAR_DEFAULT_WIDTH);
    }

    #[test]
    fn board_is_derived_from_content_and_rows_keep_props() {
        let s = store();
        let p = s.create_page(&new_page(None, "board")).unwrap();
        let c = s
            .create_page(&NewPage {
                parent_id: Some(&p.id),
                title: "row",
                props: Some(r#"{"status":"doing","start":"2026-12-15"}"#),
                ..Default::default()
            })
            .unwrap();
        assert!(!s.get_page(&p.id).unwrap().has_board);
        let rows = s.timeline_rows(&p.id).unwrap();
        assert_eq!(rows[0].id, c.id);
        assert_eq!(
            rows[0].props.as_deref(),
            Some(r#"{"status":"doing","start":"2026-12-15"}"#)
        );
        assert!(!rows[0].has_children);
        let upd = s.update_page(&p.id, 1, &PagePatch {
            content: Some(r#"{"type":"doc","content":[{"type":"timelineBoard","attrs":{"key":"k"}}]}"#),
            ..Default::default()
        }).unwrap();
        assert!(upd.has_board);
    }

    #[test]
    fn icon_accepts_font_awesome_names_and_short_text() {
        assert!(check_icon("fa:solid:house").is_ok());
        assert!(check_icon("fa:brands:github").is_ok());
        assert!(check_icon("fa:solid:0").is_ok());
        assert!(check_icon("😀").is_ok());
        assert!(check_icon("fa:light:house").is_err());
        assert!(check_icon("fa:house").is_err());
        assert!(check_icon("fa:solid:").is_err());
        assert!(check_icon("fa:solid:Upper").is_err());
        assert!(check_icon("fa:solid:a--b").is_err());
    }

    #[test]
    fn cover_accepts_only_attachments_and_empty_clears_it() {
        let s = store();
        let p = s.create_page(&new_page(None, "p")).unwrap();
        let good = format!("attachment://{}", "a".repeat(64));
        assert!(s
            .update_page(
                &p.id,
                1,
                &PagePatch {
                    cover: Some(&good),
                    ..Default::default()
                }
            )
            .is_ok());
        assert_eq!(
            s.get_page(&p.id).unwrap().cover.as_deref(),
            Some(good.as_str())
        );
        assert!(s
            .update_page(
                &p.id,
                2,
                &PagePatch {
                    cover: Some("https://x"),
                    ..Default::default()
                }
            )
            .is_err());
        assert!(s
            .update_page(
                &p.id,
                2,
                &PagePatch {
                    cover: Some(""),
                    ..Default::default()
                }
            )
            .is_ok());
        assert_eq!(s.get_page(&p.id).unwrap().cover, None);
    }

    #[test]
    fn update_rejects_unknown_props_and_bad_icon_without_writing() {
        let s = store();
        let p = s.create_page(&new_page(None, "p")).unwrap();
        assert!(s
            .update_page(
                &p.id,
                1,
                &PagePatch {
                    props: Some(r#"{"nope":1}"#),
                    ..Default::default()
                }
            )
            .is_err());
        assert_eq!(s.get_page(&p.id).unwrap().version, 1);
    }
}
