#![forbid(unsafe_code)]
//! Local vault. Keys are provisioned outside SQLite. No plaintext fallback.
use enhance_engine::ledger::{Flow, History, Snapshot};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{de::DeserializeOwned, Serialize};
use std::{fmt::Write, path::Path, time::Duration};
use zeroize::Zeroizing;

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum VaultError {
    Key,
    Locked,
    Unsupported,
    Store,
    Conflict,
    Missing,
}
type Result<T> = std::result::Result<T, VaultError>;
impl From<rusqlite::Error> for VaultError {
    fn from(_: rusqlite::Error) -> Self {
        Self::Store
    }
}
impl From<serde_json::Error> for VaultError {
    fn from(_: serde_json::Error) -> Self {
        Self::Store
    }
}

pub struct Vault {
    db: Connection,
    key: Zeroizing<Vec<u8>>,
}

fn connect(path: &Path, key: &[u8]) -> Result<Connection> {
    if key.len() != 32 {
        return Err(VaultError::Key);
    }
    let db = Connection::open(path)?;
    let mut pragma = Zeroizing::new(String::from("PRAGMA key = \"x'"));
    for b in key {
        write!(pragma, "{b:02x}").map_err(|_| VaultError::Key)?;
    }
    pragma.push_str("'\";");
    db.execute_batch(&pragma)?;
    let cipher: String = db
        .query_row("PRAGMA cipher_version", [], |r| r.get(0))
        .map_err(|_| VaultError::Unsupported)?;
    if cipher.is_empty() {
        return Err(VaultError::Unsupported);
    }
    db.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
        .map_err(|_| VaultError::Locked)?;
    db.execute_batch("PRAGMA cipher_memory_security=ON; PRAGMA temp_store=MEMORY; PRAGMA foreign_keys=ON; PRAGMA secure_delete=ON;")?;
    Ok(db)
}

pub fn data_dir() -> Result<std::path::PathBuf> {
    enhance_platform::data_dir().map_err(|_| VaultError::Store)
}

impl Vault {
    pub fn system() -> Result<Self> {
        let root = data_dir()?;
        let lock = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(root.join("vault.lock"))
            .map_err(|_| VaultError::Store)?;
        lock.try_lock().map_err(|_| VaultError::Locked)?;
        let path = root.join("portfolio.db");
        let exists = path.try_exists().map_err(|_| VaultError::Store)?;
        let key = enhance_platform::vault_key(exists).map_err(|_| VaultError::Key)?;
        Self::open(&path, key)
    }

    pub fn open(path: &Path, key: Zeroizing<Vec<u8>>) -> Result<Self> {
        let mut db = connect(path, &key)?;
        let tx = db.transaction()?;
        let version: i64 = tx.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        match version{
            0=>tx.execute_batch("
                CREATE TABLE frames (
                    profile TEXT NOT NULL, stamp INTEGER NOT NULL, snapshot BLOB NOT NULL, flows BLOB,
                    PRIMARY KEY (profile,stamp)
                ) WITHOUT ROWID;
                CREATE TABLE records (
                    profile TEXT NOT NULL, namespace TEXT NOT NULL, name TEXT NOT NULL, value BLOB NOT NULL,
                    PRIMARY KEY(profile,namespace,name)
                ) WITHOUT ROWID;
                PRAGMA user_version=1;
            ")?,
            1=>(),
            _=>return Err(VaultError::Unsupported),
        }
        tx.commit()?;
        Ok(Self { db, key })
    }

    pub fn second_connection(&self) -> Result<Self> {
        let path = self.db.path().ok_or(VaultError::Missing)?;
        Self::open(Path::new(path), self.key.clone())
    }

    pub fn append(
        &mut self,
        profile: &str,
        snapshot: &Snapshot,
        flows: Option<&[Flow]>,
    ) -> Result<()> {
        let tx = self
            .db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        let last: Option<i64> = tx.query_row(
            "SELECT max(stamp) FROM frames WHERE profile=?",
            [profile],
            |r| r.get(0),
        )?;
        if profile.is_empty()
            || last.is_some_and(|at| snapshot.at <= at)
            || flows.is_some_and(|book| {
                book.iter()
                    .any(|f| f.at > snapshot.at || last.is_some_and(|at| f.at <= at))
            })
        {
            return Err(VaultError::Conflict);
        }
        tx.execute(
            "INSERT INTO frames VALUES(?,?,?,?)",
            params![
                profile,
                snapshot.at,
                serde_json::to_vec(snapshot)?,
                flows.map(serde_json::to_vec).transpose()?
            ],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn history(&self, profile: &str) -> Result<History> {
        let mut stmt = self
            .db
            .prepare("SELECT snapshot,flows FROM frames WHERE profile=? ORDER BY stamp")?;
        let mut rows = stmt.query([profile])?;
        let mut history = History::default();
        let mut flows = Vec::new();
        while let Some(r) = rows.next()? {
            let snapshot: Snapshot = serde_json::from_slice(&r.get::<_, Vec<u8>>(0)?)?;
            if let Some(data) = r.get::<_, Option<Vec<u8>>>(1)? {
                flows.extend(serde_json::from_slice::<Vec<Flow>>(&data)?);
            } else {
                history.missing_book_at.push(snapshot.at);
            }
            history.append(snapshot).map_err(|_| VaultError::Conflict)?;
        }
        history.book = Some(flows);
        history.last_visit = self.get(profile, "visits", "previous")?;
        history.last_close = self.get(profile, "visits", "close")?;
        Ok(history)
    }

    pub fn put<T: Serialize + ?Sized>(
        &self,
        profile: &str,
        namespace: &str,
        name: &str,
        value: &T,
    ) -> Result<()> {
        self.db.execute("INSERT INTO records VALUES(?,?,?,?) ON CONFLICT(profile,namespace,name) DO UPDATE SET value=excluded.value",
            params![profile,namespace,name,serde_json::to_vec(value)?])?;
        Ok(())
    }

    pub fn get<T: DeserializeOwned>(
        &self,
        profile: &str,
        namespace: &str,
        name: &str,
    ) -> Result<Option<T>> {
        let bytes: Option<Vec<u8>> = self
            .db
            .query_row(
                "SELECT value FROM records WHERE profile=? AND namespace=? AND name=?",
                params![profile, namespace, name],
                |r| r.get(0),
            )
            .optional()?;
        Ok(bytes.map(|b| serde_json::from_slice(&b)).transpose()?)
    }

    pub fn remove(&self, profile: &str, namespace: &str, name: &str) -> Result<()> {
        self.db.execute(
            "DELETE FROM records WHERE profile=? AND namespace=? AND name=?",
            params![profile, namespace, name],
        )?;
        Ok(())
    }

    /// Restore only a backup selected by the application. Keep the original copy intact.
    /// SQLite commits the replacement atomically. Prepare a private, keyed staging
    /// database first so restored preferences can never silently reactivate cloud calls.
    pub fn recover(&mut self, source: &Path, safety: &Path) -> Result<()> {
        if !source.symlink_metadata().is_ok_and(|m| m.is_file()) {
            return Err(VaultError::Missing);
        }
        let input = connect(source, &self.key)?;
        let status: String = input.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        let version: i64 = input.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if status != "ok" || version != 1 {
            return Err(VaultError::Unsupported);
        }
        let mut stage = connect(Path::new(":memory:"), &self.key)?;
        rusqlite::backup::Backup::new(&input, &mut stage)?.run_to_completion(
            128,
            Duration::from_millis(2),
            None,
        )?;
        stage.execute("DELETE FROM records WHERE (namespace='assistant' AND name='enabled') OR namespace='restore'",[])?;
        stage.query_row(
            "SELECT count(*) FROM frames WHERE stamp IS NULL",
            [],
            |_| Ok(()),
        )?;
        self.backup(safety)?;
        rusqlite::backup::Backup::new(&stage, &mut self.db)?.run_to_completion(
            128,
            Duration::from_millis(2),
            None,
        )?;
        Ok(())
    }

    /// Online copy into a separate keyed database. Never overwrite an existing file.
    pub fn backup(&self, path: &Path) -> Result<()> {
        std::fs::File::create_new(path).map_err(|_| VaultError::Conflict)?;
        let mut dest = connect(path, &self.key)?;
        {
            let backup = rusqlite::backup::Backup::new(&self.db, &mut dest)?;
            backup.run_to_completion(64, Duration::from_millis(10), None)?;
        }
        let status: String = dest.query_row("PRAGMA integrity_check", [], |r| r.get(0))?;
        if status != "ok" {
            return Err(VaultError::Store);
        }
        Ok(())
    }
}
