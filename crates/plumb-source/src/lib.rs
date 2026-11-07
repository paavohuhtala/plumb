//! Source trees: a package as a folder of text and raw files. [`unpack`] turns a package into
//! one and [`build`] turns one back into a package; [`workshop`] extracts, clones and forks
//! game objects as source trees. The layout is specified in `docs/formats/source-tree.md`.

mod build;
mod diag;
mod edit;
mod fields;
pub mod inherit;
pub mod meta;
mod naming;
mod registry;
pub mod sima;
pub mod symbols;
mod tree;
mod unpack;
pub mod workshop;

pub use build::{BuildOptions, BuildReport, Built, build, check_file, file_resources, read_group_file, read_toml_form};
pub use diag::{Diagnostic, Diagnostics, Location};
pub use edit::{TextEdit, set_field};
pub use fields::{FieldChange, diff_fields, fields, has_fields};
pub use inherit::{ColourOptions, Inherit, Recolors};
pub use naming::{group_toml, instance_token, key_token, keyed_file, raw_name, slug, text_file};
pub use symbols::{GLOBAL_GROUP, PackageSymbols, Resources, tree_name};
pub use tree::{GROUP_FILE, LOCAL_GROUP, MANIFEST, Manifest, Names, SourceTree};
pub use unpack::{Conversion, Form, Layout, ResourceFile, UnpackOptions, Unpacked, english_only, to_sima, unpack};
