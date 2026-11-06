//! Mods installed in the game folder: the game packages that aren't Maxis's, grouped by mod where
//! the mod is known. Design: `docs/research/r2-game-folder-mods.md#detection-design`.

use plumb_api as api;
use plumb_db::{Confidence, Layer, PackageRow, Provenance, is_neighbourhood, known_mod_of};

use crate::workspace;

pub fn provenance(p: Provenance) -> api::Provenance {
    match p {
        Provenance::Maxis => api::Provenance::Maxis,
        Provenance::MaxisReplaced => api::Provenance::MaxisReplaced,
        Provenance::Added => api::Provenance::Added,
        Provenance::Unknown => api::Provenance::Unknown,
    }
}

pub fn confidence(c: Confidence) -> api::Confidence {
    match c {
        Confidence::High => api::Confidence::High,
        Confidence::Medium => api::Confidence::Medium,
        Confidence::Low => api::Confidence::Low,
    }
}

/// The game packages of `rows` that aren't Maxis's: known mods by name, then replaced Maxis files,
/// added packages, the unconfirmed ones, and the premade neighbourhoods; empty groups left out.
pub fn game_mods(rows: &[PackageRow]) -> api::GameMods {
    let mut known: Vec<(&'static str, Vec<api::Package>)> = Vec::new();
    let mut by_kind: Vec<(api::GameModKind, Vec<api::Package>)> = [
        api::GameModKind::Replaced,
        api::GameModKind::Added,
        api::GameModKind::Unknown,
        api::GameModKind::Neighbourhoods,
    ]
    .into_iter()
    .map(|k| (k, Vec::new()))
    .collect();
    for row in rows.iter().filter(|r| r.layer == Layer::Game) {
        let Some(p) = row.provenance.filter(|p| *p != Provenance::Maxis) else {
            continue;
        };
        let package = workspace::package(row);
        if let Some(m) = known_mod_of(&row.evidence) {
            match known.iter_mut().find(|(name, _)| *name == m.name) {
                Some((_, packages)) => packages.push(package),
                None => known.push((m.name, vec![package])),
            }
            continue;
        }
        let kind = if is_neighbourhood(&row.rel) {
            api::GameModKind::Neighbourhoods
        } else {
            match p {
                Provenance::MaxisReplaced => api::GameModKind::Replaced,
                Provenance::Added => api::GameModKind::Added,
                _ => api::GameModKind::Unknown,
            }
        };
        if let Some((_, packages)) = by_kind.iter_mut().find(|(k, _)| *k == kind) {
            packages.push(package);
        }
    }
    known.sort_by_key(|(name, _)| *name);
    let groups = known
        .into_iter()
        .map(|(name, packages)| api::GameModGroup {
            kind: api::GameModKind::Known,
            name: Some(name.to_owned()),
            packages,
        })
        .chain(
            by_kind
                .into_iter()
                .filter(|(_, packages)| !packages.is_empty())
                .map(|(kind, packages)| api::GameModGroup {
                    kind,
                    name: None,
                    packages,
                }),
        )
        .collect();
    api::GameMods { groups }
}

#[cfg(test)]
mod tests {
    use plumb_db::Role;

    use super::*;

    fn row(rel: &str, provenance: Provenance, evidence: &[&str]) -> PackageRow {
        PackageRow {
            layer: Layer::Game,
            path: format!("G:/TS2/TSData/{rel}"),
            pack: "Base".to_owned(),
            pack_order: 0,
            rel: rel.to_owned(),
            role: Role::Live,
            position: None,
            size: 0,
            mtime: 0,
            created: Some(0),
            provenance: Some(provenance),
            confidence: Some(Confidence::Medium),
            evidence: evidence.iter().map(|e| (*e).to_owned()).collect(),
            entries: 0,
            error: None,
        }
    }

    #[test]
    fn groups_by_mod_and_kind() {
        let rows = [
            row("Res/Catalog/Chairs.package", Provenance::Maxis, &[]),
            row(
                "Res/UI/Fix.package",
                Provenance::Added,
                &["date_outlier", "name_pattern"],
            ),
            row(
                "Res/Sims3D/_EnableColorOptionsMMAT.package",
                Provenance::Added,
                &["known_mod:cep"],
            ),
            row(
                "Res/GlobalLots/CAS!.package",
                Provenance::MaxisReplaced,
                &["sibling_mismatch"],
            ),
            row(
                "Res/NeighborhoodTemplate/N001/N001.package",
                Provenance::Unknown,
                &["date_outlier"],
            ),
        ];
        let groups: Vec<_> = game_mods(&rows)
            .groups
            .into_iter()
            .map(|g| (g.kind, g.name, g.packages.len()))
            .collect();
        assert_eq!(
            groups,
            [
                (api::GameModKind::Known, Some("Color Enable Package".to_owned()), 1),
                (api::GameModKind::Replaced, None, 1),
                (api::GameModKind::Added, None, 1),
                (api::GameModKind::Neighbourhoods, None, 1),
            ]
        );
    }
}
