//! Exercise the same verifier and installer linked by the pinned desktop shell.
use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::SigningKey;
use enhance_storage::Vault;
use nsh_updater::{install::Installation, Config, Download};
use serde_json::{json, Value};
use std::fs;
use zeroize::Zeroizing;

#[test]
fn signed_feed_rejects_wrong_versions_targets_and_bytes() {
    let app: Value = serde_json::from_str(include_str!("../../../nsh.json")).unwrap();
    let mut config = Config::default();
    config.id = app["id"].as_str().unwrap().into();
    config.version = app["version"].as_str().unwrap().into();
    config.github = Some(app["updater"]["github"].as_str().unwrap().into());
    config.public_key = Some(app["updater"]["publicKey"].as_str().unwrap().into());
    config.validate().unwrap();
    assert_eq!(
        config.manifest_url(),
        "https://github.com/cute-rui/Longbridge-Enhance/releases/latest/download/latest.json"
    );
    let target = nsh_updater::platform();
    let bytes = b"synthetic";
    let make = |version: &str| {
        serde_json::to_vec(&json!({
        "id":app["id"],"version":version,"platforms":{
            (target.clone()):{"url":"fixture.zip","size":bytes.len(),"sha256":nsh_updater::sha256(bytes)}
        }
    })).unwrap()
    };
    let key = SigningKey::from_bytes(&[7; 32]);
    let sign = |feed: &[u8]| nsh_updater::sign(&STANDARD.encode(key.to_bytes()), feed).unwrap();
    let feed = make("99.0.0");
    let sig = sign(&feed);
    assert!(config.check(&feed, Some(sig.as_bytes()), &target).is_err());
    config.public_key = Some(STANDARD.encode(key.verifying_key().to_bytes()));
    assert!(config.check(&feed, None, &target).is_err());
    assert!(config
        .check(&make("98.0.0"), Some(sig.as_bytes()), &target)
        .is_err());
    assert!(config
        .check(&feed, Some(sig.as_bytes()), "unknown")
        .unwrap()
        .is_none());
    for version in [&config.version[..], "0.1.0"] {
        let old = make(version);
        assert!(config
            .check(&old, Some(sign(&old).as_bytes()), &target)
            .unwrap()
            .is_none());
    }
    let update = config
        .check(&feed, Some(sig.as_bytes()), &target)
        .unwrap()
        .unwrap();
    let download = |data: &[u8]| {
        let mut d = Download::new(update.sha256.as_deref().unwrap(), update.size);
        for chunk in data.chunks(3) {
            d.update(chunk)?;
        }
        d.finish()
    };
    assert!(download(bytes).is_ok());
    assert!(download(b"synthetiC").is_err());
    assert!(download(&bytes[..4]).is_err());
}

#[test]
fn replacement_leaves_vault_backups_and_preferences_intact() {
    let root = tempfile::tempdir().unwrap();
    let old = root.path().join("installed");
    fs::create_dir(&old).unwrap();
    let exe = old.join("Sample.exe");
    fs::write(&exe, b"previous").unwrap();
    let data = root.path().join("data");
    fs::create_dir(&data).unwrap();
    let open = || Vault::open(&data.join("portfolio.db"), Zeroizing::new(vec![5; 32])).unwrap();
    let db = open();
    db.put("alpha", "memory", "note", "synthetic text").unwrap();
    db.backup(&data.join("backup.db")).unwrap();
    drop(db);
    fs::write(data.join("settings"), b"synthetic preferences").unwrap();
    let installed = Installation::directory(&old, &exe).unwrap();
    assert!(installed.can_install());
    let archive = root.path().join("fixture.tar");
    fs::write(&archive, b"not a valid archive").unwrap();
    assert!(installed.install(&archive).is_err());
    assert_eq!(fs::read(&exe).unwrap(), b"previous");
    let mut tar = tar::Builder::new(fs::File::create(&archive).unwrap());
    let mut header = tar::Header::new_ustar();
    let next = b"next version";
    header.set_mode(0o755);
    header.set_size(next.len() as u64);
    tar.append_data(&mut header, "Sample/Sample.exe", &next[..])
        .unwrap();
    tar.finish().unwrap();
    drop(tar);
    let staged = installed.stage(&archive).unwrap();
    assert_eq!(fs::read(&exe).unwrap(), b"previous");
    let launched = staged.finish().unwrap();
    assert_eq!(fs::read(launched).unwrap(), next);
    assert_eq!(
        open()
            .get::<String>("alpha", "memory", "note")
            .unwrap()
            .as_deref(),
        Some("synthetic text")
    );
    assert!(data.join("backup.db").exists());
    assert_eq!(
        fs::read(data.join("settings")).unwrap(),
        b"synthetic preferences"
    );
}
