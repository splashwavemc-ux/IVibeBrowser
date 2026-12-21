use aes_gcm::{
    Aes256Gcm, KeyInit, Nonce,
    aead::{Aead, OsRng, rand_core::RngCore},
};
use anyhow::{Result, anyhow};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::Connection;
use zeroize::Zeroizing;

pub struct Db(Connection);
impl Db {
    pub fn new() -> Result<Self> {
        let root = dirs::data_local_dir()
            .ok_or_else(|| anyhow!("No data directory"))?
            .join("Orbit");
        std::fs::create_dir_all(&root)?;
        let db = Connection::open(root.join("profiles.sqlite"))?;
        db.execute_batch("PRAGMA journal_mode=WAL; CREATE TABLE IF NOT EXISTS profiles(id TEXT PRIMARY KEY, state TEXT NOT NULL);")?;
        Ok(Self(db))
    }
    pub fn load(&self, id: &str) -> String {
        self.0
            .query_row("SELECT state FROM profiles WHERE id=?", [id], |r| r.get(0))
            .unwrap_or_else(|_| "{}".into())
    }
    pub fn save(&self, id: &str, data: &str) -> Result<()> {
        self.0
            .execute("INSERT OR REPLACE INTO profiles VALUES(?,?)", [id, data])?;
        Ok(())
    }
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
