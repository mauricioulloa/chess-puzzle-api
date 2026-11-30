use crate::api::catalog::Catalog;
use crate::api::query::Sampler;
use crate::api::routes;
use crate::auth::keys::KeyStore;
use crate::auth::middleware::AuthState;
use crate::db::{self, pool};
use anyhow::{Context, Result};
use clap::Args;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::net::TcpListener;

#[derive(Args, Debug)]
pub struct ServeArgs {
    /// Path to the puzzle database built by `import`
    #[arg(long, env = "PUZZLES_DB", default_value = "data/puzzles.db")]
    pub db: PathBuf,

    /// Address to listen on
    #[arg(long, env = "BIND_ADDR", default_value = "127.0.0.1:8080")]
    pub bind: String,

    /// Number of pooled read connections
    #[arg(long, env = "POOL_SIZE", default_value_t = 8)]
    pub pool_size: u32,

    /// Path to the read-write database holding API keys
    #[arg(long, env = "API_DB", default_value = "data/api.db")]
    pub api_db: PathBuf,

    /// Requests per minute allowed without an API key
    #[arg(long, env = "ANONYMOUS_LIMIT", default_value_t = 30)]
    pub anonymous_limit: u32,

    /// Believe the proxy headers that carry the client address. Only enable
    /// this behind a proxy that sets them, or callers can forge their own
    /// address and give themselves a private rate-limit budget.
    #[arg(long, env = "TRUST_PROXY_HEADERS")]
    pub trust_proxy_headers: bool,

    /// Public hostnames the MCP endpoint should answer to, comma separated.
    ///
    /// The MCP transport refuses Host headers it does not recognise, which is
    /// DNS-rebinding protection. It knows the loopback names already, so a
    /// deployment on a real domain has to name itself here or /mcp returns
    /// 403 to every caller.
    #[arg(long, env = "MCP_ALLOWED_HOSTS", value_delimiter = ',')]
    pub mcp_allowed_hosts: Vec<String>,

    /// The address the public pages name as canonical, e.g.
    /// `https://puzzles.example.org`.
    ///
    /// Without it they quote whatever host they were reached on, which is
    /// right until a deployment answers on two names (a custom domain and the
    /// platform's own), and each then claims to be the original.
    #[arg(long, env = "PUBLIC_URL", value_parser = parse_public_url)]
    pub public_url: Option<String>,
}

/// An absolute http(s) address, stored without a trailing slash so paths can
/// be appended to it directly.
fn parse_public_url(raw: &str) -> Result<String, String> {
    let url = raw.trim_end_matches('/');
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
        .ok_or_else(|| format!("{raw} must start with https:// or http://"))?;
    if rest.is_empty() || rest.contains('/') {
        return Err(format!("{raw} must be a bare origin, without a path"));
    }
    Ok(url.to_string())
}

/// How often buffered usage counts are written and stale rate-limit windows
/// are dropped.
const MAINTENANCE_INTERVAL: Duration = Duration::from_secs(30);

pub async fn run(args: ServeArgs) -> Result<()> {
    let pool = pool::open_read_only(&args.db, args.pool_size)?;

    let catalog = {
        let conn = pool.get().context("acquiring a connection for startup")?;
        Catalog::load(&conn)?
    };

    if catalog.is_empty() {
        anyhow::bail!(
            "{} has no themes; it looks like an incomplete import",
            args.db.display()
        );
    }

    tracing::info!(
        "loaded {} puzzles across {} themes from {}",
        catalog.puzzle_count,
        catalog.len(),
        args.db.display()
    );
    // Serving on regardless is deliberate: a schema change is deployed before
    // the database is rebuilt on the machine, so refusing to start would take
    // the service down. /health reports the mismatch until the re-import.
    if catalog.schema_version != Some(db::SCHEMA_VERSION) {
        tracing::error!(
            "{} was built with schema {:?}, this binary expects {}; queries that need the \
             newer schema will fail until it is rebuilt with `import`",
            args.db.display(),
            catalog.schema_version,
            db::SCHEMA_VERSION
        );
    }

    let auth = Arc::new(AuthState::new(
        KeyStore::open(&args.api_db)?,
        args.anonymous_limit,
        args.trust_proxy_headers,
    ));

    if args.trust_proxy_headers {
        tracing::warn!("trusting X-Forwarded-For; only correct behind a proxy that sets it");
    }
    tracing::info!(
        "anonymous callers get {} requests/min; keys carry their own limit",
        args.anonymous_limit
    );

    if !args.mcp_allowed_hosts.is_empty() {
        tracing::info!(
            "MCP endpoint answers to {}",
            args.mcp_allowed_hosts.join(", ")
        );
    }

    tokio::spawn(maintenance(Arc::clone(&auth)));

    let sampler = Arc::new(Sampler::new(pool, catalog));
    if let Some(public_url) = &args.public_url {
        tracing::info!("public pages name {public_url} as canonical");
    }

    let app = routes::router(
        sampler,
        Arc::clone(&auth),
        &args.mcp_allowed_hosts,
        args.public_url.as_deref(),
    );

    let listener = TcpListener::bind(&args.bind)
        .await
        .with_context(|| format!("binding {}", args.bind))?;
    tracing::info!("listening on http://{}", listener.local_addr()?);

    // ConnectInfo is what gives anonymous callers a rate-limit identity.
    axum::serve(
        listener,
        app.into_make_service_with_connect_info::<SocketAddr>(),
    )
    .with_graceful_shutdown(shutdown_signal())
    .await
    .context("serving")?;

    // Whatever accumulated since the last tick would otherwise be lost.
    flush(&auth);
    Ok(())
}

async fn maintenance(auth: Arc<AuthState>) {
    let mut ticker = tokio::time::interval(MAINTENANCE_INTERVAL);
    ticker.tick().await;
    loop {
        ticker.tick().await;
        flush(&auth);
        auth.prune();
    }
}

fn flush(auth: &AuthState) {
    if let Err(err) = auth.flush() {
        tracing::warn!("could not flush usage counters: {err:#}");
    }
}

/// Waits for either interactive interruption or the signal an orchestrator
/// actually sends. Listening only for SIGINT would mean every container
/// restart and every deploy killed the process outright, discarding whatever
/// usage had accumulated since the last flush.
async fn shutdown_signal() {
    let interrupt = async {
        let _ = tokio::signal::ctrl_c().await;
        "SIGINT"
    };

    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut stream) => {
                stream.recv().await;
                "SIGTERM"
            }
            Err(err) => {
                tracing::warn!("cannot listen for SIGTERM: {err}");
                std::future::pending().await
            }
        }
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<&str>();

    let signal = tokio::select! {
        signal = interrupt => signal,
        signal = terminate => signal,
    };
    tracing::info!("received {signal}, shutting down");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_public_url_loses_its_trailing_slash() {
        assert_eq!(
            parse_public_url("https://chess.example.org/").unwrap(),
            "https://chess.example.org"
        );
    }

    #[test]
    fn a_public_url_needs_a_scheme() {
        assert!(parse_public_url("chess.example.org").is_err());
    }

    #[test]
    fn a_public_url_is_an_origin_not_a_page() {
        assert!(parse_public_url("https://example.org/chess").is_err());
    }
}
