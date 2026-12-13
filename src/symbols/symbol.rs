use super::combined_area_symbol::UnresolvedComponent;
use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, BytesText, Event},
};

use super::{
    AreaSymbol, CombinedAreaSymbol, CombinedAreaSymbolMut, CombinedLineSymbol,
    CombinedLineSymbolMut, CombinedSymbolMut, LineSymbol, PointSymbol, SymbolKind, SymbolSet,
    TextSymbol,
};

use crate::colors::FileColors;
use crate::{
    Code, Error, Result,
    colors::{ColorId, ColorSet},
    utils::{parse_attr, parse_attr_raw},
};

/// Where a `<symbol>` element sits in the file, which decides whether its
/// opening tag carries an index and a code.
#[derive(Clone, Copy)]
pub(super) enum SymbolPosition {
    /// A symbol in the set: index and code.
    Indexed(usize),
    /// A private sub-symbol of a combined symbol: code only.
    Private,
    /// A point-symbol element: neither.
    Element,
}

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
    /// base64 encoded symbol icon
    pub custom_icon: Option<String>,
}

impl SymbolCommon {
    /// Write the `<symbol>` opening tag and the `<description>` that follows it.
    pub(super) fn write_open<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_type: &str,
        position: SymbolPosition,
    ) -> Result<()> {
        let code = match position {
            SymbolPosition::Element => String::new(),
            SymbolPosition::Indexed(_) | SymbolPosition::Private => self.code.to_string(),
        };
        let mut bs = BytesStart::new("symbol").with_attributes([
            ("type", symbol_type),
            ("code", code.as_str()),
            ("name", self.name.as_str()),
        ]);
        if let SymbolPosition::Indexed(index) = position {
            bs.push_attribute(("id", index.to_string().as_str()));
        }
        if self.is_hidden {
            bs.push_attribute(("is_hidden", "true"));
        }
        if self.is_helper_symbol {
            bs.push_attribute(("is_helper_symbol", "true"));
        }
        if self.is_protected {
            bs.push_attribute(("is_protected", "true"));
        }
        writer.write_event(Event::Start(bs))?;

        if !self.description.is_empty() {
            writer.write_event(Event::Start(BytesStart::new("description")))?;
            writer.write_event(Event::Text(BytesText::new(&self.description)))?;
            writer.write_event(Event::End(BytesEnd::new("description")))?;
        }
        Ok(())
    }

    /// Write the `<icon>` and close the `<symbol>`.
    pub(super) fn write_close<W: std::io::Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        if let Some(icon) = &self.custom_icon {
            writer.write_event(Event::Empty(
                BytesStart::new("icon").with_attributes([("src", icon.as_str())]),
            ))?;
        }
        writer.write_event(Event::End(BytesEnd::new("symbol")))?;
        Ok(())
    }
}

/// A symbol of any type.
#[derive(Debug, Clone)]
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
    /// Combined symbols can be either `CombinedArea` or `CombinedLine`
    /// The difference is what object geometry to relate with the symbol
    /// Mapper does not discern between any line and area objects
    CombinedArea(Box<CombinedAreaSymbol>),
    /// A combined line symbol.
    CombinedLine(Box<CombinedLineSymbol>),
}

/// A symbol of any type, to change. Returned for handles to several kinds,
/// so the symbol cannot change kind.
#[derive(Debug)]
pub enum SymbolMut<'a> {
    /// A line symbol.
    Line(&'a mut LineSymbol),
    /// An area symbol.
    Area(&'a mut AreaSymbol),
    /// A point symbol.
    Point(&'a mut PointSymbol),
    /// A text symbol.
    Text(&'a mut TextSymbol),
    /// A combined area symbol. Public components cannot be added here.
    CombinedArea(CombinedAreaSymbolMut<'a>),
    /// A combined line symbol. Public components cannot be added here.
    CombinedLine(CombinedLineSymbolMut<'a>),
}

impl SymbolMut<'_> {
    /// The kind of this symbol.
    pub fn kind(&self) -> SymbolKind {
        match self {
            Self::Line(_) => SymbolKind::Line,
            Self::Area(_) => SymbolKind::Area,
            Self::Point(_) => SymbolKind::Point,
            Self::Text(_) => SymbolKind::Text,
            Self::CombinedArea(_) => SymbolKind::CombinedArea,
            Self::CombinedLine(_) => SymbolKind::CombinedLine,
        }
    }

    /// The [`SymbolCommon`] properties shared by every symbol type.
    pub fn common(&self) -> &SymbolCommon {
        match self {
            Self::Line(symbol) => symbol.common(),
            Self::Area(symbol) => symbol.common(),
            Self::Point(symbol) => symbol.common(),
            Self::Text(symbol) => symbol.common(),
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
            Self::CombinedLine(symbol) => symbol.common_mut(),
            Self::CombinedArea(symbol) => symbol.common_mut(),
        }
    }

    common_accessors!(getters);
    common_accessors!(setters);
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
impl_from_symbol!(CombinedAreaSymbol, CombinedArea);
impl_from_symbol!(CombinedLineSymbol, CombinedLine);

/// Accessors for the [`SymbolCommon`] properties, so every symbol type,
/// whether owned, borrowed or a `Mut` view, offers the same ones.
///
/// - `field`: `common` and `common_mut`, from a `common` field.
/// - `getters`: read accessors, built on `common`.
/// - `setters`: write accessors, built on `common_mut`.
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
    (getters) => {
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

        /// The symbol's base64-encoded custom icon.
        pub fn custom_icon(&self) -> Option<&str> {
            self.common().custom_icon.as_deref()
        }

        /// Whether the symbol has a custom icon.
        pub fn has_custom_icon(&self) -> bool {
            self.common().custom_icon.is_some()
        }
    };
    (setters) => {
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

        /// Sets the symbol's base64-encoded custom icon.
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
            Self::CombinedLine(symbol) => symbol.common_mut(),
            Self::CombinedArea(symbol) => symbol.common_mut(),
        }
    }

    /// Every color used in this symbol definition.
    ///
    /// Takes the [`SymbolSet`] that owns the symbol, because a combined
    /// symbol's public components live in the set rather than in the symbol.
    /// A component no longer in the set contributes no colors.
    pub fn colors<'a>(&'a self, symbol_set: &'a SymbolSet) -> impl Iterator<Item = ColorId> {
        crate::references::colors_through(self, symbol_set)
    }

    common_accessors!(getters);
    common_accessors!(setters);

    /// The symbol, to change. Its kind cannot change.
    pub(crate) fn as_mut(&mut self) -> SymbolMut<'_> {
        match self {
            Self::Line(symbol) => SymbolMut::Line(symbol),
            Self::Area(symbol) => SymbolMut::Area(symbol),
            Self::Point(symbol) => SymbolMut::Point(symbol),
            Self::Text(symbol) => SymbolMut::Text(symbol),
            Self::CombinedArea(symbol) => SymbolMut::CombinedArea(CombinedSymbolMut::new(symbol)),
            Self::CombinedLine(symbol) => SymbolMut::CombinedLine(CombinedSymbolMut::new(symbol)),
        }
    }

    /// The kind of this symbol, which is also the kind of any handle to it.
    pub fn kind(&self) -> SymbolKind {
        match self {
            Self::Line(_) => SymbolKind::Line,
            Self::Area(_) => SymbolKind::Area,
            Self::Point(_) => SymbolKind::Point,
            Self::Text(_) => SymbolKind::Text,
            Self::CombinedArea(_) => SymbolKind::CombinedArea,
            Self::CombinedLine(_) => SymbolKind::CombinedLine,
        }
    }

    pub(super) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        element: &BytesStart<'_>,
        color_set: &FileColors,
    ) -> Result<(usize, Self, Vec<UnresolvedComponent>)> {
        let mut id = usize::MAX;
        let mut symbol_type = u8::MAX;
        let mut common = SymbolCommon::default();
        for attr in element.attributes().filter_map(Result::ok) {
            match attr.key.local_name().as_ref() {
                "type" => symbol_type = parse_attr_raw(attr.value).unwrap_or(symbol_type),
                "name" => common.name = parse_attr(attr).unwrap_or(common.name),
                "code" => common.code = parse_attr_raw(attr.value).unwrap_or(common.code),
                "id" => id = parse_attr_raw(attr.value).unwrap_or(id),
                "is_helper_symbol" => {
                    common.is_helper_symbol = attr.as_bool().unwrap_or(false);
                }
                "is_hidden" => {
                    common.is_hidden = attr.as_bool().unwrap_or(false);
                }
                "is_protected" => {
                    common.is_protected = attr.as_bool().unwrap_or(false);
                }
                _ => {}
            }
        }

        if id == usize::MAX {
            return Err(Error::MissingSymbolId);
        }

        // Components can only be resolved once every symbol is parsed.
        let mut unresolved = Vec::new();
        let symbol = match symbol_type {
            1 => Self::Point(Box::new(PointSymbol::parse(reader, color_set, common)?)),
            2 => Self::Line(Box::new(LineSymbol::parse(reader, color_set, common)?)),
            4 => Self::Area(Box::new(AreaSymbol::parse(reader, color_set, common)?)),
            8 => Self::Text(Box::new(TextSymbol::parse(reader, color_set, common)?)),
            16 => {
                // Reclassified as a line symbol later if its components say so.
                let (symbol, components) = CombinedAreaSymbol::parse(reader, color_set, common)?;
                unresolved = components;

                Self::CombinedArea(Box::new(symbol))
            }
            _ => {
                return Err(Error::UnknownSymbolType(symbol_type));
            }
        };

        Ok((id, symbol, unresolved))
    }

    pub(super) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_set: &SymbolSet,
        color_set: &ColorSet,
        index: usize,
    ) -> Result<()> {
        let common = self.common();
        common.write_open(
            writer,
            self.kind().type_id(),
            SymbolPosition::Indexed(index),
        )?;
        match self {
            Self::Line(symbol) => symbol.write_body(writer, color_set),
            Self::Area(symbol) => symbol.write_body(writer, color_set),
            Self::Point(symbol) => symbol.write_body(writer, color_set),
            Self::Text(symbol) => symbol.write_body(writer, color_set),
            Self::CombinedArea(symbol) => symbol.write_body(writer, symbol_set, color_set),
            Self::CombinedLine(symbol) => symbol.write_body(writer, symbol_set, color_set),
        }?;
        common.write_close(writer)
    }
}
