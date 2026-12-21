#![forbid(unsafe_code)]
//! Desktop integration. No key material is read from environment variables.
use std::{env, ffi::OsString, fs, io, path::PathBuf};
use zeroize::Zeroizing;

const PRODUCT: &str = "LongbridgeEnhance";

fn data_root(mut get: impl FnMut(&str) -> Option<PathBuf>) -> Option<PathBuf> {
    #[cfg(windows)]
    let base = get("LOCALAPPDATA")?;
    #[cfg(target_os = "macos")]
    let base = get("HOME")?.join("Library").join("Application Support");
    #[cfg(target_os = "linux")]
    let base = get("XDG_DATA_HOME")
        .filter(|p| p.is_absolute())
        .or_else(|| Some(get("HOME")?.join(".local/share")))?;
    base.is_absolute().then(|| base.join(PRODUCT))
}

pub fn data_dir() -> io::Result<PathBuf> {
    let dir =
        data_root(|name| env::var_os(name).map(PathBuf::from)).ok_or(io::ErrorKind::NotFound)?;
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.recursive(true).create(&dir)?;
    Ok(dir)
}

#[derive(Debug, Clone, Copy)]
pub struct Locked;

pub fn vault_key(existing: bool) -> Result<Zeroizing<Vec<u8>>, Locked> {
    let entry = keyring::Entry::new(PRODUCT, "local-vault-v1").map_err(|_| Locked)?;
    provision(&entry, existing)
}

fn provision(entry: &keyring::Entry, existing: bool) -> Result<Zeroizing<Vec<u8>>, Locked> {
    let key = match entry.get_secret() {
        Ok(bytes) => Zeroizing::new(bytes),
        Err(keyring::Error::NoEntry) if !existing => {
            let mut key = Zeroizing::new(vec![0; 32]);
            getrandom::fill(&mut key).map_err(|_| Locked)?;
            entry.set_secret(&key).map_err(|_| Locked)?;
            key
        }
        _ => return Err(Locked),
    };
    if key.len() != 32 {
        return Err(Locked);
    }
    Ok(key)
}

pub fn provider_key(target: &str) -> Result<Zeroizing<String>, Locked> {
    #[cfg(windows)]
    let entry = keyring::Entry::new_with_target(target, PRODUCT, "analysis");
    #[cfg(unix)]
    let entry = keyring::Entry::new(target, "analysis");
    entry
        .and_then(|e| e.get_password())
        .map(Zeroizing::new)
        .map_err(|_| Locked)
}

#[derive(Copy, Clone)]
pub enum Tool {
    Longbridge,
    Codex,
}

/// GUI sessions often lack shell startup paths. Include the executable's
/// directory for launchers using /usr/bin/env without running a login shell.
pub fn cli(tool: Tool) -> Option<(PathBuf, OsString)> {
    let filename = match tool {
        Tool::Longbridge => "longbridge",
        Tool::Codex => "codex",
    };
    let name = format!("{filename}{}", env::consts::EXE_SUFFIX);
    let path = env::var_os("PATH").unwrap_or_default();
    let mut dirs: Vec<_> = env::split_paths(&path)
        .filter(|p| p.is_absolute())
        .collect();
    #[cfg(unix)]
    {
        dirs.extend(["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"].map(PathBuf::from));
        if let Some(home) = env::var_os("HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
        {
            dirs.extend([".local/bin", ".cargo/bin", ".npm-global/bin"].map(|p| home.join(p)));
        }
    }
    #[cfg(windows)]
    if let Some(dir) = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
    {
        dirs.push(dir.join("Microsoft/WindowsApps"));
    }
    Some((find(&name, &dirs)?, env::join_paths(dirs).ok()?))
}

fn find(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .filter(|p| p.is_absolute())
        .map(|p| p.join(name))
        .find(|path| {
            let Ok(meta) = path.metadata() else {
                return false;
            };
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                if meta.permissions().mode() & 0o111 == 0 {
                    return false;
                }
            }
            meta.is_file()
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn platform_root_and_executable_search() {
        let temp = tempfile::tempdir().unwrap();
        let base = temp.path();
        assert!(data_root(|_| Some("relative".into())).is_none());
        let dir = data_root(|_| Some(base.to_owned())).unwrap();
        assert!(dir.starts_with(base) && dir.ends_with(PRODUCT));
        #[cfg(windows)]
        assert_eq!(dir, base.join("LongbridgeEnhance"));
        #[cfg(target_os = "linux")]
        assert_eq!(
            data_root(|s| (s == "HOME").then(|| base.to_owned())).unwrap(),
            base.join(".local/share/LongbridgeEnhance")
        );
        let exe = base.join("fixture");
        fs::write(&exe, b"synthetic").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        }
        assert_eq!(find("fixture", &[".".into(), base.to_owned()]), Some(exe));
        assert!(find("fixture", &[".".into()]).is_none());
    }

    #[test]
    fn synthetic_credential_round_trip() {
        if env::var_os("LBE_TEST_KEYRING").is_none() {
            return;
        }
        let service = format!("EnhanceSynthetic-{}", std::process::id());
        let entry = keyring::Entry::new(&service, "test").unwrap();
        assert!(provision(&entry, true).is_err());
        let key = provision(&entry, false).unwrap();
        let same = keyring::Entry::new(&service, "test").unwrap();
        let agrees = key.as_slice() == provision(&same, true).unwrap().as_slice();
        entry.delete_credential().unwrap();
        assert!(agrees && provision(&same, true).is_err());
    }
}
