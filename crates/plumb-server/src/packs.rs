//! What a game pack changed, for a pack's page: `/api/packs/changes`.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex};

use anyhow::{Result, bail};
use axum::Json;
use axum::extract::{Query, State};
use plumb_api as api;
use plumb_db::{Layer, PackChangeKind, PackChanges, Role};
use serde::Deserialize;

use crate::cache::{Cached, lock};
use crate::http::{Failure, Shared, blocking};
use crate::workspace::{self, BadRequest, NotFound, Workspace, hex};

/// The most changes a page holds.
const MAX_LIMIT: usize = 5_000;
const DEFAULT_LIMIT: usize = 200;

#[derive(Deserialize)]
pub(crate) struct Changes {
    pack: String,
    /// Only keys of this type: a name, FourCC or hex value.
    r#type: Option<String>,
    offset: Option<usize>,
    limit: Option<usize>,
}

/// A pack's changes, computed once per index generation: a few hundred thousand keys are
/// compared to produce them.
type Computed = Cached<PackChanges>;

type ComputedByPack = Mutex<HashMap<(PathBuf, String), Arc<Computed>>>;

static COMPUTED: LazyLock<ComputedByPack> = LazyLock::new(Default::default);

pub(crate) async fn pack_changes(
    State(state): State<Shared>,
    Query(q): Query<Changes>,
) -> Result<Json<api::PackChanges>, Failure> {
    let found = blocking(&state, move |ws| changes(ws, &q)).await?;
    Ok(Json(found))
}

fn changes(ws: &Workspace, q: &Changes) -> Result<api::PackChanges> {
    let type_id = q.r#type.as_deref().map(workspace::parse_type).transpose()?;
    let rows = ws.package_rows()?;
    let in_game = |r: &&plumb_db::PackageRow| r.layer == Layer::Game && matches!(r.role, Role::Live | Role::History);
    if !rows.iter().filter(in_game).any(|r| r.pack == q.pack) {
        if rows.iter().any(|r| r.layer == Layer::User && r.pack == q.pack) {
            bail!(BadRequest(format!(
                "{} is user content, not a pack of the game",
                q.pack
            )));
        }
        bail!(NotFound(format!("no pack {}", q.pack)));
    }
    let computed = lock(&COMPUTED)
        .entry((ws.setup.paths.game.clone(), q.pack.clone()))
        .or_default()
        .clone();
    let all = computed.get_or_try_init(ws.generation(), || ws.with_index(|index| index.pack_changes(&q.pack)))?;
    let wanted = |c: &&plumb_db::PackChange| type_id.is_none_or(|t| c.key.type_id == t);
    let total = all.changes.iter().filter(wanted).count();
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(DEFAULT_LIMIT).min(MAX_LIMIT);
    let items = all
        .changes
        .iter()
        .filter(wanted)
        .skip(offset)
        .take(limit)
        .map(change)
        .collect();
    Ok(api::PackChanges {
        pack: all.pack.clone(),
        added: all.added as u32,
        changed: all.changed as u32,
        unchanged: all.unchanged as u32,
        page: api::Page {
            total: total as u32,
            offset: offset as u32,
            items,
        },
    })
}

fn change(c: &plumb_db::PackChange) -> api::PackChange {
    api::PackChange {
        key: c.key.to_string(),
        type_name: c.key.type_id.name(),
        name: c.name.clone(),
        kind: match c.kind {
            PackChangeKind::Added => api::PackChangeKind::Added,
            PackChangeKind::Changed => api::PackChangeKind::Changed,
        },
        package: c.path.clone(),
        hash: hex(&c.hash),
        before_pack: c.before.as_ref().map(|(pack, _)| pack.clone()),
        before_hash: c.before.as_ref().map(|(_, hash)| hex(hash)),
        fields: c.fields,
    }
}

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
    use plumb_core::{ResourceKey, TypeId};
    use plumb_db::{Found, Index, IndexPaths};
    use serde_json::Value;
    use tokio::sync::Notify;
    use tower::ServiceExt as _;

    use crate::Setup;
    use crate::http::{AppState, router};

    fn package(path: &std::path::Path, resources: &[(TypeId, u32, &[u8])]) {
        let mut writer = PackageWriter::new(IndexFormat::Long);
        for (type_id, instance, data) in resources {
            writer
                .add(
                    ResourceKey::new(*type_id, 0x7F00_0001, *instance, 0),
                    data,
                    Compression::None,
                )
                .unwrap();
        }
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, writer.write().unwrap()).unwrap();
    }

    fn found(path: &std::path::Path, pack: &'static str, order: usize) -> Found {
        Found {
            path: path.to_owned(),
            pack,
            pack_order: order,
            rel: "Res/Objects/objects.package".to_owned(),
            role: plumb_db::Role::Live,
            position: Some(order),
        }
    }

    /// The route pages a pack's changes, narrows them to a type and refuses what isn't a pack.
    #[tokio::test]
    async fn serves_a_packs_changes() {
        let dir = std::env::temp_dir().join(format!("plumb-server-pack-changes-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (base, ep1) = (dir.join("Base/objects.package"), dir.join("EP1/objects.package"));
        package(
            &base,
            &[
                (TypeId::OBJD, 1, b"one"),
                (TypeId::OBJD, 2, b"two"),
                (TypeId::STR, 3, b"text"),
            ],
        );
        package(
            &ep1,
            &[
                (TypeId::OBJD, 1, b"one"),
                (TypeId::OBJD, 2, b"two again"),
                (TypeId::OBJD, 4, b"four"),
                (TypeId::STR, 5, b"more text"),
            ],
        );
        let game = dir.join("game.db");
        let mut index = Index::open_writer(&game).unwrap();
        index.update(&[found(&base, "Base", 0), found(&ep1, "EP1", 1)]).unwrap();
        drop(index);
        let setup = Setup {
            game_dir: dir.clone(),
            user_dir: None,
            paths: IndexPaths::new(&dir, None, Some(&game)).unwrap(),
            game_language: None,
            languages: Vec::new(),
            annotations: vec![dir.join("annotations")],
            library: vec![dir.join("library")],
            editor: None,
            saves_dir: None,
        };
        let app = router(std::sync::Arc::new(AppState {
            ws: std::sync::Arc::new(crate::Workspace::new(setup).unwrap()),
            token: "secret".into(),
            port: 4000,
            shutdown: Notify::new(),
        }));
        let call = |uri: &str| {
            let app = app.clone();
            let request = Request::get(uri)
                .header("Host", "127.0.0.1:4000")
                .header("Authorization", "Bearer secret")
                .body(Body::empty())
                .unwrap();
            async move {
                let response = app.oneshot(request).await.unwrap();
                let status = response.status();
                let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
                (status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
            }
        };

        let (status, body) = call("/api/packs/changes?pack=EP1").await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(
            (
                body["added"].as_u64(),
                body["changed"].as_u64(),
                body["unchanged"].as_u64()
            ),
            (Some(2), Some(1), Some(1))
        );
        let items = body["page"]["items"].as_array().unwrap();
        assert_eq!(body["page"]["total"], 3);
        let keys: Vec<(&str, &str, Option<&str>)> = items
            .iter()
            .map(|i| {
                (
                    i["key"].as_str().unwrap(),
                    i["kind"].as_str().unwrap(),
                    i["before_pack"].as_str(),
                )
            })
            .collect();
        assert_eq!(
            keys,
            [
                ("plumb:OBJD/7F000001/2", "changed", Some("Base")),
                ("plumb:OBJD/7F000001/4", "added", None),
                ("plumb:STR#/7F000001/5", "added", None),
            ]
        );
        assert_eq!(items[0]["type_name"], "OBJD");
        assert_eq!(items[0]["hash"].as_str().unwrap().len(), 32);

        let (_, body) = call("/api/packs/changes?pack=EP1&type=STR%23&limit=1").await;
        assert_eq!(
            (
                body["page"]["total"].as_u64(),
                body["page"]["items"].as_array().map(Vec::len)
            ),
            (Some(1), Some(1))
        );
        assert_eq!(body["added"], 2, "the counts are the pack's");
        let (_, body) = call("/api/packs/changes?pack=EP1&offset=2").await;
        assert_eq!(body["page"]["items"][0]["key"], "plumb:STR#/7F000001/5");

        assert_eq!(call("/api/packs/changes?pack=EP7").await.0, StatusCode::NOT_FOUND);
        assert_eq!(
            call("/api/packs/changes?pack=EP1&type=nonsense").await.0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(call("/api/packs/changes").await.0, StatusCode::BAD_REQUEST);
        drop(app);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
