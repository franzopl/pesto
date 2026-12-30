//! Compression integration using a mock NNTP server, without executing hooks.
//! Hook input paths and environment values are checked by pure CLI unit tests.

use std::io::{BufRead, BufReader, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::Command;

fn spawn_accepting_server() -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();

    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            std::thread::spawn(move || handle_connection(stream));
        }
    });

    addr
}

fn handle_connection(stream: TcpStream) {
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return,
    };
    let mut reader = BufReader::new(stream);
    if writer.write_all(b"200 pesto mock ready\r\n").is_err() {
        return;
    }

    let mut line = String::new();
    loop {
        line.clear();
        match reader.read_line(&mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => {}
        }
        let command = line.trim_end().to_string();

        if command == "POST" {
            if writer.write_all(b"340 send article\r\n").is_err() {
                return;
            }
            let mut raw = Vec::new();
            loop {
                raw.clear();
                match reader.read_until(b'\n', &mut raw) {
                    Ok(0) | Err(_) => return,
                    Ok(_) => {}
                }
                if raw == b".\r\n" {
                    break;
                }
            }
            if writer
                .write_all(b"240 <article@test> Article received OK\r\n")
                .is_err()
            {
                return;
            }
        } else if command.starts_with("MODE READER") {
            if writer.write_all(b"200 reader mode\r\n").is_err() {
                return;
            }
        } else if command == "QUIT" {
            let _ = writer.write_all(b"205 bye\r\n");
            return;
        } else if writer.write_all(b"500 unknown command\r\n").is_err() {
            return;
        }
    }
}

/// Post `inputs` through the mock server and return the written `.nzb`.
fn post_and_read_nzb(
    dir: &std::path::Path,
    extra: &[&str],
    inputs: &[std::path::PathBuf],
) -> String {
    let addr = spawn_accepting_server();
    let out = dir.join("out.nzb");
    let xdg_home = tempfile::tempdir().unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_pesto"))
        .env("XDG_CONFIG_HOME", xdg_home.path())
        .arg("--no-ssl")
        .args(["-s", "127.0.0.1"])
        .args(["-P", &addr.port().to_string()])
        .args(["-g", "alt.binaries.test"])
        .args(["-n", "1"])
        .args(["--par2", "0"])
        .args([
            "--no-check",
            "--no-hooks",
            "--no-history",
            "--no-session-log",
        ])
        .args(extra)
        .args(["-o", out.to_str().unwrap()])
        .args(inputs)
        .output()
        .expect("failed to run pesto");

    assert!(
        output.status.success(),
        "pesto exited with {}\nstdout:\n{}\nstderr:\n{}",
        output.status,
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    std::fs::read_to_string(out).unwrap()
}

#[test]
fn compression_posts_the_archive_without_executing_hooks() {
    if which_7z_missing() {
        eprintln!("skipping: 7z not found in PATH");
        return;
    }

    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("movie.mkv");
    std::fs::write(&input, vec![0xABu8; 64]).unwrap();

    let nzb = post_and_read_nzb(dir.path(), &["--compress"], &[input]);
    assert!(
        nzb.contains(".7z"),
        "the upload must contain the compressed archive: {nzb}"
    );
    // Issue #229: pesto created the archive, so it declares the store mode.
    assert!(
        nzb.contains(r#"<meta type="tag">archive:7z-store</meta>"#),
        "missing archive tag: {nzb}"
    );
}

/// PAR2 describes the archive under its NZB name, so a release name in the NZB
/// would also be readable from any recovery volume.
#[test]
fn article_mode_publishes_a_random_archive_name() {
    if which_7z_missing() {
        eprintln!("skipping: 7z not found in PATH");
        return;
    }
    for (mode, hidden) in [("article", true), ("light", true), ("full", false)] {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("Secret.Release.mkv");
        std::fs::write(&input, vec![0xABu8; 64]).unwrap();

        let obfuscate = format!("--obfuscate={mode}");
        let nzb = post_and_read_nzb(dir.path(), &["--compress", &obfuscate], &[input]);
        assert!(nzb.contains(".7z"), "{mode}: {nzb}");
        assert_eq!(!nzb.contains("Secret.Release"), hidden, "{mode}: {nzb}");
    }
}

#[test]
fn loose_upload_declares_no_archive() {
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("movie.mkv");
    std::fs::write(&input, vec![0xABu8; 64]).unwrap();

    let nzb = post_and_read_nzb(dir.path(), &[], &[input]);
    assert!(
        nzb.contains(r#"<meta type="tag">archive:none</meta>"#),
        "missing archive:none tag: {nzb}"
    );
}

#[test]
fn archive_pesto_did_not_create_gets_no_archive_tag() {
    let dir = tempfile::tempdir().unwrap();
    // Named like an archive but unreadable: pesto posts it as given and
    // must not guess how it was made.
    let input = dir.path().join("movie.part1.rar");
    std::fs::write(&input, vec![0xABu8; 64]).unwrap();

    let nzb = post_and_read_nzb(dir.path(), &[], &[input]);
    assert!(nzb.contains("movie.part1.rar"), "{nzb}");
    assert!(!nzb.contains("archive:"), "unexpected archive tag: {nzb}");
}

#[test]
fn pre_existing_archive_is_inspected_from_disk() {
    let Some(bin) = pesto::compress::find_binary("7z") else {
        eprintln!("skipping: 7z not found in PATH");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let movie = dir.path().join("movie.mkv");
    std::fs::write(&movie, vec![0x41u8; 64 * 1024]).unwrap();
    // A compressed 7z made outside pesto: posted as given, but its headers
    // say how it was made (issue #229, part A).
    let archive = dir.path().join("movie.7z");
    let status = Command::new(bin)
        .args(["a", "-mx=5", "-bd", "-y"])
        .arg(&archive)
        .arg(&movie)
        .stdout(std::process::Stdio::null())
        .status()
        .unwrap();
    assert!(status.success());

    let nzb = post_and_read_nzb(dir.path(), &[], &[archive]);
    assert!(
        nzb.contains(r#"<meta type="tag">archive:7z-compressed</meta>"#),
        "missing archive tag: {nzb}"
    );
}

#[test]
fn compress_level_tags_the_archive_as_compressed() {
    if which_7z_missing() {
        eprintln!("skipping: 7z not found in PATH");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let input = dir.path().join("book.txt");
    std::fs::write(&input, "lorem ipsum ".repeat(4_000)).unwrap();

    let nzb = post_and_read_nzb(
        dir.path(),
        &["--compress", "--compress-level", "5"],
        &[input],
    );
    assert!(
        nzb.contains(r#"<meta type="tag">archive:7z-compressed</meta>"#),
        "missing archive tag: {nzb}"
    );
}

fn which_7z_missing() -> bool {
    pesto::compress::find_binary("7z").is_none()
}
