//! Per-NZB early stop (`CheckConfig::stop_missing_pct`).
//!
//! Unlike `fail_fast`, which ends the whole run on the first miss, each NZB
//! has its own allowance: once more than that share of its content segments is
//! confirmed missing, only *its* remaining segments are skipped.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use super::plan::WorkItem;
use crate::queue::DownloadQueue;

/// `STAT`s pipelined per round trip while an NZB is still unproven or is
/// already missing segments. Some servers answer a miss hundreds of times
/// slower than a hit, so a full pipeline on every connection would spend
/// longer on requests in flight than the early stop saves.
const CAUTIOUS_DEPTH: usize = 8;
/// Answers needed before an NZB may use the full pipeline depth.
const PROBE_ANSWERS: u32 = 64;
/// One miss in this many answers (5%) keeps an NZB on `CAUTIOUS_DEPTH`.
const CAUTIOUS_MISS_RATIO: u64 = 20;

struct NzbState {
    /// Content segments that may be missing before the NZB is given up on.
    allowance: f64,
    /// True when the NZB lists nothing but PAR2: it then counts as content.
    only_par2: bool,
    answers: AtomicU32,
    misses: AtomicU32,
    content_misses: AtomicU32,
    stopped: AtomicBool,
}

pub(super) struct StopTracker {
    /// Empty when no threshold is configured: every method is then a no-op.
    nzbs: Vec<NzbState>,
}

/// PAR2 volumes are redundancy: losing them does not make a release incomplete.
fn is_par2(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".par2")
}

impl StopTracker {
    pub(super) fn new(queues: &[DownloadQueue], stop_missing_pct: Option<f64>) -> Self {
        let Some(pct) = stop_missing_pct else {
            return Self { nzbs: Vec::new() };
        };
        let nzbs = queues
            .iter()
            .map(|queue| {
                let count = |par2: bool| -> usize {
                    queue
                        .files
                        .iter()
                        .filter(|f| is_par2(&f.name) == par2)
                        .map(|f| f.segments.len())
                        .sum()
                };
                let content = count(false);
                let only_par2 = content == 0;
                let total = if only_par2 { count(true) } else { content };
                NzbState {
                    allowance: total as f64 * pct / 100.0,
                    only_par2,
                    answers: AtomicU32::new(0),
                    misses: AtomicU32::new(0),
                    content_misses: AtomicU32::new(0),
                    stopped: AtomicBool::new(false),
                }
            })
            .collect();
        Self { nzbs }
    }

    pub(super) fn is_stopped(&self, queue_idx: usize) -> bool {
        self.nzbs
            .get(queue_idx)
            .is_some_and(|n| n.stopped.load(Ordering::Relaxed))
    }

    /// Record one definitive, final answer. Never called for a segment that a
    /// lower-priority tier could still have, nor for an unreachable one.
    pub(super) fn record(&self, item: &WorkItem, present: bool) {
        let Some(nzb) = self.nzbs.get(item.queue_idx) else {
            return;
        };
        nzb.answers.fetch_add(1, Ordering::Relaxed);
        if present {
            return;
        }
        nzb.misses.fetch_add(1, Ordering::Relaxed);
        if nzb.only_par2 || !is_par2(&item.file_name) {
            let missing = nzb.content_misses.fetch_add(1, Ordering::Relaxed) + 1;
            if f64::from(missing) > nzb.allowance {
                nzb.stopped.store(true, Ordering::Relaxed);
            }
        }
    }

    /// How many `STAT`s a batch may hold while it includes this NZB.
    pub(super) fn depth(&self, queue_idx: usize, configured: usize) -> usize {
        let Some(nzb) = self.nzbs.get(queue_idx) else {
            return configured;
        };
        let answers = nzb.answers.load(Ordering::Relaxed);
        let misses = nzb.misses.load(Ordering::Relaxed);
        if answers < PROBE_ANSWERS || u64::from(misses) * CAUTIOUS_MISS_RATIO >= u64::from(answers)
        {
            configured.min(CAUTIOUS_DEPTH)
        } else {
            configured
        }
    }
}
