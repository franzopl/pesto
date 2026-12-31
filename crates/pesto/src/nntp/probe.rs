//! Check that a server accepts this account, without posting or downloading.

use anyhow::{Context, Result};

use super::response::{post_refused, AccountRejected};
use super::Connection;
use crate::config::ServerEntry;

/// Upper bound for each step of the check. Shorter than the posting timeout:
/// someone is waiting for the answer.
const PROBE_TIMEOUT_SECS: u64 = 15;

/// Connect, log in and ask to post, then hang up before sending an article.
///
/// The `POST` command is the only reliable answer about permission: the
/// greeting (RFC 3977 §5.1) precedes the login. `340` means "send the article"
/// (§6.3.1); closing the connection there leaves nothing for the server to
/// store.
pub async fn check_posting(server: &ServerEntry) -> Result<()> {
    let mut conn = log_in(server).await?;
    let resp = conn.command("POST").await?;
    if resp.code != 340 {
        return Err(post_refused(&resp));
    }
    Ok(())
}

/// Connect, log in and ask about an article that does not exist.
///
/// `STAT` (RFC 3977 §6.2.4) answers `430` when the account may read. A server
/// that wants a login only says so here (`480`), not in the greeting.
pub async fn check_reading(server: &ServerEntry) -> Result<()> {
    let mut conn = log_in(server).await?;
    let resp = conn.command("STAT <connection-check@invalid>").await?;
    if AccountRejected::applies(resp.code, &resp.text) {
        let message = format!("reading not permitted: {} {}", resp.code, resp.text);
        return Err(AccountRejected::new(message).into());
    }
    conn.quit().await;
    Ok(())
}

async fn log_in(server: &ServerEntry) -> Result<Connection> {
    let timeout = server.timeout.min(PROBE_TIMEOUT_SECS);
    let (host, port) = (&server.host, server.port);
    let mut conn =
        Connection::connect_with_proxy(host, port, server.ssl, timeout, server.proxy.as_ref())
            .await
            .with_context(|| {
                let tls = if server.ssl { "with" } else { "without" };
                format!("could not open an NNTP session with {host}:{port} {tls} TLS")
            })?;
    if let Some(username) = &server.username {
        conn.authenticate(username, server.password.as_deref().unwrap_or(""))
            .await?;
    }
    Ok(conn)
}
