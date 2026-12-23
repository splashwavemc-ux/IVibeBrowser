use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, OsRng, rand_core::RngCore},
};
use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::Connection;
use serde_json::{Value, json};
use std::time::{SystemTime, UNIX_EPOCH};
use zeroize::Zeroizing;

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

/// Одна запись журнала посещений: (id, url, метка времени в мс).
pub type HistRow = (i64, String, i64);

enum DbWrite {
    Save(String, String),
}

pub struct Db {
    conn: Connection,
    tx: Option<std::sync::mpsc::Sender<DbWrite>>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl Db {
    pub fn new() -> Result<Self> {
        let root = dirs::data_local_dir()
            .ok_or_else(|| anyhow!("No data directory"))?
            .join("SplashWaveMC");
        std::fs::create_dir_all(&root)?;
        let path = root.join("profiles.sqlite");
        let db = Connection::open(&path)?;
        db.execute_batch(
            "PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000; PRAGMA cache_size=-2000;\
             CREATE TABLE IF NOT EXISTS profiles(id TEXT PRIMARY KEY, state TEXT NOT NULL);\
             CREATE TABLE IF NOT EXISTS history(id INTEGER PRIMARY KEY AUTOINCREMENT, profile TEXT NOT NULL, url TEXT NOT NULL, ts INTEGER NOT NULL);\
             CREATE INDEX IF NOT EXISTS idx_history_profile ON history(profile, id DESC);",
        )?;
        // Фоновая запись full-state в SQLite: save() вызывается с
        // потока цикла событий на каждое изменение состояния фронта
        // (Telegram Web меняет title/метаданные часто) — синхронная
        // запись блокировала UI и давала микрозаморозки SPA.
        let writer = Connection::open(&path)?;
        writer.execute_batch("PRAGMA journal_mode=WAL; PRAGMA busy_timeout=5000; PRAGMA cache_size=-2000;")?;
        let (tx, rx) = std::sync::mpsc::channel::<DbWrite>();
        let worker = std::thread::spawn(move || {
            while let Ok(DbWrite::Save(id, data)) = rx.recv() {
                let _ = writer.execute(
                    "INSERT OR REPLACE INTO profiles VALUES(?,?)",
                    [&id, &data],
                );
            }
        });
        Ok(Self {
            conn: db,
            tx: Some(tx),
            worker: Some(worker),
        })
    }
    pub fn load(&self, id: &str) -> String {
        self.conn
            .query_row("SELECT state FROM profiles WHERE id=?", [id], |r| r.get(0))
            .unwrap_or_else(|_| "{}".into())
    }
    pub fn save(&self, id: &str, data: &str) -> Result<()> {
        // Неблокирующая постановка в очередь фонового писателя:
        // поток событий WebView2/UI никогда не ждёт SQLite.
        match &self.tx {
            Some(tx) => {
                tx.send(DbWrite::Save(id.to_owned(), data.to_owned()))
                    .map_err(|_| anyhow!("db writer closed"))?;
                Ok(())
            }
            None => {
                self.conn
                    .execute("INSERT OR REPLACE INTO profiles VALUES(?,?)", [id, data])?;
                Ok(())
            }
        }
    }
    /// Удалить перетаскиваемый PNG-объект стартовой страницы: очистить
    /// его путь (data URL — ключ `png`) и сбросить координаты к
    /// дефолтным (`x`=10, `y`=20, как в начальном состоянии фронта)
    /// в JSON-состоянии профиля в SQLite.
    pub fn clear_png_sticker(&self, profile: &str) -> Result<()> {
        let mut state: Value =
            serde_json::from_str(&self.load(profile)).unwrap_or_else(|_| json!({}));
        if let Some(obj) = state.as_object_mut() {
            obj.insert("png".into(), json!(""));
            obj.insert("x".into(), json!(10));
            obj.insert("y".into(), json!(20));
        }
        self.save(profile, &state.to_string())
    }
    /// Последние 1500 посещений профиля, от новых к старым.
    pub fn history(&self, profile: &str) -> Vec<HistRow> {
        let Ok(mut stmt) = self.conn.prepare(
            "SELECT id, url, ts FROM history WHERE profile=? ORDER BY id DESC LIMIT 1500",
        ) else {
            return Vec::new();
        };
        let Ok(rows) = stmt.query_map([profile], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?))
        }) else {
            return Vec::new();
        };
        rows.filter_map(Result::ok).collect()
    }
    /// Добавляет посещение и возвращает (id, ts). Хранит не более 1500 строк на профиль.
    pub fn add_history(&self, profile: &str, url: &str) -> Result<(i64, i64)> {
        let ts = now_ms();
        self.conn.execute(
            "INSERT INTO history(profile, url, ts) VALUES(?,?,?)",
            (profile, url, ts),
        )?;
        let id = self.conn.last_insert_rowid();
        self.conn.execute(
            "DELETE FROM history WHERE profile=?1 AND id NOT IN \
             (SELECT id FROM history WHERE profile=?1 ORDER BY id DESC LIMIT 1500)",
            [profile],
        )?;
        Ok((id, ts))
    }
    /// Удаляет одну запись журнала.
    pub fn delete_history(&self, profile: &str, id: i64) -> Result<()> {
        self.conn
            .execute("DELETE FROM history WHERE profile=? AND id=?", (profile, id))?;
        Ok(())
    }
    /// Очищает весь журнал профиля: DELETE FROM history.
    pub fn clear_history(&self, profile: &str) -> Result<()> {
        self.conn
            .execute("DELETE FROM history WHERE profile=?", [profile])?;
        Ok(())
    }
    /// Удаляет записи с ts >= cutoff (мс) — для очистки «за последний час/сутки».
    pub fn clear_history_from(&self, profile: &str, cutoff: i64) -> Result<()> {
        self.conn.execute(
            "DELETE FROM history WHERE profile=? AND ts>=?",
            (profile, cutoff),
        )?;
        Ok(())
    }
    /// Переносит историю из старого JSON-состояния профиля в таблицу history
    /// (только если таблица ещё пуста), вырезает ключ "history" из состояния
    /// и возвращает актуальный журнал профиля.
    pub fn take_history(&self, profile: &str, state: &mut Value) -> Vec<HistRow> {
        let count: i64 = self
            .conn
            .query_row(
                "SELECT COUNT(*) FROM history WHERE profile=?",
                [profile],
                |r| r.get(0),
            )
            .unwrap_or(0);
        if count == 0 {
            let legacy: Vec<(String, i64)> = state
                .get("history")
                .and_then(Value::as_array)
                .map(|arr| {
                    arr.iter()
                        .filter_map(|e| {
                            if let Some(a) = e.as_array() {
                                // Старый формат: [url, "ts"]
                                Some((
                                    a.first()?.as_str()?.to_owned(),
                                    a.get(1)
                                        .and_then(|v| {
                                            v.as_str()
                                                .and_then(|s| s.parse::<i64>().ok())
                                                .or_else(|| v.as_i64())
                                        })
                                        .unwrap_or(0),
                                ))
                            } else {
                                // Новый формат: {"url": ..., "ts": ...}
                                Some((
                                    e.get("url")?.as_str()?.to_owned(),
                                    e.get("ts").and_then(Value::as_i64).unwrap_or(0),
                                ))
                            }
                        })
                        .collect()
                })
                .unwrap_or_default();
            // В старом массиве записи шли от новых к старым — вставляем наоборот.
            for (url, ts) in legacy.iter().rev() {
                let _ = self.conn.execute(
                    "INSERT INTO history(profile, url, ts) VALUES(?,?,?)",
                    (profile, url, ts),
                );
            }
        }
        if let Some(obj) = state.as_object_mut() {
            obj.remove("history");
        }
        self.history(profile)
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        self.tx.take();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}

pub fn hist_json(rows: &[HistRow]) -> Value {
    let v: Vec<Value> = rows
        .iter()
        .map(|(id, url, ts)| json!({"id": id, "url": url, "ts": ts}))
        .collect();
    json!(v)
}

pub fn crypt(password: &str, data: &str, lock: bool) -> Result<String> {
    let err = || anyhow!("Не удалось открыть хранилище");
    let mut bytes = if lock {
        let mut b = vec![0; 28];
        OsRng.fill_bytes(&mut b);
        b
    } else {
        STANDARD.decode(data)?
    };
    if bytes.len() < 28 {
        return Err(err());
    }
    let mut key = Zeroizing::new([0u8; 32]);
    argon2::Argon2::default()
        .hash_password_into(password.as_bytes(), &bytes[..16], &mut *key)
        .map_err(|_| err())?;
    let cipher = Aes256Gcm::new_from_slice(&*key).map_err(|_| err())?;
    let nonce = Nonce::from_slice(&bytes[16..28]);
    if lock {
        let encrypted = cipher.encrypt(nonce, data.as_bytes()).map_err(|_| err())?;
        bytes.extend(encrypted);
        Ok(STANDARD.encode(bytes))
    } else {
        Ok(String::from_utf8(
            cipher.decrypt(nonce, &bytes[28..]).map_err(|_| err())?,
        )?)
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn roundtrip() {
        let s = super::crypt("long passphrase", "Пример", true).unwrap();
        assert_eq!(
            super::crypt("long passphrase", &s, false).unwrap(),
            "Пример"
        );
        assert!(super::crypt("other", &s, false).is_err());
    }
}
