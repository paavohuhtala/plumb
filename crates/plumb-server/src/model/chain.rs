//! The resolver against a small synthetic chain in an index: a CRES placing one SHPE under an
//! offset node, its GMND, GMDC and a material that isn't loaded.

use plumb_core::dbpf::{Compression, IndexFormat, PackageWriter};
use plumb_core::hash::scenegraph_key;
use plumb_core::{ResourceKey, SCENEGRAPH_GROUP, TypeId};
use plumb_db::{Found, Index, Role};
use plumb_resources::scenegraph::*;

use super::{Reason, Request, build};
use crate::cache::Cached;

fn sgres(name: &str) -> Sgres {
    Sgres {
        version: 2,
        name: name.into(),
    }
}

fn ogn(name: Option<&str>) -> Ogn {
    Ogn {
        version: if name.is_some() { 4 } else { 3 },
        items: vec![],
        name: name.map(str::to_owned),
    }
}

fn transform(name: &str, children: Vec<(u16, i32)>, translation: [f32; 3]) -> TransformNode {
    TransformNode {
        version: 7,
        composition_version: 1,
        ogn: ogn(Some(name)),
        children,
        translation,
        rotation: [0.0, 0.0, 0.0, 1.0],
        joint: NO_JOINT,
    }
}

fn key_of(name: &str, type_id: TypeId) -> ResourceKey {
    let k = scenegraph_key(name);
    ResourceKey::new(type_id, SCENEGRAPH_GROUP, k.instance, k.resource)
}

fn link(name: &str, type_id: TypeId) -> Link {
    let k = key_of(name, type_id);
    Link {
        type_id: type_id.0,
        group: k.group,
        instance: k.instance,
        resource: k.resource,
    }
}

fn rcol(links: Vec<Link>, types: Vec<u32>, blocks: Vec<Block>) -> Vec<u8> {
    Rcol {
        extended: true,
        links,
        block_types: types,
        blocks,
        tail: vec![],
    }
    .to_bytes()
}

fn chain() -> Vec<(ResourceKey, Vec<u8>)> {
    let cres = rcol(
        vec![link("chair_shpe", TypeId::SHPE)],
        vec![0xE519_C933, 0x6524_6462, 0x6524_5517],
        vec![
            Block::ResourceNode(ResourceNode {
                version: 7,
                resource: sgres("chair_cres"),
                composition_version: 1,
                ogn: ogn(Some("chair")),
                children: vec![(0, 1 << 24)],
                unknown1: 0,
                unknown2: 0,
            }),
            Block::TransformNode(transform("offset", vec![(0, 2)], [0.0, 0.0, 0.85])),
            Block::ShapeRefNode(ShapeRefNode {
                version: 20,
                renderable_version: 1,
                bounded_version: 1,
                transform: transform("drawer", vec![], [0.5, 0.0, 0.0]),
                kind: 1,
                unknown1: 0,
                name: "Practical".into(),
                unknown2: 0,
                unknown3: 0,
                shapes: vec![(0x101, 0)],
                unknown4: 0,
                blend_values: vec![],
                blend_names: vec![],
                data: vec![],
                unknown5: -1,
            }),
        ],
    );
    let shpe = rcol(
        vec![],
        vec![0xFC6E_B1F7],
        vec![Block::Shape(Shape {
            version: 8,
            resource: sgres("chair_shpe"),
            referent_version: 1,
            ogn: ogn(Some("chair")),
            lods: vec![],
            items: vec![ShapeItem {
                lod: 0,
                flag: 1,
                old: None,
                gmnd: Some("chair_tslocator_gmnd".into()),
            }],
            parts: vec![ShapePart {
                subset: "Fabric".into(),
                material: "chair_fabric".into(),
                unknown: [0; 9],
            }],
        })],
    );
    let gmnd = rcol(
        vec![link("chair_tslocator_gmdc", TypeId::GMDC)],
        vec![0x7BA3_838C],
        vec![Block::GeometryNode(GeometryNode {
            version: 12,
            ogn: ogn(Some("chair")),
            resource: sgres("chair_tslocator_gmnd"),
            unknown1: None,
            unknown2: 0,
            unknown3: 0,
            count: 0,
            blocks: vec![],
            stopped: false,
        })],
    );
    let floats = |v: &[f32]| v.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let element = |identity, block_format, data: &[f32]| Element {
        count: data.len() as i32 / if block_format == 2 { 3 } else { 2 },
        identity,
        repeat: 0,
        block_format,
        set_format: 0,
        data: floats(data),
        items: vec![],
    };
    let gmdc = rcol(
        vec![],
        vec![0xAC4F_8687],
        vec![Block::Gmdc(Gmdc {
            version: 4,
            resource: sgres("chair_tslocator_gmdc"),
            elements: vec![
                element(identity::VERTEX, 2, &[0., 0., 0., 1., 0., 0., 0., 1., 0.]),
                element(identity::NORMAL, 2, &[0., 0., 1., 0., 0., 1., 0., 0., 1.]),
                element(identity::UV, 1, &[0., 0., 1., 0., 0., 1.]),
            ],
            links: vec![StreamLink {
                elements: vec![0, 1, 2],
                size: 3,
                active: 3,
                aliases: [vec![], vec![], vec![]],
            }],
            groups: vec![Group {
                primitive: 2,
                link: 0,
                name: "fabric".into(),
                faces: vec![0, 1, 2],
                opacity: Some(0xFFFF_FFFF),
                joints: vec![],
            }],
            transforms: vec![],
            blend_names: vec![],
            bounding: Hull {
                vertex_count: 0,
                index_count: 0,
                vertices: vec![],
                indices: vec![],
            },
            joints: vec![],
        })],
    );
    vec![
        (key_of("chair_cres", TypeId::CRES), cres),
        (key_of("chair_shpe", TypeId::SHPE), shpe),
        (key_of("chair_tslocator_gmnd", TypeId::GMND), gmnd),
        (key_of("chair_tslocator_gmdc", TypeId::GMDC), gmdc),
    ]
}

fn index(test: &str, resources: &[(ResourceKey, Vec<u8>)]) -> (Index, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("plumb-model-{test}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut writer = PackageWriter::new(IndexFormat::Long);
    for (key, data) in resources {
        writer.add(*key, data, Compression::None).unwrap();
    }
    let package = dir.join("objects.package");
    std::fs::write(&package, writer.write().unwrap()).unwrap();
    let mut index = Index::open_writer(&dir.join("game.db")).unwrap();
    index
        .update(&[Found {
            path: package,
            pack: "Base",
            pack_order: 0,
            rel: "Res/Sims3D/objects.package".to_owned(),
            role: Role::Live,
            position: Some(0),
        }])
        .unwrap();
    index.derive(&[]).unwrap();
    (index, dir)
}

#[test]
fn a_bare_model_resolves_to_nodes_in_game_space() {
    let resources = chain();
    let (index, dir) = index("bare", &resources);
    let cres = format!("plumb:{}", {
        let k = resources[0].0;
        format!("CRES/{:08X}/{:X}/{:08X}", k.group, k.instance, k.resource)
    });
    let mmats = Cached::default();
    let request = Request {
        key: &cres,
        model: 1,
        colour: None,
        lod: 0,
    };
    let model = build(&index, &mmats.at(0), &request).unwrap();
    assert_eq!(model.info.model, "chair");
    let shape = &model.info.shapes[0];
    assert_eq!(shape.node, "drawer");
    // The subset matches its SHPE part regardless of case; the material isn't loaded.
    assert_eq!(shape.subsets[0].material, "chair_fabric");
    assert_eq!(shape.subsets[0].txmt, None);
    assert_eq!((shape.subsets[0].vertices, shape.subsets[0].triangles), (3, 1));
    assert_eq!(model.measures.winding_total, 1);
    assert_eq!(model.measures.winding_agree, 1);
    assert_eq!(model.measures.groups_without_material, 1);

    let (json, bin) = crate::glb::split(&model.glb).unwrap();
    assert_eq!(json["scenes"][0]["nodes"], serde_json::json!([0]));
    // chair > offset (z 0.85) > drawer (x 0.5, with the mesh): nothing is pre-multiplied.
    assert_eq!(
        json["nodes"][1]["translation"],
        serde_json::json!([0.0f32, 0.0f32, 0.85f32])
    );
    assert_eq!(
        json["nodes"][2]["translation"],
        serde_json::json!([0.5f32, 0.0f32, 0.0f32])
    );
    assert_eq!(json["nodes"][2]["mesh"], 0);
    let primitive = &json["meshes"][0]["primitives"][0];
    for attribute in ["POSITION", "NORMAL", "TEXCOORD_0"] {
        assert!(primitive["attributes"][attribute].is_u64(), "{attribute}");
    }
    let positions = &json["accessors"][primitive["attributes"]["POSITION"].as_u64().unwrap() as usize];
    assert_eq!(positions["max"], serde_json::json!([1.0, 1.0, 0.0]));
    assert!(!bin.is_empty());
    assert_eq!(json["materials"][0]["extras"]["plumb"]["subset"], "fabric");
    assert_eq!(json["materials"][0]["extras"]["plumb"]["txmt"], serde_json::Value::Null);
    assert_eq!(json["asset"]["extras"]["plumb"]["model"], "chair");
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn what_is_missing_is_named() {
    let mut resources = chain();
    resources.retain(|(k, _)| k.type_id != TypeId::GMND);
    let (index, dir) = index("missing", &resources);
    let k = resources[0].0;
    let cres = format!("plumb:CRES/{:08X}/{:X}/{:08X}", k.group, k.instance, k.resource);
    let mmats = Cached::default();
    let request = Request {
        key: &cres,
        model: 1,
        colour: None,
        lod: 0,
    };
    let problem = build(&index, &mmats.at(0), &request).err().unwrap();
    assert_eq!(problem.reason, Reason::MissingGmnd);

    let request = Request {
        key: "plumb:BHAV/7FD46CD0/2042",
        ..request
    };
    assert_eq!(
        build(&index, &mmats.at(0), &request).err().unwrap().reason,
        Reason::BadRequest
    );
    let _ = std::fs::remove_dir_all(dir);
}
