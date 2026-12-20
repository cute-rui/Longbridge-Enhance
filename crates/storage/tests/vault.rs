use enhance_engine::demo;
use enhance_storage::{Vault, VaultError};
use zeroize::Zeroizing;

#[test]
fn encrypted_migration_backup_and_profile_isolation() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("test.db");
    let copy = tmp.path().join("copy.db");
    let key = || Zeroizing::new(vec![42; 32]);
    let mut db = Vault::open(&path, key()).unwrap();
    let history = demo::history();
    let a = &history.snapshots[0];
    let b = &history.snapshots[1];
    db.append("alpha", a, Some(&[])).unwrap();
    assert_eq!(db.append("alpha", a, Some(&[])), Err(VaultError::Conflict));
    db.append("alpha", b, None).unwrap();
    db.put("alpha", "memory", "k", "synthetic-private-note")
        .unwrap();
    assert!(db.history("beta").unwrap().snapshots.is_empty());
    assert!(db.get::<String>("beta", "memory", "k").unwrap().is_none());
    db.backup(&copy).unwrap();
    assert_eq!(db.backup(&copy), Err(VaultError::Conflict));
    db.remove("alpha", "memory", "k").unwrap();
    drop(db);
    for file in [&path, &copy] {
        let bytes = std::fs::read(file).unwrap();
        assert!(!bytes.starts_with(b"SQLite format"));
        assert!(!String::from_utf8_lossy(&bytes).contains("synthetic-private-note"));
        assert!(Vault::open(file, Zeroizing::new(vec![43; 32])).is_err());
        let opened = Vault::open(file, key()).unwrap();
        let history = opened.history("alpha").unwrap();
        assert_eq!(history.snapshots.len(), 2);
        assert!(history.interval(a.at, b.at).is_err());
        assert_eq!(
            opened
                .get::<String>("alpha", "memory", "k")
                .unwrap()
                .is_some(),
            file == &copy
        );
    }
}
