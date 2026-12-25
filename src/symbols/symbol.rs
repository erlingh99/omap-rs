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

/// Accessors for the [`SymbolCommon`] properties, so every symbol type,
/// and [`Symbol`] itself, offers the same ones.
///
/// - `field`: `common` and `common_mut`, from a `common` field.
/// - `properties`: the rest, built on those two.
macro_rules! common_accessors {
    (field) => {
        /// The properties every symbol type has: name, code, description,
        /// flags and icon.
        pub fn common(&self) -> &$crate::symbols::SymbolCommon {
            &self.common
        }

        /// The properties every symbol type has, to change.
        pub fn common_mut(&mut self) -> &mut $crate::symbols::SymbolCommon {
            &mut self.common
        }
    };
    (properties) => {
        /// The symbol's name.
        pub fn name(&self) -> &str {
            &self.common().name
        }

        /// The symbol's code, of the form A.B.C.
        pub fn code(&self) -> $crate::Code {
            self.common().code
        }

        /// The symbol's description.
        pub fn description(&self) -> &str {
            &self.common().description
        }

        /// Whether the symbol is left off the printed map.
        pub fn is_helper_symbol(&self) -> bool {
            self.common().is_helper_symbol
        }

        /// Whether the symbol is hidden in Mapper.
        pub fn is_hidden(&self) -> bool {
            self.common().is_hidden
        }

        /// Whether the symbol is protected in Mapper.
        pub fn is_protected(&self) -> bool {
            self.common().is_protected
        }

        /// The symbol's custom icon, as a `data:image/png;base64,` URL.
        pub fn custom_icon(&self) -> Option<&str> {
            self.common().custom_icon.as_deref()
        }

        /// Sets the symbol's name.
        pub fn set_name(&mut self, name: impl Into<String>) {
            self.common_mut().name = name.into();
        }

        /// Sets the symbol's code.
        pub fn set_code(&mut self, code: $crate::Code) {
            self.common_mut().code = code;
        }

        /// Sets the symbol's description.
        pub fn set_description(&mut self, description: impl Into<String>) {
            self.common_mut().description = description.into();
        }

        /// Sets whether the symbol is left off the printed map.
        pub fn set_helper_symbol(&mut self, is_helper: bool) {
            self.common_mut().is_helper_symbol = is_helper;
        }

        /// Sets whether the symbol is hidden in Mapper.
        pub fn set_hidden(&mut self, is_hidden: bool) {
            self.common_mut().is_hidden = is_hidden;
        }

        /// Sets whether the symbol is protected in Mapper.
        pub fn set_protected(&mut self, is_protected: bool) {
            self.common_mut().is_protected = is_protected;
        }

        /// Sets the symbol's custom icon, a `data:image/png;base64,` URL.
        pub fn set_custom_icon(&mut self, icon: Option<String>) {
            self.common_mut().custom_icon = icon;
        }
    };
}
pub(crate) use common_accessors;

impl Symbol {
    /// The [`SymbolCommon`] properties shared by every symbol type.
    pub fn common(&self) -> &SymbolCommon {
        match self {
            Self::Line(symbol) => symbol.common(),
            Self::Area(symbol) => symbol.common(),
            Self::Point(symbol) => symbol.common(),
            Self::Text(symbol) => symbol.common(),
            Self::Rectangle(symbol) => symbol.common(),
            Self::CombinedLine(symbol) => symbol.common(),
            Self::CombinedArea(symbol) => symbol.common(),
        }
    }

    /// The [`SymbolCommon`] properties shared by every symbol type, mutably.
    pub fn common_mut(&mut self) -> &mut SymbolCommon {
        match self {
            Self::Line(symbol) => symbol.common_mut(),
            Self::Area(symbol) => symbol.common_mut(),
            Self::Point(symbol) => symbol.common_mut(),
            Self::Text(symbol) => symbol.common_mut(),
            Self::Rectangle(symbol) => symbol.common_mut(),
            Self::CombinedLine(symbol) => symbol.common_mut(),
            Self::CombinedArea(symbol) => symbol.common_mut(),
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

    common_accessors!(properties);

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

#[cfg(test)]
mod tests {
    use super::Symbol;
    use crate::{
        Code,
        symbols::{
            AreaSymbol, CombinedAreaSymbol, CombinedLineSymbol, LineSymbol, PointSymbol,
            RectangleSymbol, TextSymbol,
        },
    };

    fn one_of_each() -> Vec<Symbol> {
        let code = Code::new(1, 2, 3);
        vec![
            LineSymbol::new(code, "line").into(),
            AreaSymbol::new(code, "area").into(),
            PointSymbol::new(code, "point").into(),
            TextSymbol::new(code, "text").into(),
            RectangleSymbol::new(code, "rectangle").into(),
            CombinedAreaSymbol::new(code, "combined area").into(),
            CombinedLineSymbol::new(code, "combined line").into(),
        ]
    }

    #[test]
    fn common_sees_the_same_values_as_the_individual_getters() {
        for mut symbol in one_of_each() {
            symbol.set_helper_symbol(true);
            symbol.set_description("a description".to_owned());

            let common = symbol.common();
            assert_eq!(common.code, symbol.code(), "code mismatch");
            assert_eq!(common.name, symbol.name(), "name mismatch");
            assert_eq!(common.description, "a description", "description mismatch");
            assert!(common.is_helper_symbol, "helper flag mismatch");
            assert!(!common.is_hidden, "hidden flag mismatch");
        }
    }

    #[test]
    fn common_mut_writes_through_to_the_getters() {
        for mut symbol in one_of_each() {
            {
                let common = symbol.common_mut();
                common.name = "renamed".to_owned();
                common.code = Code::new(4, 5, 6);
                common.is_hidden = true;
            }

            assert_eq!(symbol.name(), "renamed");
            assert_eq!(symbol.code(), Code::new(4, 5, 6));
            assert!(symbol.is_hidden());
        }
    }
}
