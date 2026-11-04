//! Search over loaded resources: names (trees, objects, constant tables, semi-global libraries)
//! by substring, and US English strings by words. Only winning copies are found.

use std::collections::HashSet;

use anyhow::Result;
use plumb_core::TypeId;
use rusqlite::params;

use crate::index::Index;
use crate::query::{KeyQuery, Layer};

#[derive(Debug, Clone)]
pub struct Hit {
    pub key: KeyQuery,
    /// `tree`, `object`, `constants`, `semiglobal` or `string`.
    pub kind: String,
    /// The name, or the string found.
    pub text: String,
    /// The string's index in its table.
    pub index: Option<u32>,
    pub layer: Layer,
    pub pack: String,
    pub rel: String,
}

/// `text` as one FTS5 phrase, matching its last word as a prefix.
fn phrase(text: &str) -> String {
    format!("\"{}\"*", text.replace('"', "\"\""))
}

impl Index {
    /// Loaded resources whose name contains `text`, then strings containing its words, at most
    /// `limit` of each.
    pub fn search(&self, text: &str, limit: usize) -> Result<Vec<Hit>> {
        let text = text.trim();
        if text.is_empty() {
            return Ok(Vec::new());
        }
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        // Trigram matching needs three characters; shorter names are matched by scanning.
        let names = if text.chars().count() >= 3 {
            "SELECT n.hash, n.kind, n.name, NULL FROM {s}.name_search JOIN {s}.name n ON n.id = name_search.rowid
             WHERE name_search MATCH ?1 LIMIT ?3"
        } else {
            "SELECT hash, kind, name, NULL FROM {s}.name WHERE name LIKE '%' || ?2 || '%' LIMIT ?3"
        };
        let strings = "SELECT hash, 'string', text, idx FROM {s}.string_search WHERE string_search MATCH ?1 LIMIT ?3";
        for sql in [names, strings] {
            let mut found = 0;
            for &(schema, _) in self.schemas() {
                let mut stmt = self.conn.prepare(&sql.replace("{s}", schema))?;
                // Over-fetch: copies that lost to an override are dropped below.
                let rows: Vec<([u8; 16], String, String, Option<u32>)> = stmt
                    .query_map(params![phrase(text), text, (limit * 4) as i64], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
                    })?
                    .collect::<rusqlite::Result<_>>()?;
                for (hash, kind, found_text, index) in rows {
                    if found >= limit {
                        break;
                    }
                    for hit in self.loaded_holders(&hash)? {
                        if found >= limit || !seen.insert((hit.0.to_string(), index)) {
                            continue;
                        }
                        out.push(Hit {
                            key: hit.0,
                            kind: kind.clone(),
                            text: found_text.clone(),
                            index,
                            layer: hit.1,
                            pack: hit.2,
                            rel: hit.3,
                        });
                        found += 1;
                    }
                }
            }
        }
        Ok(out)
    }

    /// The keys whose winning copy has contents `hash`, with where that copy is.
    fn loaded_holders(&self, hash: &[u8; 16]) -> Result<Vec<(KeyQuery, Layer, String, String)>> {
        let mut out = Vec::new();
        let mut seen = HashSet::new();
        for (schema, _) in self.schemas() {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT e.type, e.scope, e.instance, e.resource FROM {schema}.entry e
                 JOIN {schema}.package p ON p.id = e.package WHERE e.hash = ?1 AND p.role = 'live'"
            ))?;
            let rows: Vec<(u32, i64, u32, u32)> = stmt
                .query_map([hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (type_id, scope, instance, resource) in rows {
                if !seen.insert((type_id, scope, instance, resource)) {
                    continue;
                }
                let type_id = TypeId(type_id);
                if let Some(w) = self.winner(type_id, scope, instance, resource)?
                    && &w.hash == hash
                {
                    out.push((self.key_of(type_id, scope, instance, resource)?, w.layer, w.pack, w.rel));
                }
            }
        }
        Ok(out)
    }
}
