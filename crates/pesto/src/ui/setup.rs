//! Setup steps shared by `pesto --config` and `penne --config`: prompts,
//! server login with a connection test, and writing the config safely.

use std::future::Future;
use std::io::{self, BufRead, IsTerminal, StdinLock, Stdout, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use crate::config::{self, ServerEntry};

/// Tries the entered server settings, e.g. with [`crate::nntp::check_posting`].
pub type Check<'a> = &'a mut dyn FnMut(&ServerEntry) -> Result<()>;

/// Run a blocking `wizard`, giving it `check` as a plain function. Must be
/// called from a multi-threaded tokio runtime.
pub fn run_blocking<F: Future<Output = Result<()>>>(
    check: impl Fn(ServerEntry) -> F,
    wizard: impl FnOnce(Check<'_>) -> Result<()>,
) -> Result<()> {
    let runtime = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| wizard(&mut |server| runtime.block_on(check(server.clone()))))
}

/// Server and account answers.
pub struct Login {
    pub host: String,
    pub port: u16,
    pub ssl: bool,
    pub username: String,
    pub password: String,
}

impl Login {
    fn server(&self) -> ServerEntry {
        let has_user = !self.username.is_empty();
        ServerEntry {
            host: self.host.clone(),
            port: self.port,
            ssl: self.ssl,
            connections: 1,
            username: has_user.then(|| self.username.clone()),
            password: has_user.then(|| self.password.clone()),
            retry_delay: config::DEFAULT_RETRY_DELAY,
            timeout: config::DEFAULT_TIMEOUT_SECS,
            proxy: None,
        }
    }
}

/// Asks questions on `output` and reads the answers from `input`, so tests can
/// feed answers without a terminal.
pub struct Prompter<R, W> {
    input: R,
    output: W,
    /// Read secrets from the terminal with echo off instead of from `input`.
    hide_secrets: bool,
    /// `pesto` or `penne`, for messages.
    program: &'static str,
}

impl Prompter<StdinLock<'static>, Stdout> {
    /// Talk to the user on stdin and stdout.
    pub fn terminal(program: &'static str) -> Self {
        let stdin = io::stdin();
        Prompter {
            hide_secrets: stdin.is_terminal(),
            input: stdin.lock(),
            output: io::stdout(),
            program,
        }
    }
}

impl<R: BufRead, W: Write> Prompter<R, W> {
    /// Test constructor: `input` holds one answer per line.
    pub fn scripted(program: &'static str, input: R, output: W) -> Self {
        Prompter {
            input,
            output,
            hide_secrets: false,
            program,
        }
    }

    /// Greet, and confirm before replacing `path`. False means stop.
    pub fn begin(&mut self, path: &Path) -> Result<bool> {
        self.say(&format!(
            "{} setup — answer a few questions to create your config.",
            self.program
        ))?;
        self.say("Press Enter to accept the [default] shown in brackets.\n")?;
        let replace = "Config already exists; replace it? A backup is kept.";
        if path.exists() && !self.yes_no(replace, false)? {
            self.say("Aborted; existing config kept.")?;
            return Ok(false);
        }
        Ok(true)
    }

    /// Write the config readable only by its owner, keeping a replaced one.
    pub fn save(&mut self, path: &Path, toml: &str) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .with_context(|| format!("creating config directory `{}`", parent.display()))?;
        }
        if path.exists() {
            let backup = back_up(path)
                .with_context(|| format!("backing up the existing config `{}`", path.display()))?;
            self.say(&format!("\nPrevious config saved as {}", backup.display()))?;
        }
        write_private(path, toml.as_bytes())
            .with_context(|| format!("writing config file `{}`", path.display()))?;
        self.say(&format!("\nWrote {}", path.display()))
    }

    pub fn say(&mut self, text: &str) -> Result<()> {
        writeln!(self.output, "{text}").context("writing to the terminal")
    }

    fn prompt(&mut self, prompt: &str) -> Result<()> {
        write!(self.output, "{prompt}: ")
            .and_then(|()| self.output.flush())
            .context("writing to the terminal")
    }

    /// One trimmed line. End of input is an error, never an empty answer:
    /// otherwise a closed stdin (`docker run` without `-it`, Ctrl-D) would
    /// repeat a required question forever or accept every remaining default.
    fn line(&mut self) -> Result<String> {
        let mut line = String::new();
        let read = self
            .input
            .read_line(&mut line)
            .context("reading from stdin")?;
        if read == 0 {
            bail!(
                "input ended before the setup was finished; no config was written. \
                 Run `{} --config` in an interactive terminal",
                self.program
            );
        }
        Ok(line.trim().to_string())
    }

    pub fn ask(&mut self, label: &str, default: &str) -> Result<String> {
        if default.is_empty() {
            self.prompt(label)?;
        } else {
            self.prompt(&format!("{label} [{default}]"))?;
        }
        let answer = self.line()?;
        Ok(if answer.is_empty() {
            default.to_string()
        } else {
            answer
        })
    }

    /// Ask until `parse` accepts the answer, showing why it did not.
    pub fn ask_valid<T>(
        &mut self,
        label: &str,
        default: &str,
        parse: impl Fn(&str) -> Result<T, String>,
    ) -> Result<T> {
        loop {
            match parse(&self.ask(label, default)?) {
                Ok(value) => return Ok(value),
                Err(reason) => self.say(&format!("  ({reason})"))?,
            }
        }
    }

    pub fn yes_no(&mut self, label: &str, default: bool) -> Result<bool> {
        let choices = if default { "Y/n" } else { "y/N" };
        loop {
            self.prompt(&format!("{label} [{choices}]"))?;
            match self.line()?.to_ascii_lowercase().as_str() {
                "" => return Ok(default),
                "y" | "yes" => return Ok(true),
                "n" | "no" => return Ok(false),
                _ => self.say("  (answer y or n)")?,
            }
        }
    }

    /// A blank answer keeps `previous`, which is never displayed.
    fn secret(&mut self, label: &str, previous: &str) -> Result<String> {
        let keep = if previous.is_empty() {
            ""
        } else {
            ", Enter keeps the last one"
        };
        self.prompt(&format!("{label} (not shown{keep})"))?;
        let secret = if self.hide_secrets {
            let secret = rpassword::read_password().context("reading the password")?;
            secret.trim().to_string()
        } else {
            self.line()?
        };
        Ok(if secret.is_empty() {
            previous.to_string()
        } else {
            secret
        })
    }

    /// Ask for the login until it works or the user keeps it anyway (offline, or
    /// a server behind a proxy). The flag says whether it was confirmed.
    pub fn working_login(
        &mut self,
        check: Check<'_>,
        testing: &str,
        confirmed: &str,
    ) -> Result<(Login, bool)> {
        let mut previous = None;
        loop {
            let login = self.login(previous.as_ref())?;
            self.say(&format!("\n{testing}"))?;
            match check(&login.server()) {
                Ok(()) => {
                    self.say(&format!("  {confirmed}\n"))?;
                    return Ok((login, true));
                }
                Err(error) => self.say(&format!("  Failed: {error:#}\n"))?,
            }
            if !self.yes_no("Correct the settings and test again?", true)? {
                self.say("")?;
                return Ok((login, false));
            }
            previous = Some(login);
        }
    }

    fn login(&mut self, previous: Option<&Login>) -> Result<Login> {
        let host_default = previous.map_or("", |login| &login.host);
        let (host, pasted_port) =
            self.ask_valid("NNTP server hostname", host_default, parse_host)?;
        let port_default = pasted_port
            .or(previous.map(|login| login.port))
            .unwrap_or(config::DEFAULT_PORT);
        let port = self.ask_valid(
            "Port (563 is encrypted, 119 is not)",
            &port_default.to_string(),
            |raw| at_least_one(raw, "a port number between 1 and 65535"),
        )?;
        let ssl = match port {
            443 | 563 => true,
            119 => false,
            _ => {
                let same_port = previous.filter(|login| login.port == port);
                self.yes_no("Does this port use TLS?", same_port.is_none_or(|l| l.ssl))?
            }
        };

        let user_default = previous.map_or("", |login| &login.username);
        let username = self.ask("Username (blank for none)", user_default)?;
        let password = if username.is_empty() {
            String::new()
        } else {
            // Only for the same user: another account has another password.
            let kept = previous
                .filter(|login| login.username == username)
                .map_or("", |login| &login.password);
            self.secret("Password", kept)?
        };
        Ok(Login {
            host,
            port,
            ssl,
            username,
            password,
        })
    }
}

/// Accept a bare hostname, or take it out of a pasted URL such as
/// `nntps://news.example.com:563/`, along with the port if it has one.
fn parse_host(raw: &str) -> Result<(String, Option<u16>), String> {
    let rest = raw.split_once("://").map_or(raw, |(_, rest)| rest);
    let rest = rest.split('/').next().unwrap_or_default();
    let (host, port) = match rest.split_once(':') {
        // More than one colon is an IPv6 address, not `host:port`.
        Some((host, port)) if !port.contains(':') => {
            let port = at_least_one(port, "the port after ':' must be between 1 and 65535")?;
            (host, Some(port))
        }
        _ => (rest, None),
    };
    if host.is_empty() {
        return Err("required — enter a hostname such as news.example.com".to_string());
    }
    if host.contains(|c: char| c.is_whitespace() || c == '@') {
        return Err("enter only the hostname, such as news.example.com".to_string());
    }
    Ok((host.to_string(), port))
}

/// A whole number from 1 up; the error names what was `expected`.
pub fn at_least_one(raw: &str, expected: &str) -> Result<u16, String> {
    raw.parse()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("enter {expected}"))
}

/// `value` as a TOML string, quoted and escaped.
pub fn quoted(value: &str) -> String {
    toml::Value::String(value.to_string()).to_string()
}

/// Copy `path` to the first free `config.toml.bak`, `config.toml.bak1`, ….
fn back_up(path: &Path) -> io::Result<PathBuf> {
    let content = std::fs::read(path)?;
    let mut n = 0u32;
    loop {
        let mut name = path.as_os_str().to_os_string();
        name.push(".bak");
        if n > 0 {
            name.push(n.to_string());
        }
        let backup = PathBuf::from(name);
        // `symlink_metadata` so a dangling symlink also counts as taken.
        if std::fs::symlink_metadata(&backup).is_err() {
            write_private(&backup, &content)?;
            return Ok(backup);
        }
        n += 1;
    }
}

/// Write `content` to `path` through a temporary file that only the current
/// user can read (mode 0600 on Unix): the config holds the server password.
/// A symlinked config keeps its link and has its target replaced.
fn write_private(path: &Path, content: &[u8]) -> io::Result<()> {
    let target = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = target.parent().unwrap_or(Path::new("."));
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(content)?;
    file.persist(&target)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pasted_url_is_reduced_to_host_and_port() {
        let ok = |raw: &str| parse_host(raw).unwrap();
        assert_eq!(ok("news.x.com"), ("news.x.com".into(), None));
        assert_eq!(
            ok("https://news.x.com:443/a"),
            ("news.x.com".into(), Some(443))
        );
        assert_eq!(ok("news.x.com:563"), ("news.x.com".into(), Some(563)));
        assert_eq!(ok("2001:db8::1"), ("2001:db8::1".into(), None));
        for bad in [
            "",
            "https://",
            "news x",
            "user@news.x.com",
            "news.x.com:abc",
        ] {
            assert!(parse_host(bad).is_err(), "{bad}");
        }
    }
}
