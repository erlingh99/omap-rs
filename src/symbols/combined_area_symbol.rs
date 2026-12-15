use quick_xml::{Reader, events::Event};

use super::{
    AreaSymbol, CombinedAreaSymbol, CombinedLineSymbol, Component, LineSymbol, SymbolCommon,
    combined_symbol::smallest_nonzero,
};
use crate::{
    Error, OmapSection, Result,
    colors::FileColors,
    notes,
    symbols::{AreaOrLineSymbol, AreaShape, Symbol, SymbolSet},
    utils::{parse_attr, parse_attr_raw, try_get_attr_raw},
};

/// A public component read from the file, to resolve once every symbol is
/// parsed.
#[derive(Debug, Clone, Copy)]
pub(crate) struct UnresolvedComponent {
    /// The component's place among the combined symbol's components.
    pub(crate) position: usize,
    /// The file index of the symbol it names.
    pub(crate) file_index: usize,
}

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

    /// Whether a private component is an area, which a line symbol cannot hold.
    pub(super) fn has_private_area(&self) -> bool {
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
    pub(super) fn into_line(self) -> Result<CombinedLineSymbol, Self> {
        if self.has_private_area() {
            return Err(self);
        }
        let (common, components) = self.into_components();
        // Without a private area, every component carries over.
        let components = components
            .into_iter()
            .filter_map(|component| match component {
                Component::Private(AreaOrLineSymbol::Line(line)) => Some(Component::Private(line)),
                Component::Private(AreaOrLineSymbol::Area(_)) => None,
                Component::Public(_) => Some(Component::Public(None)),
            })
            .collect();
        Ok(CombinedLineSymbol::from_components(common, components))
    }

    pub(super) fn parse<R: std::io::BufRead>(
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
                    return Err(Error::UnexpectedEof(OmapSection::CombinedAreaSymbol));
                }
                _ => {}
            }
        }

        Ok((Self::from_components(common, components), unresolved))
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
