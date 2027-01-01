use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context;
use toketoke_server::chain::Chains;
use toketoke_server::config::Config;
use toketoke_server::{App, database, live, router, routes, work};
use tokio::sync::watch;

/// How long running requests and jobs get after a stop signal.
const GRACE: Duration = Duration::from_secs(35);

/// Two threads are plenty for the load and keep the stacks few.
#[tokio::main(worker_threads = 2)]
async fn main() -> anyhow::Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    tracing_subscriber::fmt()
        .json()
        .with_env_filter(filter)
        .init();
    let config = Config::from_env()?;
    let db = database(&config.database_url, config.database_connections)
        .await
        .context("database")?;
    let app = App {
        db,
        chains: chains()?,
        config: Arc::new(config),
    };
    routes::work::same_gateways(&app).await?;
    let (stop, stopped) = watch::channel(false);
    let worker = if app.config.run_worker {
        work::seed(&app).await?;
        Some(tokio::spawn(work::serve(app.clone(), stopped.clone())))
    } else {
        None
    };
    tokio::spawn(async move {
        signal().await;
        tracing::info!("stopping");
        let _ = stop.send(true);
    });
    let mut api_stop = stopped.clone();
    let wait = async move {
        let _ = api_stop.wait_for(|s| *s).await;
    };
    if app.config.run_api {
        let listener = tokio::net::TcpListener::bind(app.config.bind)
            .await
            .context("bind")?;
        tracing::info!(address = %app.config.bind, "listening");
        let service = router(app.clone()).into_make_service_with_connect_info::<SocketAddr>();
        let mut forced = stopped.clone();
        let server = axum::serve(listener, service).with_graceful_shutdown(wait);
        tokio::select! {
            result = server => result?,
            () = async {
                let _ = forced.wait_for(|s| *s).await;
                tokio::time::sleep(GRACE).await;
            } => tracing::warn!("requests were still open"),
        }
    } else {
        wait.await;
    }
    if let Some(worker) = worker
        && tokio::time::timeout(GRACE, worker).await.is_err()
    {
        // Every job can be cut off and run again.
        tracing::warn!("a job was still running");
    }
    app.db.close().await;
    Ok(())
}

fn chains() -> anyhow::Result<Arc<dyn Chains>> {
    let get = |name: &str| std::env::var(name).ok().filter(|v| !v.is_empty());
    #[cfg(feature = "fake")]
    if get("FAKE_CHAINS").is_some() {
        tracing::warn!("running against made up chains");
        return Ok(Arc::new(toketoke_server::chain::fake::Fake::default()));
    }
    Ok(Arc::new(live::Live::new(live::Settings::from(get)?)?))
}

async fn signal() {
    use tokio::signal::unix::{SignalKind, signal};
    let term = async {
        match signal(SignalKind::terminate()) {
            Ok(mut s) => {
                s.recv().await;
            }
            Err(error) => tracing::error!(%error, "cannot wait for SIGTERM"),
        }
    };
    tokio::select! {
        () = term => {}
        _ = tokio::signal::ctrl_c() => {}
    }
}
