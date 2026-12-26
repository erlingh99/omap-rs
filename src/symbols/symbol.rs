use super::{
    AreaSymbol, CombinedAreaSymbol, CombinedLineSymbol, LineSymbol, PointSymbol, RectangleSymbol,
    SymbolKind, SymbolSet, TextSymbol,
};

use crate::{Code, colors::ColorId};

/// Common properties shared by all symbol types.
#[derive(Default, Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SymbolCommon {
    /// The symbol's name
    pub name: String,
    /// The symbol's code, of the form A.B.C
    pub code: Code,
    /// A description of the symbol
    pub description: String,
    /// Do not show the symbol on the printed map
    pub is_helper_symbol: bool,
    /// Hide the symbol in oomapper
    pub is_hidden: bool,
    /// Protect the symbol in oomapper
    pub is_protected: bool,
    /// The symbol's icon, as a `data:image/png;base64,` URL. Mapper drops any
    /// other value.
    pub custom_icon: Option<String>,
}

impl SymbolCommon {
    /// The properties of a symbol with a name and a code, and nothing else.
    pub fn new(code: Code, name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            code,
            ..Self::default()
        }
    }
}

/// A symbol of any type.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Symbol {
    /// A line symbol.
    Line(Box<LineSymbol>),
    /// An area symbol.
    Area(Box<AreaSymbol>),
    /// A point symbol.
    Point(Box<PointSymbol>),
    /// A text symbol.
    Text(Box<TextSymbol>),
    /// A rectangle symbol.
    Rectangle(Box<RectangleSymbol>),
    /// Combined symbols can be either `CombinedArea` or `CombinedLine`
    /// The difference is what object geometry to relate with the symbol
    /// Mapper does not discern between any line and area objects
    CombinedArea(Box<CombinedAreaSymbol>),
    /// A combined line symbol.
    CombinedLine(Box<CombinedLineSymbol>),
}

macro_rules! impl_from_symbol {
    ($symbol_ty:ty, $variant:ident) => {
        impl From<$symbol_ty> for Symbol {
            fn from(value: $symbol_ty) -> Self {
                Symbol::$variant(Box::new(value))
            }
        }
    };
}

impl_from_symbol!(AreaSymbol, Area);
impl_from_symbol!(LineSymbol, Line);
impl_from_symbol!(PointSymbol, Point);
impl_from_symbol!(TextSymbol, Text);
impl_from_symbol!(RectangleSymbol, Rectangle);
impl_from_symbol!(CombinedAreaSymbol, CombinedArea);
impl_from_symbol!(CombinedLineSymbol, CombinedLine);

impl Symbol {
    /// The [`SymbolCommon`] properties shared by every symbol type.
    pub fn common(&self) -> &SymbolCommon {
        match self {
            Self::Line(symbol) => &symbol.common,
            Self::Area(symbol) => &symbol.common,
            Self::Point(symbol) => &symbol.common,
            Self::Text(symbol) => &symbol.common,
            Self::Rectangle(symbol) => &symbol.common,
            Self::CombinedLine(symbol) => &symbol.common,
            Self::CombinedArea(symbol) => &symbol.common,
        }
    }

    /// The [`SymbolCommon`] properties shared by every symbol type, mutably.
    pub fn common_mut(&mut self) -> &mut SymbolCommon {
        match self {
            Self::Line(symbol) => &mut symbol.common,
            Self::Area(symbol) => &mut symbol.common,
            Self::Point(symbol) => &mut symbol.common,
            Self::Text(symbol) => &mut symbol.common,
            Self::Rectangle(symbol) => &mut symbol.common,
            Self::CombinedLine(symbol) => &mut symbol.common,
            Self::CombinedArea(symbol) => &mut symbol.common,
        }
    }

    /// Every color used in this symbol definition.
    ///
    /// Takes the [`SymbolSet`] that owns the symbol, because a combined
    /// symbol's public components live in the set rather than in the symbol.
    /// A component no longer in the set contributes no colors.
    pub fn colors(&self, symbol_set: &SymbolSet) -> Vec<ColorId> {
        crate::references::colors_through(self, symbol_set)
    }

    /// The symbol's name.
    pub fn name(&self) -> &str {
        &self.common().name
    }

    /// The symbol's code, of the form A.B.C.
    pub fn code(&self) -> Code {
        self.common().code
    }

    /// The kind of this symbol, which is also the kind of any handle to it.
    pub fn kind(&self) -> SymbolKind {
        match self {
            Self::Line(_) => SymbolKind::Line,
            Self::Area(_) => SymbolKind::Area,
            Self::Point(_) => SymbolKind::Point,
            Self::Text(_) => SymbolKind::Text,
            Self::Rectangle(_) => SymbolKind::Rectangle,
            Self::CombinedArea(_) => SymbolKind::CombinedArea,
            Self::CombinedLine(_) => SymbolKind::CombinedLine,
        }
    }
}
