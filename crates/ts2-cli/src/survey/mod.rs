//! Corpus-wide surveys of resource contents.

use std::collections::BTreeMap;
use std::fmt::Write as _;

pub mod bhav;
pub mod flow;
mod flow_cfg;
pub mod packages;
pub mod resources;
pub mod sasm;
pub mod unpack;

pub type Histogram = BTreeMap<u32, usize>;

pub fn merge_hist<K: Ord>(mine: &mut BTreeMap<K, usize>, theirs: BTreeMap<K, usize>) {
    for (k, v) in theirs {
        *mine.entry(k).or_default() += v;
    }
}

pub fn hist(h: &Histogram) -> String {
    h.iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn hex_hist(h: &Histogram) -> String {
    h.iter()
        .map(|(k, v)| format!("{k:#X}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn top_hex(h: &Histogram, n: usize) -> String {
    let mut items: Vec<_> = h.iter().collect();
    items.sort_by_key(|(_, v)| std::cmp::Reverse(**v));
    let mut s = items
        .iter()
        .take(n)
        .map(|(k, v)| format!("{k:#X}: {v}"))
        .collect::<Vec<_>>()
        .join(", ");
    if items.len() > n {
        write!(s, " (+{} more values)", items.len() - n).unwrap();
    }
    s
}

pub fn fmt_map(m: &BTreeMap<String, usize>) -> String {
    m.iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Count-weighted min / median / p99 / max of a histogram.
pub fn summary(h: &Histogram) -> String {
    let total: usize = h.values().sum();
    if total == 0 {
        return "none".to_owned();
    }
    let quantile = |q: f64| {
        let target = ((total as f64) * q).ceil().max(1.0) as usize;
        let mut seen = 0;
        for (k, v) in h {
            seen += v;
            if seen >= target {
                return *k;
            }
        }
        *h.keys().last().unwrap()
    };
    format!(
        "min {}, median {}, p90 {}, p99 {}, max {}",
        h.keys().next().unwrap(),
        quantile(0.5),
        quantile(0.9),
        quantile(0.99),
        h.keys().last().unwrap()
    )
}
