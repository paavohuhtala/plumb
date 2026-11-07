//! Trees as Sima. A source tree holds each tree as `.sasm` or as `.sima`; this crate reads and
//! lays out the files, and an implementation of [`Sima`] (the `sima-source` crate) decompiles
//! and compiles them, since the Sima crates build on this one.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};

use plumb_core::ResourceKey;
pub use simantics_asm::asm::Declared;

use crate::diag::Diagnostic;
use crate::symbols::{PackageSymbols, Resources};

/// One `.sima` file of a tree being built.
pub struct SimaFile<'t> {
    pub path: &'t str,
    pub group: u32,
    pub text: &'t str,
    /// The instances given to its trees that leave theirs out, by BHAV name.
    pub allocated: &'t HashMap<Vec<u8>, u32>,
}

/// Sima's decompiler and compiler, as source trees use them.
pub trait Sima: Sync {
    /// The trees a file declares: each one's instance, if the file gives it, and its BHAV name.
    fn declared(&self, path: &str, text: &str) -> Result<Vec<Declared>, Diagnostic>;

    /// Compiles the `.sima` files of a tree whose other resources are `resources`, with
    /// `.sasm` assembled: per file, its trees as BHAVs by instance, or its problems.
    fn compile(&self, files: &[SimaFile], resources: &dyn Resources, symbols: &PackageSymbols) -> Vec<Compiled>;

    /// [`Self::compile`], adding to `warnings` what compiles but may not be meant.
    fn compile_warning(
        &self,
        files: &[SimaFile],
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        warnings: &mut Vec<Diagnostic>,
    ) -> Vec<Compiled> {
        let _ = warnings;
        self.compile(files, resources, symbols)
    }

    /// The BHAVs `keys` of `resources` as Sima files' text, or why one can't be.
    fn decompile(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        keys: &[ResourceKey],
    ) -> Vec<Result<String, String>>;

    /// Whether `built`, compiled from Sima, does what the BHAV `key` of `resources` does.
    fn equivalent(
        &self,
        resources: &dyn Resources,
        symbols: &PackageSymbols,
        key: ResourceKey,
        built: &[u8],
    ) -> Result<(), String>;
}

/// A `.sima` file's trees as BHAVs by instance, or its problems.
pub type Compiled = Result<Vec<(u32, Vec<u8>)>, Vec<Diagnostic>>;

/// Resources by key, as a build holds them.
pub struct Map<'m, 't>(pub &'m BTreeMap<ResourceKey, Cow<'t, [u8]>>);

impl Resources for Map<'_, '_> {
    fn keys(&self) -> Vec<ResourceKey> {
        self.0.keys().copied().collect()
    }

    fn get(&self, key: &ResourceKey) -> Option<Cow<'_, [u8]>> {
        self.0.get(key).map(|d| Cow::Borrowed(&**d))
    }
}
