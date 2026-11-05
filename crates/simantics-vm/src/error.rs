use std::fmt;

use crate::program::DefId;

/// Why a thread stopped abnormally.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// A VM error the game raises, by code (`docs/research/vm-errors.md`). The game shows the
    /// error dialog and resets the object.
    Vm(u16),
    /// Behaviour the interpreter doesn't model: an unconfirmed owner, a primitive without a
    /// stub, a value that reads past the game's buffers.
    Unmodelled(String),
}

impl Error {
    pub(crate) fn unmodelled(what: impl Into<String>) -> Self {
        Self::Unmodelled(what.into())
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Vm(code) => write!(f, "VM error {code}"),
            Self::Unmodelled(what) => write!(f, "not modelled: {what}"),
        }
    }
}

/// A frame of the stack an error was raised in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Site {
    pub tree: u16,
    pub table: DefId,
    pub node: u16,
}

/// An error with the stack it was raised on, innermost frame last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    pub error: Error,
    pub trace: Vec<Site>,
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.error)?;
        for s in self.trace.iter().rev() {
            write!(f, "\n  at tree {:#06X} node {}", s.tree, s.node)?;
        }
        Ok(())
    }
}

impl std::error::Error for Fault {}
