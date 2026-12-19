//! Issue #238: one incomplete episode must not cost the whole `--season` pack.
//!
//! Runs the real binary against a mock NNTP server that refuses (or loses) one
//! article of episode 2, and checks both ways out: the automatic retry inside
//! the run, and a later `--reuse-nzb` run.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};

const ARTICLE_SIZE: usize = 4096;

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    /// `POST` answers 441.
    Post,
    /// `POST` answers 240, but `STAT` never finds the article.
    Stat,
}

struct State {
    fault: Fault,
    /// Faults still to inject on the cursed article.
    remaining: usize,
    injected: usize,
    /// Subjects of every accepted article.
    accepted: Vec<String>,
    subject_by_id: HashMap<String, String>,
}

#[derive(Clone)]
struct Server {
    addr: SocketAddr,
    state: Arc<Mutex<State>>,
}

impl Server {
    fn start(fault: Fault, remaining: usize) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let state = Arc::new(Mutex::new(State {
            fault,
            remaining,
            injected: 0,
            accepted: Vec::new(),
            subject_by_id: HashMap::new(),
        }));
        let shared = Arc::clone(&state);
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let state = Arc::clone(&shared);
                std::thread::spawn(move || {
                    let _ = serve(stream, &state);
                });
            }
        });
        Self { addr, state }
    }

    fn injected(&self) -> usize {
        self.state.lock().unwrap().injected
    }

    fn heal(&self) {
        self.state.lock().unwrap().remaining = 0;
    }

    /// Accepted subjects since the last call.
    fn take_accepted(&self) -> Vec<String> {
        std::mem::take(&mut self.state.lock().unwrap().accepted)
    }
}

impl State {
    fn inject(&mut self, fault: Fault, subject: &str) -> bool {
        let cursed = (subject.contains("\"Show.S01E02.mkv\"")
            || subject.contains("\"Show.S01E02.zip\""))
            && subject.contains("(2/");
        if self.fault != fault || !cursed || self.remaining == 0 {
            return false;
        }
        self.remaining -= 1;
        self.injected += 1;
        true
    }
}

fn serve(stream: TcpStream, state: &Mutex<State>) -> std::io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    writer.write_all(b"200 mock ready\r\n")?;
    let mut line = String::new();
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let command = line.trim_end();
        let reply: &[u8] = if command == "POST" {
            writer.write_all(b"340 send article\r\n")?;
            let (mut id, mut subject) = (String::new(), String::new());
            let mut raw = Vec::new();
            loop {
                raw.clear();
                if reader.read_until(b'\n', &mut raw)? == 0 {
                    return Ok(());
                }
                if raw == b".\r\n" {
                    break;
                }
                let text = String::from_utf8_lossy(&raw);
                if let Some(value) = text.strip_prefix("Message-ID: ") {
                    id = value.trim_end().to_string();
                } else if let Some(value) = text.strip_prefix("Subject: ") {
                    subject = value.trim_end().to_string();
                }
            }
            let mut state = state.lock().unwrap();
            if state.inject(Fault::Post, &subject) {
                b"441 posting failed\r\n"
            } else {
                state.accepted.push(subject.clone());
                state.subject_by_id.insert(id, subject);
                b"240 article received\r\n"
            }
        } else if let Some(id) = command.strip_prefix("STAT ") {
            let mut state = state.lock().unwrap();
            let subject = state.subject_by_id.get(id).cloned().unwrap_or_default();
            if state.inject(Fault::Stat, &subject) {
                b"430 no such article\r\n"
            } else {
                b"223 0 article exists\r\n"
            }
        } else if command == "QUIT" {
            return writer.write_all(b"205 bye\r\n");
        } else {
            b"500 unknown command\r\n"
        };
        writer.write_all(reply)?;
    }
}

struct Season {
    _dir: tempfile::TempDir,
    source: PathBuf,
    nzbs: PathBuf,
    pack: PathBuf,
    home: PathBuf,
}

impl Season {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let source = dir.path().join("Show.S01.1080p-GRP");
        let nzbs = dir.path().join("nzbs");
        let home = dir.path().join("home");
        for path in [&source, &nzbs, &home] {
            std::fs::create_dir_all(path).unwrap();
        }
        for episode in 1..=3u8 {
            std::fs::write(
                source.join(format!("Show.S01E0{episode}.mkv")),
                vec![episode; ARTICLE_SIZE * 3],
            )
            .unwrap();
        }
        Self {
            pack: dir.path().join("pack.nzb"),
            _dir: dir,
            source,
            nzbs,
            home,
        }
    }

    fn run(&self, server: &Server, extra: &[&str]) -> Output {
        let check: &[&str] = match server.state.lock().unwrap().fault {
            Fault::Post => &["--no-check"],
            Fault::Stat => &["--check", "--check-delay", "0", "--check-retries", "1"],
        };
        Command::new(env!("CARGO_BIN_EXE_pesto"))
            .env("XDG_CONFIG_HOME", &self.home)
            .env("HOME", &self.home)
            .args(["--no-ssl", "-s", "127.0.0.1", "-n", "2"])
            .args(["-P", &server.addr.port().to_string()])
            .args(["-g", "alt.binaries.test", "--no-hooks"])
            .args(["--article-size", &ARTICLE_SIZE.to_string()])
            .args(["--par2", "10", "--retries", "1"])
            .args(check)
            .arg("--nzb-dir")
            .arg(&self.nzbs)
            .arg("--out")
            .arg(&self.pack)
            .arg("--season")
            .args(extra)
            .arg(&self.source)
            .output()
            .unwrap()
    }

    /// The pack must hold every data segment once and only the season PAR2.
    fn assert_pack_complete(&self, context: &str) {
        let xml = std::fs::read_to_string(&self.pack)
            .unwrap_or_else(|error| panic!("no season pack ({error})\n{context}"));
        let parsed = pesto::nzb::parse(&xml).unwrap();
        for episode in 1..=3 {
            let name = format!("Show.S01E0{episode}.mkv");
            let parts: Vec<u32> = parsed
                .segments
                .iter()
                .filter(|segment| segment.file_name == name)
                .map(|segment| segment.part)
                .collect();
            assert_eq!(parts, [1, 2, 3], "{name}\n{context}");
        }
        let recovery: Vec<&str> = parsed
            .segments
            .iter()
            .map(|segment| segment.file_name.as_str())
            .filter(|name| name.ends_with(".par2"))
            .collect();
        assert!(!recovery.is_empty(), "{context}");
        assert!(
            recovery.iter().all(|name| !name.contains("S01E0")),
            "per-episode PAR2 left in the pack: {recovery:?}"
        );
    }
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn count(subjects: &[String], needle: &str) -> usize {
    subjects.iter().filter(|s| s.contains(needle)).count()
}

fn exists(path: &Path) -> bool {
    path.exists()
}

fn recovers(fault: Fault) {
    // A permanent fault exhausts every pass and leaves no pack behind.
    let broken = Server::start(fault, usize::MAX);
    let season = Season::new();
    let output = season.run(&broken, &[]);
    let log = stderr(&output);
    assert!(!output.status.success(), "{log}");
    assert!(log.contains("pass 2 of 2"), "{log}");
    assert!(log.contains("--reuse-nzb"), "{log}");
    assert!(!exists(&season.pack), "{log}");
    assert!(exists(&season.nzbs.join("Show.S01E01.nzb")), "{log}");
    assert!(!exists(&season.nzbs.join("Show.S01E02.nzb")), "{log}");
    assert!(
        exists(&season.nzbs.join("Show.S01E02.pesto-state")),
        "{log}"
    );
    let per_run = broken.injected();

    // Once the server recovers, only the gap and the season PAR2 are posted.
    broken.heal();
    broken.take_accepted();
    let output = season.run(&broken, &["--reuse-nzb"]);
    let log = stderr(&output);
    assert!(output.status.success(), "{log}");
    season.assert_pack_complete(&log);
    let posted = broken.take_accepted();
    assert_eq!(count(&posted, "\"Show.S01E01.mkv\""), 0, "{posted:?}");
    assert_eq!(count(&posted, "\"Show.S01E02.mkv\""), 1, "{posted:?}");
    assert_eq!(count(&posted, "\"Show.S01E03.mkv\""), 0, "{posted:?}");

    // A fault that outlasts the first pass is fixed inside the same run.
    let flaky = Server::start(fault, per_run / 3);
    let season = Season::new();
    let output = season.run(&flaky, &[]);
    let log = stderr(&output);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("pass 1 of 2"), "{log}");
    season.assert_pack_complete(&log);
    let posted = flaky.take_accepted();
    assert_eq!(count(&posted, "\"Show.S01E01.mkv\""), 3, "{posted:?}");
    assert_eq!(count(&posted, "\"Show.S01E03.mkv\""), 3, "{posted:?}");
    assert_eq!(
        count(&posted, "\"Show.S01E02.mkv\" yEnc (1/"),
        1,
        "{posted:?}"
    );
}

#[test]
fn season_recovers_from_a_refused_article() {
    recovers(Fault::Post);
}

#[test]
fn season_recovers_from_an_article_missing_on_the_server() {
    recovers(Fault::Stat);
}

#[test]
fn reuse_nzb_refuses_unusable_input_before_posting() {
    let server = Server::start(Fault::Post, 0);
    let season = Season::new();
    let output = season.run(&server, &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    server.take_accepted();

    for flags in [
        ["--reuse-nzb", "--compress=7z"],
        ["--reuse-nzb", "--password=secret"],
        ["--reuse-nzb", "--obfuscate=light"],
    ] {
        let output = season.run(&server, &flags);
        let log = stderr(&output);
        assert!(!output.status.success(), "{flags:?}");
        assert!(log.contains("--reuse-nzb cannot be combined"), "{log}");
    }

    // Episode 3 was replaced after its .nzb was written.
    std::thread::sleep(std::time::Duration::from_millis(50));
    std::fs::write(season.source.join("Show.S01E03.mkv"), b"another cut").unwrap();
    let output = season.run(&server, &["--reuse-nzb"]);
    let log = stderr(&output);
    assert!(!output.status.success(), "{log}");
    assert!(log.contains("Show.S01E03.mkv"), "{log}");
    assert!(log.contains("modified after"), "{log}");
    assert!(server.take_accepted().is_empty(), "{log}");
}

#[test]
fn reuse_nzb_keeps_same_named_files_of_episode_folders_apart() {
    let server = Server::start(Fault::Post, 0);
    let season = Season::new();
    for episode in 1..=3u8 {
        std::fs::remove_file(season.source.join(format!("Show.S01E0{episode}.mkv"))).unwrap();
        let folder = season.source.join(format!("Show.S01E0{episode}"));
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("video.mkv"), vec![episode; ARTICLE_SIZE * 2]).unwrap();
    }
    let output = season.run(&server, &[]);
    assert!(output.status.success(), "{}", stderr(&output));
    let files = |path: &Path| {
        std::fs::read_to_string(path)
            .unwrap()
            .matches("&quot;video.mkv&quot;")
            .count()
    };
    let expected = files(&season.pack);
    assert_eq!(expected, 3);
    server.take_accepted();
    let output = season.run(&server, &["--reuse-nzb"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(files(&season.pack), expected);
    assert_eq!(count(&server.take_accepted(), "video.mkv"), 0);
}

/// A compressed episode cannot resume, so the retry rebuilds and reposts it.
#[test]
fn season_retries_a_compressed_episode_in_full() {
    if pesto::compress::find_binary("7z").is_none() {
        eprintln!("skipping: 7z not found");
        return;
    }
    let broken = Server::start(Fault::Post, usize::MAX);
    let output = Season::new().run(&broken, &["--compress=zip"]);
    let log = stderr(&output);
    assert!(!output.status.success(), "{log}");
    assert!(!log.contains("--reuse-nzb"), "{log}");

    let flaky = Server::start(Fault::Post, broken.injected() / 3);
    let season = Season::new();
    let output = season.run(&flaky, &["--compress=zip"]);
    let log = stderr(&output);
    assert!(output.status.success(), "{log}");
    assert!(log.contains("pass 1 of 2"), "{log}");
    let pack = pesto::nzb::parse(&std::fs::read_to_string(&season.pack).unwrap()).unwrap();
    let parts = |name: &str| {
        pack.segments
            .iter()
            .filter(|segment| segment.file_name == name)
            .count()
    };
    assert!(parts("Show.S01E02.zip") > 1);
    assert_eq!(parts("Show.S01E02.zip"), parts("Show.S01E01.zip"));
}

/// `--cleanup` used to delete each episode right after its upload, before the
/// season PAR2 could read it.
#[test]
fn season_cleanup_waits_for_the_pack() {
    let server = Server::start(Fault::Post, 0);
    let season = Season::new();
    let output = season.run(&server, &["--cleanup"]);
    let log = stderr(&output);
    assert!(output.status.success(), "{log}");
    season.assert_pack_complete(&log);
    assert_eq!(std::fs::read_dir(&season.source).unwrap().count(), 0);
}

#[test]
fn season_cleanup_keeps_every_source_when_the_pack_fails() {
    let server = Server::start(Fault::Post, usize::MAX);
    let season = Season::new();
    let output = season.run(&server, &["--cleanup"]);
    assert!(!output.status.success(), "{}", stderr(&output));
    assert_eq!(std::fs::read_dir(&season.source).unwrap().count(), 3);

    server.heal();
    let output = season.run(&server, &["--cleanup", "--reuse-nzb"]);
    let log = stderr(&output);
    assert!(output.status.success(), "{log}");
    season.assert_pack_complete(&log);
    assert_eq!(std::fs::read_dir(&season.source).unwrap().count(), 0);
}

#[test]
fn cleanup_never_touches_sources_when_nothing_is_posted() {
    let server = Server::start(Fault::Post, 0);
    for mode in ["--dry-run", "--par2-only"] {
        let season = Season::new();
        let output = season.run(&server, &["--cleanup", mode]);
        assert!(output.status.success(), "{mode}: {}", stderr(&output));
        for episode in 1..=3 {
            let path = season.source.join(format!("Show.S01E0{episode}.mkv"));
            assert!(exists(&path), "{mode} deleted {}", path.display());
        }
    }
    assert!(server.take_accepted().is_empty());
}
