//! The save routes: `GET /api/hoods`, `/api/hood`, `/api/sims`, `/api/sim`,
//! `/api/relationships`, `/api/memories`, `/api/lots`, `/api/lot` and `/api/save/check`. Each
//! takes the entity as `uri` (`plumb:sim/N001/0x0012`, or the path without `plumb:`), with
//! `template=<pack>` or `copy=<id>` as an alternative to the URI's own query.

use axum::Json;
use axum::Router;
use axum::extract::{Query, State};
use axum::routing::get;
use plumb_api as api;
use serde::Deserialize;

use crate::http::{Failure, Shared, blocking};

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

#[derive(Deserialize)]
struct HoodsQuery {
    /// Also the install's templates.
    templates: Option<bool>,
}

async fn hoods(
    State(state): State<Shared>,
    Query(q): Query<HoodsQuery>,
) -> Result<Json<Vec<api::HoodSummary>>, Failure> {
    let templates = q.templates.unwrap_or(true);
    Ok(Json(blocking(&state, move |ws| Ok(ws.saves.hoods(templates))).await?))
}

#[derive(Deserialize)]
struct EntityQuery {
    uri: String,
    template: Option<String>,
    copy: Option<String>,
}

impl EntityQuery {
    /// The address, with `template` or `copy` added to its query.
    fn address(&self) -> String {
        let (key, value) = match (&self.template, &self.copy) {
            (Some(t), _) => ("template", t),
            (None, Some(c)) => ("copy", c),
            (None, None) => return self.uri.clone(),
        };
        let sep = if self.uri.contains('?') { '&' } else { '?' };
        format!("{}{sep}{key}={value}", self.uri)
    }
}

async fn hood(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<api::HoodView>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.hood(&address)).await?))
}

#[derive(Deserialize)]
struct SimsQuery {
    uri: String,
    template: Option<String>,
    copy: Option<String>,
    family: Option<u32>,
    lot: Option<u32>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn sims(
    State(state): State<Shared>,
    Query(q): Query<SimsQuery>,
) -> Result<Json<api::Page<api::SimRow>>, Failure> {
    let address = EntityQuery {
        uri: q.uri,
        template: q.template,
        copy: q.copy,
    }
    .address();
    let filter = crate::saves::SimFilter {
        family: q.family,
        lot: q.lot,
    };
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(1000).min(10_000);
    Ok(Json(
        blocking(&state, move |ws| {
            let names = ws.object_names().unwrap_or_default();
            ws.saves.sims(&address, filter, &names, offset, limit)
        })
        .await?,
    ))
}

async fn sim(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<api::SimSheet>, Failure> {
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
    Query(q): Query<EntityQuery>,
) -> Result<Json<api::Relationships>, Failure> {
    let address = q.address();
    Ok(Json(
        blocking(&state, move |ws| ws.saves.relationships(&address)).await?,
    ))
}

async fn memories(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<api::Memories>, Failure> {
    let address = q.address();
    Ok(Json(
        blocking(&state, move |ws| {
            let names = ws.object_names().unwrap_or_default();
            ws.saves.memories(&address, &names)
        })
        .await?,
    ))
}

async fn lots(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<Vec<api::LotRow>>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.lots(&address)).await?))
}

async fn lot(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<api::LotView>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.lot(&address)).await?))
}

async fn check(State(state): State<Shared>, Query(q): Query<EntityQuery>) -> Result<Json<api::SaveCheck>, Failure> {
    let address = q.address();
    Ok(Json(blocking(&state, move |ws| ws.saves.check(&address)).await?))
}
