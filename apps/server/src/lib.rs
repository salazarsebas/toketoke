//! API, worker and website of the toketoke bridge.

pub mod api;
pub mod chain;
pub mod config;
pub mod live;
pub mod model;
pub mod relay;
pub mod routes;
pub mod thruput;
pub mod web;
pub mod webhooks;
pub mod work;

use std::sync::Arc;

use sqlx::postgres::{PgPool, PgPoolOptions};

#[derive(Clone)]
pub struct App {
    pub db: PgPool,
    pub chains: Arc<dyn chain::Chains>,
    pub config: Arc<config::Config>,
}

/// Connects and brings the schema up to date.
pub async fn database(url: &str, connections: u32) -> anyhow::Result<PgPool> {
    let db = PgPoolOptions::new()
        .max_connections(connections)
        .acquire_timeout(std::time::Duration::from_secs(5))
        .connect(url)
        .await?;
    sqlx::migrate!().run(&db).await?;
    Ok(db)
}

pub fn router(app: App) -> axum::Router {
    let routes = api::router().merge(relay::router());
    web::wrap(routes, app)
}
