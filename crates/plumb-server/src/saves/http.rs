//! The save routes: `GET /api/hoods`, `/api/hood`, `/api/sims`, `/api/sim`,
//! `/api/relationships`, `/api/memories`, `/api/lots`, `/api/lot` and `/api/save/check`. Each
//! takes the arguments of the MCP tool of the same name: the entity as `uri`
//! (`plumb:sim/N001/0x0012`, or the path without `plumb:`), with `template=<pack>` or `copy=<id>`
//! as an alternative to the URI's own query.
//!
//! Working copies: `GET /api/save/copies` and `/api/save/diff`, and `POST /api/save/copy`,
//! `/api/save/edit`, `/api/save/rebase` and `/api/save/discard` with the JSON arguments of the
//! `save_*` tools.

use axum::Json;
use axum::Router;
use axum::extract::State;
use axum::routing::{get, post};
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
        .route("/api/save/copies", get(copies))
        .route("/api/save/diff", get(diff))
        .route("/api/save/copy", post(copy))
        .route("/api/save/edit", post(edit))
        .route("/api/save/rebase", post(rebase))
        .route("/api/save/discard", post(discard))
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

async fn copies(
    State(state): State<Shared>,
    Args(q): Args<api::SaveCopiesRequest>,
) -> Result<Json<Vec<api::CopySummary>>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| ws.saves.copies(q.hood.as_deref())).await?,
    ))
}

async fn diff(State(state): State<Shared>, Args(q): Args<api::SaveCopyRef>) -> Result<Json<api::SaveDiff>, Failure> {
    Ok(Json(blocking(&state, move |ws| ws.saves.diff(&q.copy)).await?))
}

async fn copy(
    State(state): State<Shared>,
    Json(q): Json<api::SaveCopyRequest>,
) -> Result<Json<api::CopySummary>, Failure> {
    Ok(Json(blocking(&state, move |ws| ws.saves.copy(&q.address())).await?))
}

async fn edit(
    State(state): State<Shared>,
    Json(q): Json<api::SaveEditsRequest>,
) -> Result<Json<api::SaveEdited>, Failure> {
    Ok(Json(
        blocking(&state, move |ws| ws.saves.edit(&q.copy, &q.edits)).await?,
    ))
}

async fn rebase(
    State(state): State<Shared>,
    Json(q): Json<api::SaveCopyRef>,
) -> Result<Json<api::SaveRebase>, Failure> {
    Ok(Json(blocking(&state, move |ws| ws.saves.rebase(&q.copy)).await?))
}

async fn discard(
    State(state): State<Shared>,
    Json(q): Json<api::SaveCopyRef>,
) -> Result<Json<api::CopySummary>, Failure> {
    Ok(Json(blocking(&state, move |ws| ws.saves.discard(&q.copy)).await?))
}
