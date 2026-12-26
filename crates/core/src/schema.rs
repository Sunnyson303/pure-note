//! 版本化迁移：SCHEMA_VERSION = 5，迁移只追加、不修改已发布的 SQL。
//!
//! 版本号存在 PRAGMA user_version。每个迁移在自己的事务里执行 SQL 和可选的
//! Rust 后处理，然后写 user_version。迁移中途失败停在上一个版本。

use rusqlite::{Connection, Result as SqlResult};

use crate::{database, error::Result, tokenize};

pub const SCHEMA_VERSION: i64 = 5;

pub struct Migration {
    pub sql: &'static str,
    pub post: Option<fn(&Connection) -> Result<()>>,
}

pub static MIGRATIONS: &[Migration] = &[
    Migration {
        sql: r#"
CREATE TABLE page (
    id          TEXT PRIMARY KEY,
    parent_id   TEXT REFERENCES page(id),
    title       TEXT NOT NULL DEFAULT '',
    icon        TEXT,
    cover       TEXT,
    sort_key    TEXT NOT NULL DEFAULT '',
    version     INTEGER NOT NULL DEFAULT 1,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_deleted  INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER,
    content     TEXT NOT NULL DEFAULT '{}',
    plain_text  TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
CREATE INDEX idx_page_parent ON page(parent_id, sort_key);
CREATE TABLE setting (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE VIRTUAL TABLE fts_page USING fts5(
    page_id UNINDEXED,
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);
"#,
        post: None,
    },
    Migration {
        sql: r#"
CREATE TABLE page_v2 (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    id          TEXT NOT NULL UNIQUE,
    parent_id   TEXT,
    title       TEXT NOT NULL DEFAULT '',
    icon        TEXT,
    cover       TEXT,
    sort_key    TEXT NOT NULL DEFAULT '',
    version     INTEGER NOT NULL DEFAULT 1,
    is_favorite INTEGER NOT NULL DEFAULT 0,
    is_deleted  INTEGER NOT NULL DEFAULT 0,
    deleted_at  INTEGER,
    trash_root  TEXT,
    content     TEXT NOT NULL DEFAULT '{}',
    plain_text  TEXT NOT NULL DEFAULT '',
    created_at  INTEGER NOT NULL,
    updated_at  INTEGER NOT NULL
);
INSERT INTO page_v2 (id, parent_id, title, icon, cover, sort_key, version, is_favorite,
                     is_deleted, deleted_at, content, plain_text, created_at, updated_at)
SELECT id, parent_id, title, icon, cover, sort_key, version, is_favorite,
       is_deleted, deleted_at, content, plain_text, created_at, updated_at
FROM page;
DROP TABLE page;
ALTER TABLE page_v2 RENAME TO page;
CREATE INDEX idx_page_parent ON page(parent_id, is_deleted, sort_key);
CREATE INDEX idx_page_trash ON page(trash_root);
DROP TABLE fts_page;
CREATE VIRTUAL TABLE fts_page USING fts5(
    title,
    body,
    tokenize = 'unicode61 remove_diacritics 2'
);
"#,
        post: Some(reindex_all),
    },
    Migration {
        sql: r#"
CREATE TABLE attachment (
    hash        TEXT PRIMARY KEY,
    filename    TEXT NOT NULL,
    mime        TEXT NOT NULL,
    size        INTEGER NOT NULL,
    created_at  INTEGER NOT NULL
);
"#,
        post: None,
    },
    Migration {
        sql: r#"
ALTER TABLE page ADD COLUMN db TEXT;
ALTER TABLE page ADD COLUMN props TEXT;
"#,
        post: None,
    },
    Migration {
        sql: r#"
ALTER TABLE page ADD COLUMN has_board INTEGER NOT NULL DEFAULT 0;
"#,
        post: Some(boards_from_db),
    },
];

fn fts_put(conn: &Connection, seq: i64, title: &str, body: &str) -> Result<()> {
    conn.execute("DELETE FROM fts_page WHERE rowid = ?1", [seq])?;
    conn.execute(
        "INSERT INTO fts_page (rowid, title, body) VALUES (?1, ?2, ?3)",
        rusqlite::params![seq, tokenize::index_text(title), tokenize::index_text(body)],
    )?;
    Ok(())
}

/// V2 后处理：按新结构全量重建全文索引。
fn reindex_all(conn: &Connection) -> Result<()> {
    let rows: Vec<(i64, String, String)> = {
        let mut stmt =
            conn.prepare("SELECT seq, title, plain_text FROM page WHERE is_deleted = 0")?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
        mapped.collect::<SqlResult<Vec<_>>>()?
    };
    for (seq, title, body) in rows {
        fts_put(conn, seq, &title, &body)?;
    }
    Ok(())
}

/// V5 后处理：旧版"时间线页面"（db 非空）在正文最前面补一个看板块，
/// 版本加 1，避免基于旧版本的草稿静默覆盖看板；再按正文重算 has_board。
fn boards_from_db(conn: &Connection) -> Result<()> {
    let rows: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT seq, content FROM page WHERE db IS NOT NULL")?;
        let mapped = stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        mapped.collect::<SqlResult<Vec<_>>>()?
    };
    for (seq, content) in rows {
        let new_content = if database::has_board(&content) {
            content
        } else {
            database::prepend_board(&content)
        };
        conn.execute(
            "UPDATE page SET content = ?1, version = version + 1 WHERE seq = ?2",
            rusqlite::params![new_content, seq],
        )?;
    }
    let has_boards: Vec<i64> = {
        let mut stmt =
            conn.prepare("SELECT seq, content FROM page WHERE content LIKE '%timelineBoard%'")?;
        let mapped = stmt.query_map([], |r| {
            let seq: i64 = r.get(0)?;
            let content: String = r.get(1)?;
            Ok((seq, content))
        })?;
        let mut out = Vec::new();
        for row in mapped {
            let (seq, content) = row?;
            if database::has_board(&content) {
                out.push(seq);
            }
        }
        out
    };
    for seq in has_boards {
        conn.execute("UPDATE page SET has_board = 1 WHERE seq = ?1", [seq])?;
    }
    conn.execute_batch("ALTER TABLE page DROP COLUMN db;")?;
    Ok(())
}

/// 按 PRAGMA user_version 逐版迁移。版本过高返回 SchemaTooNew。
pub fn migrate(conn: &Connection) -> Result<()> {
    debug_assert_eq!(MIGRATIONS.len() as i64, SCHEMA_VERSION);
    let found: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
    if found > SCHEMA_VERSION {
        return Err(crate::error::Error::SchemaTooNew {
            found,
            supported: SCHEMA_VERSION,
        });
    }
    for (i, migration) in MIGRATIONS.iter().enumerate() {
        let target = i as i64 + 1;
        if target <= found {
            continue;
        }
        let tx = conn.unchecked_transaction()?;
        tx.execute_batch(migration.sql)?;
        if let Some(post) = migration.post {
            post(&tx)?;
        }
        tx.pragma_update(None, "user_version", target)?;
        tx.commit()?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNTER: AtomicUsize = AtomicUsize::new(0);

    fn memory() -> Connection {
        Connection::open_in_memory().unwrap()
    }

    fn seed_v1(conn: &Connection) {
        conn.execute_batch(MIGRATIONS[0].sql).unwrap();
        conn.execute_batch(
            r#"
INSERT INTO page (id, parent_id, title, sort_key, version, content, plain_text, created_at, updated_at)
VALUES ('p1', NULL, '标题', 'V', 3, '{"type":"doc","content":[{"type":"paragraph","content":[{"type":"text","text":"正文"}]}]}', '正文', 1, 1);
INSERT INTO fts_page (page_id, title, body) VALUES ('p1', '标题', '正文');
INSERT INTO page (id, parent_id, title, sort_key, version, is_deleted, content, plain_text, created_at, updated_at)
VALUES ('p2', NULL, '删除的', 'W', 1, 1, '{}', '', 1, 1);
PRAGMA user_version = 1;
"#,
        )
        .unwrap();
    }

    #[test]
    fn upgrades_v1_database_keeping_data_and_search() {
        let conn = memory();
        seed_v1(&conn);
        migrate(&conn).unwrap();
        let found: i64 = conn
            .pragma_query_value(None, "user_version", |r| r.get(0))
            .unwrap();
        assert_eq!(found, SCHEMA_VERSION);
        let title: String = conn
            .query_row("SELECT title FROM page WHERE id='p1'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(title, "标题");
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM fts_page", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
        // 旧已删除行没有 trash_root。
        let tr: Option<String> = conn
            .query_row("SELECT trash_root FROM page WHERE id='p2'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(tr, None);
        // db 列在 V5 被删掉。
        let has_db = conn.prepare("SELECT db FROM page").is_ok();
        assert!(!has_db);
    }

    #[test]
    fn v4_timeline_pages_get_a_board_block() {
        let conn = memory();
        seed_v1(&conn);
        // 只跑到 V4（V1 已由 seed_v1 建立）。
        for (i, m) in MIGRATIONS.iter().enumerate().take(4).skip(1) {
            let tx = conn.unchecked_transaction().unwrap();
            tx.execute_batch(m.sql).unwrap();
            if let Some(post) = m.post {
                post(&tx).unwrap();
            }
            tx.pragma_update(None, "user_version", i as i64 + 1)
                .unwrap();
            tx.commit().unwrap();
        }
        conn.execute(
            "UPDATE page SET db = '{\"view\":\"timeline\"}' WHERE id = 'p1'",
            [],
        )
        .unwrap();
        migrate(&conn).unwrap();
        let content: String = conn
            .query_row("SELECT content FROM page WHERE id='p1'", [], |r| r.get(0))
            .unwrap();
        assert!(database::has_board(&content));
        let (version, has_board): (i64, i64) = conn
            .query_row(
                "SELECT version, has_board FROM page WHERE id='p1'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(version, 4);
        assert_eq!(has_board, 1);
        // 没有 db 的普通页面不受影响。
        let v2: i64 = conn
            .query_row("SELECT version FROM page WHERE id='p2'", [], |r| r.get(0))
            .unwrap();
        assert_eq!(v2, 1);
    }

    #[test]
    fn migrate_is_idempotent() {
        let conn = memory();
        seed_v1(&conn);
        migrate(&conn).unwrap();
        migrate(&conn).unwrap();
        let counter = COUNTER.fetch_add(1, Ordering::SeqCst);
        assert!(counter < 100);
        let n: i64 = conn
            .query_row("SELECT COUNT(*) FROM fts_page", [], |r| r.get(0))
            .unwrap();
        assert_eq!(n, 1);
    }

    #[test]
    fn newer_schema_is_rejected() {
        let conn = memory();
        conn.pragma_update(None, "user_version", 99).unwrap();
        assert!(matches!(
            migrate(&conn),
            Err(crate::error::Error::SchemaTooNew { found: 99, .. })
        ));
    }
}
