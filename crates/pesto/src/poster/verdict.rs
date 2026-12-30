//! Stop a run early when every server refuses the account.
//!
//! A wrong password or an account that may not post fails the same way for
//! every article. Without this, each one goes through all its attempts and is
//! reported separately.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::OnceLock;

use crate::nntp::AccountRejected;

/// Refusals needed before a server counts as refusing the account: as many as
/// one article gets by default. Some providers word a connection limit in a
/// way that looks like a bad login, and a refusal can be a passing fault; a
/// single reply must not end a run whose other connections are still starting.
const REFUSALS: u32 = crate::config::DEFAULT_RETRIES;

#[derive(Default)]
struct ServerVerdict {
    logged_in: AtomicBool,
    login_refusals: AtomicU32,
    posted: AtomicBool,
    post_refusals: AtomicU32,
}

impl ServerVerdict {
    /// A login or a post that worked outweighs any number of refusals.
    fn refuses_account(&self) -> bool {
        let refused = |worked: &AtomicBool, refusals: &AtomicU32| {
            !worked.load(Ordering::Relaxed) && refusals.load(Ordering::Relaxed) >= REFUSALS
        };
        refused(&self.logged_in, &self.login_refusals) || refused(&self.posted, &self.post_refusals)
    }
}

/// What each server has answered so far in one run.
pub(super) struct AccountVerdict {
    servers: Vec<ServerVerdict>,
    reason: OnceLock<String>,
}

impl AccountVerdict {
    pub(super) fn new(servers: usize) -> Self {
        Self {
            servers: (0..servers).map(|_| ServerVerdict::default()).collect(),
            reason: OnceLock::new(),
        }
    }

    pub(super) fn logged_in(&self, server: usize) {
        self.servers[server]
            .logged_in
            .store(true, Ordering::Relaxed);
    }

    pub(super) fn posted(&self, server: usize) {
        self.servers[server].posted.store(true, Ordering::Relaxed);
    }

    /// Record a failed connection attempt; true when the run should stop.
    pub(super) fn login_failed(&self, server: usize, error: &anyhow::Error) -> bool {
        self.refused(&self.servers[server].login_refusals, error)
    }

    /// Record a failed post; true when the run should stop.
    pub(super) fn post_failed(&self, server: usize, error: &anyhow::Error) -> bool {
        self.refused(&self.servers[server].post_refusals, error)
    }

    fn refused(&self, refusals: &AtomicU32, error: &anyhow::Error) -> bool {
        if error.downcast_ref::<AccountRejected>().is_some() {
            refusals.fetch_add(1, Ordering::Relaxed);
            if self.servers.iter().all(ServerVerdict::refuses_account) {
                let _ = self.reason.set(format!("{error:#}"));
            }
        }
        self.stopped()
    }

    pub(super) fn stopped(&self) -> bool {
        self.reason.get().is_some()
    }

    /// Why the run stopped, when it did.
    pub(super) fn reason(&self) -> Option<&str> {
        self.reason.get().map(String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::{anyhow, Context};

    fn rejected() -> anyhow::Error {
        Err::<(), _>(AccountRejected::new("481 bad".into()))
            .context("connect to host (server 0)")
            .unwrap_err()
    }

    #[test]
    fn repeated_refusals_stop_the_run() {
        let verdict = AccountVerdict::new(1);
        for _ in 1..REFUSALS {
            assert!(!verdict.login_failed(0, &rejected()));
        }
        assert!(verdict.login_failed(0, &rejected()));
        let reason = verdict.reason().unwrap();
        assert!(reason.contains("connect to host") && reason.contains("481 bad"));
    }

    #[test]
    fn network_errors_never_stop_the_run() {
        let verdict = AccountVerdict::new(1);
        for _ in 0..10 {
            assert!(!verdict.login_failed(0, &anyhow!("connection reset")));
            assert!(!verdict.post_failed(0, &anyhow!("timed out")));
        }
    }

    #[test]
    fn a_working_login_or_post_outweighs_refusals() {
        let verdict = AccountVerdict::new(1);
        verdict.logged_in(0);
        for _ in 0..5 {
            assert!(!verdict.login_failed(0, &rejected()));
        }
        verdict.posted(0);
        for _ in 0..5 {
            assert!(!verdict.post_failed(0, &rejected()));
        }
    }

    #[test]
    fn every_server_has_to_refuse() {
        let verdict = AccountVerdict::new(2);
        for _ in 0..5 {
            assert!(!verdict.login_failed(0, &rejected()));
        }
        verdict.logged_in(1);
        for _ in 1..REFUSALS {
            assert!(!verdict.post_failed(1, &rejected()));
        }
        assert!(verdict.post_failed(1, &rejected()));
    }
}
