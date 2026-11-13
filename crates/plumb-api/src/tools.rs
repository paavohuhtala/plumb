//! The arguments of the daemon's tools. An MCP tool deserializes its arguments into one of these
//! and takes its input schema from it, the tool's HTTP route extracts the same type from the query
//! string, and its `plumb resource` command parses into it (feature `clap`), so each default and
//! range is stated once, on the field. Counts are [`Bounded`]: a value out of range is refused
//! wherever it is parsed.

use std::borrow::Cow;

use schemars::{JsonSchema, Schema, SchemaGenerator, json_schema};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use ts_rs::TS;

use crate::{SearchKind, Syntax, UnknownValue};

/// An argument a tool can't take.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BadArgument(pub String);

impl std::fmt::Display for BadArgument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for BadArgument {}

/// A count from `MIN` to `MAX`, `DEFAULT` when left out.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Bounded<const MIN: u32, const DEFAULT: u32, const MAX: u32>(u32);

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> Bounded<MIN, DEFAULT, MAX> {
    pub fn new(value: u32) -> Result<Self, BadArgument> {
        if value < MIN {
            Err(BadArgument(format!("{value} is less than {MIN}")))
        } else if value > MAX {
            Err(BadArgument(format!("{value} is more than {MAX}")))
        } else {
            Ok(Self(value))
        }
    }

    pub fn get(self) -> u32 {
        self.0
    }

    pub fn as_usize(self) -> usize {
        usize::try_from(self.0).unwrap_or(usize::MAX)
    }
}

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> Default for Bounded<MIN, DEFAULT, MAX> {
    fn default() -> Self {
        const { assert!(MIN <= DEFAULT && DEFAULT <= MAX) };
        Self(DEFAULT)
    }
}

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> std::fmt::Display for Bounded<MIN, DEFAULT, MAX> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> std::str::FromStr for Bounded<MIN, DEFAULT, MAX> {
    type Err = BadArgument;

    fn from_str(s: &str) -> Result<Self, BadArgument> {
        let value = s
            .parse()
            .map_err(|_| BadArgument(format!("{s} is not a whole number from {MIN} to {MAX}")))?;
        Self::new(value)
    }
}

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> Serialize for Bounded<MIN, DEFAULT, MAX> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(self.0)
    }
}

impl<'de, const MIN: u32, const DEFAULT: u32, const MAX: u32> Deserialize<'de> for Bounded<MIN, DEFAULT, MAX> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Self::new(u32::deserialize(deserializer)?).map_err(serde::de::Error::custom)
    }
}

impl<const MIN: u32, const DEFAULT: u32, const MAX: u32> JsonSchema for Bounded<MIN, DEFAULT, MAX> {
    fn inline_schema() -> bool {
        true
    }

    fn schema_name() -> Cow<'static, str> {
        format!("Bounded_{MIN}_{DEFAULT}_{MAX}").into()
    }

    fn json_schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({"type": "integer", "minimum": MIN, "maximum": MAX, "default": DEFAULT})
    }
}

/// The group a hex argument names, with or without `0x`.
pub fn parse_group(what: &str, hex: &str) -> Result<u32, BadArgument> {
    let digits = hex.strip_prefix("0x").or_else(|| hex.strip_prefix("0X")).unwrap_or(hex);
    u32::from_str_radix(digits, 16).map_err(|_| BadArgument(format!("{what} {hex} is not a group in hex")))
}

fn yes() -> bool {
    true
}

/// `overrides`: the copies of a resource the game loads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct OverridesRequest {
    /// Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:BHAV/7FD46CD0/2042.
    pub key: String,
    /// Also the fields each copy changes in the one beneath it.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub fields: bool,
}

/// `history`: a resource's versions across the packs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct HistoryRequest {
    /// Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:OBJD/7F03B3AF/41A7.
    pub key: String,
    /// Also the fields that changed from version to version.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub fields: bool,
}

/// `references`: what a resource refers to and what refers to it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct ReferencesRequest {
    /// Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:BHAV/7FD46CD0/105, or a Lua
    /// script, plumb:lua/<script name>.
    pub key: String,
    /// Most referrers to list (default 200, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 200, 10_000>,
}

/// `search`: loaded resources by key, GUID, name or string text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct SearchRequest {
    /// A key URI, an object GUID, part of a name, or words of string text (the last one as a
    /// prefix).
    pub text: String,
    /// Only hits of this kind, a page at a time from offset.
    #[cfg_attr(feature = "clap", arg(long))]
    pub kind: Option<SearchKind>,
    /// With kind: the hits to skip (default 0, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub offset: Bounded<0, 0, 10_000>,
    /// Most names and most strings to list, or with kind most hits (default 50, at most 1000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 50, 1_000>,
    /// The language of the strings and catalog names searched, e.g. fi; US English without one.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lang: Option<String>,
}

impl SearchRequest {
    /// Refuses an offset without a kind, which lists no pages.
    pub fn check(&self) -> Result<(), BadArgument> {
        if self.kind.is_none() && self.offset.get() != 0 {
            return Err(BadArgument("offset needs a kind".into()));
        }
        Ok(())
    }
}

/// `read`: the text form of a loaded resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct ReadRequest {
    /// Key URI or TYPE/GROUP/INSTANCE[/RESOURCE] in hex, e.g. plumb:BHAV/7FD46CD0/105.
    pub key: String,
    /// For a tree: sima (decompiled), sasm (only what the game reads) or sasm_exact (byte for
    /// byte). For a Lua script: disasm (the instruction listing; without a syntax it reads as
    /// decompiled source). Without it, the text form plumb unpack writes.
    #[cfg_attr(feature = "clap", arg(long))]
    pub syntax: Option<Syntax>,
    /// For a semi-global or global tree: the group of the object running it, in hex. Without it,
    /// the tree is read for all its users.
    #[cfg_attr(feature = "clap", arg(long))]
    pub owner: Option<String>,
    /// A copy other than the one in use, by the content hash the overrides and history list.
    #[cfg_attr(feature = "clap", arg(long))]
    pub copy: Option<String>,
}

/// `resolve`: a summary of an object, a tree, a library or any other resource.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct ResolveRequest {
    /// plumb:object/<GUID>, plumb:tree/<GROUP>/<INSTANCE>, plumb:library/<GROUP>, plumb:lua/<script name>
    /// or a key URI, e.g. plumb:OBJD/7F03B3AF/41A7.
    pub key: String,
    /// Most callers and runs of a tree to list (default 200, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 200, 10_000>,
    /// For a tree: the group of the object running it, in hex, to resolve the calls that depend
    /// on it.
    #[cfg_attr(feature = "clap", arg(long))]
    pub owner: Option<String>,
    /// The language of catalog names and strings, e.g. fi; US English without one.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lang: Option<String>,
}

impl ResolveRequest {
    pub fn owner_group(&self) -> Result<Option<u32>, BadArgument> {
        self.owner.as_deref().map(|h| parse_group("owner", h)).transpose()
    }
}

/// `callers` and `callees`: the trees calling a tree, or called by it, to a depth.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct CallsRequest {
    /// A BHAV key, plumb:tree/<GROUP>/<INSTANCE> (e.g. plumb:BHAV/7FD46CD0/105) or a Lua script,
    /// plumb:lua/<script name>.
    pub key: String,
    /// Levels to follow (default 3, 1 to 10).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub depth: Bounded<1, 3, 10>,
    /// The group of the object running the trees, in hex, to resolve the calls that depend on it.
    #[cfg_attr(feature = "clap", arg(long))]
    pub owner: Option<String>,
    /// The language of interaction names, e.g. fi; US English without one.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lang: Option<String>,
}

impl CallsRequest {
    pub fn owner_group(&self) -> Result<Option<u32>, BadArgument> {
        self.owner.as_deref().map(|h| parse_group("owner", h)).transpose()
    }
}

/// How an object listing is sorted.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[serde(rename_all = "snake_case")]
#[ts(export)]
pub enum ObjectSort {
    #[default]
    Name,
    Price,
    Pack,
}

names!(ObjectSort "sort" {
    Name => "name",
    Price => "price",
    Pack => "pack",
});

/// `objects`: the loaded objects in a catalog category.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct ObjectsRequest {
    /// A path from the catalog, e.g. buy/seating or build/garden/trees; none for objects outside
    /// the catalog; every object if empty.
    #[serde(default)]
    #[ts(as = "Option<String>", optional)]
    #[cfg_attr(feature = "clap", arg(default_value = "", hide_default_value = true))]
    pub category: String,
    /// Only the objects using this library: a group in hex or plumb:library/<GROUP>.
    #[cfg_attr(feature = "clap", arg(long))]
    pub library: Option<String>,
    /// The order: name (the default), price or pack.
    #[serde(default)]
    #[ts(as = "Option<ObjectSort>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub sort: ObjectSort,
    /// Descending.
    #[serde(default)]
    #[ts(as = "Option<bool>", optional)]
    #[cfg_attr(feature = "clap", arg(long))]
    pub desc: bool,
    /// The objects to skip.
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t))]
    pub offset: u32,
    /// Most objects to list (default 100, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 100, 10_000>,
    /// The language of catalog names, e.g. fi; US English without one.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lang: Option<String>,
}

/// `lua`: the game's Lua engine API.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct LuaRequest {
    /// Part of a function, namespace or class name, e.g. Lot, nBusiness, Inventory.
    pub query: String,
    /// Most functions to list (default 50, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 50, 10_000>,
}

/// `hoods`: the neighbourhoods.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export)]
pub struct HoodsRequest {
    /// Also the install's Maxis templates (default true).
    #[serde(default = "yes")]
    #[ts(as = "Option<bool>", optional)]
    #[cfg_attr(
        feature = "clap",
        arg(long = "no-templates", action = clap::ArgAction::SetFalse, help = "Only the user's neighbourhoods")
    )]
    pub templates: bool,
}

impl Default for HoodsRequest {
    fn default() -> Self {
        Self { templates: true }
    }
}

/// A save entity's address: its URI with `template` or `copy` added to its query.
fn address(uri: &str, template: Option<&str>, copy: Option<&str>) -> String {
    let (key, value) = match (template, copy) {
        (Some(t), _) => ("template", t),
        (None, Some(c)) => ("copy", c),
        (None, None) => return uri.to_owned(),
    };
    let sep = if uri.contains('?') { '&' } else { '?' };
    format!("{uri}{sep}{key}={value}")
}

macro_rules! save_request {
    ($(#[$doc:meta])* $name:ident, $uri:literal) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
        #[cfg_attr(feature = "clap", derive(clap::Args))]
        #[ts(export, optional_fields)]
        pub struct $name {
            #[doc = $uri]
            pub uri: String,
            /// A pack whose Maxis template to read instead, e.g. EP1.
            #[cfg_attr(feature = "clap", arg(long))]
            pub template: Option<String>,
            /// A saved copy to read instead, by its ID.
            #[cfg_attr(feature = "clap", arg(long))]
            pub copy: Option<String>,
        }

        impl $name {
            /// The URI with `template` or `copy` added to its query.
            pub fn address(&self) -> String {
                address(&self.uri, self.template.as_deref(), self.copy.as_deref())
            }
        }
    };
}

save_request!(
    /// `hood`, `lots` and `save_check`: a neighbourhood.
    HoodRequest,
    "A neighbourhood's URI or folder ID, e.g. plumb:hood/N001, N001_University001 or U001?template=EP1."
);
save_request!(
    /// `sim`, `relationships` and `memories`: a sim.
    SimRequest,
    "A sim's URI, e.g. plumb:sim/N001/0x0012 (the NID) or N001/0x12."
);
save_request!(
    /// `lot`: a lot.
    LotRequest,
    "A lot's URI, e.g. plumb:lot/N001/11 or N001/11."
);

/// `sims`: a neighbourhood's sims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS, JsonSchema)]
#[cfg_attr(feature = "clap", derive(clap::Args))]
#[ts(export, optional_fields)]
pub struct SimsRequest {
    /// A neighbourhood's URI or folder ID, e.g. plumb:hood/N001 or N001.
    pub uri: String,
    /// A pack whose Maxis template to read instead, e.g. EP1.
    #[cfg_attr(feature = "clap", arg(long))]
    pub template: Option<String>,
    /// A saved copy to read instead, by its ID.
    #[cfg_attr(feature = "clap", arg(long))]
    pub copy: Option<String>,
    /// Only this family's members.
    #[cfg_attr(feature = "clap", arg(long))]
    pub family: Option<u32>,
    /// Only the family living on this lot.
    #[cfg_attr(feature = "clap", arg(long))]
    pub lot: Option<u32>,
    /// The sims to skip.
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t))]
    pub offset: u32,
    /// Most sims to list (default 1000, at most 10000).
    #[serde(default)]
    #[ts(as = "Option<u32>", optional)]
    #[cfg_attr(feature = "clap", arg(long, default_value_t, hide_default_value = true))]
    pub limit: Bounded<1, 1_000, 10_000>,
}

impl SimsRequest {
    /// The URI with `template` or `copy` added to its query.
    pub fn address(&self) -> String {
        address(&self.uri, self.template.as_deref(), self.copy.as_deref())
    }
}

impl From<UnknownValue> for BadArgument {
    fn from(e: UnknownValue) -> Self {
        Self(e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_out_of_range_are_refused_not_truncated() {
        type Depth = Bounded<1, 3, 10>;
        assert_eq!(Depth::default().get(), 3);
        assert_eq!("10".parse::<Depth>().unwrap().get(), 10);
        assert_eq!("11".parse::<Depth>().unwrap_err().to_string(), "11 is more than 10");
        assert_eq!("0".parse::<Depth>().unwrap_err().to_string(), "0 is less than 1");
        assert!("-1".parse::<Depth>().is_err());
        let err = serde_json::from_value::<CallsRequest>(serde_json::json!({"key": "k", "depth": 11})).unwrap_err();
        assert!(err.to_string().contains("11 is more than 10"), "{err}");
        let big = serde_json::json!({"key": "k", "limit": u64::from(u32::MAX) + 1});
        assert!(serde_json::from_value::<ReferencesRequest>(big).is_err());
    }

    #[test]
    fn save_addresses_carry_template_or_copy() {
        let hood = |template: Option<&str>, copy: Option<&str>| HoodRequest {
            uri: "N001".into(),
            template: template.map(Into::into),
            copy: copy.map(Into::into),
        };
        assert_eq!(hood(None, None).address(), "N001");
        assert_eq!(hood(Some("EP1"), Some("x")).address(), "N001?template=EP1");
        assert_eq!(hood(None, Some("x")).address(), "N001?copy=x");
    }
}
