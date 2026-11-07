//! The cloning routes: `GET /api/lineage` takes the arguments of the MCP tool `lineage`;
//! `POST /api/clone`, `/api/fork` and `/api/revert` take the JSON arguments of the tools of the
//! same names, and with `dry_run` answer the plan without writing it.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::{get, post};
use plumb_api as api;

use super::Env;
use crate::http::{Args, Failure, Shared, blocking};

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/lineage", get(lineage))
        .route("/api/clone", post(clone))
        .route("/api/fork", post(fork))
        .route("/api/revert", post(revert))
}

async fn lineage(
    State(state): State<Shared>,
    Args(q): Args<api::LineageRequest>,
) -> Result<Json<api::Lineage>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| super::lineage(&Env::daemon(&ws.setup), &q)).await?,
    ))
}

async fn clone(State(state): State<Shared>, Json(q): Json<api::CloneRequest>) -> Result<Json<api::ClonePlan>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| super::plan_clone(&Env::daemon(&ws.setup), &q)).await?,
    ))
}

async fn fork(State(state): State<Shared>, Json(q): Json<api::ForkRequest>) -> Result<Json<api::Plan>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| super::plan_fork(&Env::daemon(&ws.setup), &q)).await?,
    ))
}

async fn revert(State(state): State<Shared>, Json(q): Json<api::RevertRequest>) -> Result<Json<api::Plan>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| super::plan_revert(&Env::daemon(&ws.setup), &q)).await?,
    ))
}
