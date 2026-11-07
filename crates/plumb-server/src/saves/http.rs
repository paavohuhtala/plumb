//! The save routes: `GET /api/hoods`, `/api/hood`, `/api/sims`, `/api/sim`,
//! `/api/relationships`, `/api/memories`, `/api/lots`, `/api/lot` and `/api/save/check`. Each
//! takes the arguments of the MCP tool of the same name: the entity as `uri`
//! (`plumb:sim/N001/0x0012`, or the path without `plumb:`), with `template=<pack>` or `copy=<id>`
//! as an alternative to the URI's own query.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::get;
use plumb_api as api;

use crate::http::{Args, Failure, Shared, blocking};

pub(crate) fn routes() -> Router<Shared> {
    Router::new()
        .route("/api/hoods", get(hoods))
        .route("/api/hood", get(hood))
        .route("/api/sims", get(sims))
        .route("/api/sim", get(sim))
        .route("/api/relationships", get(relationships))
        .route("/api/memories", get(memories))
        .route("/api/lots", get(lots))
        .route("/api/lot", get(lot))
        .route("/api/save/check", get(check))
}

async fn hoods(
    State(state): State<Shared>,
    Args(q): Args<api::HoodsRequest>,
) -> Result<Json<Vec<api::HoodSummary>>, Failure> {
    Ok(Json(blocking(&state, move |ws| Ok(ws.saves.hoods(q.templates))).await?))
}

async fn hood(State(state): State<Shared>, Args(q): Args<api::HoodRequest>) -> Result<Json<api::HoodView>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.hood(&address)).await?))
}

async fn sims(
    State(state): State<Shared>,
    Args(q): Args<api::SimsRequest>,
) -> Result<Json<api::Page<api::SimRow>>, Failure> {
    let address = q.address();
    let filter = crate::saves::SimFilter {
        family: q.family,
        lot: q.lot,
    };
    let offset = usize::try_from(q.offset).unwrap_or(usize::MAX);
    let limit = q.limit.as_usize();
    Ok(Json(
        blocking(&state, move |ws| {
            let names = ws.object_names().unwrap_or_default();
            ws.saves.sims(&address, filter, &names, offset, limit)
        })
        .await?,
    ))
}

async fn sim(State(state): State<Shared>, Args(q): Args<api::SimRequest>) -> Result<Json<api::SimSheet>, Failure> {
    let address = q.address();
    Ok(Json(
        blocking(&state, move |ws| {
            let names = ws.object_names().unwrap_or_default();
            ws.saves.sim(&address, &names)
        })
        .await?,
    ))
}

async fn relationships(
    State(state): State<Shared>,
    Args(q): Args<api::SimRequest>,
) -> Result<Json<api::Relationships>, Failure> {
    let address = q.address();
    Ok(Json(
        blocking(&state, move |ws| ws.saves.relationships(&address)).await?,
    ))
}

async fn memories(State(state): State<Shared>, Args(q): Args<api::SimRequest>) -> Result<Json<api::Memories>, Failure> {
    let address = q.address();
    Ok(Json(
        blocking(&state, move |ws| {
            let names = ws.object_names().unwrap_or_default();
            ws.saves.memories(&address, &names)
        })
        .await?,
    ))
}

async fn lots(State(state): State<Shared>, Args(q): Args<api::HoodRequest>) -> Result<Json<Vec<api::LotRow>>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.lots(&address)).await?))
}

async fn lot(State(state): State<Shared>, Args(q): Args<api::LotRequest>) -> Result<Json<api::LotView>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.lot(&address)).await?))
}

async fn check(State(state): State<Shared>, Args(q): Args<api::HoodRequest>) -> Result<Json<api::SaveCheck>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.check(&address)).await?))
}
