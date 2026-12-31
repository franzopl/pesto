//! A server that refuses the account (wrong password, no posting permission)
//! ends the run at once with one reason, instead of every article going
//! through its retries and being reported separately.
#[path = "integration/config.rs"]
mod config;
use config::make_config;

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use pesto::config::{Config, ObfuscateMode, ServerEntry};
use pesto::nntp::{check_posting, check_reading, AccountRejected};
use pesto::poster::{post_files, PostOutcome};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

#[derive(Clone, Copy)]
struct Replies {
    pass: &'static str,
    post: &'static str,
    stat: &'static str,
}

const WORKING: Replies = Replies {
    pass: "281 ok",
    post: "340 send",
    stat: "430 no such article",
};
const BAD_PASSWORD: Replies = Replies {
    pass: "481 Authentication failed",
    ..WORKING
};
const NO_POSTING: Replies = Replies {
    post: "440 Posting not allowed",
    ..WORKING
};

#[derive(Default)]
struct Seen {
    logins: AtomicUsize,
    articles: AtomicUsize,
    /// Bytes received after a `340`.
    article_bytes: AtomicUsize,
}

async fn mock(replies: Replies) -> (u16, Arc<Seen>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let seen = Arc::new(Seen::default());
    let counters = seen.clone();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = counters.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut read = BufReader::new(read);
                let mut reply = "200 mock";
                loop {
                    if write
                        .write_all(format!("{reply}\r\n").as_bytes())
                        .await
                        .is_err()
                    {
                        return;
                    }
                    let mut line = Vec::new();
                    if reply.starts_with("340") {
                        while line != b".\r\n" {
                            line.clear();
                            match read.read_until(b'\n', &mut line).await {
                                Ok(n) if n > 0 => seen.article_bytes.fetch_add(n, Ordering::SeqCst),
                                _ => return,
                            };
                        }
                        seen.articles.fetch_add(1, Ordering::SeqCst);
                        reply = "240 posted";
                        continue;
                    }
                    if read.read_until(b'\n', &mut line).await.unwrap_or(0) == 0 {
                        return;
                    }
                    reply = match &line[..4] {
                        b"AUTH" if line.starts_with(b"AUTHINFO USER") => "381 password",
                        b"AUTH" => {
                            seen.logins.fetch_add(1, Ordering::SeqCst);
                            replies.pass
                        }
                        b"POST" => replies.post,
                        b"STAT" => replies.stat,
                        _ => "205 bye",
                    };
                }
            });
        }
    });
    (port, seen)
}

fn config(port: u16, connections: usize) -> Config {
    Config {
        connections,
        retries: 3,
        retry_delay: 1,
        check: false,
        history: false,
        no_hooks: true,
        ..make_config(port)
    }
}

fn server(port: u16) -> ServerEntry {
    config(port, 1).all_servers().next().unwrap()
}

/// Post a file of 40 articles.
async fn post(config: &Config) -> (PostOutcome, Duration) {
    post_bytes(config, 4000).await
}

async fn post_bytes(config: &Config, size: usize) -> (PostOutcome, Duration) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("movie.bin");
    std::fs::write(&path, vec![7u8; size]).unwrap();
    let inputs = pesto::walk::expand_inputs(&[path]).unwrap();
    let started = Instant::now();
    let outcome = post_files(config, &inputs).await.unwrap();
    (outcome, started.elapsed())
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_account_stops_the_run_with_one_reason() {
    for (replies, expected) in [
        (BAD_PASSWORD, "code 481"),
        (NO_POSTING, "440 Posting not allowed"),
    ] {
        for connections in [1, 4] {
            for pipeline_depth in [1, 4] {
                let (port, _) = mock(replies).await;
                let config = Config {
                    pipeline_depth,
                    ..config(port, connections)
                };
                let (outcome, elapsed) = post(&config).await;
                let reason = outcome.failure_reason.unwrap();
                assert!(reason.contains(expected), "{reason}");
                assert!(outcome.cancelled);
                assert!(outcome.failures.is_empty(), "{:?}", outcome.failures);
                assert!(outcome.segments.is_empty());
                // Forty articles with two one-second pauses each took far longer.
                assert!(elapsed < Duration::from_secs(4), "{elapsed:?}");
            }
        }
    }
}

/// Files over 8 MiB are read ahead by a separate task, which must also stop.
#[tokio::test(flavor = "multi_thread")]
async fn a_large_file_does_not_hang_the_stopped_run() {
    let (port, _) = mock(BAD_PASSWORD).await;
    for par2_before_upload in [false, true] {
        let config = Config {
            article_size: 100_000,
            par2: 10,
            par2_before_upload,
            ..config(port, 2)
        };
        let run = post_bytes(&config, 20_000_000);
        let (outcome, _) = tokio::time::timeout(Duration::from_secs(60), run)
            .await
            .expect("the run hung");
        assert!(outcome.failure_reason.unwrap().contains("code 481"));
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a_second_server_still_takes_over() {
    let (bad, _) = mock(BAD_PASSWORD).await;
    let (good, seen) = mock(WORKING).await;
    let config = Config {
        extra_servers: vec![server(good)],
        ..config(bad, 1)
    };
    let (outcome, _) = post(&config).await;
    assert_eq!(outcome.failure_reason, None);
    assert_eq!(outcome.segments.len(), 40);
    assert_eq!(seen.articles.load(Ordering::SeqCst), 40);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_connection_limit_is_still_retried() {
    let (port, seen) = mock(Replies {
        pass: "481 too many connections",
        ..WORKING
    })
    .await;
    let config = Config {
        retry_delay: 0,
        ..config(port, 1)
    };
    let (outcome, _) = post(&config).await;
    assert_eq!(outcome.failure_reason, None);
    assert_eq!(outcome.failures.len(), 40);
    assert!(seen.logins.load(Ordering::SeqCst) >= 120);
}

#[tokio::test]
async fn the_account_check_never_sends_an_article() {
    let (port, seen) = mock(WORKING).await;
    check_posting(&server(port)).await.unwrap();
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(seen.articles.load(Ordering::SeqCst), 0);
    assert_eq!(seen.article_bytes.load(Ordering::SeqCst), 0);

    for replies in [BAD_PASSWORD, NO_POSTING] {
        let (port, _) = mock(replies).await;
        let error = check_posting(&server(port)).await.unwrap_err();
        assert!(error.downcast_ref::<AccountRejected>().is_some());
    }
}

#[tokio::test]
async fn the_reading_check_needs_no_posting_permission() {
    let (port, _) = mock(NO_POSTING).await;
    check_reading(&server(port)).await.unwrap();

    let login_required = Replies {
        stat: "480 Authentication required",
        ..WORKING
    };
    for replies in [BAD_PASSWORD, login_required] {
        let (port, _) = mock(replies).await;
        let error = check_reading(&server(port)).await.unwrap_err();
        assert!(error.downcast_ref::<AccountRejected>().is_some());
    }
}

#[tokio::test]
async fn the_account_check_names_an_unreachable_server() {
    // Bind and drop, so nothing listens on the port.
    let port = TcpListener::bind("127.0.0.1:0")
        .await
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let error = format!("{:#}", check_posting(&server(port)).await.unwrap_err());
    assert!(
        error.contains(&format!("127.0.0.1:{port} without TLS")),
        "{error}"
    );
}
