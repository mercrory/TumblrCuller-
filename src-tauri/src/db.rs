use rusqlite::{Connection, params};
use serde::Serialize;
use std::path::PathBuf;
use std::sync::Mutex;

pub struct Db {
    conn: Mutex<Connection>,
}

#[derive(Serialize, Clone)]
pub struct BlogInfo {
    pub blog_name: String,
    pub added_at: String,
    pub last_fetched_at: Option<String>,
    pub total_posts: i64,
    pub oldest_timestamp: Option<i64>,
    pub unseen_count: i64,
    pub kept_count: i64,
    pub rejected_count: i64,
}

#[derive(Serialize, Clone)]
pub struct CullImage {
    pub id: i64,
    pub blog_name: String,
    pub post_id: i64,
    pub photo_url: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

#[derive(Serialize)]
pub struct Stats {
    pub total: i64,
    pub unseen: i64,
    pub pending: i64,
    pub kept: i64,
    pub rejected: i64,
}

fn db_path() -> PathBuf {
    let mut dir = dirs::config_dir().expect("No config dir");
    dir.push("tumblr-culler");
    std::fs::create_dir_all(&dir).ok();
    dir.push("tumblr_culler.db");
    dir
}

impl Db {
    pub fn open() -> Result<Self, String> {
        let path = db_path();
        let conn = Connection::open(&path).map_err(|e| e.to_string())?;
        conn.execute_batch("PRAGMA journal_mode=WAL;").map_err(|e| e.to_string())?;

        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS blogs (
                blog_name       TEXT PRIMARY KEY,
                added_at        TEXT NOT NULL,
                last_fetched_at TEXT,
                total_posts     INTEGER DEFAULT 0,
                oldest_timestamp INTEGER
            );

            CREATE TABLE IF NOT EXISTS images (
                id         INTEGER PRIMARY KEY AUTOINCREMENT,
                blog_name  TEXT NOT NULL REFERENCES blogs(blog_name) ON DELETE CASCADE,
                post_id    INTEGER NOT NULL,
                photo_url  TEXT NOT NULL,
                width      INTEGER,
                height     INTEGER,
                status     TEXT NOT NULL DEFAULT 'unseen',
                fetched_at TEXT NOT NULL,
                UNIQUE(blog_name, post_id, photo_url)
            );

            CREATE INDEX IF NOT EXISTS idx_images_status ON images(status, blog_name);

            CREATE TABLE IF NOT EXISTS settings (
                key   TEXT PRIMARY KEY,
                value TEXT NOT NULL
            );

            PRAGMA foreign_keys = ON;"
        ).map_err(|e| e.to_string())?;

        // Reset any stale pending images from interrupted sessions
        conn.execute("UPDATE images SET status = 'unseen' WHERE status = 'pending'", [])
            .map_err(|e| e.to_string())?;

        Ok(Db { conn: Mutex::new(conn) })
    }

    pub fn get_setting(&self, key: &str) -> Result<Option<String>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare("SELECT value FROM settings WHERE key = ?1")
            .map_err(|e| e.to_string())?;
        let result = stmt.query_row(params![key], |row| row.get(0)).ok();
        Ok(result)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?1, ?2)",
            params![key, value],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn add_blog(&self, blog_name: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = chrono_now();
        conn.execute(
            "INSERT OR IGNORE INTO blogs (blog_name, added_at) VALUES (?1, ?2)",
            params![blog_name, now],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn remove_blog(&self, blog_name: &str) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM images WHERE blog_name = ?1", params![blog_name])
            .map_err(|e| e.to_string())?;
        conn.execute("DELETE FROM blogs WHERE blog_name = ?1", params![blog_name])
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn list_blogs(&self) -> Result<Vec<BlogInfo>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT b.blog_name, b.added_at, b.last_fetched_at, b.total_posts, b.oldest_timestamp,
                    COALESCE((SELECT COUNT(*) FROM images i WHERE i.blog_name = b.blog_name AND i.status = 'unseen'), 0),
                    COALESCE((SELECT COUNT(*) FROM images i WHERE i.blog_name = b.blog_name AND i.status = 'kept'), 0),
                    COALESCE((SELECT COUNT(*) FROM images i WHERE i.blog_name = b.blog_name AND i.status = 'rejected'), 0)
             FROM blogs b ORDER BY b.added_at DESC"
        ).map_err(|e| e.to_string())?;

        let rows = stmt.query_map([], |row| {
            Ok(BlogInfo {
                blog_name: row.get(0)?,
                added_at: row.get(1)?,
                last_fetched_at: row.get(2)?,
                total_posts: row.get(3)?,
                oldest_timestamp: row.get(4)?,
                unseen_count: row.get(5)?,
                kept_count: row.get(6)?,
                rejected_count: row.get(7)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut blogs = Vec::new();
        for row in rows {
            blogs.push(row.map_err(|e| e.to_string())?);
        }
        Ok(blogs)
    }

    pub fn insert_images(&self, blog_name: &str, images: &[(i64, i64, String, Option<i32>, Option<i32>)]) -> Result<usize, String> {
        let conn = self.conn.lock().unwrap();
        let now = chrono_now();
        let mut count = 0usize;
        for (post_id, _post_timestamp, url, w, h) in images {
            let changed = conn.execute(
                "INSERT OR IGNORE INTO images (blog_name, post_id, photo_url, width, height, fetched_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![blog_name, post_id, url, w, h, now],
            ).map_err(|e| e.to_string())?;
            count += changed;
        }
        Ok(count)
    }

    pub fn update_blog_fetch(&self, blog_name: &str, total_posts: i64, oldest_timestamp: Option<i64>) -> Result<(), String> {
        let conn = self.conn.lock().unwrap();
        let now = chrono_now();
        conn.execute(
            "UPDATE blogs SET last_fetched_at = ?1, total_posts = ?2, oldest_timestamp = ?3 WHERE blog_name = ?4",
            params![now, total_posts, oldest_timestamp, blog_name],
        ).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn load_cull_batch(&self, batch_size: usize) -> Result<Vec<CullImage>, String> {
        let conn = self.conn.lock().unwrap();

        // Reset any stale pending
        conn.execute("UPDATE images SET status = 'unseen' WHERE status = 'pending'", [])
            .map_err(|e| e.to_string())?;

        // Load batch
        let mut stmt = conn.prepare(
            "SELECT id, blog_name, post_id, photo_url, width, height FROM images
             WHERE status = 'unseen'
             ORDER BY fetched_at ASC, id ASC
             LIMIT ?1"
        ).map_err(|e| e.to_string())?;

        let rows = stmt.query_map(params![batch_size as i64], |row| {
            Ok(CullImage {
                id: row.get(0)?,
                blog_name: row.get(1)?,
                post_id: row.get(2)?,
                photo_url: row.get(3)?,
                width: row.get(4)?,
                height: row.get(5)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut batch = Vec::new();
        for row in rows {
            batch.push(row.map_err(|e| e.to_string())?);
        }

        // Mark as pending
        let ids: Vec<i64> = batch.iter().map(|img| img.id).collect();
        if !ids.is_empty() {
            let placeholders: Vec<String> = ids.iter().map(|_| "?".to_string()).collect();
            let sql = format!("UPDATE images SET status = 'pending' WHERE id IN ({})", placeholders.join(","));
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let params: Vec<&dyn rusqlite::types::ToSql> = ids.iter().map(|id| id as &dyn rusqlite::types::ToSql).collect();
            stmt.execute(params.as_slice()).map_err(|e| e.to_string())?;
        }

        Ok(batch)
    }

    pub fn keep_images(&self, ids: &[i64]) -> Result<(), String> {
        if ids.is_empty() { return Ok(()); }
        let conn = self.conn.lock().unwrap();
        let placeholders: Vec<String> = ids.iter().map(|_| "?".to_string()).collect();
        let sql = format!("UPDATE images SET status = 'kept' WHERE id IN ({})", placeholders.join(","));
        let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
        let params: Vec<&dyn rusqlite::types::ToSql> = ids.iter().map(|id| id as &dyn rusqlite::types::ToSql).collect();
        stmt.execute(params.as_slice()).map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn reject_remaining(&self) -> Result<usize, String> {
        let conn = self.conn.lock().unwrap();
        let count = conn.execute("UPDATE images SET status = 'rejected' WHERE status = 'pending'", [])
            .map_err(|e| e.to_string())?;
        Ok(count)
    }

    pub fn get_kept_images_for_download(&self) -> Result<Vec<CullImage>, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT id, blog_name, post_id, photo_url, width, height FROM images WHERE status = 'kept'"
        ).map_err(|e| e.to_string())?;

        let rows = stmt.query_map([], |row| {
            Ok(CullImage {
                id: row.get(0)?,
                blog_name: row.get(1)?,
                post_id: row.get(2)?,
                photo_url: row.get(3)?,
                width: row.get(4)?,
                height: row.get(5)?,
            })
        }).map_err(|e| e.to_string())?;

        let mut images = Vec::new();
        for row in rows {
            images.push(row.map_err(|e| e.to_string())?);
        }
        Ok(images)
    }

    pub fn get_stats(&self) -> Result<Stats, String> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn.prepare(
            "SELECT
                COUNT(*),
                SUM(CASE WHEN status = 'unseen' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status = 'pending' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status = 'kept' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status = 'rejected' THEN 1 ELSE 0 END)
             FROM images"
        ).map_err(|e| e.to_string())?;

        stmt.query_row([], |row| {
            Ok(Stats {
                total: row.get(0)?,
                unseen: row.get::<_, Option<i64>>(1)?.unwrap_or(0),
                pending: row.get::<_, Option<i64>>(2)?.unwrap_or(0),
                kept: row.get::<_, Option<i64>>(3)?.unwrap_or(0),
                rejected: row.get::<_, Option<i64>>(4)?.unwrap_or(0),
            })
        }).map_err(|e| e.to_string())
    }
}

fn chrono_now() -> String {
    // Simple ISO 8601 timestamp without chrono crate
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    // Return unix timestamp as string - good enough for ordering
    now.to_string()
}
