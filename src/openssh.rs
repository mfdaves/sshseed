use crate::config::{set_mode, Paths};
use std::fs;
use std::path::Path;
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Created,
    Existing,
}

pub fn ensure_key(paths: &Paths, alias: &str) -> Result<KeyState, String> {
    match (
        regular_file(&paths.private_key)?,
        regular_file(&paths.public_key)?,
    ) {
        (true, true) => return Ok(KeyState::Existing),
        (false, false) => {}
        _ => {
            return Err(format!(
                "incomplete key pair at {}; restore or remove both key files before retrying",
                paths.private_key.display()
            ))
        }
    }

    println!("Generating an Ed25519 key for '{alias}'...");
    let status = Command::new("ssh-keygen")
        .arg("-t")
        .arg("ed25519")
        .arg("-f")
        .arg(&paths.private_key)
        .arg("-C")
        .arg(format!("sshseed:{alias}"))
        .status()
        .map_err(|error| format!("cannot run ssh-keygen: {error}"))?;

    if !status.success() {
        return Err(format!("ssh-keygen failed with {status}"));
    }
    if !regular_file(&paths.private_key)? || !regular_file(&paths.public_key)? {
        return Err("ssh-keygen finished without creating a complete key pair".to_owned());
    }
    set_mode(&paths.private_key, 0o600)?;
    set_mode(&paths.public_key, 0o644)?;
    Ok(KeyState::Created)
}

fn regular_file(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(format!(
            "refusing to use symlinked key file {}",
            path.display()
        )),
        Ok(metadata) if metadata.is_file() => Ok(true),
        Ok(_) => Err(format!("{} is not a regular file", path.display())),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("cannot inspect {}: {error}", path.display())),
    }
}
