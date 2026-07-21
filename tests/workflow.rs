use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static TEST_ID: AtomicU64 = AtomicU64::new(0);

struct TestHome {
    root: PathBuf,
    bin: PathBuf,
    log: PathBuf,
}

impl TestHome {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "sshseed-workflow-{}-{}",
            std::process::id(),
            TEST_ID.fetch_add(1, Ordering::Relaxed)
        ));
        let bin = root.join("bin");
        fs::create_dir_all(&bin).unwrap();
        let home = Self {
            log: root.join("commands.log"),
            root,
            bin,
        };
        home.write_tools();
        home
    }

    fn run(&self, copy_fails: bool) -> Output {
        let path = format!("{}:/usr/bin:/bin", self.bin.display());
        Command::new(env!("CARGO_BIN_EXE_sshseed"))
            .args(["production", "root@203.0.113.10", "--port", "2222"])
            .env("HOME", &self.root)
            .env("PATH", path)
            .env("SSHSEED_TEST_LOG", &self.log)
            .env("SSHSEED_COPY_FAIL", if copy_fails { "1" } else { "0" })
            .output()
            .unwrap()
    }

    fn write_tools(&self) {
        self.script(
            "ssh-keygen",
            r#"key=
while [ "$#" -gt 0 ]; do
    if [ "$1" = "-f" ]; then key=$2; shift 2; else shift; fi
done
printf 'keygen\n' >> "$SSHSEED_TEST_LOG"
printf 'private\n' > "$key"
printf 'ssh-ed25519 fake sshseed:production\n' > "$key.pub"
"#,
        );
        self.script(
            "ssh-copy-id",
            r#"printf 'copy %s\n' "$*" >> "$SSHSEED_TEST_LOG"
[ "$SSHSEED_COPY_FAIL" = "0" ]
"#,
        );
        self.script(
            "ssh",
            r#"if [ "$1" = "-G" ]; then
    if [ -f "$HOME/.ssh/sshseed/config.d/production" ]; then
        printf '%s\n' 'hostname 203.0.113.10' 'user root' 'port 2222' 'identitiesonly yes' 'identityfile ~/.ssh/sshseed/keys/production'
    else
        printf '%s\n' 'hostname production' 'user tester' 'port 22' 'identitiesonly no' 'identityfile ~/.ssh/id_ed25519'
    fi
else
    printf 'verify %s\n' "$*" >> "$SSHSEED_TEST_LOG"
fi
"#,
        );
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.bin.join(name);
        fs::write(&path, format!("#!/bin/sh\nset -eu\n{body}")).unwrap();
        fs::set_permissions(path, fs::Permissions::from_mode(0o755)).unwrap();
    }
}

impl Drop for TestHome {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

#[test]
fn completes_the_workflow_and_makes_reruns_a_no_op() {
    let home = TestHome::new();
    let first = home.run(false);
    assert!(first.status.success(), "{}", text(&first));
    assert!(home.root.join(".ssh/sshseed/keys/production").is_file());
    assert!(home.root.join(".ssh/sshseed/config.d/production").is_file());

    let private_key = home.root.join(".ssh/sshseed/keys/production");
    let fragment = home.root.join(".ssh/sshseed/config.d/production");
    fs::set_permissions(&private_key, fs::Permissions::from_mode(0o644)).unwrap();
    fs::set_permissions(&fragment, fs::Permissions::from_mode(0o644)).unwrap();
    let second = home.run(false);
    assert!(second.status.success(), "{}", text(&second));
    assert_eq!(
        fs::metadata(private_key).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(fragment).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let log = fs::read_to_string(&home.log).unwrap();
    assert_eq!(log.lines().filter(|line| *line == "keygen").count(), 1);
    assert_eq!(
        log.lines().filter(|line| line.starts_with("copy ")).count(),
        1
    );
    assert_eq!(
        log.lines()
            .filter(|line| line.starts_with("verify "))
            .count(),
        2
    );
}

#[test]
fn preserves_the_key_and_defers_config_when_copy_fails() {
    let home = TestHome::new();
    let failed = home.run(true);
    assert!(!failed.status.success());
    assert!(home.root.join(".ssh/sshseed/keys/production").is_file());
    assert!(!home.root.join(".ssh/sshseed/config.d/production").exists());
    assert!(!home.root.join(".ssh/config").exists());

    let retry = home.run(false);
    assert!(retry.status.success(), "{}", text(&retry));
    let log = fs::read_to_string(&home.log).unwrap();
    assert_eq!(log.lines().filter(|line| *line == "keygen").count(), 1);
    assert_eq!(
        log.lines().filter(|line| line.starts_with("copy ")).count(),
        2
    );
}

fn text(output: &Output) -> String {
    format!(
        "stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    )
}
