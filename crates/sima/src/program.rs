//! What the compiler and the decompiler know of the program around a tree: one set of facts
//! about the trees its calls reach, which `sima-program` gives for a set of resources and an
//! owner.

use std::sync::Arc;

use simantics_asm::Context;
use simantics_asm::symbols::identifier;
use simantics_ir::dataflow::CallSummary;

use crate::library::TreeDecl;

/// The program around a tree, as far as it is known; every fact but the names may be missing.
pub trait Program {
    /// Names for data, trees, constants and strings.
    fn context(&self) -> Context<'_>;
    /// The parameter count of the tree a call reaches, when known.
    fn callee_args(&self, _tree: u16) -> Option<u8> {
        None
    }
    /// The function name a call uses, when the callee has one.
    fn callee_name(&self, _tree: u16) -> Option<String> {
        None
    }
    /// Whether the tree a call reaches can yield, when known.
    fn callee_yields(&self, _tree: u16) -> Option<bool> {
        None
    }
    /// What the tree a call reaches does to the caller's temps, when known; without it a call
    /// reads and may write every temp.
    fn callee_summary(&self, _tree: u16) -> Option<CallSummary> {
        None
    }
    /// The temps, as a mask, that the tree a call of this ID reaches writes on every path that
    /// returns true and that its callers read after it does: its results. The decompiled tree
    /// asks this of its own ID.
    fn result_temps(&self, _tree: u16) -> Option<u8> {
        None
    }
    /// The library's declaration of the tree a call of this ID reaches: `Ok` where it
    /// describes the tree, which the decompiled tree then follows, and otherwise why not. The
    /// decompiled tree asks this of its own ID too.
    fn declaration(&self, _tree: u16) -> Option<Result<Arc<TreeDecl>, String>> {
        None
    }
    /// The types the library declares, whose interfaces' methods Run Tree by Name nodes call.
    fn types(&self) -> Option<&crate::types::Types> {
        None
    }
    /// The library's `#[inline]` wrappers whose names no tree has, which nodes are recognised
    /// as calls of.
    fn wrappers(&self) -> Vec<Arc<crate::wrapper::Wrapper>> {
        Vec::new()
    }
    /// The tree a function name stands for in calls.
    fn tree_named(&self, _name: &str) -> Option<u16> {
        None
    }
    /// The result temps, in order, of the tree a call of `tree` reaches: those of
    /// [`Self::result_temps`].
    fn results(&self, tree: u16) -> Option<Vec<u16>> {
        let mask = self.result_temps(tree)?;
        (mask != 0).then(|| (0..8).filter(|k| mask & (1 << k) != 0).collect())
    }
    /// The `#[inline]` wrapper a name stands for, where no tree has the name.
    fn wrapper(&self, name: &str) -> Option<Arc<crate::wrapper::Wrapper>> {
        self.wrappers().into_iter().find(|w| w.name == name)
    }
}

/// A function that names trees, and nothing else.
impl<F: Fn(&str) -> Option<u16>> Program for F {
    fn context(&self) -> Context<'_> {
        Context::empty()
    }

    fn tree_named(&self, name: &str) -> Option<u16> {
        self(name)
    }
}

/// Sima's keywords, which a generated name must avoid.
const KEYWORDS: &[&str] = &[
    "as",
    "assert",
    "await",
    "break",
    "const",
    "continue",
    "defer",
    "else",
    "enum",
    "extern",
    "false",
    "fn",
    "for",
    "goto",
    "if",
    "impl",
    "in",
    "interaction",
    "interface",
    "let",
    "loop",
    "match",
    "me",
    "mod",
    "mut",
    "object",
    "pub",
    "return",
    "self",
    "semiglobal",
    "static",
    "struct",
    "table",
    "test",
    "true",
    "type",
    "use",
    "where",
    "while",
    "wrap",
];

/// A function name for a tree name, if it makes one.
pub fn function_name(name: &str) -> Option<String> {
    identifier(name).filter(|n| !KEYWORDS.contains(&n.as_str()))
}
