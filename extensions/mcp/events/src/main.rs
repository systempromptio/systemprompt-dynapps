//! Entry point for the `events` MCP server binary.
//!
//! No hand-written server: core's toolset host builds the toolsets this
//! server's deployment lists under `toolsets:` and serves them, `events/list`
//! and `events/stream` included for those that declare event types (MCP Events,
//! SEP-3415). `demo-events` is core's; an extension adds its own toolsets with
//! `submit_toolset!` and is linked here. `declared-notices` is this
//! instance's: one event type per channel of `services/config/notices.yaml`
//! that declares an `event:`, so an event this instance needs is a
//! declaration and not a release.

use anyhow::{Context, Result};
use std::env;
use std::sync::Arc;
use std::time::Duration;
use systemprompt::identifiers::McpServerId;
use systemprompt::system::HostContext;
// Why: core discovers the governance authz hook, the connection snapshot
// source, the group/project/role subject providers and the document template
// providers through inventory, so the crates that register them must be
// linked into this binary or rules on those bands never fire here and the
// install's compiled-in template is missing. The external secrets source is
// found the same way, so a profile naming `onepassword` needs that crate too.
// Why: `declared-notices` registers itself with `submit_toolset!`, an
// inventory submission too, so the deployment's `toolsets:` entry finds it
// only when this crate is linked here.
use dynapps_notices as _;
use systemprompt_secrets_onepassword as _;
use systemprompt_web_admin_governance as _;
use systemprompt_web_admin_identity as _;
use systemprompt_web_admin_platform as _;
use systemprompt_web_shared as _;

const DEFAULT_SERVICE_ID: &str = "events";
const DEFAULT_PORT: u16 = 5016;
const DEFAULT_STARTUP_TIMEOUT_SECS: u64 = 60;

fn port() -> u16 {
    env::var("MCP_PORT").map_or_else(
        |_| {
            tracing::warn!(default = DEFAULT_PORT, "MCP_PORT not set, using default");
            DEFAULT_PORT
        },
        |p| {
            p.parse::<u16>().unwrap_or_else(|e| {
                tracing::warn!(error = %e, port = %p, default = DEFAULT_PORT, "Invalid MCP_PORT, using default");
                DEFAULT_PORT
            })
        },
    )
}

fn startup_timeout() -> Duration {
    let secs = env::var("MCP_STARTUP_TIMEOUT_SECS").map_or(DEFAULT_STARTUP_TIMEOUT_SECS, |s| {
        s.parse::<u64>().unwrap_or_else(|e| {
            tracing::warn!(error = %e, value = %s, default = DEFAULT_STARTUP_TIMEOUT_SECS, "Invalid MCP_STARTUP_TIMEOUT_SECS, using default");
            DEFAULT_STARTUP_TIMEOUT_SECS
        })
    });
    Duration::from_secs(secs)
}

async fn init_context() -> Result<Arc<HostContext>> {
    Ok(Arc::new(
        HostContext::from_process_env()
            .await
            .context("Failed to initialize the MCP host context")?,
    ))
}

// Why: reqwest is built without a bundled crypto provider (core enables
// `rustls-no-provider`), so this binary, which does not enter through
// `systemprompt::cli::run`, installs ring before the first client is built.
fn install_tls_crypto_provider() {
    if rustls::crypto::CryptoProvider::get_default().is_some() {
        return;
    }
    if rustls::crypto::aws_lc_rs::default_provider()
        .install_default()
        .is_err()
    {
        tracing::debug!("rustls crypto provider was installed concurrently");
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    install_tls_crypto_provider();
    systemprompt::logging::init_console_logging();

    let addr = format!("127.0.0.1:{}", port());
    // Why: core's supervisor judges this process by pid and port, so the port
    // is claimed before the slow, bounded bring-up and a clash fails at once.
    let listener = systemprompt::mcp::bind_loopback(port())
        .await
        .with_context(|| format!("Failed to bind {addr}"))?;
    let timeout = startup_timeout();
    let ctx = tokio::time::timeout(timeout, init_context())
        .await
        .with_context(|| {
            format!(
                "Startup did not complete within {}s (MCP_STARTUP_TIMEOUT_SECS)",
                timeout.as_secs()
            )
        })??;

    let service_id = env::var("MCP_SERVICE_ID")
        .map_or_else(
            |_| {
                tracing::warn!(
                    default = DEFAULT_SERVICE_ID,
                    "MCP_SERVICE_ID not set, using default"
                );
                McpServerId::try_new(DEFAULT_SERVICE_ID)
            },
            McpServerId::try_new,
        )
        .context("Invalid MCP_SERVICE_ID")?;

    tracing::info!(
        service_id = %service_id,
        addr = %addr,
        "events MCP server listening"
    );

    systemprompt::system::mcp_host::serve_on(ctx, service_id, listener).await?;
    Ok(())
}
