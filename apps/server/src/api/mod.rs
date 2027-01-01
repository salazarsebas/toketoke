//! The public API, as `docs/api/openapi.yaml` describes it.

pub mod network;
pub mod problem;
pub mod transfers;

use axum::Router;
use axum::routing::{get, post};

use crate::App;
use crate::thruput::api as thruput;

pub fn router() -> Router<App> {
    Router::new()
        .route("/v1/status", get(network::status))
        .route("/v1/assets", get(network::assets))
        .route("/v1/routes", get(network::routes))
        .route("/v1/quotes", post(network::quote))
        .route("/v1/reserves", get(network::reserves))
        .route(
            "/v1/transfers",
            post(transfers::create).get(transfers::list),
        )
        .route("/v1/transfers/{id}", get(transfers::read))
        .route("/v1/thruput", get(thruput::overview))
        .route("/v1/thruput/locks/{id}", get(thruput::lock))
        .route("/v1/thruput/burns/{number}", get(thruput::burn))
        .route("/v1/transactions/{chain}/{hash}", get(transfers::lookup))
}
