//! Check that a server accepts this account's posts, without posting.

use anyhow::{Context, Result};

use super::response::post_refused;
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
    let resp = conn.command("POST").await?;
    if resp.code != 340 {
        return Err(post_refused(&resp));
    }
    Ok(())
}
