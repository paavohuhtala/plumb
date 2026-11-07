use std::path::PathBuf;

use plumb_save::fixture;

use super::*;

/// The user-data root, and the folder working copies are kept in.
struct Root(PathBuf, PathBuf);

impl Drop for Root {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
        let _ = std::fs::remove_dir_all(&self.1);
    }
}

fn saves(name: &str) -> (Root, Saves) {
    let root = std::env::temp_dir().join(format!("plumb-server-saves-{name}-{}", std::process::id()));
    let copies = std::env::temp_dir().join(format!("plumb-server-saves-{name}-copies-{}", std::process::id()));
    fixture::write(&root).unwrap();
    let saves = Saves::new(&root.join("no-game"), Some(&root), Some(&copies));
    (Root(root, copies), saves)
}

fn names() -> ObjectNames {
    [
        (fixture::CAREER, "Testing".to_owned()),
        (fixture::MEMORY, "Met".to_owned()),
    ]
    .into()
}

#[test]
fn lists_and_reads_the_neighbourhood() {
    let (_root, saves) = saves("hood");
    let hoods = saves.hoods(true);
    assert_eq!(hoods.len(), 1);
    assert_eq!(hoods[0].uri, "plumb:hood/N001");
    assert_eq!(hoods[0].name.as_deref(), Some("Testville"));

    let hood = saves.hood("N001").unwrap();
    assert_eq!(hood.counts.sims, 3);
    assert_eq!(hood.counts.orphan_sdna, 1);
    assert_eq!(hood.counts.next_nid, Some(4));
    let family = hood.families.iter().find(|f| f.id == 1).unwrap();
    assert_eq!(family.name.as_deref(), Some("Tester"));
    assert_eq!(family.members.len(), 2);
    assert_eq!(family.lot.as_ref().unwrap().name.as_deref(), Some("1 Test Lane"));
    assert!(text::hood(&hood).contains("plumb:family/N001/1 Tester: §20000, 2 members"));
}

#[test]
fn reads_sims_and_their_sheets() {
    let (_root, saves) = saves("sims");
    let sims = saves
        .sims("plumb:hood/N001", SimFilter::default(), &names(), 0, 100)
        .unwrap();
    assert_eq!(sims.total, 3);
    assert_eq!(sims.items[0].name.as_deref(), Some("Ada Tester"));
    assert_eq!(sims.items[0].career.as_ref().unwrap().name.as_deref(), Some("Testing"));
    assert!(!sims.items[2].has_character);
    let filter = SimFilter {
        lot: Some(5),
        family: None,
    };
    assert_eq!(saves.sims("N001", filter, &names(), 0, 100).unwrap().total, 2);

    let ada = saves.sim("N001/1", &names()).unwrap();
    assert_eq!(ada.uri, "plumb:sim/N001/0x0001");
    assert_eq!(ada.age.as_deref(), Some("adult"));
    assert_eq!(ada.gender.as_deref(), Some("female"));
    assert_eq!(ada.aspiration.as_deref(), Some("fortune"));
    assert_eq!(ada.skills.iter().find(|s| s.name == "cooking").unwrap().value, 400);
    assert!(text::sim(&ada).contains("0x0A cooking_skill = 400"));
}

#[test]
fn reads_relationships_and_memories() {
    let (_root, saves) = saves("rels");
    let rels = saves.relationships("plumb:sim/N001/0x0001").unwrap();
    assert_eq!(
        rels.items.len(),
        1,
        "the sim's own NID in its relation list isn't a relationship"
    );
    let bob = &rels.items[0];
    assert_eq!(bob.other.name.as_deref(), Some("Bob Tester"));
    let outgoing = bob.outgoing.as_ref().unwrap();
    assert_eq!(outgoing.daily, 60);
    assert!(outgoing.flags.contains(&"married".to_owned()));
    assert_eq!(bob.incoming.as_ref().unwrap().lifetime, 45);
    assert_eq!(rels.ties[0].kind, "spouse");

    let memories = saves.memories("N001/1", &names()).unwrap();
    assert_eq!(memories.memories.len(), 1);
    let met = &memories.memories[0];
    assert_eq!(met.uri.as_deref(), Some("plumb:memory/N001/0x0001/1"));
    assert_eq!(met.object.name.as_deref(), Some("Met"));
    assert_eq!(met.subject.as_ref().unwrap().nid, 2);
    assert_eq!(memories.tokens.len(), 1);
}

#[test]
fn reads_lots() {
    let (_root, saves) = saves("lots");
    let lots = saves.lots("N001").unwrap();
    assert_eq!(
        lots[0].name.as_deref(),
        Some("1 Test Lane"),
        "the hood STR# wins over the LTXT"
    );
    assert!(lots[0].has_package);
    let lot = saves.lot("plumb:lot/N001/5").unwrap();
    assert_eq!(lot.description.as_deref(), Some("A test house."));
    assert_eq!(lot.residents.len(), 2);
    assert_eq!(lot.roads, ["right"]);
}

#[test]
fn checks_the_neighbourhood() {
    let (_root, saves) = saves("check");
    let check = saves.check("N001").unwrap();
    assert!(
        check.types.iter().all(|t| t.round_trip == t.resources),
        "{:?}",
        check.types
    );
    let messages: Vec<&str> = check.problems.iter().map(|p| p.message.as_str()).collect();
    // The townie isn't in POPS and has no character file; nothing else is wrong.
    assert_eq!(check.problems.len(), 2, "{messages:?}");
    assert!(check.problems.iter().all(|p| p.uri == "plumb:sim/N001/0x0003"));
}

#[test]
fn rejects_what_browsing_doesnt_read() {
    let (_root, saves) = saves("reject");
    let is = |e: anyhow::Error| {
        (
            e.downcast_ref::<BadRequest>().is_some(),
            e.downcast_ref::<NotFound>().is_some(),
        )
    };
    assert_eq!(is(saves.hood("N001?copy=x").unwrap_err()), (false, true));
    assert_eq!(is(saves.hood("N002").unwrap_err()), (false, true));
    assert_eq!(is(saves.sim("N001/0x7", &names()).unwrap_err()), (false, true));
    assert_eq!(is(saves.sim("plumb:lot/N001/5", &names()).unwrap_err()), (true, false));
}

/// The routes and MCP tools answer from the same reads.
#[tokio::test]
async fn serves_routes_and_tools() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use serde_json::Value;
    use tower::ServiceExt as _;

    let (root, saves) = saves("http");
    let setup = crate::Setup {
        game_dir: root.0.join("no-game"),
        user_dir: Some(root.0.clone()),
        paths: plumb_db::IndexPaths::new(&root.0, None, Some(&root.0.join("game.db"))).unwrap(),
        game_language: None,
        languages: Vec::new(),
        annotations: vec![root.0.join("annotations")],
        library: vec![root.0.join("library")],
        editor: None,
        saves_dir: Some(root.1.clone()),
    };
    let app = crate::http::router(std::sync::Arc::new(crate::http::AppState {
        ws: std::sync::Arc::new(crate::Workspace::new(setup).unwrap()),
        token: "secret".into(),
        port: 4000,
        shutdown: tokio::sync::Notify::new(),
    }));
    let call = |request: Request<Body>| {
        let app = app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            (status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
        }
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header("Host", "127.0.0.1:4000")
            .header("Authorization", "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    let (status, body) = call(get("/api/sim?uri=plumb:sim/N001/0x0002")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body["name"], "Bob Tester");
    let (status, body) = call(get("/api/sims?uri=N001&family=1&limit=1")).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        (body["total"].as_u64(), body["items"].as_array().map(Vec::len)),
        (Some(2), Some(1))
    );
    let (status, _) = call(get("/api/hood?uri=N001&copy=x")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let (status, _) = call(get("/api/lot?uri=N001/6")).await;
    assert_eq!(status, StatusCode::NOT_FOUND);

    let tool = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"relationships","arguments":{"uri":"N001/1"}}}"#;
    let request = Request::post("/mcp")
        .header("Host", "127.0.0.1:4000")
        .header("Authorization", "Bearer secret")
        .body(Body::from(tool))
        .unwrap();
    let (_, body) = call(request).await;
    let answer = body["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(answer, text::relationships(&saves.relationships("N001/1").unwrap()));
}

/// Copies, edits, diffs and discards over the daemon's routes, and the tools of the same names.
#[tokio::test]
async fn edits_a_copy_over_the_routes() {
    use axum::body::{Body, to_bytes};
    use axum::http::{Request, StatusCode};
    use serde_json::{Value, json};
    use tower::ServiceExt as _;

    let (root, saves) = saves("copy-http");
    let setup = crate::Setup {
        game_dir: root.0.join("no-game"),
        user_dir: Some(root.0.clone()),
        paths: plumb_db::IndexPaths::new(&root.0, None, Some(&root.0.join("game.db"))).unwrap(),
        game_language: None,
        languages: Vec::new(),
        annotations: vec![root.0.join("annotations")],
        library: vec![root.0.join("library")],
        editor: None,
        saves_dir: Some(root.1.clone()),
    };
    let app = crate::http::router(std::sync::Arc::new(crate::http::AppState {
        ws: std::sync::Arc::new(crate::Workspace::new(setup).unwrap()),
        token: "secret".into(),
        port: 4000,
        shutdown: tokio::sync::Notify::new(),
    }));
    let call = |request: Request<Body>| {
        let app = app.clone();
        async move {
            let response = app.oneshot(request).await.unwrap();
            let status = response.status();
            let body = to_bytes(response.into_body(), 1 << 20).await.unwrap();
            (status, serde_json::from_slice::<Value>(&body).unwrap_or(Value::Null))
        }
    };
    let get = |uri: &str| {
        Request::get(uri)
            .header("Host", "127.0.0.1:4000")
            .header("Authorization", "Bearer secret")
            .body(Body::empty())
            .unwrap()
    };
    let post = |uri: &str, body: Value| {
        Request::post(uri)
            .header("Host", "127.0.0.1:4000")
            .header("Authorization", "Bearer secret")
            .header("Content-Type", "application/json")
            .body(Body::from(body.to_string()))
            .unwrap()
    };
    let skill = |sim: &Value, name: &str| {
        sim["skills"]
            .as_array()
            .unwrap()
            .iter()
            .find(|s| s["name"] == name)
            .unwrap()["value"]
            .clone()
    };

    let (status, copy) = call(post("/api/save/copy", json!({"uri": "N001"}))).await;
    assert_eq!(status, StatusCode::OK, "{copy}");
    let id = copy["id"].as_str().unwrap().to_owned();
    assert_eq!(copy["hood"], format!("plumb:hood/N001?copy={id}"));
    assert_eq!(copy["fresh"], true);

    let edit = json!({"copy": id, "edits": [
        {"target": "plumb:sim/N001/0x0001", "field": "skills.cooking", "value": 1000},
        {"target": "plumb:family/N001/1", "field": "funds", "value": 5},
    ]});
    let (status, done) = call(post("/api/save/edit", edit)).await;
    assert_eq!(status, StatusCode::OK, "{done}");
    assert_eq!(done["copy"]["edits"], 2);
    assert_eq!(done["edits"][0]["old"], 400);
    assert_eq!(done["edits"][0]["label"], "Ada Tester");
    assert_eq!(done["edits"][0]["verified"], false);

    // The copy reads with the edits and the neighbourhood is untouched.
    let (_, sim) = call(get(&format!("/api/sim?uri=plumb:sim/N001/0x0001&copy={id}"))).await;
    assert_eq!(skill(&sim, "cooking"), 1000);
    assert_eq!(sim["hood"], format!("plumb:hood/N001?copy={id}"));
    let (_, sim) = call(get("/api/sim?uri=plumb:sim/N001/0x0001")).await;
    assert_eq!(skill(&sim, "cooking"), 400);

    let (status, diff) = call(get(&format!("/api/save/diff?copy={id}"))).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(diff["edits"].as_array().unwrap().len(), 2);
    assert_eq!(diff["edits"][1]["file"], "N001/N001_Neighborhood.package");
    assert!(
        diff["edits"][1]["resource"]
            .as_str()
            .unwrap()
            .starts_with("plumb:FAMI/"),
        "{diff}"
    );
    let (_, list) = call(get("/api/save/copies?hood=N001")).await;
    assert_eq!(list[0]["edits"], 2);

    // The same through a tool.
    let tool = json!({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
        "params": {"name": "save_diff", "arguments": {"copy": id}}});
    let request = Request::post("/mcp")
        .header("Host", "127.0.0.1:4000")
        .header("Authorization", "Bearer secret")
        .body(Body::from(tool.to_string()))
        .unwrap();
    let (_, body) = call(request).await;
    let answer = body["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(answer, text::diff(&saves.diff(&id).unwrap()));

    // Mistakes are the caller's.
    let over = json!({"copy": id, "edits": [
        {"target": "plumb:sim/N001/0x0001", "field": "skills.cooking", "value": 1001}]});
    assert_eq!(call(post("/api/save/edit", over)).await.0, StatusCode::BAD_REQUEST);
    let unknown = json!({"copy": "nope", "edits": [
        {"target": "plumb:sim/N001/0x0001", "field": "skills.cooking", "value": 5}]});
    assert_eq!(call(post("/api/save/edit", unknown)).await.0, StatusCode::NOT_FOUND);
    assert_eq!(saves.diff(&id).unwrap().edits.len(), 2);

    let (status, _) = call(post("/api/save/discard", json!({"copy": id}))).await;
    assert_eq!(status, StatusCode::OK);
    let (_, list) = call(get("/api/save/copies")).await;
    assert_eq!(list.as_array().unwrap().len(), 0);
}

fn request(target: &str, field: &str, value: i32) -> api::SaveEditRequest {
    api::SaveEditRequest {
        target: target.into(),
        field: field.into(),
        value,
    }
}

#[test]
fn copies_edit_check_and_rebase() {
    let (root, saves) = saves("copy");
    assert!(saves.copies(None).unwrap().is_empty());
    let copy = saves.copy("N001").unwrap();
    assert!(copy.fresh && copy.edits == 0, "{copy:?}");
    assert_eq!(copy.source, "plumb:hood/N001");

    let relationship = format!("plumb:relationship/N001/0x0001/0x0002?copy={}", copy.id);
    let done = saves
        .edit(
            &copy.id,
            &[
                request("plumb:sim/N001/0x0001", "personality.neat", 1000),
                request(&relationship, "daily", -20),
            ],
        )
        .unwrap();
    assert_eq!(done.edits[1].label.as_deref(), Some("Ada Tester to Bob Tester"));
    assert_eq!(done.edits[1].old, 60);
    assert_eq!(done.copy.changed_files, ["N001/N001_Neighborhood.package"]);
    let rels = saves
        .relationships(&format!("plumb:sim/N001/0x0001?copy={}", copy.id))
        .unwrap();
    assert_eq!(rels.items[0].outgoing.as_ref().unwrap().daily, -20);

    // Setting a value back to the snapshot's drops the edit.
    let back = [request("plumb:relationship/N001/0x0001/0x0002", "daily", 60)];
    assert_eq!(saves.edit(&copy.id, &back).unwrap().copy.edits, 1);

    // The copy passes the invariants.
    let check = saves.check(&format!("N001?copy={}", copy.id)).unwrap();
    assert!(check.types.iter().all(|t| t.round_trip == t.resources));
    assert!(
        check.problems.iter().all(|p| p.severity != api::Severity::Error),
        "{:?}",
        check.problems
    );

    // The game plays on: the neighbourhood changes under the copy.
    let hood_package = root.0.join("Neighborhoods/N001/N001_Neighborhood.package");
    let mut bytes = std::fs::read(&hood_package).unwrap();
    bytes.extend_from_slice(b"padding the game would not write");
    std::fs::write(&hood_package, bytes).unwrap();
    let listed = saves.copies(Some("N001")).unwrap();
    assert!(!listed[0].fresh);
    assert_eq!(listed[0].changed_since, ["N001/N001_Neighborhood.package"]);

    let rebased = saves.rebase(&copy.id).unwrap();
    assert_eq!(rebased.replayed.len(), 1);
    assert!(rebased.conflicts.is_empty());
    assert!(rebased.copy.fresh);
    assert!(text::rebased(&rebased).contains("1 edit applied again"));

    // A personality past what CAS gives an adult is allowed and warned about.
    let maxed: Vec<_> = ["neat", "outgoing", "active", "playful", "nice"]
        .iter()
        .map(|n| request("plumb:sim/N001/0x0001", &format!("personality.{n}"), 1000))
        .collect();
    let done = saves.edit(&copy.id, &maxed).unwrap();
    assert_eq!(done.warnings.len(), 1, "{:?}", done.warnings);
    assert!(done.warnings[0].message.contains("personality totals 5000"));
    let check = saves.check(&format!("N001?copy={}", copy.id)).unwrap();
    assert!(
        check
            .problems
            .iter()
            .any(|p| p.message.contains("personality totals 5000"))
    );

    let gone = saves.discard(&copy.id).unwrap();
    assert_eq!(gone.id, copy.id);
    assert!(saves.copies(None).unwrap().is_empty());
    assert!(saves.diff(&copy.id).is_err());
}

#[test]
fn refuses_copies_it_cant_keep() {
    let (root, saves) = saves("copy-refuse");
    let is = |e: anyhow::Error| {
        (
            e.downcast_ref::<BadRequest>().is_some(),
            e.downcast_ref::<NotFound>().is_some(),
        )
    };
    assert_eq!(is(saves.copy("N009").unwrap_err()), (false, true));
    let copy = saves.copy("N001").unwrap();
    assert_eq!(is(saves.copy(&copy.hood).unwrap_err()), (true, false));
    assert_eq!(is(saves.edit(&copy.id, &[]).unwrap_err()), (true, false));
    assert_eq!(is(saves.diff("nope").unwrap_err()), (false, true));
    let wrong = request("plumb:lot/N001/5", "name", 1);
    assert_eq!(is(saves.edit(&copy.id, &[wrong]).unwrap_err()), (true, false));

    // A saves directory inside the user-data root is refused, and so is none at all.
    let inside = Saves::new(&root.0.join("no-game"), Some(&root.0), Some(&root.0.join("saves")));
    assert_eq!(is(inside.copy("N001").unwrap_err()), (true, false));
    let none = Saves::new(&root.0.join("no-game"), Some(&root.0), None);
    assert!(none.copies(None).unwrap().is_empty());
    assert_eq!(is(none.copy("N001").unwrap_err()), (true, false));
}
