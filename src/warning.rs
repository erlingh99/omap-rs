//! What reading or writing a map file could not carry over exactly.

use crate::Code;

/// Something a file format and the map model could not exchange exactly.
///
/// Reading and writing never fail on these: they skip or approximate the
/// feature and report it here, so the caller can decide whether the result is
/// good enough.
#[derive(Debug, Clone, PartialEq, Eq, Hash, thiserror::Error)]
#[non_exhaustive]
pub enum Warning {
    /// The file refers to a color number it does not define. The reference
    /// reads as no color.
    #[error("color number {0} is not defined; using no color")]
    UnknownColor(i32),
    /// The file refers to a symbol number it does not define. The reference
    /// reads as no symbol.
    #[error("symbol number {0} is not defined; using no symbol")]
    UnknownSymbol(i32),
    /// A symbol of a type the map model has no counterpart for was skipped.
    #[error("symbol {code}: type {symbol_type} is not supported; skipped")]
    UnsupportedSymbolType {
        /// The symbol's code.
        code: Code,
        /// The file's symbol type value.
        symbol_type: u8,
    },
    /// Part of a symbol's definition was dropped or approximated.
    #[error("symbol {code}: {issue}")]
    Symbol {
        /// The symbol's code.
        code: Code,
        /// What was lost.
        issue: &'static str,
    },
    /// An object was dropped or changed.
    #[error("object {index}: {issue}")]
    Object {
        /// The object's position among the objects of the map, or among those of
        /// the file that are not deleted.
        index: usize,
        /// What was lost.
        issue: &'static str,
    },
    /// Something about the map as a whole was dropped or approximated.
    #[error("{0}")]
    Map(&'static str),
}

/// The warnings collected while reading or writing one map, each only once.
#[cfg(any(feature = "ocd", feature = "xml"))]
#[derive(Debug, Default)]
pub(crate) struct Warnings(indexmap::IndexSet<Warning>);

#[cfg(any(feature = "ocd", feature = "xml"))]
impl Warnings {
    pub(crate) fn add(&mut self, warning: Warning) {
        self.0.insert(warning);
    }

    pub(crate) fn map(&mut self, issue: &'static str) {
        self.add(Warning::Map(issue));
    }

    pub(crate) fn symbol(&mut self, code: Code, issue: &'static str) {
        self.add(Warning::Symbol { code, issue });
    }

    pub(crate) fn into_vec(self) -> Vec<Warning> {
        self.0.into_iter().collect()
    }
}

#[cfg(feature = "ocd")]
impl Warnings {
    pub(crate) fn object(&mut self, index: usize, issue: &'static str) {
        self.add(Warning::Object { index, issue });
    }
}
