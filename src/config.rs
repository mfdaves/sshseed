//! Paths and files owned by sshseed.

use crate::cli::SeedRequest;
use std::env;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const INCLUDE: &str = "Include ~/.ssh/sshseed/config.d/*";
const HEADER: &str = "# Managed include for sshseed\nInclude ~/.ssh/sshseed/config.d/*\n\n";
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

#[derive(Debug)]
pub struct Paths {
    pub ssh_dir: PathBuf,
    pub root: PathBuf,
    pub keys_dir: PathBuf,
    pub fragments_dir: PathBuf,
    pub main_config: PathBuf,
    pub private_key: PathBuf,
    pub public_key: PathBuf,
    pub fragment: PathBuf,
}

impl Paths {
    pub fn discover(alias: &str) -> Result<Self, String> {
        let home = env::var_os("HOME").ok_or_else(|| "$HOME is not set".to_owned())?;
        if home.is_empty() {
            return Err("$HOME is empty".to_owned());
        }
        Ok(Self::under(Path::new(&home), alias))
    }

    fn under(home: &Path, alias: &str) -> Self {
        let ssh_dir = home.join(".ssh");
        let root = ssh_dir.join("sshseed");
        let keys_dir = root.join("keys");
        let fragments_dir = root.join("config.d");
        Self {
            main_config: ssh_dir.join("config"),
            private_key: keys_dir.join(alias),
            public_key: keys_dir.join(format!("{alias}.pub")),
            fragment: fragments_dir.join(alias),
            ssh_dir,
            root,
            keys_dir,
            fragments_dir,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfigState {
    Missing,
    Created,
    Existing,
}

pub fn ensure_layout(paths: &Paths) -> Result<(), String> {
    for directory in [
        &paths.ssh_dir,
        &paths.root,
        &paths.keys_dir,
        &paths.fragments_dir,
    ] {
        fs::create_dir_all(directory)
            .map_err(|error| format!("cannot create {}: {error}", directory.display()))?;
        set_mode(directory, 0o700)?;
    }
    Ok(())
}

pub fn install(request: &SeedRequest, paths: &Paths) -> Result<ConfigState, String> {
    let state = match inspect(request, paths)? {
        ConfigState::Missing => {
            let fragment = render_fragment(request);
            atomic_write(&paths.fragment, fragment.as_bytes(), 0o600)?;
            ConfigState::Created
        }
        ConfigState::Existing => ConfigState::Existing,
        ConfigState::Created => unreachable!("inspect never returns Created"),
    };

    set_mode(&paths.fragment, 0o600)?;
    ensure_main_include(&paths.main_config)?;
    Ok(state)
}

pub fn inspect(request: &SeedRequest, paths: &Paths) -> Result<ConfigState, String> {
    reject_symlink(&paths.fragment)?;
    let fragment = render_fragment(request);
    let state = match fs::read_to_string(&paths.fragment) {
        Ok(current) if current == fragment => ConfigState::Existing,
        Ok(_) => {
            return Err(format!(
                "alias '{}' already has a different managed configuration in {}; remove it manually or choose another alias",
                request.alias,
                paths.fragment.display()
            ))
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => ConfigState::Missing,
        Err(error) => {
            return Err(format!(
                "cannot read {}: {error}",
                paths.fragment.display()
            ))
        }
    };

    check_main_include(&paths.main_config)?;
    Ok(state)
}

fn render_fragment(request: &SeedRequest) -> String {
    format!(
        "Host {alias}\n    HostName {host}\n    User {user}\n    Port {port}\n    IdentityFile ~/.ssh/sshseed/keys/{alias}\n    IdentitiesOnly yes\n\nHost *\n",
        alias = request.alias,
        host = request.host,
        user = request.user,
        port = request.port,
    )
}

fn ensure_main_include(path: &Path) -> Result<(), String> {
    let current = check_main_include(path)?;
    if current.starts_with(HEADER) {
        return set_mode(path, 0o600);
    }

    let mut updated = String::with_capacity(HEADER.len() + current.len());
    updated.push_str(HEADER);
    updated.push_str(&current);
    atomic_write(path, updated.as_bytes(), 0o600)
}

fn check_main_include(path: &Path) -> Result<String, String> {
    reject_symlink(path)?;
    let current = match fs::read_to_string(path) {
        Ok(current) => current,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(format!("cannot read {}: {error}", path.display())),
    };

    if !current.starts_with(HEADER) && current.lines().any(|line| line.trim() == INCLUDE) {
        return Err(format!(
            "{} already contains the sshseed Include outside the managed header; move it to the top or remove it before retrying",
            path.display()
        ));
    }
    Ok(current)
}

fn reject_symlink(path: &Path) -> Result<(), String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "refusing to replace symlink {}; use a regular file",
            path.display()
        )),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}

fn atomic_write(path: &Path, contents: &[u8], mode: u32) -> Result<(), String> {
    reject_symlink(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("invalid file name {}", path.display()))?;
    let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
    let temporary = parent.join(format!(".{name}.sshseed.{}.{id}.tmp", std::process::id()));

    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(mode)
            .open(&temporary)
            .map_err(|error| format!("cannot create {}: {error}", temporary.display()))?;
        file.write_all(contents)
            .map_err(|error| format!("cannot write {}: {error}", temporary.display()))?;
        file.sync_all()
            .map_err(|error| format!("cannot sync {}: {error}", temporary.display()))?;
        set_mode(&temporary, mode)?;
        fs::rename(&temporary, path).map_err(|error| {
            format!(
                "cannot replace {} with {}: {error}",
                path.display(),
                temporary.display()
            )
        })?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

pub fn set_mode(path: &Path, mode: u32) -> Result<(), String> {
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .map_err(|error| format!("cannot set permissions on {}: {error}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::{ensure_layout, install, render_fragment, ConfigState, Paths, HEADER};
    use crate::cli::SeedRequest;
    use std::fs;
    use std::os::unix::fs::symlink;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    static TEST_ID: AtomicU64 = AtomicU64::new(0);

    fn request() -> SeedRequest {
        SeedRequest {
            alias: "production".to_owned(),
            user: "root".to_owned(),
            host: "203.0.113.10".to_owned(),
            port: 2222,
        }
    }

    fn home() -> PathBuf {
        std::env::temp_dir().join(format!(
            "sshseed-test-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ))
    }

    #[test]
    fn renders_an_isolated_host_block() {
        assert_eq!(
            render_fragment(&request()),
            "Host production\n    HostName 203.0.113.10\n    User root\n    Port 2222\n    IdentityFile ~/.ssh/sshseed/keys/production\n    IdentitiesOnly yes\n\nHost *\n"
        );
    }

    #[test]
    fn prepends_the_include_without_touching_existing_text() {
        let home = home();
        let paths = Paths::under(&home, "production");
        ensure_layout(&paths).unwrap();
        fs::write(&paths.main_config, "Host old\n    User alice\n").unwrap();

        assert_eq!(install(&request(), &paths), Ok(ConfigState::Created));
        assert_eq!(
            fs::read_to_string(&paths.main_config).unwrap(),
            format!("{HEADER}Host old\n    User alice\n")
        );
        assert_eq!(install(&request(), &paths), Ok(ConfigState::Existing));
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn refuses_a_conflicting_fragment() {
        let home = home();
        let paths = Paths::under(&home, "production");
        ensure_layout(&paths).unwrap();
        fs::write(&paths.fragment, "Host production\n    HostName elsewhere\n").unwrap();

        assert!(install(&request(), &paths).is_err());
        fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn refuses_a_symlinked_fragment() {
        let home = home();
        let paths = Paths::under(&home, "production");
        ensure_layout(&paths).unwrap();
        let target = home.join("host-fragment");
        fs::write(&target, render_fragment(&request())).unwrap();
        symlink(target, &paths.fragment).unwrap();

        assert!(install(&request(), &paths).is_err());
        fs::remove_dir_all(home).unwrap();
    }
}
