//! `CheckConfig::stop_missing_pct` against a local fake NNTP server (loopback
//! only): one dead NZB is given up on without affecting the others.

use std::collections::HashSet;
use std::net::SocketAddr;

use pesto::config::ServerEntry;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use penne::check::{check_nzbs, CheckConfig, CheckMethod, CheckOutcome};
use penne::config::ServerTier;
use penne::queue::{DownloadQueue, QueuedFile, QueuedSegment};

/// Answers `STAT`/`HEAD` as present only for the bare Message-IDs in `known`.
async fn spawn_stat_server(known: HashSet<&'static str>) -> SocketAddr {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(serve(stream, known.clone()));
        }
    });
    addr
}

async fn serve(stream: TcpStream, known: HashSet<&'static str>) {
    let (r, mut w) = stream.into_split();
    let mut lines = BufReader::new(r).lines();
    let mut reply = "200 mock ready\r\n".to_string();
    loop {
        if w.write_all(reply.as_bytes()).await.is_err() {
            return;
        }
        let Ok(Some(line)) = lines.next_line().await else {
            return;
        };
        let (cmd, id) = line.split_once(' ').unwrap_or((&line, ""));
        let present = known.contains(id.trim_matches(['<', '>']));
        reply = match (cmd, present) {
            ("STAT", true) => format!("223 0 {id}\r\n"),
            ("HEAD", true) => format!("221 0 {id}\r\nSubject: x\r\n.\r\n"),
            ("STAT" | "HEAD", false) => "430 No such article\r\n".to_string(),
            _ => "205 bye\r\n".to_string(),
        };
    }
}

fn server_entry(addr: SocketAddr) -> ServerEntry {
    ServerEntry {
        host: addr.ip().to_string(),
        port: addr.port(),
        ssl: false,
        connections: 1,
        username: None,
        password: None,
        retry_delay: 0,
        timeout: 5,
        proxy: None,
    }
}

fn queue_with(files: &[(&str, &[&str])]) -> DownloadQueue {
    DownloadQueue {
        files: files
            .iter()
            .map(|(name, ids)| QueuedFile {
                name: name.to_string(),
                segments: ids
                    .iter()
                    .enumerate()
                    .map(|(i, id)| QueuedSegment {
                        message_id: id.to_string(),
                        part: (i + 1) as u32,
                        bytes: 4,
                    })
                    .collect(),
            })
            .collect(),
    }
}

/// `count` ids with a common prefix, leaked to fit the fake server's `&'static str`.
fn ids(prefix: &str, count: usize) -> Vec<&'static str> {
    (0..count)
        .map(|i| &*Box::leak(format!("{prefix}{i}@x").into_boxed_str()))
        .collect()
}

fn stop_at(pct: f64, method: CheckMethod) -> CheckConfig {
    CheckConfig {
        stop_missing_pct: Some(pct),
        ..CheckConfig::new(method, 0)
    }
}

/// Final outcomes plus the ones streamed while running, which is what
/// `--json` prints; both must agree.
async fn check_both_ways(
    queues: &[DownloadQueue],
    tiers: &[ServerTier],
    config: &CheckConfig,
) -> Vec<CheckOutcome> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let outcomes = check_nzbs(queues, tiers, config, None, Some(tx))
        .await
        .unwrap();
    let mut streamed = 0;
    while let Some((idx, line)) = rx.recv().await {
        let last = &outcomes[idx];
        assert_eq!(line.missing.len(), last.missing.len());
        assert_eq!(line.unreachable.len(), last.unreachable.len());
        assert_eq!(line.skipped, last.skipped);
        assert_eq!(line.stopped_early, last.stopped_early);
        assert_eq!(line.total_present, last.total_present);
        streamed += 1;
    }
    assert_eq!(streamed, queues.len(), "one line per NZB");
    outcomes
}

#[tokio::test]
async fn stop_missing_pct_gives_up_on_the_dead_nzb_only() {
    let (dead, alive) = (ids("dead", 1000), ids("alive", 1000));
    let addr = spawn_stat_server(alive.iter().copied().collect()).await;
    let queues = [
        queue_with(&[("dead.bin", &dead)]),
        queue_with(&[("alive.bin", &alive)]),
    ];
    for method in [CheckMethod::Stat, CheckMethod::Head] {
        let out = check_both_ways(
            &queues,
            &[ServerTier::solo(ServerEntry {
                connections: 4,
                ..server_entry(addr)
            })],
            &stop_at(10.0, method),
        )
        .await;

        assert!(out[0].stopped_early);
        // Past 10%, and only what 4 connections had in flight beyond it:
        // the full 128-deep pipeline would have asked for hundreds more.
        let missing = out[0].missing.len();
        assert!((101..=140).contains(&missing), "{method}: {missing}");
        assert_eq!(out[0].skipped as usize, 1000 - missing);
        assert!(!out[0].is_complete() && !out[0].is_conclusive());

        assert!(out[1].is_complete());
        assert_eq!(out[1].total_present, 1000);
    }
}

#[tokio::test]
async fn stop_missing_pct_never_triggers_at_or_below_the_threshold() {
    let all = ids("seg", 200);
    let addr = spawn_stat_server(all[20..].iter().copied().collect()).await;
    let queues = [queue_with(&[("movie.bin", &all)])];
    let out = check_both_ways(
        &queues,
        &[ServerTier::solo(server_entry(addr))],
        &stop_at(10.0, CheckMethod::Stat),
    )
    .await;

    assert!(!out[0].stopped_early);
    assert_eq!((out[0].missing.len(), out[0].total_present), (20, 180));
}

#[tokio::test]
async fn stop_missing_pct_ignores_par2_unless_it_is_all_there_is() {
    let (movie, par2) = (ids("movie", 100), ids("par", 100));
    let addr = spawn_stat_server(movie.iter().copied().collect()).await;
    let tiers = [ServerTier::solo(server_entry(addr))];
    let config = stop_at(10.0, CheckMethod::Stat);

    let with_content = [queue_with(&[
        ("r.vol0+1.PAR2", &par2),
        ("movie.bin", &movie),
    ])];
    let out = check_both_ways(&with_content, &tiers, &config).await;
    assert!(!out[0].stopped_early);
    assert_eq!((out[0].missing.len(), out[0].total_present), (100, 100));

    let only_par2 = [queue_with(&[("r.par2", &par2)])];
    let out = check_both_ways(&only_par2, &tiers, &config).await;
    assert!(out[0].stopped_early);
}

#[tokio::test]
async fn stop_missing_pct_waits_for_the_backup_server() {
    let all = ids("seg", 100);
    let primary = spawn_stat_server(HashSet::new()).await;
    let backup = spawn_stat_server(all.iter().copied().collect()).await;
    let out = check_both_ways(
        &[queue_with(&[("movie.bin", &all)])],
        &[
            ServerTier::solo(server_entry(primary)),
            ServerTier::solo(server_entry(backup)),
        ],
        &stop_at(10.0, CheckMethod::Stat),
    )
    .await;

    assert!(out[0].is_complete());
}

#[tokio::test]
async fn stop_missing_pct_does_not_count_unreachable_as_missing() {
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = closed.local_addr().unwrap();
    drop(closed);
    let out = check_both_ways(
        &[queue_with(&[("movie.bin", &ids("seg", 50))])],
        &[ServerTier::solo(server_entry(addr))],
        &stop_at(10.0, CheckMethod::Stat),
    )
    .await;

    assert!(!out[0].stopped_early);
    assert_eq!(out[0].unreachable.len(), 50);
}
