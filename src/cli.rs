//! The small, dependency-free command-line parser.

use std::env;
use std::ffi::{OsStr, OsString};

pub const HELP: &str = "\
Set up a new SSH host with one command.

Usage:
  sshseed [OPTIONS] <alias> <user@host>

Arguments:
  <alias>      Name used later with `ssh <alias>`
  <user@host>  Remote SSH user and hostname or IP address

Options:
  -p, --port <port>  SSH port [default: 22]
  -h, --help         Print help
  -V, --version      Print version
";

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Seed(SeedRequest),
    Help,
    Version,
}

#[derive(Debug, PartialEq, Eq)]
pub struct SeedRequest {
    pub alias: String,
    pub user: String,
    pub host: String,
    pub port: u16,
}

pub fn parse_env() -> Result<Action, String> {
    parse(env::args_os().skip(1))
}

fn parse<I, S>(args: I) -> Result<Action, String>
where
    I: IntoIterator<Item = S>,
    S: Into<OsString>,
{
    let args: Vec<OsString> = args.into_iter().map(Into::into).collect();

    if args
        .iter()
        .any(|arg| arg == OsStr::new("-h") || arg == OsStr::new("--help"))
    {
        return Ok(Action::Help);
    }
    if args
        .iter()
        .any(|arg| arg == OsStr::new("-V") || arg == OsStr::new("--version"))
    {
        return Ok(Action::Version);
    }

    let mut positionals = Vec::new();
    let mut port = 22;
    let mut options = true;
    let mut index = 0;

    while index < args.len() {
        let argument = utf8(&args[index])?;

        if options && argument == "--" {
            options = false;
        } else if options && (argument == "-p" || argument == "--port") {
            index += 1;
            let value = args
                .get(index)
                .ok_or_else(|| format!("{argument} requires a port"))?;
            port = parse_port(&utf8(value)?)?;
        } else if options && argument.starts_with("--port=") {
            port = parse_port(&argument[7..])?;
        } else if options && argument.starts_with('-') {
            return Err(format!("unknown option '{argument}'"));
        } else {
            positionals.push(argument);
        }

        index += 1;
    }

    if positionals.len() != 2 {
        return Err("expected <alias> and <user@host>".to_owned());
    }

    validate_alias(&positionals[0])?;
    let (user, host) = parse_target(&positionals[1])?;

    Ok(Action::Seed(SeedRequest {
        alias: positionals.remove(0),
        user,
        host,
        port,
    }))
}

fn utf8(value: &OsStr) -> Result<String, String> {
    value
        .to_str()
        .map(str::to_owned)
        .ok_or_else(|| "arguments must be valid UTF-8".to_owned())
}

fn parse_port(value: &str) -> Result<u16, String> {
    match value.parse::<u16>() {
        Ok(0) | Err(_) => Err(format!("invalid SSH port '{value}'")),
        Ok(port) => Ok(port),
    }
}

fn validate_alias(alias: &str) -> Result<(), String> {
    let mut characters = alias.chars();
    let Some(first) = characters.next() else {
        return Err("alias cannot be empty".to_owned());
    };

    if !first.is_ascii_alphanumeric()
        || !characters.all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '_' | '-')
        })
    {
        return Err(format!(
            "invalid alias '{alias}'; use letters, digits, '.', '_' or '-', starting with a letter or digit"
        ));
    }

    Ok(())
}

fn parse_target(target: &str) -> Result<(String, String), String> {
    let Some((user, raw_host)) = target.split_once('@') else {
        return Err("target must use the form <user@host>".to_owned());
    };

    if user.is_empty() || user.starts_with('-') || unsafe_value(user) {
        return Err(format!("invalid SSH user '{user}'"));
    }

    let host = raw_host
        .strip_prefix('[')
        .and_then(|value| value.strip_suffix(']'))
        .unwrap_or(raw_host);

    if host.is_empty()
        || host.starts_with('-')
        || !host.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_' | ':' | '%')
        })
    {
        return Err(format!("invalid SSH host '{raw_host}'"));
    }

    Ok((user.to_owned(), host.to_owned()))
}

fn unsafe_value(value: &str) -> bool {
    value
        .chars()
        .any(|character| character.is_whitespace() || character.is_control())
}

#[cfg(test)]
mod tests {
    use super::{parse, Action, SeedRequest};

    #[test]
    fn parses_the_short_form() {
        assert_eq!(
            parse(["production", "root@203.0.113.10"]),
            Ok(Action::Seed(SeedRequest {
                alias: "production".to_owned(),
                user: "root".to_owned(),
                host: "203.0.113.10".to_owned(),
                port: 22,
            }))
        );
    }

    #[test]
    fn parses_a_port_and_bracketed_ipv6() {
        assert_eq!(
            parse(["--port", "2222", "lab-6", "admin@[2001:db8::1]"]),
            Ok(Action::Seed(SeedRequest {
                alias: "lab-6".to_owned(),
                user: "admin".to_owned(),
                host: "2001:db8::1".to_owned(),
                port: 2222,
            }))
        );
    }

    #[test]
    fn recognizes_help_and_version() {
        assert_eq!(parse(["--help"]), Ok(Action::Help));
        assert_eq!(parse(["-V"]), Ok(Action::Version));
    }

    #[test]
    fn rejects_unsafe_aliases() {
        assert!(parse(["../prod", "root@example.com"]).is_err());
        assert!(parse(["*", "root@example.com"]).is_err());
    }

    #[test]
    fn rejects_bad_targets_and_ports() {
        assert!(parse(["prod", "example.com"]).is_err());
        assert!(parse(["prod", "root@bad host"]).is_err());
        assert!(parse(["prod", "root@bad#host"]).is_err());
        assert!(parse(["prod", "root@example.com", "--port=0"]).is_err());
        assert!(parse(["prod", "root@example.com", "--port=70000"]).is_err());
    }
}
