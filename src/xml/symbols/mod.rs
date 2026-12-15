//! The `<symbols>` section: the symbol set and each kind of symbol.

mod area;
mod combined;
mod line;
mod point;
mod text;

use crate::Collection;
use crate::colors::ColorSet;
use crate::symbols::{
    AreaSymbol, CombinedAreaSymbol, CombinedSymbol, Component, LinePathSymbolId, LineSymbol,
    PathSymbolId, PointSymbol, Shape, Symbol, SymbolCommon, SymbolId, SymbolKind, SymbolSet,
    TextSymbol,
};
use crate::xml::attrs::{parse_attr, parse_attr_raw, try_get_attr, try_get_attr_raw};
use crate::xml::colors::FileColors;
use crate::xml::{Error, Result, Section};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

/// The symbols of a [`SymbolSet`], as the reader builds them.
type Symbols = Collection<SymbolId>;

/// Where a `<symbol>` element sits in the file, which decides whether its
/// opening tag carries an index and a code.
#[derive(Clone, Copy)]
pub(in crate::xml) enum SymbolPosition {
    /// A symbol in the set: index and code.
    Indexed(usize),
    /// A private sub-symbol of a combined symbol: code only.
    Private,
    /// A point-symbol element: neither.
    Element,
}

/// A public component read from the file, to resolve once every symbol is
/// parsed.
#[derive(Debug, Clone, Copy)]
pub(in crate::xml) struct UnresolvedComponent {
    /// The component's place among the combined symbol's components.
    pub(in crate::xml) position: usize,
    /// The file index of the symbol it names.
    pub(in crate::xml) file_index: usize,
}

impl SymbolCommon {
    /// Write the `<symbol>` opening tag and the `<description>` that follows it.
    pub(in crate::xml) fn write_open<W: std::io::Write>(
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
    pub(in crate::xml) fn write_close<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
    ) -> Result<()> {
        if let Some(icon) = &self.custom_icon {
            writer.write_event(Event::Empty(
                BytesStart::new("icon").with_attributes([("src", icon.as_str())]),
            ))?;
        }
        writer.write_event(Event::End(BytesEnd::new("symbol")))?;
        Ok(())
    }
}

impl Symbol {
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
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
                let (symbol, parts) = CombinedAreaSymbol::parse(reader, color_set, common)?;
                unresolved = parts;

                Self::CombinedArea(Box::new(symbol))
            }
            _ => {
                return Err(Error::UnknownSymbolType(symbol_type));
            }
        };

        Ok((id, symbol, unresolved))
    }

    pub(in crate::xml) fn write<W: std::io::Write>(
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

impl SymbolSet {
    /// The index written for a symbol reference. `-1` for none or a removed one.
    pub(in crate::xml) fn file_index(&self, id: Option<impl Into<SymbolId>>) -> i32 {
        id.and_then(|id| self.position(id.into()))
            .map_or(-1, |index| index as i32)
    }

    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        element: &BytesStart<'_>,
        colors: &FileColors,
    ) -> Result<Self> {
        let name = try_get_attr(element, "id")?.unwrap_or_else(|| "Custom".to_owned());
        let count = try_get_attr_raw(element, "count")
            .ok()
            .flatten()
            .unwrap_or(1);

        let mut symbols = vec![None; count];
        let mut components = vec![Vec::new(); count];

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(bytes_start) => {
                    if matches!(bytes_start.local_name().as_ref(), "symbol") {
                        let (symbol_id, symbol, combined_components) =
                            Symbol::parse(reader, &bytes_start, colors)?;
                        if symbol_id >= symbols.len() {
                            return Err(Error::SymbolIdOutOfRange(symbol_id));
                        }
                        if symbols[symbol_id].is_some() {
                            return Err(Error::DuplicateSymbolId(symbol_id));
                        }
                        components[symbol_id] = combined_components;
                        symbols[symbol_id] = Some(symbol);
                    }
                }
                Event::End(bytes_end) => {
                    if matches!(bytes_end.local_name().as_ref(), "symbols") {
                        break;
                    }
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::Symbols));
                }
                _ => (),
            }
        }
        let symbols: Vec<Symbol> = symbols
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .ok_or(Error::SymbolCountMismatch)?;

        let lines = combined_lines(&symbols, &components);
        let mut symbols: Symbols = symbols
            .into_iter()
            .zip(lines)
            .map(|(symbol, is_line)| match symbol {
                Symbol::CombinedArea(combined) if is_line => match combined.into_line() {
                    Ok(line) => Symbol::CombinedLine(Box::new(line)),
                    Err(area) => Symbol::CombinedArea(Box::new(area)),
                },
                symbol => symbol,
            })
            .collect();
        resolve_components(&mut symbols, components)?;
        if symbols.has_cycle() {
            return Err(crate::Error::Cycle.into());
        }

        Ok(Self { name, symbols })
    }

    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        colors: &ColorSet,
    ) -> Result<()> {
        writer.write_event(Event::Start(BytesStart::new("symbols").with_attributes([
            ("count", self.symbols.len().to_string().as_str()),
            ("id", self.name.as_str()),
        ])))?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        for (index, symbol) in self.symbols.values().enumerate() {
            symbol.write(writer, self, colors, index)?;
            writer.get_mut().write_all(b"\n".as_slice())?;
        }
        writer.write_event(Event::End(BytesEnd::new("symbols")))?;
        Ok(())
    }
}

impl SymbolKind {
    /// The `type` attribute the `.omap` format stores for this kind. The format
    /// has no combined line symbol, so both combined kinds write `16`.
    pub(in crate::xml) fn type_id(self) -> &'static str {
        match self {
            Self::Point => "1",
            Self::Line => "2",
            Self::Area => "4",
            Self::Text => "8",
            Self::CombinedArea | Self::CombinedLine => "16",
        }
    }
}

/// Which of the combined symbols read from a file are combined line symbols.
///
/// The format has one combined symbol type, so every combined symbol is read
/// as an area symbol. One is a line symbol if it has a component, no private
/// area component, and every public component names a line symbol or a
/// combined line symbol. `components` holds each symbol's public components, by file
/// index.
fn combined_lines(symbols: &[Symbol], components: &[Vec<UnresolvedComponent>]) -> Vec<bool> {
    let mut lines: Vec<bool> = symbols
        .iter()
        .zip(components)
        .map(|(symbol, components)| match symbol {
            Symbol::CombinedArea(combined) => {
                combined.num_components() > 0
                    && !combined.has_private_area()
                    && components.iter().all(|component| {
                        matches!(
                            symbols.get(component.file_index),
                            Some(Symbol::Line(_) | Symbol::CombinedArea(_))
                        )
                    })
            }
            _ => false,
        })
        .collect();
    // A combined component disqualifies a candidate once it is disqualified
    // itself.
    loop {
        let mut changed = false;
        for index in 0..lines.len() {
            if lines[index]
                && components[index].iter().any(|component| {
                    matches!(
                        symbols.get(component.file_index),
                        Some(Symbol::CombinedArea(_))
                    ) && !lines[component.file_index]
                })
            {
                lines[index] = false;
                changed = true;
            }
        }
        if !changed {
            return lines;
        }
    }
}

/// Points each public component read from the file at the symbol it names.
///
/// # Errors
///
/// Returns an error if a component names no symbol or one its combined
/// symbol may not contain.
fn resolve_components(
    symbols: &mut Symbols,
    components: Vec<Vec<UnresolvedComponent>>,
) -> Result<()> {
    for (index, components) in components.into_iter().enumerate() {
        for UnresolvedComponent {
            position,
            file_index,
        } in components
        {
            let component = symbols
                .at(file_index)
                .ok_or(Error::SymbolSetIndexOutOfRange(file_index))?;
            let kind = component.kind();
            let path = component.narrow::<PathSymbolId>();
            let line = component.narrow::<LinePathSymbolId>();
            match symbols.at_mut(index) {
                Some(Symbol::CombinedArea(combined)) => set_public(
                    combined,
                    position,
                    path.ok_or(Error::CombinedSymbolContainsPointOrText(kind))?,
                ),
                Some(Symbol::CombinedLine(combined)) => set_public(
                    combined,
                    position,
                    line.ok_or(Error::CombinedLineSymbolContainsNonLine(kind))?,
                ),
                _ => return Err(Error::ComponentsInNonCombinedSymbol),
            }
        }
    }
    Ok(())
}

/// Point the public component at `position` at `id`. Does nothing if
/// there is no public component there.
fn set_public<S: Shape>(combined: &mut CombinedSymbol<S>, position: usize, id: S::Public) {
    if let Some(Component::Public(slot)) = combined.components.get_mut(position) {
        *slot = Some(id);
    }
}

#[cfg(test)]
mod tests {
    use crate::Code;
    use crate::symbols::{AreaSymbol, CombinedAreaSymbol, Component, LineSymbol, Symbol};

    #[test]
    fn a_read_combined_symbol_is_a_line_symbol_only_if_it_reaches_only_lines() {
        // As read: a public component is a placeholder until it is resolved.
        let combined = |parts| {
            let mut symbol = CombinedAreaSymbol::new(Code::default(), "combined");
            for _ in 0..parts {
                symbol.add_component(Component::Public(None));
            }
            Symbol::from(symbol)
        };
        let component = |file_index| super::UnresolvedComponent {
            position: 0,
            file_index,
        };
        let symbols = [
            Symbol::from(LineSymbol::new(Code::default(), "line")),
            Symbol::from(AreaSymbol::new(Code::default(), "area")),
            combined(1), // the line
            combined(1), // combined line 2
            combined(1), // the area
            combined(2), // combined 4, so an area
            combined(0), // nothing, so an area as written
        ];
        let parts = [
            vec![],
            vec![],
            vec![component(0)],
            vec![component(2)],
            vec![component(1)],
            vec![component(0), component(4)],
            vec![],
        ];

        assert_eq!(
            super::combined_lines(&symbols, &parts),
            [false, false, true, true, false, false, false]
        );
    }
}
