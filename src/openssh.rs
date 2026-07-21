//! Calls into the user's OpenSSH tools instead of reimplementing SSH.

use crate::cli::SeedRequest;
use crate::config::{set_mode, Paths};
use std::env;
use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum KeyState {
    Created,
    Existing,
}

pub fn preflight(request: &SeedRequest) -> Result<(), String> {
    for program in ["ssh", "ssh-keygen", "ssh-copy-id"] {
        if !program_exists(program)? {
            return Err(format!(
                "required program '{program}' was not found in $PATH"
            ));
        }
    }

    let current = effective_config(&request.alias)?;
    if current.hostname != request.alias && current.hostname != request.host {
        return Err(format!(
            "alias '{}' already resolves to '{}'; choose another alias",
            request.alias, current.hostname
        ));
    }
    Ok(())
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

pub fn install_key(request: &SeedRequest, paths: &Paths) -> Result<(), String> {
    let destination = destination(request);
    println!("Installing the public key on {destination}...");
    let status = Command::new("ssh-copy-id")
        .arg("-i")
        .arg(&paths.public_key)
        .arg("-p")
        .arg(request.port.to_string())
        .arg(&destination)
        .status()
        .map_err(|error| format!("cannot run ssh-copy-id: {error}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "ssh-copy-id failed with {status}; fix the remote login and rerun the same sshseed command"
        ))
    }
}

pub fn validate_config(request: &SeedRequest, paths: &Paths) -> Result<(), String> {
    let config = effective_config(&request.alias)?;
    let expected_key = format!("~/.ssh/sshseed/keys/{}", request.alias);
    let actual_key = paths.private_key.to_string_lossy();

    check_value("HostName", &config.hostname, &request.host)?;
    check_value("User", &config.user, &request.user)?;
    if config.port != request.port {
        return Err(format!(
            "effective Port is {}, expected {}",
            config.port, request.port
        ));
    }
    if !config.identities_only {
        return Err("effective IdentitiesOnly is not 'yes'".to_owned());
    }
    if !config
        .identity_files
        .iter()
        .any(|path| path == &expected_key || path == actual_key.as_ref())
    {
        return Err(format!(
            "effective IdentityFile does not contain {expected_key}"
        ));
    }
    Ok(())
}

pub fn verify(alias: &str) -> Result<(), String> {
    println!("Checking public-key login with 'ssh {alias}'...");
    let status = Command::new("ssh")
        .arg("-o")
        .arg("PreferredAuthentications=publickey")
        .arg("-o")
        .arg("PasswordAuthentication=no")
        .arg("-o")
        .arg("KbdInteractiveAuthentication=no")
        .arg(alias)
        .arg("true")
        .status()
        .map_err(|error| format!("cannot run ssh: {error}"))?;

    if status.success() {
        Ok(())
    } else {
        Err(format!(
            "public-key login failed with {status}; the local files were kept so you can fix the server and retry"
        ))
    }
}

#[derive(Debug)]
struct EffectiveConfig {
    hostname: String,
    user: String,
    port: u16,
    identities_only: bool,
    identity_files: Vec<String>,
}

fn effective_config(alias: &str) -> Result<EffectiveConfig, String> {
    let output = Command::new("ssh")
        .arg("-G")
        .arg(alias)
        .output()
        .map_err(|error| format!("cannot run 'ssh -G {alias}': {error}"))?;
    ensure_success(&output, &format!("ssh -G {alias}"))?;
    let stdout = String::from_utf8(output.stdout)
        .map_err(|_| format!("ssh -G {alias} returned non-UTF-8 output"))?;

    let value = |name: &str| {
        stdout.lines().find_map(|line| {
            let (key, value) = line.split_once(char::is_whitespace)?;
            key.eq_ignore_ascii_case(name)
                .then(|| value.trim().to_owned())
        })
    };

    let hostname = value("hostname").ok_or_else(|| "ssh -G omitted HostName".to_owned())?;
    let user = value("user").ok_or_else(|| "ssh -G omitted User".to_owned())?;
    let port = value("port")
        .ok_or_else(|| "ssh -G omitted Port".to_owned())?
        .parse::<u16>()
        .map_err(|_| "ssh -G returned an invalid Port".to_owned())?;
    let identities_only = value("identitiesonly").as_deref() == Some("yes");
    let identity_files = stdout
        .lines()
        .filter_map(|line| {
            let (key, value) = line.split_once(char::is_whitespace)?;
            key.eq_ignore_ascii_case("identityfile")
                .then(|| value.trim().to_owned())
        })
        .collect();

    Ok(EffectiveConfig {
        hostname,
        user,
        port,
        identities_only,
        identity_files,
    })
}

fn ensure_success(output: &Output, command: &str) -> Result<(), String> {
    if output.status.success() {
        return Ok(());
    }
    let stderr = String::from_utf8_lossy(&output.stderr);
    let detail = stderr.trim();
    if detail.is_empty() {
        Err(format!("'{command}' failed with {}", output.status))
    } else {
        Err(format!("'{command}' failed: {detail}"))
    }
}

fn check_value(name: &str, actual: &str, expected: &str) -> Result<(), String> {
    if actual == expected {
        Ok(())
    } else {
        Err(format!(
            "effective {name} is '{actual}', expected '{expected}'"
        ))
    }
}

fn destination(request: &SeedRequest) -> String {
    if request.host.contains(':') {
        format!("{}@[{}]", request.user, request.host)
    } else {
        format!("{}@{}", request.user, request.host)
    }
}

fn program_exists(program: &str) -> Result<bool, String> {
    let path = env::var_os("PATH").ok_or_else(|| "$PATH is not set".to_owned())?;
    for directory in env::split_paths(&path) {
        let candidate = directory.join(program);
        match fs::metadata(candidate) {
            Ok(metadata) if metadata.is_file() && metadata.permissions().mode() & 0o111 != 0 => {
                return Ok(true)
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(format!("cannot inspect $PATH: {error}")),
        }
    }
    Ok(false)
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
