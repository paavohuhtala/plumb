//! `plumb survey model`: resolves the model of every Buy mode object through the effective
//! view, as `/api/model` does, and writes its glTF in memory. Reports how many resolve and why
//! the rest don't, what the meshes measure (triangle winding against the stored normals, node
//! rotations, materials and textures not found), and builds one colour option of every object
//! that has any. Design: `docs/model-api.md`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;
use std::time::Instant;

use anyhow::Result;
use plumb_server::cache::Cached;
use plumb_server::catalog::{self, Catalog, Filter, Sort};
use plumb_server::colours;
use plumb_server::model::{self, Measures, Reason, Request};

use crate::context::Context;

const MAX_EXAMPLES: usize = 8;

#[derive(Debug, Default, serde::Serialize)]
struct Stats {
    objects: usize,
    resolved: usize,
    /// Reason label → objects, with examples.
    failures: BTreeMap<String, usize>,
    examples: BTreeMap<String, Vec<String>>,
    /// Objects with more than one shape-ref node placing a mesh.
    multi_shape: usize,
    groups: usize,
    shadow_groups: usize,
    hidden_groups: usize,
    /// Helper groups a viewer hides by default, by kind: `null`, `bounds` or `unresolved`.
    helper_groups: BTreeMap<String, usize>,
    /// Objects with a group to draw but none that a viewer shows by default (every group a helper or a shadow).
    objects_nothing_visible: usize,
    nothing_visible: Vec<String>,
    /// Shader family → mesh groups.
    kinds: BTreeMap<String, usize>,
    glb_bytes: usize,
    winding_agree: usize,
    winding_total: usize,
    groups_measured: usize,
    groups_clockwise: usize,
    groups_mixed: usize,
    rotated_nodes: usize,
    rotated_translated_nodes: usize,
    objects_with_rotated_nodes: usize,
    groups_without_material: usize,
    textures: usize,
    textures_missing: usize,
    objects_borrowing: usize,
    /// Objects with colour options, those built in one, and why the rest didn't.
    with_colours: usize,
    colour_built: usize,
    colour_failures: BTreeMap<String, usize>,
    seconds: f64,
}

fn add(m: &Measures, s: &mut Stats) {
    s.winding_agree += m.winding_agree;
    s.winding_total += m.winding_total;
    s.groups_measured += m.groups_measured;
    s.groups_clockwise += m.groups_clockwise;
    s.groups_mixed += m.groups_mixed;
    s.rotated_nodes += m.rotated_nodes;
    s.rotated_translated_nodes += m.rotated_translated_nodes;
    s.objects_with_rotated_nodes += usize::from(m.rotated_nodes > 0);
    s.groups_without_material += m.groups_without_material;
    s.textures += m.textures;
    s.textures_missing += m.textures_missing;
}

pub fn run(cx: &Context, out_dir: &Path) -> Result<()> {
    let started = Instant::now();
    let index = cx.setup()?.paths.open()?;
    let all = Catalog::read(&index)?;
    let page = catalog::objects_in(
        &all,
        Filter {
            category: "buy",
            library: None,
        },
        Sort::Name,
        false,
        0,
        usize::MAX,
        1,
    );
    let mmats = Cached::default();
    let mut s = Stats::default();
    for object in &page.items {
        s.objects += 1;
        let request = Request {
            key: &object.key,
            model: 1,
            colour: None,
            lod: 0,
        };
        let m = match model::build(&index, &mmats.at(0), &request) {
            Ok(m) => m,
            Err(p) => {
                let label = p.reason.label().to_owned();
                *s.failures.entry(label.clone()).or_default() += 1;
                let examples = s.examples.entry(label).or_default();
                if examples.len() < MAX_EXAMPLES {
                    examples.push(format!("{} ({}): {}", object.key, object.name, p.detail));
                }
                continue;
            }
        };
        s.resolved += 1;
        s.glb_bytes += m.glb.len();
        s.multi_shape += usize::from(m.info.shapes.len() > 1);
        s.objects_borrowing += usize::from(!m.info.borrowed.is_empty());
        let mut shown = 0;
        for g in m.info.shapes.iter().flat_map(|sh| &sh.subsets) {
            s.groups += 1;
            s.shadow_groups += usize::from(g.shadow);
            s.hidden_groups += usize::from(g.hidden);
            if let Some(h) = &g.helper {
                *s.helper_groups.entry(h.clone()).or_default() += 1;
            }
            shown += usize::from(g.helper.is_none() && !g.shadow);
            *s.kinds.entry(g.kind.clone()).or_default() += 1;
        }
        if shown == 0 {
            s.objects_nothing_visible += 1;
            if s.nothing_visible.len() < MAX_EXAMPLES {
                s.nothing_visible.push(format!("{} ({})", object.key, object.name));
            }
        }
        add(&m.measures, &mut s);
        // One colour option other than the default.
        let options = colours::colours(&index, &mmats.at(0), &object.key)?;
        if let Some(swatch) = options
            .swatches
            .iter()
            .find(|w| !w.default)
            .or(options.swatches.first())
        {
            s.with_colours += 1;
            let request = Request {
                colour: Some(&swatch.family),
                ..request
            };
            match model::build(&index, &mmats.at(0), &request) {
                Ok(_) => s.colour_built += 1,
                Err(p) => {
                    let label = p.reason.label().to_owned();
                    *s.colour_failures.entry(label.clone()).or_default() += 1;
                    let examples = s.examples.entry(format!("colour: {label}")).or_default();
                    if examples.len() < MAX_EXAMPLES {
                        examples.push(format!("{} family {}: {}", object.key, swatch.family, p.detail));
                    }
                }
            }
        }
    }
    s.seconds = started.elapsed().as_secs_f64();

    std::fs::create_dir_all(out_dir)?;
    std::fs::write(out_dir.join("model.json"), serde_json::to_string_pretty(&s)?)?;
    let md = report(&s);
    std::fs::write(out_dir.join("model.md"), &md)?;
    println!("{md}");
    // Objects that have no model, or whose resources aren't in the install, are findings; the
    // survey fails on what is a bug: a resource it can't read, a mesh that contradicts itself.
    let bugs: usize = [Reason::Unreadable, Reason::BadGeometry, Reason::Internal]
        .iter()
        .map(|r| s.failures.get(r.label()).copied().unwrap_or(0))
        .sum();
    super::verdict(&[], bugs)
}

fn report(s: &Stats) -> String {
    let mut md = String::from("# Model survey: Buy mode objects\n\n");
    let pct = |a: usize, b: usize| if b == 0 { 0.0 } else { 100.0 * a as f64 / b as f64 };
    writeln!(
        md,
        "{} objects, {} resolve to a glTF ({:.1}%), {} KiB of glTF in all, {:.0} s.\n",
        s.objects,
        s.resolved,
        pct(s.resolved, s.objects),
        s.glb_bytes / 1024,
        s.seconds
    )
    .unwrap();
    if !s.failures.is_empty() {
        md.push_str("## Failures by reason\n\n");
        for (reason, n) in &s.failures {
            writeln!(md, "- {reason}: {n}").unwrap();
            for e in s.examples.get(reason).into_iter().flatten() {
                writeln!(md, "  - {e}").unwrap();
            }
        }
        md.push('\n');
    }
    writeln!(md, "## Resolved models\n").unwrap();
    writeln!(
        md,
        "- {} with several shapes, {} borrowing another model's materials",
        s.multi_shape, s.objects_borrowing
    )
    .unwrap();
    writeln!(
        md,
        "- {} mesh groups: {} shadow, {} hidden (Null), {} without a loaded material",
        s.groups, s.shadow_groups, s.hidden_groups, s.groups_without_material
    )
    .unwrap();
    writeln!(
        md,
        "- textures named by materials: {}, not loaded: {}",
        s.textures, s.textures_missing
    )
    .unwrap();
    let helpers: Vec<_> = s.helper_groups.iter().map(|(k, n)| format!("{k} {n}")).collect();
    writeln!(
        md,
        "- helper groups a viewer hides by default: {}; {} objects have nothing else to show{}",
        if helpers.is_empty() {
            "none".to_owned()
        } else {
            helpers.join(", ")
        },
        s.objects_nothing_visible,
        if s.nothing_visible.is_empty() {
            String::new()
        } else {
            format!(" ({})", s.nothing_visible.join(", "))
        }
    )
    .unwrap();
    let kinds: Vec<_> = s
        .kinds
        .iter()
        .map(|(k, n)| format!("{} {n}", if k.is_empty() { "none" } else { k }))
        .collect();
    writeln!(md, "- shader families: {}", kinds.join(", ")).unwrap();
    writeln!(md, "\n## Measurements\n").unwrap();
    writeln!(
        md,
        "- winding: {} of {} triangles ({:.2}%) wind counterclockwise seen from the side their vertex normals point to; of {} groups, {} are mostly clockwise and {} mixed",
        s.winding_agree,
        s.winding_total,
        pct(s.winding_agree, s.winding_total),
        s.groups_measured,
        s.groups_clockwise,
        s.groups_mixed
    )
    .unwrap();
    writeln!(
        md,
        "- nodes with a mesh under them and a rotation: {} in {} objects, {} of them also translated",
        s.rotated_nodes, s.objects_with_rotated_nodes, s.rotated_translated_nodes
    )
    .unwrap();
    writeln!(
        md,
        "- colour options: {} objects have them, one swatch built for {}{}",
        s.with_colours,
        s.colour_built,
        if s.colour_failures.is_empty() {
            String::new()
        } else {
            format!(
                "; failed: {}",
                s.colour_failures
                    .iter()
                    .map(|(k, n)| format!("{k} {n}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            )
        }
    )
    .unwrap();
    md
}
