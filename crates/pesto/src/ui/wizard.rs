//! Interactive `pesto --config` setup wizard.
//!
//! Every answer is checked as it is typed and asked again when it is not
//! usable, so the file written at the end always loads. Prompts go through
//! [`Prompter`] so tests can feed answers without a terminal, and the
//! connection test is passed in so they need no server.

use std::io::{self, BufRead, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};

use super::setup_report::setup_report;
use crate::compress::find_binary;
use crate::config::{self, Config, FileConfig, Overrides, ServerEntry};

/// Tries the entered server settings; see [`crate::nntp::check_posting`].
type Check<'a> = &'a mut dyn FnMut(&ServerEntry) -> Result<()>;

/// Run the interactive setup wizard. Must be called from a multi-threaded
/// tokio runtime, which the connection test uses.
pub fn run() -> Result<()> {
    let path = config::default_config_path()
        .context("cannot locate a config directory: set $HOME or $XDG_CONFIG_HOME")?;
    let stdin = io::stdin();
    let hide_secrets = stdin.is_terminal();
    let mut prompter = Prompter {
        input: stdin.lock(),
        output: io::stdout(),
        hide_secrets,
    };
    let runtime = tokio::runtime::Handle::current();
    tokio::task::block_in_place(|| {
        run_at(&path, &mut prompter, &mut |server| {
            runtime.block_on(crate::nntp::check_posting(server))
        })
    })
}

fn run_at<R: BufRead, W: Write>(
    path: &Path,
    p: &mut Prompter<R, W>,
    check: Check<'_>,
) -> Result<()> {
    p.say("pesto setup — answer a few questions to create your config.")?;
    p.say("Press Enter to accept the [default] shown in brackets.\n")?;

    let exists = path.exists();
    if exists
        && !p.yes_no(
            "Config already exists; replace it? A backup is kept.",
            false,
        )?
    {
        p.say("Aborted; existing config kept.")?;
        return Ok(());
    }

    let (login, tested) = ask_working_login(p, check)?;
    let toml = ask_rest(p, &login)?;
    // The answers were validated one by one; this guards the file as a whole.
    let resolved = toml::from_str::<FileConfig>(&toml)
        .map_err(anyhow::Error::from)
        .and_then(|file| Config::resolve(file, Overrides::default()))
        .context("the generated config is invalid")?;

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .with_context(|| format!("creating config directory `{}`", parent.display()))?;
    }
    if exists {
        let backup = back_up(path)
            .with_context(|| format!("backing up the existing config `{}`", path.display()))?;
        p.say(&format!("\nPrevious config saved as {}", backup.display()))?;
    }
    write_private(path, toml.as_bytes())
        .with_context(|| format!("writing config file `{}`", path.display()))?;

    p.say(&format!("\nWrote {}", path.display()))?;
    for line in setup_report(&resolved, path.parent(), |tool| find_binary(tool).is_some()) {
        p.say(&format!("  {line}"))?;
    }
    if !tested {
        p.say("\nThe server settings were not confirmed. Test them with: pesto --test-config")?;
    }
    p.say("\nPost a file with: pesto <FILE>")
}

/// Server and account answers.
struct Login {
    host: String,
    port: u16,
    ssl: bool,
    username: String,
    password: String,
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

/// Ask for the login until it works or the user keeps it anyway (offline, or
/// a server behind a proxy). The flag says whether it was confirmed.
fn ask_working_login<R: BufRead, W: Write>(
    p: &mut Prompter<R, W>,
    check: Check<'_>,
) -> Result<(Login, bool)> {
    let mut previous = None;
    loop {
        let login = ask_login(p, previous.as_ref())?;
        p.say("\nTesting the connection (nothing is posted)...")?;
        match check(&login.server()) {
            Ok(()) => {
                p.say("  OK: logged in, and this account can post.\n")?;
                return Ok((login, true));
            }
            Err(error) => p.say(&format!("  Failed: {error:#}\n"))?,
        }
        if !p.yes_no("Correct the settings and test again?", true)? {
            p.say("")?;
            return Ok((login, false));
        }
        previous = Some(login);
    }
}

fn ask_login<R: BufRead, W: Write>(
    p: &mut Prompter<R, W>,
    previous: Option<&Login>,
) -> Result<Login> {
    let host_default = previous.map_or("", |login| &login.host);
    let (host, pasted_port) = p.ask_valid("NNTP server hostname", host_default, parse_host)?;
    let port_default = pasted_port
        .or(previous.map(|login| login.port))
        .unwrap_or(config::DEFAULT_PORT);
    let port = p.ask_valid(
        "Port (563 is encrypted, 119 is not)",
        &port_default.to_string(),
        |raw| at_least_one(raw, "a port number between 1 and 65535"),
    )?;
    let ssl = match port {
        443 | 563 => true,
        119 => false,
        _ => {
            let same_port = previous.filter(|login| login.port == port);
            p.yes_no("Does this port use TLS?", same_port.is_none_or(|l| l.ssl))?
        }
    };

    let user_default = previous.map_or("", |login| &login.username);
    let username = p.ask("Username (blank for none)", user_default)?;
    let password = if username.is_empty() {
        String::new()
    } else {
        // Only for the same user: another account has another password.
        let kept = previous
            .filter(|login| login.username == username)
            .map_or("", |login| &login.password);
        p.secret("Password", kept)?
    };
    Ok(Login {
        host,
        port,
        ssl,
        username,
        password,
    })
}

/// Ask the remaining questions and return the resulting `config.toml` text.
fn ask_rest<R: BufRead, W: Write>(p: &mut Prompter<R, W>, login: &Login) -> Result<String> {
    let connections = p.ask_valid(
        "Parallel connections (your provider sets the maximum)",
        &config::DEFAULT_CONNECTIONS.to_string(),
        |raw| at_least_one(raw, "a number of 1 or more"),
    )?;
    let groups = p.ask_valid(
        "Newsgroups (comma-separated; one is picked per upload)",
        "alt.binaries.test",
        parse_groups,
    )?;

    p.say("\nHow should your posts appear on Usenet?")?;
    p.say("  1  Indexable:  real file names. Indexers can find and list the release.")?;
    p.say("  2  Obfuscated: random names. Made to be found only through your .nzb.")?;
    p.say("     The PAR2 files still contain the real names, unless you post with --compress.")?;
    let obfuscate = p.ask_valid("Choose 1 or 2", "", |raw| {
        match raw.to_ascii_lowercase().as_str() {
            "1" | "indexable" => Ok("none"),
            "2" | "obfuscated" => Ok("article"),
            _ => Err("enter 1 or 2".to_string()),
        }
    })?;

    p.say("")?;
    let nzb_dir = p.ask(
        "Folder for .nzb files, such as ~/nzbs (blank = next to the uploaded file)",
        "",
    )?;
    let nfo = p.yes_no("Create a .nfo file with each .nzb?", true)?;

    let mut toml = String::from(
        "# pesto configuration — generated by `pesto --config`.\n\
         # Every option: https://github.com/franzopl/pesto/blob/main/config.example.toml\n\n",
    );
    toml.push_str("[server]\n");
    toml.push_str(&format!("host = {}\n", quoted(&login.host)));
    toml.push_str(&format!("port = {}\n", login.port));
    toml.push_str(&format!("ssl = {}\n", login.ssl));
    toml.push_str(&format!("connections = {connections}\n\n"));

    if !login.username.is_empty() {
        toml.push_str("[auth]\n");
        toml.push_str(&format!("username = {}\n", quoted(&login.username)));
        toml.push_str(&format!("password = {}\n\n", quoted(&login.password)));
    }

    toml.push_str("[posting]\n");
    let group_list: Vec<_> = groups.iter().map(|group| quoted(group)).collect();
    toml.push_str(&format!("groups = [{}]\n", group_list.join(", ")));
    toml.push_str("# \"none\" posts real names; \"article\" posts random ones.\n");
    toml.push_str(&format!("obfuscate = {}\n", quoted(obfuscate)));
    toml.push_str("# from omitted: each run posts under a random identity.\n");
    toml.push_str("# Recovery data, in percent of the upload. 0 disables it.\n");
    toml.push_str(&format!("par2 = {}\n\n", config::DEFAULT_PAR2));

    toml.push_str("[output]\n");
    if nzb_dir.is_empty() {
        toml.push_str("# nzb_dir omitted: .nzb is placed next to the uploaded file.\n");
    } else {
        toml.push_str(&format!("nzb_dir = {}\n", quoted(&nzb_dir)));
    }
    toml.push_str(&format!("nfo = {nfo}\n"));
    Ok(toml)
}

struct Prompter<R, W> {
    input: R,
    output: W,
    /// Read secrets from the terminal with echo off instead of from `input`.
    hide_secrets: bool,
}

impl<R: BufRead, W: Write> Prompter<R, W> {
    fn say(&mut self, text: &str) -> Result<()> {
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
                 Run `pesto --config` in an interactive terminal"
            );
        }
        Ok(line.trim().to_string())
    }

    fn ask(&mut self, label: &str, default: &str) -> Result<String> {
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
    fn ask_valid<T>(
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

    fn yes_no(&mut self, label: &str, default: bool) -> Result<bool> {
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

fn at_least_one(raw: &str, expected: &str) -> Result<u16, String> {
    raw.parse()
        .ok()
        .filter(|number| *number > 0)
        .ok_or_else(|| format!("enter {expected}"))
}

fn parse_groups(raw: &str) -> Result<Vec<String>, String> {
    let groups: Vec<String> = raw
        .split(',')
        .map(|group| group.trim().to_string())
        .filter(|group| !group.is_empty())
        .collect();
    if groups.is_empty() {
        return Err("enter at least one newsgroup".to_string());
    }
    if groups.iter().any(|g| g.contains(char::is_whitespace)) {
        return Err("separate newsgroups with commas, not spaces".to_string());
    }
    config::validate_groups(&groups).map_err(|e| e.to_string())?;
    Ok(groups)
}

/// `value` as a TOML string, quoted and escaped.
fn quoted(value: &str) -> String {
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
mod tests;
