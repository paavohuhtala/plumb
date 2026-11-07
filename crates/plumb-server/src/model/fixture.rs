//! A small synthetic model in the shape `/api/model` answers with, for clients to develop
//! against without a daemon: `web/public/fixtures/model/synthetic.glb` and its texture. It has
//! a textured body, a ground shadow, a hidden bounds group and a lid under a rotated, offset
//! node, so composing the node transforms is visible. The test keeps the committed files equal to
//! what this writes; `PLUMB_WRITE_FIXTURES=1 cargo test -p plumb-server fixture` rewrites them.

use serde_json::{Value as Json, json};

use crate::glb::Buffer;

/// An axis-aligned box: positions, normals, UVs (D3D style, v down) and counterclockwise
/// triangles, as the game's meshes wind.
fn cuboid(min: [f32; 3], max: [f32; 3]) -> (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>) {
    let (mut p, mut n, mut uv, mut i) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    // Each face: its normal and its four corners, counterclockwise seen from outside.
    let [x0, y0, z0] = min;
    let [x1, y1, z1] = max;
    let faces: [([f32; 3], [[f32; 3]; 4]); 6] = [
        ([1., 0., 0.], [[x1, y0, z0], [x1, y1, z0], [x1, y1, z1], [x1, y0, z1]]),
        ([-1., 0., 0.], [[x0, y1, z0], [x0, y0, z0], [x0, y0, z1], [x0, y1, z1]]),
        ([0., 1., 0.], [[x1, y1, z0], [x0, y1, z0], [x0, y1, z1], [x1, y1, z1]]),
        ([0., -1., 0.], [[x0, y0, z0], [x1, y0, z0], [x1, y0, z1], [x0, y0, z1]]),
        ([0., 0., 1.], [[x0, y0, z1], [x1, y0, z1], [x1, y1, z1], [x0, y1, z1]]),
        ([0., 0., -1.], [[x0, y1, z0], [x1, y1, z0], [x1, y0, z0], [x0, y0, z0]]),
    ];
    let corner_uv = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
    for (f, (normal, corners)) in faces.iter().enumerate() {
        for (c, corner) in corners.iter().enumerate() {
            p.extend_from_slice(corner);
            n.extend_from_slice(normal);
            uv.extend_from_slice(&corner_uv[c]);
        }
        let base = 4 * f as u32;
        i.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    (p, n, uv, i)
}

fn material(name: &str, kind: &str, properties: Json, textures: Json, extras: Json) -> Json {
    let mut plumb = json!({
        "subset": name,
        "group": 0,
        "opacity": 0xFFFF_FFFFu32,
        "shadow": false,
        "shadowKind": null,
        "defaultVisible": true,
        "hidden": false,
        "recoloured": false,
        "materialName": format!("synthetic_{name}"),
        "order": 0.0,
        "cull": "cullClockwise",
        "txmt": {
            "key": format!("plumb:TXMT/1C0532FA/FF000001/{:08X}", name.len()),
            "type": kind,
            "name": format!("synthetic_{name}_txmt"),
            "properties": properties,
        },
        "textures": textures,
    });
    for (k, v) in extras.as_object().into_iter().flatten() {
        plumb[k] = v.clone();
    }
    json!({
        "name": name,
        "pbrMetallicRoughness": { "baseColorFactor": [1.0, 1.0, 1.0, 1.0], "metallicFactor": 0.0, "roughnessFactor": 1.0 },
        "extras": { "plumb": plumb },
    })
}

/// The synthetic model.
pub fn synthetic() -> Vec<u8> {
    let mut b = Buffer::default();
    let mut materials = Vec::new();
    let primitive = |b: &mut Buffer, geometry: (Vec<f32>, Vec<f32>, Vec<f32>, Vec<u32>), material: usize| {
        let (p, n, uv, i) = geometry;
        json!({
            "attributes": {
                "POSITION": b.floats(&p, 3),
                "NORMAL": b.floats(&n, 3),
                "TEXCOORD_0": b.floats(&uv, 2),
            },
            "indices": b.indices(&i),
            "material": material,
            "mode": 4,
        })
    };

    materials.push(material(
        "body",
        "StandardMaterial",
        json!({
            "stdMatBaseTextureName": "synthetic-checker",
            "stdMatDiffCoef": "0.8,0.8,0.8",
            "stdMatSpecCoef": "0.5,0.5,0.5",
            "stdMatSpecPower": "20",
        }),
        json!({ "stdMatBaseTextureName": {
            "key": "plumb:TXTR/1C0532FA/FF000002/00000002",
            "name": "synthetic-checker_txtr",
            "width": 8,
            "height": 8,
            "format": "ARGB8",
            "url": "/fixtures/model/checker.png",
        } }),
        json!({ "group": 0 }),
    ));
    materials.push(material(
        "groundshadow",
        "StandardMaterial",
        json!({ "stdMatAlphaBlendMode": "blend", "stdMatLayer": "0", "stdMatUntexturedDiffAlpha": "0.35" }),
        json!({}),
        json!({ "group": 1, "opacity": 3, "shadow": true, "shadowKind": "ground", "order": 17.0 }),
    ));
    materials.push(material(
        "bounds",
        "Null",
        json!({}),
        json!({}),
        json!({ "group": 2, "opacity": 3, "hidden": true, "defaultVisible": false }),
    ));
    let mut lid = material(
        "lid",
        "StandardMaterial",
        json!({
            "stdMatBaseTextureName": "synthetic-checker",
            "stdMatCullMode": "none",
            "stdMatAlphaTestEnabled": "true",
            "stdMatAlphaRefValue": "127",
        }),
        json!({ "stdMatBaseTextureName": {
            "key": "plumb:TXTR/1C0532FA/FF000002/00000002",
            "name": "synthetic-checker_txtr",
            "width": 8,
            "height": 8,
            "format": "ARGB8",
            "url": "/fixtures/model/checker.png",
        } }),
        json!({ "group": 0, "cull": "none" }),
    );
    lid["doubleSided"] = json!(true);
    lid["alphaMode"] = json!("MASK");
    materials.push(lid);
    materials[1]["alphaMode"] = json!("BLEND");

    let body = primitive(&mut b, cuboid([-0.4, -0.3, 0.0], [0.4, 0.3, 0.5]), 0);
    let shadow = primitive(&mut b, cuboid([-0.5, -0.4, 0.0], [0.5, 0.4, 0.002]), 1);
    let bounds = primitive(&mut b, cuboid([-0.4, -0.3, 0.0], [0.4, 0.3, 0.5]), 2);
    let lid_prim = primitive(&mut b, cuboid([-0.2, -0.1, 0.0], [0.2, 0.1, 0.1]), 3);

    let root = json!({
        "asset": {
            "version": "2.0",
            "generator": "plumb",
            "extras": { "plumb": {
                "model": "synthetic",
                "cres": "plumb:CRES/1C0532FA/FF000000/00000000",
                "key": "plumb:CRES/1C0532FA/FF000000/00000000",
                "guid": null,
                "models": [],
                "modelIndex": 1,
                "lod": 0,
                "colour": null,
                "borrowed": [],
                "recolourable": [],
                "space": "game: right-handed, Z-up, 1 unit = 1 tile, no axis conversion",
                "uv": "Direct3D: v grows downward; do not flip",
            } },
        },
        "scene": 0,
        "scenes": [{ "name": "synthetic", "nodes": [0] }],
        "nodes": [
            { "name": "synthetic", "children": [1, 2] },
            { "name": "body_trans", "mesh": 0 },
            { "name": "lid_trans", "translation": [0.0, 0.0, 0.5], "rotation": [0.0, 0.0, 0.70710677, 0.70710677], "children": [3] },
            { "name": "lid_ref", "translation": [0.2, 0.0, 0.0], "mesh": 1 },
        ],
        "meshes": [
            { "name": "body_trans", "primitives": [body, shadow, bounds] },
            { "name": "lid_ref", "primitives": [lid_prim] },
        ],
        "materials": materials,
    });
    b.finish(root)
}

/// An 8×8 checkerboard PNG.
pub fn checker() -> Vec<u8> {
    let mut out = Vec::new();
    let mut encoder = png::Encoder::new(&mut out, 8, 8);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = (0..64)
        .flat_map(|i| {
            if (i % 8 + i / 8) % 2 == 0 {
                [236, 148, 54, 255]
            } else {
                [250, 240, 224, 255]
            }
        })
        .collect();
    encoder.write_header().unwrap().write_image_data(&pixels).unwrap();
    out
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use super::*;

    fn dir() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../web/public/fixtures/model")
    }

    #[test]
    fn the_committed_fixture_is_what_this_writes() {
        let files = [("synthetic.glb", synthetic()), ("checker.png", checker())];
        for (name, bytes) in files {
            let path = dir().join(name);
            if std::env::var_os("PLUMB_WRITE_FIXTURES").is_some() {
                std::fs::create_dir_all(dir()).unwrap();
                std::fs::write(&path, &bytes).unwrap();
            }
            assert_eq!(std::fs::read(&path).ok().as_deref(), Some(bytes.as_slice()), "{name}");
        }
    }

    #[test]
    fn the_fixture_is_a_wellformed_glb() {
        let glb = synthetic();
        let (json, bin) = crate::glb::split(&glb).unwrap();
        assert_eq!(json["asset"]["version"], "2.0");
        for a in json["accessors"].as_array().unwrap() {
            let view = &json["bufferViews"][a["bufferView"].as_u64().unwrap() as usize];
            assert!(view["byteOffset"].as_u64().unwrap() + view["byteLength"].as_u64().unwrap() <= bin.len() as u64);
        }
        // Every box winds counterclockwise against its normals, as the game's meshes do.
        let (p, n, _, i) = cuboid([0.0; 3], [1.0; 3]);
        assert_eq!(crate::model::winding_agreement(&p, &n, &i), (12, 12));
    }
}
