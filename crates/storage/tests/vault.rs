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

#[test]
fn restore_is_reversible_and_does_not_reenable_cloud() {
    let root = tempfile::tempdir().unwrap();
    let key = || Zeroizing::new(vec![72; 32]);
    let snapshot = root.path().join("one.db");
    let safety = root.path().join("two.db");
    let mut db = Vault::open(&root.path().join("main.db"), key()).unwrap();
    db.put("alpha", "assistant", "enabled", &true).unwrap();
    db.put("alpha", "memo", "time", &1).unwrap();
    db.backup(&snapshot).unwrap();
    db.put("alpha", "memo", "time", &2).unwrap();
    let wrong = root.path().join("wrong.db");
    drop(Vault::open(&wrong, Zeroizing::new(vec![73; 32])).unwrap());
    assert!(db.recover(&wrong, &safety).is_err());
    assert!(!safety.exists());
    db.recover(&snapshot, &safety).unwrap();
    assert_eq!(db.get::<i32>("alpha", "memo", "time").unwrap(), Some(1));
    assert_eq!(
        db.get::<bool>("alpha", "assistant", "enabled").unwrap(),
        None
    );
    let old = Vault::open(&safety, key()).unwrap();
    assert_eq!(old.get::<i32>("alpha", "memo", "time").unwrap(), Some(2));
    let original = Vault::open(&snapshot, key()).unwrap();
    assert_eq!(
        original
            .get::<bool>("alpha", "assistant", "enabled")
            .unwrap(),
        Some(true)
    );
}
