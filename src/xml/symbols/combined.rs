//! Combined symbols and their parts.

use crate::colors::ColorSet;
use crate::symbols::{
    AreaOrLineSymbol, AreaShape, AreaSymbol, CombinedAreaSymbol, CombinedLineSymbol,
    CombinedSymbol, Component, LineSymbol, Shape, SymbolCommon, SymbolSet,
};
use crate::xml::attrs::{parse_attr, parse_attr_raw, try_get_attr_raw};
use crate::xml::colors::FileColors;
use crate::xml::symbols::{SymbolPosition, UnresolvedComponent};
use crate::xml::{Error, Result, Section};
use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};

pub(in crate::xml) trait PrivatePart {
    fn write_part<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        color_set: &ColorSet,
    ) -> Result<()>;
}

impl PrivatePart for AreaOrLineSymbol {
    fn write_part<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        color_set: &ColorSet,
    ) -> Result<()> {
        match self {
            Self::Area(symbol) => symbol.write(writer, color_set, SymbolPosition::Private),
            Self::Line(symbol) => symbol.write(writer, color_set, SymbolPosition::Private),
        }
    }
}

impl PrivatePart for LineSymbol {
    fn write_part<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        color_set: &ColorSet,
    ) -> Result<()> {
        self.write(writer, color_set, SymbolPosition::Private)
    }
}

impl<S: Shape> CombinedSymbol<S> {
    pub(in crate::xml) fn write_body<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_set: &SymbolSet,
        color_set: &ColorSet,
    ) -> Result<()>
    where
        S::Private: PrivatePart,
    {
        let mut cs = BytesStart::new("combined_symbol");
        cs.push_attribute(("parts", self.components().count().to_string().as_str()));
        writer.write_event(Event::Start(cs))?;

        for component in self.components() {
            match component {
                Component::Public(id) => {
                    let sym_index = symbol_set.file_index(*id);
                    writer.write_event(Event::Empty(
                        BytesStart::new("part")
                            .with_attributes([("symbol", sym_index.to_string().as_str())]),
                    ))?;
                }
                Component::Private(symbol) => {
                    writer.write_event(Event::Start(
                        BytesStart::new("part").with_attributes([("private", "true")]),
                    ))?;
                    symbol.write_part(writer, color_set)?;
                    writer.write_event(Event::End(BytesEnd::new("part")))?;
                }
            }
        }

        writer.write_event(Event::End(BytesEnd::new("combined_symbol")))?;
        Ok(())
    }
}

impl CombinedAreaSymbol {
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        color_set: &FileColors,
        attributes: SymbolCommon,
    ) -> Result<(Self, Vec<UnresolvedComponent>)> {
        let mut common = attributes;
        let mut components: Vec<Component<AreaShape>> = Vec::new();
        let mut unresolved: Vec<UnresolvedComponent> = Vec::new();

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(e) => match e.local_name().as_ref() {
                    "description" => common.description = crate::xml::read_text(reader)?,
                    "combined_symbol" => {
                        // num_parts attribute is informational, we parse dynamically
                    }
                    "part" => {
                        let is_private = try_get_attr_raw(&e, "private")?.unwrap_or(false);
                        if is_private {
                            let sym = Self::parse_private_component(reader, color_set)?;
                            components.push(Component::Private(sym));
                        } else {
                            let symbol_index = try_get_attr_raw::<i32>(&e, "symbol")?;
                            // Mapper writes -1 for a component whose symbol is gone;
                            // it stays an empty component in its place.
                            if let Some(file_index) =
                                symbol_index.and_then(|index| usize::try_from(index).ok())
                            {
                                unresolved.push(UnresolvedComponent {
                                    position: components.len(),
                                    file_index,
                                });
                            }
                            components.push(Component::Public(None));
                        }
                    }
                    "icon" => common.custom_icon = try_get_attr_raw(&e, "src")?,
                    _ => {}
                },
                Event::End(e) if e.local_name().as_ref() == "symbol" => {
                    break;
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::CombinedAreaSymbol));
                }
                _ => {}
            }
        }

        Ok((Self { common, components }, unresolved))
    }

    fn parse_private_component<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        color_set: &FileColors,
    ) -> Result<AreaOrLineSymbol> {
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(e) if e.local_name().as_ref() == "symbol" => {
                    let sym_type: u8 = try_get_attr_raw(&e, "type")?.unwrap_or(0);
                    let mut sub_common = SymbolCommon::default();
                    for attr in e.attributes().filter_map(Result::ok) {
                        match attr.key.local_name().as_ref() {
                            "name" => {
                                sub_common.name = parse_attr(attr).unwrap_or(sub_common.name);
                            }
                            "code" => {
                                sub_common.code = parse_attr_raw(attr.value).unwrap_or_default();
                            }
                            _ => {}
                        }
                    }
                    match sym_type {
                        2 => {
                            let line = LineSymbol::parse(reader, color_set, sub_common)?;
                            Self::skip_to_end_of_part(reader)?;
                            return Ok(AreaOrLineSymbol::Line(line));
                        }
                        4 => {
                            let area = AreaSymbol::parse(reader, color_set, sub_common)?;
                            Self::skip_to_end_of_part(reader)?;
                            return Ok(AreaOrLineSymbol::Area(area));
                        }
                        _ => {
                            return Err(Error::UnknownPrivateComponentSymbolType(sym_type));
                        }
                    }
                }
                Event::End(e) if e.local_name().as_ref() == "part" => {
                    return Err(Error::EmptyPrivateComponent);
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::PrivateComponent));
                }
                _ => {}
            }
        }
    }

    fn skip_to_end_of_part<R: std::io::BufRead>(reader: &mut Reader<R>) -> Result<()> {
        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::End(e) if e.local_name().as_ref() == "part" => {
                    return Ok(());
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::SkippedComponent));
                }
                _ => {}
            }
        }
    }
}

impl CombinedAreaSymbol {
    /// Whether a private component is an area, which a line symbol cannot hold.
    pub(in crate::xml) fn has_private_area(&self) -> bool {
        self.private_components()
            .any(|component| matches!(component, AreaOrLineSymbol::Area(_)))
    }

    /// This symbol, read from a file, as a combined line symbol. Public
    /// components are not resolved yet, so only their places carry over.
    ///
    /// # Errors
    ///
    /// Returns the symbol unchanged if it has a private area, which a line
    /// symbol cannot hold.
    pub(in crate::xml) fn into_line(self) -> std::result::Result<CombinedLineSymbol, Self> {
        if self.has_private_area() {
            return Err(self);
        }
        let Self { common, components } = self;
        // Without a private area, every component carries over.
        let components = components
            .into_iter()
            .filter_map(|component| match component {
                Component::Private(AreaOrLineSymbol::Line(line)) => Some(Component::Private(line)),
                Component::Private(AreaOrLineSymbol::Area(_)) => None,
                Component::Public(_) => Some(Component::Public(None)),
            })
            .collect();
        Ok(CombinedLineSymbol { common, components })
    }
}
