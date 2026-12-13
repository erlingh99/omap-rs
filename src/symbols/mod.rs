//! Symbol definitions: point, line, area, text, and combined symbols.
//!
#![cfg_attr(doc, doc = include_str!("../../docs/symbols.md"))]

mod area_symbol;
mod combined_area_symbol;
mod combined_line_symbol;
mod combined_symbol;
mod ids;
mod line_symbol;
mod point_symbol;
mod symbol;
mod symbol_set;
mod text_symbol;

pub use area_symbol::{AreaSymbol, ClippingOption, FillPattern};
pub use combined_symbol::{
    AreaShape, CombinedAreaSymbol, CombinedAreaSymbolMut, CombinedLineSymbol,
    CombinedLineSymbolMut, CombinedSymbol, CombinedSymbolMut, Component, LineShape, Shape,
};
pub use ids::{
    AreaPathSymbolId, AreaSymbolId, CombinedAreaSymbolId, CombinedLineSymbolId, LinePathSymbolId,
    LineSymbolId, PathSymbolId, PointSymbolId, SymbolId, SymbolKind, TextSymbolId,
};
pub use line_symbol::{
    BorderDash, BorderStyle, CapStyle, DashStyle, DashSymbol, GroupDashes, JoinStyle, LineSymbol,
    LineSymbolBorder, MidSymbol, MidSymbolPlacement,
};
pub use point_symbol::{Element, PointSymbol};
pub use symbol::{Symbol, SymbolCommon, SymbolMut};
pub use symbol_set::SymbolSet;
pub use text_symbol::{FramingMode, LineBelow, LineFraming, ShadowFraming, TextSymbol};

/// An area or line symbol used in private components of area combined symbols
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum AreaOrLineSymbol {
    /// An area sub-symbol.
    Area(AreaSymbol),
    /// A line sub-symbol.
    Line(LineSymbol),
}

macro_rules! impl_from_area_or_line_symbol {
    ($symbol_ty:ty, $variant:ident) => {
        impl From<$symbol_ty> for AreaOrLineSymbol {
            fn from(value: $symbol_ty) -> Self {
                AreaOrLineSymbol::$variant(value)
            }
        }
    };
}

impl_from_area_or_line_symbol!(AreaSymbol, Area);
impl_from_area_or_line_symbol!(LineSymbol, Line);
