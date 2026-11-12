//! What a listing of one resource type shows besides keys and names: its columns and the value
//! of each in a row. The server fills them from the index's per-type facets.

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use crate::Size;

/// How a column's values are shown and filtered.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
#[ts(export)]
pub enum FacetKind {
    /// A number, filtered by range.
    Number,
    Text,
    /// Few distinct text values, filtered by choosing among them.
    Choice,
    /// A width and height.
    Size,
}

/// A column a type's listing can show. Ids are stable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[ts(export)]
pub struct FacetColumn {
    pub id: String,
    pub label: String,
    pub kind: FacetKind,
}

/// A value of a column: a number for `number`, text for `text` and `choice`, a size for `size`.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(untagged)]
#[ts(export)]
pub enum FacetValue {
    Number(#[ts(type = "number")] i64),
    Text(String),
    Size(Size),
}
