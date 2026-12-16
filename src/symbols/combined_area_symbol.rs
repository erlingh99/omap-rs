use quick_xml::{Reader, events::Event};

use super::{
    AreaSymbol, CombinedAreaSymbol, Component, LineSymbol, SymbolCommon,
    combined_symbol::smallest_nonzero,
};
use crate::{
    Error, OmapSection, Result,
    colors::ColorSet,
    notes,
    symbols::{AreaOrLineSymbol, AreaShape, Symbol, SymbolSet},
    utils::{parse_attr, parse_attr_raw, try_get_attr_raw},
};

impl CombinedAreaSymbol {
    /// The smallest nonzero minimum area (in paper mm²) of the area symbols
    /// this symbol reaches, at any depth. `0` if none has one.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes nothing.
    pub fn minimum_area(&self, symbol_set: &SymbolSet) -> f64 {
        let reached = symbol_set
            .symbols_reached_by(self)
            .map(|(_, symbol)| match symbol {
                Symbol::Area(area) => area.minimum_area.get(),
                Symbol::CombinedArea(combined) => combined.own_minimum_area(),
                _ => 0.,
            });
        smallest_nonzero(std::iter::once(self.own_minimum_area()).chain(reached))
    }

    /// The smallest nonzero minimum area of the private area components.
    fn own_minimum_area(&self) -> f64 {
        smallest_nonzero(
            self.private_components()
                .filter_map(|component| match component {
                    AreaOrLineSymbol::Area(area) => Some(area.minimum_area.get()),
                    AreaOrLineSymbol::Line(_) => None,
                }),
        )
    }

    pub(super) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        color_set: &ColorSet,
        attributes: SymbolCommon,
    ) -> Result<(Self, Vec<usize>)> {
        let mut common = attributes;
        let mut components: Vec<Component<AreaShape>> = Vec::new();
        let mut public_component_ids: Vec<usize> = Vec::new();

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(e) => match e.local_name().as_ref() {
                    "description" => common.description = notes::parse(reader)?,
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
                            // Mapper writes -1 for unknown or empty public components.
                            if let Some(symbol_index) = symbol_index.filter(|&id| id >= 0) {
                                public_component_ids.push(symbol_index as usize);
                            }
                        }
                    }
                    "icon" => common.custom_icon = try_get_attr_raw(&e, "src")?,
                    _ => {}
                },
                Event::End(e) if e.local_name().as_ref() == "symbol" => {
                    break;
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(OmapSection::CombinedAreaSymbol));
                }
                _ => {}
            }
        }

        Ok((
            Self::from_components(common, components),
            public_component_ids,
        ))
    }

    fn parse_private_component<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        color_set: &ColorSet,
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
                    return Err(Error::UnexpectedEof(OmapSection::PrivateComponent));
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
                    return Err(Error::UnexpectedEof(OmapSection::SkippedComponent));
                }
                _ => {}
            }
        }
    }
}
