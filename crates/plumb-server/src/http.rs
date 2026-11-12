//! The daemon's HTTP API, event websocket and MCP endpoint.

use std::sync::Arc;

use axum::Json;
use axum::Router;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::extract::{FromRequestParts, Query, Request, State};
use axum::http::request::Parts;
use axum::http::{HeaderMap, StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use plumb_api as api;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use tokio::sync::{Notify, broadcast};

use crate::workspace::{self, BadRequest, Workspace};
use crate::{catalog, entity, language, mcp};

pub struct AppState {
    pub ws: Arc<Workspace>,
    pub token: String,
    pub port: u16,
    pub shutdown: Notify,
}

pub(crate) type Shared = Arc<AppState>;

pub fn router(state: Shared) -> Router {
    Router::new()
        .route("/api/status", get(status))
        .route("/api/packs", get(packs))
        .route("/api/packs/changes", get(crate::packs::pack_changes))
        .route("/api/packages", get(packages))
        .route("/api/entries", get(entries))
        .route("/api/overrides", get(overrides))
        .route("/api/history", get(history))
        .route("/api/references", get(references))
        .route("/api/read", get(read))
        .route("/api/bytes", get(bytes))
        .route("/api/compare/bytes", get(compare_bytes))
        .route("/api/texture", get(texture))
        .route("/api/image", get(image))
        .route("/api/material", get(material))
        .route("/api/model", get(model))
        .route("/api/colours", get(colours))
        .route("/api/thumbnail", get(thumbnail))
        .route("/api/source", get(source))
        .route("/api/graph", get(graph))
        .route("/api/lua", get(lua_api))
        .route("/api/mods", get(mods))
        .route("/api/mods/package", get(mod_package))
        .route("/api/conflicts/groups", get(conflict_groups))
        .route("/api/conflicts/duplicates", get(conflict_duplicates))
        .route("/api/game-mods", get(game_mods))
        .route("/api/annotate", post(annotate))
        .route("/api/open", post(open_file))
        .route("/api/search", get(search))
        .route("/api/search/page", get(search_page))
        .route("/api/catalog", get(catalog_tree))
        .route("/api/languages", get(languages))
        .route("/api/objects", get(objects))
        .route("/api/object", get(object))
        .route("/api/tree", get(tree))
        .route("/api/library", get(library))
        .route("/api/libraries", get(libraries))
        .route("/api/types", get(types))
        .route("/api/type-summaries", get(type_summaries))
        .route("/api/resources", get(resources))
        .route("/api/agents", get(agents))
        .route("/api/callers", get(callers))
        .route("/api/callees", get(callees))
        .route("/api/events", get(events))
        .route("/api/refresh", post(refresh))
        .route("/api/shutdown", post(shutdown))
        .merge(crate::saves::http::routes())
        .merge(crate::cloning::http::routes())
        .merge(crate::patterns::routes())
        .merge(crate::game::routes())
        .route("/mcp", post(mcp_post).get(not_allowed).delete(mcp_delete))
        .route("/lsp", get(crate::lsp::lsp))
        .fallback(frontend)
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state)
}

/// Local only: the `Host` must be this daemon's loopback address, which stops DNS rebinding,
/// and a websocket opened from a page must come from the daemon's own. The API and MCP need
/// the session token as a bearer token, or as `?token=` on a websocket upgrade, which browsers
/// send without headers; the frontend's files hold no data and need none.
async fn guard(State(state): State<Shared>, request: Request, next: Next) -> Response {
    let headers = request.headers();
    let host = headers.get(header::HOST).and_then(|h| h.to_str().ok());
    let local = local_hosts(state.port);
    if !host.is_some_and(|h| local.iter().any(|l| l == h)) {
        return error(StatusCode::FORBIDDEN, "not a local request");
    }
    let upgrade = headers
        .get(header::UPGRADE)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|u| u.eq_ignore_ascii_case("websocket"));
    // Clients outside a browser send no `Origin`.
    if upgrade
        && let Some(origin) = headers.get(header::ORIGIN)
        && !local
            .iter()
            .any(|l| origin.to_str().ok() == Some(format!("http://{l}").as_str()))
    {
        return error(StatusCode::FORBIDDEN, "a websocket from another site");
    }
    let path = request.uri().path();
    if !(path.starts_with("/api/") || path == "/mcp" || path == "/lsp") {
        return next.run(request).await;
    }
    let bearer = headers
        .get(header::AUTHORIZATION)
        .and_then(|h| h.to_str().ok())
        .and_then(|h| h.strip_prefix("Bearer "));
    let query = request
        .uri()
        .query()
        .filter(|_| upgrade)
        .and_then(|q| q.split('&').find_map(|p| p.strip_prefix("token=")));
    match bearer.or(query) {
        Some(token) if same(token.as_bytes(), state.token.as_bytes()) => next.run(request).await,
        _ => error(StatusCode::UNAUTHORIZED, "no session token or the wrong one"),
    }
}

/// The `Host`s this daemon answers to.
fn local_hosts(port: u16) -> [String; 3] {
    [
        format!("127.0.0.1:{port}"),
        format!("localhost:{port}"),
        format!("[::1]:{port}"),
    ]
}

/// Compares in time independent of where the inputs differ.
fn same(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0, |d, (x, y)| d | (x ^ y)) == 0
}

fn error(status: StatusCode, message: impl Into<String>) -> Response {
    (
        status,
        Json(api::ApiError {
            message: message.into(),
        }),
    )
        .into_response()
}

/// A failed query: a bad request if the caller got it wrong, a server error otherwise.
pub(crate) struct Failure(pub(crate) anyhow::Error);

impl IntoResponse for Failure {
    fn into_response(self) -> Response {
        let bad = self.0.downcast_ref::<BadRequest>().is_some()
            || self.0.downcast_ref::<api::UnknownValue>().is_some()
            || self.0.downcast_ref::<api::BadArgument>().is_some();
        let status = if bad {
            StatusCode::BAD_REQUEST
        } else if self.0.downcast_ref::<crate::workspace::NotFound>().is_some() {
            StatusCode::NOT_FOUND
        } else if crate::budget::over_budget(&self.0) {
            StatusCode::UNPROCESSABLE_ENTITY
        } else {
            StatusCode::INTERNAL_SERVER_ERROR
        };
        error(status, format!("{:#}", self.0))
    }
}

/// A tool's arguments from the query string, read by [`query_args`]; arguments that don't fit
/// answer a bad request naming the one at fault.
pub(crate) struct Args<T>(pub(crate) T);

impl<T: DeserializeOwned, S: Send + Sync> FromRequestParts<S> for Args<T> {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        query_args(parts.uri.query().unwrap_or_default())
            .map(Args)
            .map_err(|e| error(StatusCode::BAD_REQUEST, e))
    }
}

/// The arguments in query string `query`, as axum's `Query` reads them, or what is wrong with them.
pub(crate) fn query_args<T: DeserializeOwned>(query: &str) -> Result<T, String> {
    let uri: axum::http::Uri = format!("/?{query}").parse().map_err(|e| format!("{e}"))?;
    match Query::<T>::try_from_uri(&uri) {
        Ok(Query(args)) => Ok(args),
        Err(e) => Err(e.body_text()),
    }
}

/// Runs a query off the async threads.
pub(crate) async fn blocking<T: Send + 'static>(
    state: &Shared,
    f: impl FnOnce(&Workspace) -> anyhow::Result<T> + Send + 'static,
) -> Result<T, Failure> {
    let ws = state.ws.clone();
    match tokio::task::spawn_blocking(move || f(&ws)).await {
        Ok(out) => out.map_err(Failure),
        Err(e) => Err(Failure(e.into())),
    }
}

async fn status(State(state): State<Shared>) -> Json<api::Status> {
    Json(state.ws.status())
}

async fn packs(State(state): State<Shared>) -> Result<Json<Vec<api::Pack>>, Failure> {
    let rows = blocking(&state, |ws| ws.package_rows()).await?;
    Ok(Json(workspace::packs(&rows)))
}

#[derive(Deserialize)]
struct PackagesQuery {
    pack: Option<String>,
    layer: Option<api::Layer>,
    role: Option<api::Role>,
    provenance: Option<api::Provenance>,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn packages(
    State(state): State<Shared>,
    Query(q): Query<PackagesQuery>,
) -> Result<Json<api::Page<api::Package>>, Failure> {
    let rows = blocking(&state, |ws| ws.package_rows()).await?;
    let matching: Vec<api::Package> = rows
        .iter()
        .map(workspace::package)
        .filter(|p| q.pack.as_ref().is_none_or(|pack| &p.pack == pack))
        .filter(|p| q.layer.is_none_or(|l| p.layer == l))
        .filter(|p| q.role.is_none_or(|r| p.role == r))
        .filter(|p| q.provenance.is_none_or(|v| p.provenance == Some(v)))
        .collect();
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(1000).min(10_000);
    Ok(Json(api::Page {
        total: matching.len() as u32,
        offset: offset as u32,
        items: matching.into_iter().skip(offset).take(limit).collect(),
    }))
}

async fn game_mods(State(state): State<Shared>) -> Result<Json<api::GameMods>, Failure> {
    let rows = blocking(&state, |ws| ws.package_rows()).await?;
    Ok(Json(crate::game_mods::game_mods(&rows)))
}

#[derive(Deserialize)]
struct EntriesQuery {
    package: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn entries(State(state): State<Shared>, Query(q): Query<EntriesQuery>) -> Result<Response, Failure> {
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(1000).min(10_000);
    let package = q.package.clone();
    let page = blocking(&state, move |ws| {
        ws.with_index(|index| workspace::entries(index, &package, offset, limit))
    })
    .await?;
    Ok(match page {
        Some(page) => Json(page).into_response(),
        None => error(StatusCode::NOT_FOUND, format!("no package {}", q.package)),
    })
}

async fn overrides(
    State(state): State<Shared>,
    Args(q): Args<api::OverridesRequest>,
) -> Result<Json<api::OverrideStack>, Failure> {
    let stack = blocking(&state, move |ws| {
        ws.with_index(|index| workspace::overrides(index, &q.key, q.fields))
    })
    .await?;
    Ok(Json(stack))
}

async fn history(
    State(state): State<Shared>,
    Args(q): Args<api::HistoryRequest>,
) -> Result<Json<api::History>, Failure> {
    let history = blocking(&state, move |ws| {
        ws.with_index(|index| workspace::pack_history(index, &q.key, q.fields))
    })
    .await?;
    Ok(Json(history))
}

/// The language a `lang` parameter names.
fn lang(code: &Option<String>) -> Result<u8, Failure> {
    language::parse(code.as_deref()).map_err(|e| Failure(anyhow::anyhow!(BadRequest(format!("{e}")))))
}

/// A bad request saying `message`.
fn bad(message: &str) -> Failure {
    Failure(anyhow::anyhow!(BadRequest(message.to_owned())))
}

async fn references(
    State(state): State<Shared>,
    Args(q): Args<api::ReferencesRequest>,
) -> Result<Json<api::References>, Failure> {
    let limit = q.limit.as_usize();
    let refs = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| workspace::references(index, groups, &q.key, limit))
    })
    .await?;
    Ok(Json(refs))
}

#[derive(Deserialize)]
struct ReadQuery {
    key: String,
    /// A copy's content hash, to read it instead of the winning copy.
    copy: Option<String>,
}

async fn texture(State(state): State<Shared>, Query(q): Query<ReadQuery>) -> Result<Json<api::Texture>, Failure> {
    let meta = blocking(&state, move |ws| {
        ws.with_index(|index| crate::image::meta(index, &q.key, q.copy.as_deref()))
    })
    .await?;
    Ok(Json(meta))
}

async fn material(State(state): State<Shared>, Query(q): Query<ReadQuery>) -> Result<Json<api::Material>, Failure> {
    let found = blocking(&state, move |ws| {
        ws.with_index(|index| crate::image::material(index, &q.key, q.copy.as_deref()))
    })
    .await?;
    Ok(Json(found))
}

async fn colours(
    State(state): State<Shared>,
    Query(q): Query<ThumbnailQuery>,
) -> Result<Json<api::ColourOptions>, Failure> {
    let found = blocking(&state, move |ws| {
        ws.with_index(|index| crate::colours::colours(index, &ws.mmats.at(ws.generation()), &q.key))
    })
    .await?;
    Ok(Json(found))
}

#[derive(Deserialize)]
struct ThumbnailQuery {
    key: String,
}

/// The game's own thumbnail of an object, a 128×128 JPEG, or 404 when no pack ships one.
async fn thumbnail(State(state): State<Shared>, Query(q): Query<ThumbnailQuery>) -> Result<Response, Failure> {
    let found = blocking(&state, move |ws| {
        let jpeg = ws.with_index(|index| {
            crate::thumbnail::object(
                index,
                &ws.setup.game_dir,
                &ws.thumbnail_seeds.at(ws.generation()),
                &q.key,
            )
        })?;
        Ok(jpeg.map(|jpeg| match crate::thumbnail::with_alpha(&jpeg) {
            Ok(Some(png)) => ("image/png", png),
            _ => ("image/jpeg", jpeg),
        }))
    })
    .await?;
    Ok(match found {
        Some((kind, image)) => ([(header::CONTENT_TYPE, kind)], image).into_response(),
        None => error(StatusCode::NOT_FOUND, "no thumbnail".to_owned()),
    })
}

#[derive(Deserialize)]
struct ImageQuery {
    key: String,
    copy: Option<String>,
    mip: Option<usize>,
    /// The image of a cube map, 0 to 5: +X, -X, +Y, -Y, +Z, -Z.
    face: Option<usize>,
    /// `ktx` for the stored DXT levels in a KTX container; PNG otherwise.
    fmt: Option<String>,
    /// A height map as a tangent-space normal map.
    normal: Option<bool>,
    /// The content hash the model gave: not read, it makes the URL change with the texture.
    #[allow(dead_code)]
    v: Option<String>,
}

/// A texture as PNG, or as KTX when asked and it is stored as DXT. The answer is cacheable by its
/// ETag.
async fn image(
    State(state): State<Shared>,
    headers: HeaderMap,
    Query(q): Query<ImageQuery>,
) -> Result<Response, Failure> {
    let options = crate::image::Options {
        mip: q.mip.unwrap_or(0),
        face: q.face.unwrap_or(0),
        ktx: q.fmt.as_deref() == Some("ktx"),
        normal: q.normal.unwrap_or(false),
    };
    let rendered = blocking(&state, move |ws| {
        ws.with_index(|index| crate::image::render(index, &q.key, q.copy.as_deref(), options))
    })
    .await?;
    Ok(cached_response(&headers, rendered.kind, rendered.bytes))
}

/// `body` with a content ETag, or 304 when the request has it.
fn cached_response(headers: &HeaderMap, kind: &'static str, body: Vec<u8>) -> Response {
    let etag = format!("\"{:032x}\"", xxhash_rust::xxh3::xxh3_128(&body));
    let same = headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .is_some_and(|v| v.split(',').any(|t| t.trim() == etag));
    let cache = [
        (header::ETAG, etag),
        (header::CACHE_CONTROL, "private, no-cache".to_owned()),
    ];
    if same {
        return (StatusCode::NOT_MODIFIED, cache).into_response();
    }
    (cache, [(header::CONTENT_TYPE, kind)], body).into_response()
}

/// An object's static model as binary glTF. See `docs/model-api.md`.
async fn model(
    State(state): State<Shared>,
    headers: HeaderMap,
    Args(q): Args<api::ModelRequest>,
) -> Result<Response, Failure> {
    let built = blocking(&state, move |ws| {
        ws.with_index(|index| {
            crate::model::cached(
                index,
                &ws.mmats.at(ws.generation()),
                &ws.models.at(ws.generation()),
                &crate::model::Request::of(&q),
            )
        })
    })
    .await?;
    Ok(cached_response(&headers, "model/gltf-binary", built.glb.clone()))
}

/// The decompressed contents of the winning copy of `key`, or of the copy `copy`.
async fn bytes(State(state): State<Shared>, Query(q): Query<ReadQuery>) -> Result<Response, Failure> {
    let data = blocking(&state, move |ws| {
        ws.with_index(|index| workspace::bytes(index, &q.key, q.copy.as_deref()))
    })
    .await?;
    Ok(([(header::CONTENT_TYPE, "application/octet-stream")], data).into_response())
}

#[derive(Deserialize)]
struct CompareBytesQuery {
    a: String,
    a_copy: Option<String>,
    b: String,
    b_copy: Option<String>,
}

/// Two copies compared byte by byte, for resources without a text form.
async fn compare_bytes(
    State(state): State<Shared>,
    Query(q): Query<CompareBytesQuery>,
) -> Result<Json<api::BytesDiff>, Failure> {
    let diff = blocking(&state, move |ws| {
        ws.with_index(|index| {
            let a = workspace::bytes(index, &q.a, q.a_copy.as_deref())?;
            let b = workspace::bytes(index, &q.b, q.b_copy.as_deref())?;
            Ok(crate::bytediff::compare(&a, &b))
        })
    })
    .await?;
    Ok(Json(diff))
}

/// The text form of a resource, the `read` tool without a syntax.
async fn read(
    State(state): State<Shared>,
    Args(q): Args<api::ReadRequest>,
) -> Result<Json<api::ResourceText>, Failure> {
    if q.syntax.is_some() {
        return Err(bad("/api/read takes no syntax; /api/source reads a tree in one"));
    }
    let text = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| workspace::read_copy(index, groups, &q.key, q.copy.as_deref()))
    })
    .await?;
    Ok(Json(text))
}

async fn mods(State(state): State<Shared>) -> Result<Json<api::Mods>, Failure> {
    let mods = blocking(&state, move |ws| {
        ws.with_index(|index| crate::mods::mods(index, &ws.mod_copies.at(ws.generation())))
    })
    .await?;
    Ok(Json(mods))
}

async fn conflict_groups(State(state): State<Shared>) -> Result<Json<api::ConflictGroups>, Failure> {
    let found = blocking(&state, move |ws| {
        ws.with_index(|index| crate::conflicts::groups(index, &ws.mod_copies.at(ws.generation())))
    })
    .await?;
    Ok(Json(found))
}

#[derive(Deserialize)]
struct PageQuery {
    offset: Option<usize>,
    limit: Option<usize>,
}

async fn conflict_duplicates(
    State(state): State<Shared>,
    Query(q): Query<PageQuery>,
) -> Result<Json<api::ConflictPage>, Failure> {
    let (offset, limit) = (q.offset.unwrap_or(0), q.limit.unwrap_or(200).min(5_000));
    let found = blocking(&state, move |ws| {
        ws.with_index(|index| crate::conflicts::duplicates(index, &ws.mod_copies.at(ws.generation()), offset, limit))
    })
    .await?;
    Ok(Json(found))
}

#[derive(Deserialize)]
struct ModQuery {
    path: String,
    limit: Option<usize>,
}

async fn mod_package(State(state): State<Shared>, Query(q): Query<ModQuery>) -> Result<Json<api::ModDetail>, Failure> {
    let limit = q.limit.unwrap_or(200).min(10_000);
    let detail = blocking(&state, move |ws| {
        ws.with_index(|index| crate::mods::package(index, &ws.mod_copies.at(ws.generation()), &q.path, limit))
    })
    .await?;
    Ok(Json(detail))
}

async fn lua_api() -> Json<&'static api::LuaApi> {
    Json(crate::lua::api())
}

#[derive(Deserialize)]
struct GraphQuery {
    key: String,
    owner: Option<String>,
    /// A copy's content hash, to read it instead of the winning copy.
    copy: Option<String>,
}

async fn graph(State(state): State<Shared>, Query(q): Query<GraphQuery>) -> Result<Json<api::Graph>, Failure> {
    let graph = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| {
            crate::graph::graph(index, groups, &q.key, q.owner.as_deref(), q.copy.as_deref())
        })
    })
    .await?;
    Ok(Json(graph))
}

/// A tree's source, the `read` tool with a syntax.
async fn source(State(state): State<Shared>, Args(q): Args<api::ReadRequest>) -> Result<Json<api::Source>, Failure> {
    let Some(syntax) = q.syntax else {
        return Err(bad("/api/source needs a syntax"));
    };
    let source = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| {
            crate::source::source(
                index,
                groups,
                ws.sources(),
                crate::source::SourceRequest {
                    key: &q.key,
                    syntax,
                    owner: q.owner.as_deref(),
                    copy: q.copy.as_deref(),
                },
            )
        })
    })
    .await?;
    Ok(Json(source))
}

/// The `search` tool without a kind.
async fn search(
    State(state): State<Shared>,
    Args(q): Args<api::SearchRequest>,
) -> Result<Json<Vec<api::SearchHit>>, Failure> {
    if q.kind.is_some() {
        return Err(bad("/api/search takes no kind; /api/search/page lists the hits of one"));
    }
    q.check().map_err(|e| Failure(e.into()))?;
    let limit = q.limit.as_usize();
    let lang = lang(&q.lang)?;
    let hits = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| workspace::search(index, groups, &q.text, limit, lang))
    })
    .await?;
    Ok(Json(hits))
}

/// A page of the search hits of one kind, the `search` tool with a kind.
async fn search_page(
    State(state): State<Shared>,
    Args(q): Args<api::SearchRequest>,
) -> Result<Json<api::SearchPage>, Failure> {
    let Some(kind) = q.kind else {
        return Err(bad("/api/search/page needs a kind"));
    };
    let (offset, limit) = (q.offset.as_usize(), q.limit.as_usize());
    let lang = lang(&q.lang)?;
    let page = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| workspace::search_kind(index, groups, &q.text, kind, offset, limit, lang))
    })
    .await?;
    Ok(Json(page))
}

async fn libraries(State(state): State<Shared>) -> Result<Json<Vec<api::LibrarySummary>>, Failure> {
    let libraries = blocking(&state, |ws| ws.libraries()).await?;
    Ok(Json(libraries.to_vec()))
}

/// Every resource type with a plain-language summary.
async fn type_summaries() -> Json<Vec<api::TypeSummary>> {
    Json(
        plumb_core::TypeId::summaries()
            .map(|(t, summary)| api::TypeSummary {
                type_name: t.name(),
                type_id: t.0,
                summary: summary.to_owned(),
            })
            .collect(),
    )
}

async fn types(State(state): State<Shared>) -> Result<Json<Vec<api::ResourceType>>, Failure> {
    let types = blocking(&state, |ws| ws.types()).await?;
    Ok(Json(types.to_vec()))
}

#[derive(Deserialize)]
struct ResourcesQuery {
    /// A type name, FourCC or hex value.
    #[serde(rename = "type")]
    type_name: String,
    offset: Option<usize>,
    limit: Option<usize>,
}

/// A page of the winning copies of one type's keys.
async fn resources(
    State(state): State<Shared>,
    Query(q): Query<ResourcesQuery>,
) -> Result<Json<api::Page<api::ResourceSummary>>, Failure> {
    let type_id = workspace::parse_type(&q.type_name).map_err(Failure)?;
    let offset = q.offset.unwrap_or(0);
    let limit = q.limit.unwrap_or(1000).min(10_000);
    let page = blocking(&state, move |ws| {
        ws.with_index(|index| workspace::resources(index, type_id, offset, limit))
    })
    .await?;
    Ok(Json(page))
}

/// The connected MCP sessions.
async fn agents(State(state): State<Shared>) -> Json<Vec<api::Agent>> {
    Json(state.ws.agents.list())
}

async fn languages(State(state): State<Shared>) -> Result<Json<api::Languages>, Failure> {
    Ok(Json(blocking(&state, |ws| ws.languages()).await?))
}

async fn catalog_tree(State(state): State<Shared>) -> Result<Json<Vec<api::Category>>, Failure> {
    let tree = blocking(&state, |ws| {
        let catalog = ws.catalog()?;
        Ok(catalog::categories(&catalog))
    })
    .await?;
    Ok(Json(tree))
}

async fn objects(
    State(state): State<Shared>,
    Args(q): Args<api::ObjectsRequest>,
) -> Result<Json<api::Page<api::ObjectSummary>>, Failure> {
    let offset = usize::try_from(q.offset).unwrap_or(usize::MAX);
    let limit = q.limit.as_usize();
    let lang = lang(&q.lang)?;
    let library = q
        .library
        .as_deref()
        .map(catalog::parse_library)
        .transpose()
        .map_err(Failure)?;
    let page = blocking(&state, move |ws| {
        let catalog = ws.catalog()?;
        let filter = catalog::Filter {
            category: &q.category,
            library,
        };
        Ok(catalog::objects_in(
            &catalog, filter, q.sort, q.desc, offset, limit, lang,
        ))
    })
    .await?;
    Ok(Json(page))
}

/// The `resolve` tool for an object: `key` is `plumb:object/<guid>` or an OBJD key.
async fn object(State(state): State<Shared>, Args(q): Args<api::ResolveRequest>) -> Result<Json<api::Object>, Failure> {
    let lang = lang(&q.lang)?;
    let object = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| match entity::Address::parse(&q.key)? {
            entity::Address::Object(a) => entity::object(index, groups, a, lang),
            _ => anyhow::bail!(BadRequest(format!("{} is not an object", q.key))),
        })
    })
    .await?;
    Ok(Json(object))
}

/// The `resolve` tool for a tree: `key` is `plumb:tree/<group>/<instance>` or a BHAV key.
async fn tree(State(state): State<Shared>, Args(q): Args<api::ResolveRequest>) -> Result<Json<api::Tree>, Failure> {
    let limit = q.limit.as_usize();
    let lang = lang(&q.lang)?;
    let owner = q.owner_group().map_err(|e| Failure(e.into()))?;
    let tree = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| match entity::Address::parse(&q.key)? {
            entity::Address::Tree(key) => entity::tree(index, groups, key, limit, lang, owner),
            _ => anyhow::bail!(BadRequest(format!("{} is not a tree", q.key))),
        })
    })
    .await?;
    Ok(Json(tree))
}

/// The `resolve` tool for a library: `key` is `plumb:library/<group>`.
async fn library(
    State(state): State<Shared>,
    Args(q): Args<api::ResolveRequest>,
) -> Result<Json<api::LibraryEntity>, Failure> {
    let lang = lang(&q.lang)?;
    let library = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| match entity::Address::parse(&q.key)? {
            entity::Address::Library(group) => entity::library_entity(index, groups, group, lang),
            _ => anyhow::bail!(BadRequest(format!("{} is not a library", q.key))),
        })
    })
    .await?;
    Ok(Json(library))
}

async fn call_tree(
    state: Shared,
    q: api::CallsRequest,
    direction: entity::Direction,
) -> Result<Json<api::CallTree>, Failure> {
    let limits = entity::CallLimits {
        depth: q.depth.get(),
        ..entity::CallLimits::default()
    };
    let lang = lang(&q.lang)?;
    let owner = q.owner_group().map_err(|e| Failure(e.into()))?;
    let tree = blocking(&state, move |ws| {
        ws.with_groups(|index, groups| entity::calls(index, groups, &q.key, direction, limits, lang, owner))
    })
    .await?;
    Ok(Json(tree))
}

async fn callers(
    State(state): State<Shared>,
    Args(q): Args<api::CallsRequest>,
) -> Result<Json<api::CallTree>, Failure> {
    call_tree(state, q, entity::Direction::Callers).await
}

async fn callees(
    State(state): State<Shared>,
    Args(q): Args<api::CallsRequest>,
) -> Result<Json<api::CallTree>, Failure> {
    call_tree(state, q, entity::Direction::Callees).await
}

#[derive(Deserialize)]
struct EventsQuery {
    /// Also the MCP sessions' agent events.
    #[serde(default)]
    agents: bool,
}

async fn events(State(state): State<Shared>, Query(q): Query<EventsQuery>, upgrade: WebSocketUpgrade) -> Response {
    let events = state.ws.events.subscribe();
    let agents = q.agents.then(|| state.ws.agents.events.subscribe());
    upgrade.on_upgrade(move |socket| send_events(socket, events, agents))
}

/// The next agent event, or never without a subscription.
async fn next_agent(
    agents: &mut Option<broadcast::Receiver<api::AgentEvent>>,
) -> Result<api::AgentEvent, broadcast::error::RecvError> {
    match agents {
        Some(rx) => rx.recv().await,
        None => std::future::pending().await,
    }
}

async fn send_events(
    mut socket: WebSocket,
    mut events: broadcast::Receiver<api::Event>,
    mut agents: Option<broadcast::Receiver<api::AgentEvent>>,
) {
    fn text(e: &impl serde::Serialize) -> Message {
        Message::Text(serde_json::to_string(e).unwrap_or_default().into())
    }
    let hello = api::Event::Hello {
        version: env!("CARGO_PKG_VERSION").to_owned(),
    };
    if socket.send(text(&hello)).await.is_err() {
        return;
    }
    // A client that fell behind missed events, so it reads everything again.
    let resync = || text(&api::Event::Resync);
    loop {
        tokio::select! {
            event = events.recv() => match event {
                Ok(e) => if socket.send(text(&e)).await.is_err() { return },
                Err(broadcast::error::RecvError::Lagged(_)) => if socket.send(resync()).await.is_err() { return },
                Err(broadcast::error::RecvError::Closed) => return,
            },
            event = next_agent(&mut agents) => match event {
                Ok(e) => if socket.send(text(&e)).await.is_err() { return },
                Err(broadcast::error::RecvError::Lagged(_)) => if socket.send(resync()).await.is_err() { return },
                Err(broadcast::error::RecvError::Closed) => agents = None,
            },
            incoming = socket.recv() => match incoming {
                Some(Ok(Message::Close(_))) | Some(Err(_)) | None => return,
                Some(Ok(_)) => {}
            },
        }
    }
}

async fn annotate(
    State(state): State<Shared>,
    Json(edit): Json<api::Annotate>,
) -> Result<Json<api::Annotated>, Failure> {
    let done = blocking(&state, move |ws| {
        let done = ws.with_groups(|index, groups| {
            crate::annotations::annotate(
                index,
                groups,
                ws.stores(),
                &edit.address,
                &edit.field,
                edit.value.as_deref(),
            )
        })?;
        let _ = ws.events.send(api::Event::Annotated {
            tree: done.tree.clone(),
        });
        Ok(done)
    })
    .await?;
    Ok(Json(done))
}

async fn open_file(State(state): State<Shared>, Json(req): Json<api::OpenFile>) -> Result<StatusCode, Failure> {
    blocking(&state, move |ws| {
        let roots: Vec<_> = ws.setup.annotations.iter().chain(&ws.setup.library).cloned().collect();
        crate::open::open(
            &roots,
            ws.setup.editor.as_deref(),
            std::path::Path::new(&req.path),
            req.line,
        )
    })
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

/// Brings the indexes up to date with the install and the user folder, answering once that is
/// done; 409 while another refresh runs.
async fn refresh(State(state): State<Shared>) -> Result<Response, Failure> {
    let done = blocking(&state, |ws| Ok(ws.refresh())).await?;
    Ok(match done {
        Some(refreshed) => Json(refreshed).into_response(),
        None => error(StatusCode::CONFLICT, "the indexes are already being refreshed"),
    })
}

async fn shutdown(State(state): State<Shared>) -> StatusCode {
    state.shutdown.notify_one();
    StatusCode::NO_CONTENT
}

/// The header an MCP session's id travels in.
const SESSION: &str = "mcp-session-id";

fn session_of(headers: &HeaderMap) -> Option<String> {
    headers.get(SESSION).and_then(|h| h.to_str().ok()).map(str::to_owned)
}

async fn mcp_post(State(state): State<Shared>, headers: HeaderMap, body: String) -> Response {
    let message: Value = match serde_json::from_str(&body) {
        Ok(m) => m,
        Err(e) => {
            let answer =
                serde_json::json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": e.to_string()}});
            return (StatusCode::BAD_REQUEST, Json(answer)).into_response();
        }
    };
    let ws = state.ws.clone();
    let session = session_of(&headers);
    let answer = match tokio::task::spawn_blocking(move || mcp::handle(&ws, session.as_deref(), &message)).await {
        Ok(answer) => answer,
        Err(e) => return error(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let mut response = match answer.body {
        Some(body) => Json(body).into_response(),
        None => StatusCode::ACCEPTED.into_response(),
    };
    if let Some(id) = answer.session.and_then(|id| id.parse().ok()) {
        response.headers_mut().insert(SESSION, id);
    }
    response
}

/// Ends the MCP session in the `Mcp-Session-Id` header.
async fn mcp_delete(State(state): State<Shared>, headers: HeaderMap) -> StatusCode {
    match session_of(&headers) {
        Some(id) if state.ws.agents.disconnect(&id) => StatusCode::NO_CONTENT,
        Some(_) => StatusCode::NOT_FOUND,
        None => StatusCode::BAD_REQUEST,
    }
}

/// No server-to-client stream: every answer comes in the POST's response.
async fn not_allowed() -> StatusCode {
    StatusCode::METHOD_NOT_ALLOWED
}

/// The built web UI, `web/dist`: embedded in release builds, read from disk in debug builds.
#[derive(rust_embed::Embed)]
#[folder = "../../web/dist"]
#[allow_missing = true]
struct Frontend;

/// The web UI's files, and its page for every other path, which the UI routes itself.
async fn frontend(uri: axum::http::Uri) -> Response {
    let path = uri.path().trim_start_matches('/');
    if path.starts_with("api/") {
        return error(StatusCode::NOT_FOUND, "no such route");
    }
    let (file, path) = match Frontend::get(path) {
        Some(file) if !path.is_empty() => (file, path),
        _ => match Frontend::get("index.html") {
            Some(file) => (file, "index.html"),
            None => {
                return error(StatusCode::NOT_FOUND, "this build has no web UI (pnpm build in web/)");
            }
        },
    };
    // Built assets have content hashes in their names; the page must be revalidated.
    let cache = if path.starts_with("assets/") {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    (
        [
            (header::CONTENT_TYPE, file.metadata.mimetype().to_owned()),
            (header::CACHE_CONTROL, cache.to_owned()),
            (header::CONTENT_SECURITY_POLICY, CSP.to_owned()),
        ],
        file.data,
    )
        .into_response()
}

/// The web UI's own files only. Images come from object URLs (`blob:`) and small font subsets
/// are inlined in the stylesheet (`data:`).
const CSP: &str = "default-src 'self'; img-src 'self' blob:; font-src 'self' data:; \
                   object-src 'none'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";

#[cfg(test)]
mod tests {
    use axum::body::{Body, to_bytes};
    use axum::http::Request;
    use plumb_db::IndexPaths;
    use tower::ServiceExt as _;

    use super::*;
    use crate::Setup;

    /// The folder `test`'s daemon serves as its install, and keeps its indexes in.
    fn scratch(test: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("plumb-server-{test}-{}", std::process::id()))
    }

    fn state(test: &str, port: u16) -> Shared {
        let dir = scratch(test);
        std::fs::create_dir_all(&dir).unwrap();
        let setup = Setup {
            game_dir: dir.clone(),
            user_dir: None,
            paths: IndexPaths::new(&dir, None, Some(&dir.join("game.db"))).unwrap(),
            game_language: None,
            languages: Vec::new(),
            annotations: vec![dir.join("annotations")],
            library: vec![dir.join("library")],
            editor: None,
            saves_dir: None,
        };
        Arc::new(AppState {
            ws: Arc::new(Workspace::new(setup).unwrap()),
            token: "secret".into(),
            port,
            shutdown: Notify::new(),
        })
    }

    fn app(test: &str) -> Router {
        router(state(test, 4000))
    }

    /// The daemon for `test` listening on a free port.
    async fn serve(test: &str) -> Shared {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let state = state(test, listener.local_addr().unwrap().port());
        let app = router(state.clone());
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        state
    }

    /// Opens `path` on `state`'s daemon as a websocket with `headers`, or gives the status
    /// the upgrade was refused with.
    async fn connect(
        state: &Shared,
        path: &str,
        headers: &[(&'static str, String)],
    ) -> Result<tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>, u16> {
        use tokio_tungstenite::tungstenite::{Error, client::IntoClientRequest as _};
        let mut request = format!("ws://127.0.0.1:{}{path}", state.port)
            .into_client_request()
            .unwrap();
        for (name, value) in headers {
            request.headers_mut().insert(*name, value.parse().unwrap());
        }
        match tokio_tungstenite::connect_async(request).await {
            Ok((socket, _)) => Ok(socket),
            Err(Error::Http(response)) => Err(response.status().as_u16()),
            Err(e) => panic!("{e}"),
        }
    }

    /// The type of the next event on `socket`.
    async fn next_type(
        socket: &mut tokio_tungstenite::WebSocketStream<tokio_tungstenite::MaybeTlsStream<tokio::net::TcpStream>>,
    ) -> String {
        use futures_util::StreamExt as _;
        let message = socket.next().await.unwrap().unwrap();
        let event: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        event["type"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn websockets_take_the_query_token_from_local_pages_only() {
        let state = serve("ws-origin").await;
        let own = format!("http://127.0.0.1:{}", state.port);
        let events = "/api/events?token=secret";
        let mut socket = connect(&state, events, &[]).await.unwrap();
        assert_eq!(next_type(&mut socket).await, "hello");
        let mut socket = connect(&state, events, &[("Origin", own.clone())]).await.unwrap();
        assert_eq!(next_type(&mut socket).await, "hello");
        let localhost = format!("http://localhost:{}", state.port);
        assert!(connect(&state, events, &[("Origin", localhost)]).await.is_ok());
        let elsewhere = [("Origin", "https://plumb.example".to_owned())];
        assert_eq!(connect(&state, events, &elsewhere).await.err(), Some(403));
        let other_port = [("Origin", "http://127.0.0.1:1".to_owned())];
        assert_eq!(connect(&state, events, &other_port).await.err(), Some(403));
        assert_eq!(
            connect(&state, "/api/events", &[("Origin", own)]).await.err(),
            Some(401)
        );
        let bearer = [("Authorization", "Bearer secret".to_owned())];
        assert!(connect(&state, "/api/events", &bearer).await.is_ok());
    }

    #[tokio::test]
    async fn serves_the_web_ui_under_a_content_security_policy() {
        let response = app("csp").oneshot(get("/", "127.0.0.1:4000", None)).await.unwrap();
        // Without a web UI build there is no page to protect.
        if response.status() == StatusCode::OK {
            assert_eq!(response.headers()[header::CONTENT_SECURITY_POLICY], CSP);
        }
    }

    #[tokio::test]
    async fn a_lagging_event_socket_resyncs() {
        let state = serve("ws-lag").await;
        let mut socket = connect(&state, "/api/events?token=secret", &[]).await.unwrap();
        assert_eq!(next_type(&mut socket).await, "hello");
        // Sent without yielding, so the socket's task falls behind the channel.
        for i in 0..100 {
            let _ = state.ws.events.send(api::Event::Annotated {
                tree: format!("plumb:tree/7FD46CD0/{i:X}"),
            });
        }
        assert_eq!(next_type(&mut socket).await, "resync");
        assert_eq!(next_type(&mut socket).await, "annotated");
    }

    #[tokio::test]
    async fn games_coming_and_going_are_announced() {
        let state = serve("game-presence").await;
        let mut socket = connect(&state, "/api/events?token=secret", &[]).await.unwrap();
        assert_eq!(next_type(&mut socket).await, "hello");
        let app = router(state.clone());
        let host = format!("127.0.0.1:{}", state.port);
        let games = || get("/api/game", &host, Some("secret"));
        assert_eq!(
            call(&app, games()).await,
            (StatusCode::OK, serde_json::json!({ "processes": [] }))
        );

        let pipes =
            |names: &[&str]| -> std::io::Result<Vec<String>> { Ok(names.iter().map(|n| n.to_string()).collect()) };
        let ws = state.ws.clone();
        crate::game::watch_once(&ws, || pipes(&["plumb-game-300", "other-pipe", "plumb-game-42"]));
        let message = futures_util::StreamExt::next(&mut socket).await.unwrap().unwrap();
        let event: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        assert_eq!(
            event,
            serde_json::json!({ "type": "game_changed", "processes": [42, 300] })
        );
        assert_eq!(
            call(&app, games()).await.1,
            serde_json::json!({ "processes": [42, 300] })
        );

        // The same games again say nothing; the listing failing counts as them gone.
        crate::game::watch_once(&ws, || pipes(&["plumb-game-42", "plumb-game-300"]));
        crate::game::watch_once(&ws, || Err(std::io::ErrorKind::NotFound.into()));
        let message = futures_util::StreamExt::next(&mut socket).await.unwrap().unwrap();
        let event: Value = serde_json::from_str(message.to_text().unwrap()).unwrap();
        assert_eq!(event, serde_json::json!({ "type": "game_changed", "processes": [] }));
        assert_eq!(call(&app, games()).await.1, serde_json::json!({ "processes": [] }));
    }

    async fn call(app: &Router, request: Request<Body>) -> (StatusCode, Value) {
        let response = app.clone().oneshot(request).await.unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap_or(Value::Null))
    }

    fn get(uri: &str, host: &str, token: Option<&str>) -> Request<Body> {
        let mut request = Request::get(uri).header("Host", host);
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        request.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    async fn answers_only_local_requests_with_the_token() {
        let app = app("auth");
        let host = "127.0.0.1:4000";
        assert_eq!(
            call(&app, get("/api/status", host, None)).await.0,
            StatusCode::UNAUTHORIZED
        );
        assert_eq!(
            call(&app, get("/api/status", host, Some("wrong"))).await.0,
            StatusCode::UNAUTHORIZED
        );
        let rebound = get("/api/status", "plumb.example:4000", Some("secret"));
        assert_eq!(call(&app, rebound).await.0, StatusCode::FORBIDDEN);
        let (status, body) = call(&app, get("/api/status", "localhost:4000", Some("secret"))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["game_index"]["packages"], 0);
        // The query token is for websockets.
        let (status, _) = call(&app, get("/api/status?token=secret", host, None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let (status, body) = call(&app, get("/api/overrides?key=nope", host, Some("secret"))).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(
            body["message"]
                .as_str()
                .unwrap()
                .contains("expected TYPE/GROUP/INSTANCE")
        );
    }

    #[tokio::test]
    async fn serves_lsp_on_a_websocket() {
        use futures_util::{SinkExt as _, StreamExt as _};
        use tokio_tungstenite::tungstenite;

        let (status, _) = call(&app("lsp-token"), get("/lsp", "127.0.0.1:4000", None)).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);

        let state = serve("lsp").await;
        let bearer = [("Authorization", "Bearer secret".to_owned())];
        let mut socket = connect(&state, "/lsp", &bearer).await.unwrap();
        let body = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"capabilities":{}}}"#;
        let frame = format!(
            "Content-Length: {}

{body}",
            body.len()
        );
        socket
            .send(tungstenite::Message::Binary(frame.into_bytes().into()))
            .await
            .unwrap();
        let mut got = Vec::new();
        while !String::from_utf8_lossy(&got).contains("\"serverInfo\"") {
            match socket.next().await.unwrap().unwrap() {
                tungstenite::Message::Binary(b) => got.extend_from_slice(&b),
                m => panic!("unexpected {m:?}"),
            }
        }
        let text = String::from_utf8_lossy(&got);
        assert!(text.starts_with("Content-Length: "), "{text}");
        assert!(text.contains("\"hoverProvider\":true"), "{text}");
    }

    #[tokio::test]
    async fn serves_mcp() {
        let app = app("mcp");
        let post = |body: &str| {
            Request::post("/mcp")
                .header("Host", "127.0.0.1:4000")
                .header("Authorization", "Bearer secret")
                .body(Body::from(body.to_owned()))
                .unwrap()
        };
        let (status, body) = call(
            &app,
            post(r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26"}}"#),
        )
        .await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body["result"]["protocolVersion"], "2025-03-26");
        let (status, _) = call(&app, post(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#)).await;
        assert_eq!(status, StatusCode::ACCEPTED);
        let (_, body) = call(&app, post(r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#)).await;
        let tools: Vec<&str> = body["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            tools,
            [
                "overrides",
                "references",
                "search",
                "read",
                "resolve",
                "callers",
                "callees",
                "catalog",
                "objects",
                "libraries",
                "lua",
                "annotate",
                "model",
                "game_mods",
                "history",
                "hoods",
                "hood",
                "sims",
                "sim",
                "relationships",
                "memories",
                "lots",
                "lot",
                "save_check",
                "save_copies",
                "save_diff",
                "save_copy",
                "save_edit",
                "save_rebase",
                "save_discard",
                "lineage",
                "clone",
                "fork",
                "revert",
                "patterns",
                "game_errors"
            ]
        );
        let call_tool = r#"{"jsonrpc":"2.0","id":3,"method":"tools/call","params":{"name":"overrides","arguments":{"key":"BHAV/7FD46CD0/2042"}}}"#;
        let (_, body) = call(&app, post(call_tool)).await;
        assert_eq!(body["result"]["content"][0]["text"], "no live copy\n");
        assert_eq!(body["result"]["isError"], false);
        let (_, body) = call(&app, post(r#"{"jsonrpc":"2.0","id":4,"method":"nope"}"#)).await;
        assert_eq!(body["error"]["code"], -32601);
    }

    #[tokio::test]
    async fn tracks_mcp_sessions() {
        let app = app("sessions");
        let mcp = |method: &str, body: &str, session: Option<&str>| {
            let mut request = Request::builder()
                .method(method)
                .uri("/mcp")
                .header("Host", "127.0.0.1:4000")
                .header("Authorization", "Bearer secret");
            if let Some(session) = session {
                request = request.header("Mcp-Session-Id", session);
            }
            request.body(Body::from(body.to_owned())).unwrap()
        };
        let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-03-26","clientInfo":{"name":"claude-code","version":"2"}}}"#;
        let response = app.clone().oneshot(mcp("POST", init, None)).await.unwrap();
        let session = response.headers()["mcp-session-id"].to_str().unwrap().to_owned();
        let read = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"overrides","arguments":{"key":"BHAV/7FD46CD0/2042"}}}"#;
        call(&app, mcp("POST", read, Some(&session))).await;
        let (_, agents) = call(&app, get("/api/agents", "127.0.0.1:4000", Some("secret"))).await;
        assert_eq!(agents[0]["client_name"], "claude-code");
        assert_eq!(agents[0]["tool"], "overrides");
        assert_eq!(agents[0]["uri"], "plumb:BHAV/7FD46CD0/2042");
        let (status, _) = call(&app, mcp("DELETE", "", Some(&session))).await;
        assert_eq!(status, StatusCode::NO_CONTENT);
        let (status, _) = call(&app, mcp("DELETE", "", Some(&session))).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (_, agents) = call(&app, get("/api/agents", "127.0.0.1:4000", Some("secret"))).await;
        assert_eq!(agents, serde_json::json!([]));
    }

    const OBJD: &str = "OBJD/7F000001/41A7";

    /// Writes the base game's objects.package in `test`'s install, holding an OBJD whose
    /// contents are `contents` bytes of `b'o'`, or declaring 16 MB of compressed contents in a
    /// few bytes if `None`.
    fn objects_package(test: &str, contents: Option<usize>) -> std::path::PathBuf {
        use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
        use plumb_core::{ResourceKey, TypeId};
        let key = ResourceKey::new(TypeId::OBJD, 0x7F00_0001, 0x41A7, 0);
        let mut writer = PackageWriter::new(IndexFormat::Long);
        match contents {
            Some(n) => writer.add(key, &vec![b'o'; n], Compression::None).unwrap(),
            None => {
                // A RefPack header promising 16 MB, and no stream.
                let header = [9, 0, 0, 0, 0x10, 0xFB, 0xFF, 0xFF, 0xFF];
                writer.add_stored(key, &header, Some(0xFF_FFFF)).unwrap();
            }
        }
        let path = scratch(test).join("Double Deluxe/Base/TSData/Res/Objects/objects.package");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, writer.write().unwrap()).unwrap();
        path
    }

    fn post(uri: &str, token: Option<&str>) -> Request<Body> {
        let mut request = Request::post(uri).header("Host", "127.0.0.1:4000");
        if let Some(token) = token {
            request = request.header("Authorization", format!("Bearer {token}"));
        }
        request.body(Body::empty()).unwrap()
    }

    #[tokio::test]
    #[allow(
        clippy::await_holding_lock,
        reason = "the held lock stands for a refresh in progress"
    )]
    async fn refreshes_on_request_one_at_a_time() {
        objects_package("refresh", Some(100));
        let state = state("refresh", 4000);
        let app = router(state.clone());
        let mut events = state.ws.events.subscribe();
        assert_eq!(call(&app, post("/api/refresh", None)).await.0, StatusCode::UNAUTHORIZED);

        let (status, done) = call(&app, post("/api/refresh", Some("secret"))).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(
            (done["layers"][0]["layer"].as_str(), done["layers"][0]["read"].as_u64()),
            (Some("game"), Some(1))
        );
        let generation = state.ws.generation();
        assert!(generation > 0);
        let next =
            |events: &mut broadcast::Receiver<api::Event>| serde_json::to_value(events.try_recv().unwrap()).unwrap();
        assert_eq!(next(&mut events)["type"], "indexing");
        let indexed = next(&mut events);
        assert_eq!(
            (indexed["type"].as_str(), indexed["read"].as_u64()),
            (Some("indexed"), Some(1))
        );
        let (_, status) = call(&app, get("/api/status", "127.0.0.1:4000", Some("secret"))).await;
        assert_eq!(
            (status["game_index"]["packages"].as_u64(), status["indexing"].as_bool()),
            (Some(1), Some(false))
        );

        // Nothing changed: what was read from the index stays current.
        let (_, done) = call(&app, post("/api/refresh", Some("secret"))).await;
        assert_eq!(done["layers"][0]["read"], 0);
        assert_eq!(state.ws.generation(), generation);

        // While another refresh runs, a request says so rather than running a second one.
        let running = state.ws.refreshing.lock().unwrap();
        let (status, body) = call(&app, post("/api/refresh", Some("secret"))).await;
        assert_eq!(status, StatusCode::CONFLICT);
        assert!(body["message"].as_str().unwrap().contains("already"));
        drop(running);
        assert_eq!(call(&app, post("/api/refresh", Some("secret"))).await.0, StatusCode::OK);
    }

    /// What `plumb index update` does while a daemon runs.
    #[tokio::test]
    #[allow(
        clippy::await_holding_lock,
        reason = "the held lock stands for a refresh in progress"
    )]
    async fn the_daemon_file_refreshes_through_the_daemon() {
        objects_package("refresh-client", Some(100));
        let state = serve("refresh-client").await;
        let daemon = crate::DaemonFile {
            port: state.port,
            token: "secret".into(),
            pid: std::process::id(),
            version: String::new(),
            build: String::new(),
        };
        let client = daemon.clone();
        let done = tokio::task::spawn_blocking(move || client.refresh())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(done.unwrap().layers[0].read, 1);
        let running = state.ws.refreshing.lock().unwrap();
        let client = daemon.clone();
        let done = tokio::task::spawn_blocking(move || client.refresh())
            .await
            .unwrap()
            .unwrap();
        assert!(done.is_none());
        drop(running);
        let wrong = crate::DaemonFile {
            token: "wrong".into(),
            ..daemon
        };
        let refused = tokio::task::spawn_blocking(move || wrong.refresh()).await.unwrap();
        assert!(format!("{:#}", refused.unwrap_err()).contains("401"));
    }

    /// A package replaced since it was indexed with one whose resources would decompress far
    /// past its size is refused before any of it is read.
    #[tokio::test]
    async fn refuses_a_package_over_its_budget() {
        objects_package("budget", Some(100));
        let state = state("budget", 4000);
        let app = router(state.clone());
        assert_eq!(call(&app, post("/api/refresh", Some("secret"))).await.0, StatusCode::OK);
        let read = |uri: String| get(&uri, "127.0.0.1:4000", Some("secret"));
        let response = app
            .clone()
            .oneshot(read(format!("/api/bytes?key={OBJD}")))
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(to_bytes(response.into_body(), 1 << 20).await.unwrap().len(), 100);

        objects_package("budget", None);
        for uri in [format!("/api/bytes?key={OBJD}"), format!("/api/read?key={OBJD}")] {
            let (status, body) = call(&app, read(uri.clone())).await;
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{uri}: {body}");
            let message = body["message"].as_str().unwrap();
            assert!(
                message.contains("objects.package") && message.contains("budget"),
                "{message}"
            );
        }
    }

    /// A raw OLUA resource reads as its disassembly, with the note saying so.
    #[tokio::test]
    async fn reads_a_lua_script_as_its_disassembly() {
        use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
        use plumb_core::{ResourceKey, TypeId};
        let mut script = vec![0, 0, 0, 0, 5, 0, 0, 0];
        script.extend_from_slice(b"Outer");
        script.extend_from_slice(include_bytes!("../../lua50/tests/fixtures/closures.luac"));
        let key = ResourceKey::new(TypeId::OLUA, 0xFFFF_FFFF, 0xFF00_0001, 0);
        let mut writer = PackageWriter::new(IndexFormat::Long);
        writer.add(key, &script, Compression::None).unwrap();
        let path = scratch("lua-read").join("Double Deluxe/Base/TSData/Res/Objects/ObjectScripts.package");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, writer.write().unwrap()).unwrap();

        let app = app("lua-read");
        assert_eq!(call(&app, post("/api/refresh", Some("secret"))).await.0, StatusCode::OK);
        let uri = "/api/read?key=plumb:OLUA/local:objectscripts/FF000001";
        let (status, body) = call(&app, get(uri, "127.0.0.1:4000", Some("secret"))).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert_eq!(body["form"], "raw");
        assert_eq!(body["note"], crate::lua::DISASSEMBLY_NOTE);
        assert_eq!(body["size"], script.len());
        let text = body["text"].as_str().unwrap();
        assert!(
            text.starts_with("OLUA Outer, version 0\n\nfunction main (params 0, "),
            "{text}"
        );
    }

    #[tokio::test]
    async fn lists_libraries_types_and_resources() {
        let app = app("lists");
        let host = "127.0.0.1:4000";
        let get = |uri: &str| get(uri, host, Some("secret"));
        let (_, libraries) = call(&app, get("/api/libraries")).await;
        assert_eq!(libraries[0]["key"], "plumb:library/7FD46CD0");
        assert_eq!(libraries[0]["global"], true);
        let (_, types) = call(&app, get("/api/types")).await;
        assert_eq!(types, serde_json::json!([]));
        let (status, page) = call(&app, get("/api/resources?type=BHAV&limit=10")).await;
        assert_eq!((status, &page["total"]), (StatusCode::OK, &serde_json::json!(0)));
        let (status, _) = call(&app, get("/api/resources?type=nonsense")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, page) = call(&app, get("/api/objects?library=plumb:library/7FD46CD0")).await;
        assert_eq!((status, &page["total"]), (StatusCode::OK, &serde_json::json!(0)));
        let (status, _) = call(&app, get("/api/objects?library=nope")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, page) = call(&app, get("/api/patterns?kind=floor&hidden=true&limit=10")).await;
        assert_eq!((status, &page["total"]), (StatusCode::OK, &serde_json::json!(0)));
        let (status, _) = call(&app, get("/api/patterns?kind=roof")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(&app, get("/api/record?key=CCA8E925/4C8CC5C0/1")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, _) = call(&app, get("/api/pattern/thumbnail?uri=plumb:pattern/floor/none")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let (status, page) = call(&app, get("/api/search/page?text=lot&kind=lua&limit=2")).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(page["hits"].as_array().unwrap().len(), 2);
        assert_eq!(page["has_more"], true);
        let (status, _) = call(&app, get("/api/search/page?text=lot&kind=nonsense")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }

    #[tokio::test]
    async fn refuses_arguments_out_of_range_naming_them() {
        let app = app("ranges");
        let get = |uri: &str| get(uri, "127.0.0.1:4000", Some("secret"));
        let (status, body) = call(&app, get("/api/search/page?text=lot&kind=lua&limit=1001")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let message = body["message"].as_str().unwrap();
        assert!(message.contains("limit: 1001 is more than 1000"), "{message}");
        let (status, _) = call(&app, get("/api/search/page?text=lot&kind=lua&offset=-1")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(&app, get("/api/search?text=lot&kind=lua")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
        let (status, _) = call(&app, get("/api/callers?key=BHAV/7FD46CD0/105&depth=0")).await;
        assert_eq!(status, StatusCode::BAD_REQUEST);
    }
}
