use super::{
    AreaSymbol, CombinedAreaSymbol, CombinedAreaSymbolMut, CombinedLineSymbol,
    CombinedLineSymbolMut, CombinedSymbolMut, LineSymbol, PointSymbol, Symbol, SymbolMut,
    TextSymbol,
};
use crate::collection::Key;
use crate::collection::sealed::{RawHandle, RawKind};

/// The kind of a symbol.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SymbolKind {
    /// A [`crate::symbols::LineSymbol`].
    Line,
    /// An [`crate::symbols::AreaSymbol`].
    Area,
    /// A [`crate::symbols::PointSymbol`].
    Point,
    /// A [`crate::symbols::TextSymbol`].
    Text,
    /// A [`crate::symbols::CombinedAreaSymbol`].
    CombinedArea,
    /// A [`crate::symbols::CombinedLineSymbol`].
    CombinedLine,
}

impl SymbolKind {
    /// The `type` attribute the `.omap` format stores for this kind. The format
    /// has no combined line symbol, so both combined kinds write `16`.
    pub(crate) fn type_id(self) -> &'static str {
        match self {
            Self::Point => "1",
            Self::Line => "2",
            Self::Area => "4",
            Self::Text => "8",
            Self::CombinedArea | Self::CombinedLine => "16",
        }
    }
}

/// Defines the symbol handles. A handle converts into the wider handles listed
/// with `From`. To go the other way, use [`crate::symbols::SymbolSet::narrow`]
/// or [`crate::Entry::narrow`].
macro_rules! symbol_ids {
    ($(
        $(#[$meta:meta])*
        $name:ident => [$($wider:ident),* $(,)?];
    )+) => {
        $(
            $(#[$meta])*
            ///
            /// Stops resolving once the symbol is removed, and resolves in no
            /// other map: there it is like a handle to a removed symbol.
            #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
            #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
            pub struct $name(pub(crate) Key);


            $(
                impl From<$name> for $wider {
                    fn from(value: $name) -> Self {
                        Self(value.0)
                    }
                }
            )*
        )+
    };
}

symbol_ids! {
    /// A handle to a symbol of any kind.
    SymbolId => [];

    /// A handle to a line, area, or combined symbol.
    PathSymbolId => [SymbolId];

    /// A handle to a symbol for line objects: a [`crate::symbols::LineSymbol`]
    /// or a [`crate::symbols::CombinedLineSymbol`].
    LinePathSymbolId => [PathSymbolId, SymbolId];

    /// A handle to a symbol for area objects: an [`crate::symbols::AreaSymbol`]
    /// or a [`crate::symbols::CombinedAreaSymbol`].
    AreaPathSymbolId => [PathSymbolId, SymbolId];

    /// A handle to a [`crate::symbols::PointSymbol`].
    PointSymbolId => [SymbolId];

    /// A handle to a [`crate::symbols::TextSymbol`].
    TextSymbolId => [SymbolId];

    /// A handle to a [`crate::symbols::LineSymbol`].
    LineSymbolId => [LinePathSymbolId, PathSymbolId, SymbolId];

    /// A handle to a [`crate::symbols::CombinedLineSymbol`].
    CombinedLineSymbolId => [LinePathSymbolId, PathSymbolId, SymbolId];

    /// A handle to an [`crate::symbols::AreaSymbol`].
    AreaSymbolId => [AreaPathSymbolId, PathSymbolId, SymbolId];

    /// A handle to a [`crate::symbols::CombinedAreaSymbol`].
    CombinedAreaSymbolId => [AreaPathSymbolId, PathSymbolId, SymbolId];
}

/// Implements a handle to one kind. It resolves to that kind's type. With
/// `as`, it resolves to a [`super::CombinedSymbolMut`] to change, which stops
/// public components being added without the cycle check.
macro_rules! one_kind {
    ($($id:ident => $symbol:ident :: $variant:ident $(as $view:ident)?),+ $(,)?) => {$(
        impl RawHandle for $id {
            type Item = Symbol;
            type Target = $symbol;
            type Mut<'a> = one_kind!(@mut 'a $symbol $(, $view)?);

            fn from_key(key: Key) -> Self {
                Self(key)
            }

            fn key(self) -> Key {
                self.0
            }

            fn narrow(symbol: &Symbol) -> Option<&$symbol> {
                match symbol {
                    Symbol::$variant(symbol) => Some(symbol),
                    _ => None,
                }
            }

            fn narrow_mut(symbol: &mut Symbol) -> Option<Self::Mut<'_>> {
                match symbol {
                    Symbol::$variant(symbol) => Some(one_kind!(@wrap symbol $(, $view)?)),
                    _ => None,
                }
            }
        }

        impl RawKind for $symbol {
            type Id = $id;

            fn into_item(self) -> Symbol {
                Symbol::$variant(Box::new(self))
            }

            fn from_item(symbol: Symbol) -> Option<Self> {
                match symbol {
                    Symbol::$variant(symbol) => Some(*symbol),
                    _ => None,
                }
            }
        }
    )+};
    (@mut $lifetime:lifetime $symbol:ident) => { &$lifetime mut $symbol };
    (@mut $lifetime:lifetime $symbol:ident, $view:ident) => { $view<$lifetime> };
    (@wrap $symbol:ident) => { $symbol };
    (@wrap $symbol:ident, $view:ident) => { CombinedSymbolMut::new($symbol) };
}

one_kind! {
    PointSymbolId => PointSymbol::Point,
    TextSymbolId => TextSymbol::Text,
    LineSymbolId => LineSymbol::Line,
    AreaSymbolId => AreaSymbol::Area,
    CombinedLineSymbolId => CombinedLineSymbol::CombinedLine as CombinedLineSymbolMut,
    CombinedAreaSymbolId => CombinedAreaSymbol::CombinedArea as CombinedAreaSymbolMut,
}

/// Implements a handle to several kinds. It resolves to a [`Symbol`], or a
/// [`SymbolMut`] to change, if the symbol is one of those kinds.
macro_rules! several_kinds {
    ($($id:ident($($kind:ident),+);)+) => {$(
        impl $id {
            /// The kinds of symbol this handle can name.
            const KINDS: &'static [SymbolKind] = &[$(SymbolKind::$kind),+];
        }

        impl RawHandle for $id {
            type Item = Symbol;
            type Target = Symbol;
            type Mut<'a> = SymbolMut<'a>;

            fn from_key(key: Key) -> Self {
                Self(key)
            }

            fn key(self) -> Key {
                self.0
            }
            fn narrow(symbol: &Symbol) -> Option<&Symbol> {
                Self::KINDS.contains(&symbol.kind()).then_some(symbol)
            }

            fn narrow_mut(symbol: &mut Symbol) -> Option<SymbolMut<'_>> {
                Self::KINDS
                    .contains(&symbol.kind())
                    .then(|| symbol.as_mut())
            }
        }
    )+};
}

several_kinds! {
    SymbolId(Line, Area, Point, Text, CombinedArea, CombinedLine);
    PathSymbolId(Line, Area, CombinedLine, CombinedArea);
    LinePathSymbolId(Line, CombinedLine);
    AreaPathSymbolId(Area, CombinedArea);
}
