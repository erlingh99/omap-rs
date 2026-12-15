//! Reading and writing the `OpenOrienteering` Mapper XML format (`.omap`,
//! `.xmap`).
//!
//! The domain types know nothing of the format: everything about how a map is
//! laid out as XML, including how handles become the format's integer
//! indices, lives here.

mod attrs;
mod colors;
mod defaults;
mod error;
mod format_info;
mod georef;
mod objects;
mod parts;
mod symbols;
mod templates;
mod text;
mod units;
mod view;

pub use defaults::Standard;
pub use error::{CoordinateComponent, Error, Result, Section};
pub(in crate::xml) use text::{read_text, write_notes};

use crate::geo_referencing::GeoRef;
use crate::parts::MapParts;
use crate::references::{Live, References as _};
use crate::symbols::SymbolSet;
use crate::templates::Templates;
use crate::view::View;
use crate::{Omap, format};
use format_info::{OmapVersion, XmlDeclaration};
use quick_xml::events::{BytesEnd, Event};
use quick_xml::{Reader, Writer};
use std::io::{BufReader, Read, Write};

/// The `OpenOrienteering` Mapper XML format: `.omap` and `.xmap` files.
#[derive(Debug, Clone, Copy, Default)]
pub struct Xml;

impl format::Format for Xml {
    fn extensions(&self) -> &'static [&'static str] {
        &["omap", "xmap"]
    }

    fn read(&self, reader: &mut dyn Read) -> std::result::Result<Omap, format::Error> {
        read(reader).map_err(format::Error::Xml)
    }

    fn write(&self, map: &Omap, writer: &mut dyn Write) -> std::result::Result<(), format::Error> {
        write(map, writer).map_err(format::Error::Xml)
    }
}

/// Read a map in the `OpenOrienteering` Mapper XML format.
///
/// Parsing is intentionally permissive for some sections.
/// This function falls back to sensible defaults
/// for `notes`, `templates`, or `view`
/// if those sections cannot be parsed
///
/// `barrier`s, `undo` and `redo` sections of the file are ignored
///
/// The core sections `georeferencing`, `colors`, `symbols`, and `parts`
/// must still parse successfully or else loading fails.
///
/// # Errors
///
/// Returns an error if `georeferencing`, `colors`, `symbols` or `parts`
/// cannot be parsed.
pub fn read(reader: impl Read) -> Result<Omap> {
    let mut reader = Reader::from_reader(BufReader::new(reader));
    reader.config_mut().expand_empty_elements = true;

    let mut georef = None;
    let mut colors = None;
    let mut symbol_set = None;
    let mut parts_and_objects = None;

    let mut notes = String::new();
    let mut templates = Templates::default();
    let mut view = View::default();

    let mut xml_buf = Vec::new();
    loop {
        match reader.read_event_into(&mut xml_buf)? {
            Event::Decl(dec) => XmlDeclaration::parse(dec)?,
            Event::Start(bytes_start) => match bytes_start.local_name().as_ref() {
                "map" => OmapVersion::parse(&bytes_start)?,
                "notes" => notes = read_text(&mut reader).unwrap_or_default(),
                "georeferencing" => georef = Some(GeoRef::parse(&mut reader, &bytes_start)?),
                "colors" => {
                    colors = Some(colors::read_color_set(&mut reader, &bytes_start)?);
                }
                "symbols" => {
                    if let Some(colors) = &colors {
                        symbol_set = Some(SymbolSet::parse(&mut reader, &bytes_start, &colors.1)?);
                    } else {
                        return Err(Error::SectionOutOfOrder {
                            section: Section::Symbols,
                            required_before: Section::Colors,
                        });
                    }
                }
                "parts" => {
                    if let Some(symbol_set) = &symbol_set {
                        parts_and_objects =
                            Some(MapParts::parse(&mut reader, &bytes_start, symbol_set)?);
                    } else {
                        return Err(Error::SectionOutOfOrder {
                            section: Section::Parts,
                            required_before: Section::Symbols,
                        });
                    }
                }
                "templates" => {
                    templates = Templates::parse(&mut reader, &bytes_start).unwrap_or_default();
                }
                "view" => {
                    view =
                        View::parse(&mut reader, &bytes_start, &mut templates).unwrap_or_default();
                }
                _ => (),
            },
            Event::End(bytes_end) => {
                if bytes_end.local_name().as_ref() == "map" {
                    break;
                }
            }
            Event::Eof => break,
            _ => (),
        }
    }

    let symbol_set = symbol_set.ok_or(Error::MissingRequiredSection(Section::Symbols))?;
    let (parts, objects) =
        parts_and_objects.ok_or(Error::MissingRequiredSection(Section::Parts))?;
    Ok(Omap {
        notes,
        geo_referencing: georef.ok_or(Error::MissingRequiredSection(Section::Georeferencing))?,
        color_set: colors
            .map(|(color_set, _)| color_set)
            .ok_or(Error::MissingRequiredSection(Section::Colors))?,
        symbol_set,
        parts,
        objects,
        templates,
        view,
    })
}

/// Write `map` in the `OpenOrienteering` Mapper XML format.
///
/// The format cannot hold a reference to a removed color or symbol, so
/// the map is written as [`Omap::prune_dangling_references`] would leave
/// it. The map itself is not changed, and is only copied if something
/// dangles.
///
/// Symbols are written in the order the symbol set holds them. Call
/// [`crate::symbols::SymbolSet::sort`] first to write them by
/// [`crate::Code`].
///
/// # Errors
///
/// Returns [`crate::Error::ValidationError`], as [`Error::Domain`], if
/// [`Omap::validate`] fails, as writing would lose what it reports, and an
/// error if the map cannot be serialized or written.
pub fn write(map: &Omap, writer: impl Write) -> Result<()> {
    map.validate().map_err(crate::Error::from)?;
    if !dangles(map) {
        return write_pruned(map, writer);
    }
    let mut pruned = map.clone();
    pruned.prune_dangling_references();
    write_pruned(&pruned, writer)
}

/// Whether anything refers to a removed color or symbol.
fn dangles(map: &Omap) -> bool {
    let live = Live::of(&map.color_set, &map.symbol_set);
    map.color_set.values().any(|color| color.dangles(&live))
        || map.symbol_set.values().any(|symbol| symbol.dangles(&live))
        || map.objects.values().any(|object| object.dangles(&live))
}

/// Writes a map that has no dangling references.
fn write_pruned(map: &Omap, writer: impl Write) -> Result<()> {
    let mut writer = Writer::new(writer);

    XmlDeclaration::write(&mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    OmapVersion::write(&mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;

    write_notes(map.notes.as_str(), &mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;

    map.geo_referencing.write(&mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;

    colors::write_color_set(&map.color_set, &mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    map.symbol_set.write(&mut writer, &map.color_set)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    map.parts
        .write(&mut writer, &map.objects, &map.symbol_set)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    let vis = map.templates.write(&mut writer)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    map.view.write(&mut writer, vis)?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    writer.write_event(Event::End(BytesEnd::new("map")))?;
    writer.get_mut().flush()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use geo_types::Point;

    use super::dangles;
    use crate::{
        Code, Error, Omap, Standard, ValidationError, objects::PointObject, symbols::PointSymbol,
    };

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn dot() -> PointSymbol {
        PointSymbol::new(Code::new(1, 0, 0), "dot")
    }

    #[test]
    fn writing_refuses_a_foreign_reference_until_it_is_pruned() -> TestResult {
        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let foreign = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"))
            .symbol_set
            .add(dot())
            .expect("adds");
        let part = map.parts.first().id();
        let _id = map
            .objects
            .add(part, PointObject::new(Some(foreign), Point::new(1.0, 2.0)));

        assert!(matches!(
            super::write(&map, &mut Vec::new()),
            Err(super::Error::Domain(Error::ValidationError(
                ValidationError::ForeignObjectSymbol { object_index: 0 }
            )))
        ));

        map.prune_dangling_references();
        super::write(&map, &mut Vec::new())?;
        assert_eq!(
            map.objects
                .values()
                .next()
                .and_then(|object| object.symbol()),
            None
        );
        Ok(())
    }

    /// A map with a point object whose symbol was removed, and a removed color
    /// that a symbol used.
    fn dangling_map() -> Omap {
        let mut map = Omap::from_standard(Standard::Isom15000);
        let point = map
            .symbol_set
            .iter_of::<PointSymbol>()
            .next()
            .map(|symbol| symbol.id())
            .expect("the default map contains a point symbol");
        let part = map.parts.first().id();
        let _id = map
            .objects
            .add(part, PointObject::new(Some(point), Point::new(1.0, 2.0)));
        let _removed = map.symbol_set.remove(point);
        let color = map
            .color_set
            .at(0)
            .expect("the default map has a first color")
            .id();
        let _removed = map.color_set.remove(color);
        assert!(dangles(&map));
        map
    }

    #[test]
    fn writing_a_dangling_map_writes_it_as_pruned() -> TestResult {
        let map = dangling_map();
        let mut pruned = map.clone();
        pruned.prune_dangling_references();

        let mut written = Vec::new();
        super::write(&map, &mut written)?;
        let mut expected = Vec::new();
        super::write(&pruned, &mut expected)?;

        assert_eq!(written, expected);
        Ok(())
    }

    #[test]
    fn writing_leaves_the_map_as_it_was() -> TestResult {
        let map = dangling_map();

        super::write(&map, &mut Vec::new())?;

        assert!(dangles(&map), "the map still dangles");
        assert!(
            map.objects
                .values()
                .last()
                .is_some_and(|object| object.symbol().is_some()),
            "the object keeps its handle"
        );
        Ok(())
    }
}

#[cfg(all(test, not(all(target_family = "wasm", target_os = "unknown"))))]
mod file_tests {
    use std::{fs, path::Path};

    use geo_types::Point;

    use crate::objects::PointObject;
    use crate::{Omap, Standard};

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn save_preserves_existing_file_when_serialization_fails() -> TestResult {
        let path = std::env::temp_dir().join(format!(
            "omap-rs-atomic-write-test-{}.omap",
            std::process::id(),
        ));
        fs::write(&path, b"previous map")?;

        let mut map = Omap::new(Standard::Isom10000.scale_denominator());
        let part = map.parts.first().id();
        let _id = map
            .objects
            .add(part, PointObject::new(None, Point::new(3_000_000.0, 0.0)));

        let result = map.save(&path);
        assert!(
            matches!(
                result,
                Err(crate::format::Error::Xml(
                    crate::xml::Error::MapCoordOutOfBounds
                ))
            ),
            "the write error, not a cleanup error: {result:?}"
        );
        assert_eq!(fs::read(&path)?, b"previous map");
        assert!(!temporary_beside(&path)?, "the temporary is removed");
        fs::remove_file(path)?;
        Ok(())
    }

    /// Whether a temporary file [`Omap::save`] writes is left beside `path`,
    /// which is in the temporary directory.
    fn temporary_beside(path: &Path) -> TestResult<bool> {
        let prefix = format!("{}.omap-rs-", path.to_string_lossy());
        for entry in fs::read_dir(std::env::temp_dir())? {
            if entry?.path().to_string_lossy().starts_with(&prefix) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[test]
    fn save_replaces_the_file_and_leaves_no_temporary() -> TestResult {
        let path =
            std::env::temp_dir().join(format!("omap-rs-save-test-{}.omap", std::process::id()));
        fs::write(&path, b"previous map")?;
        let map = Omap::from_standard(Standard::Isom15000);

        map.save(&path)?;

        let read = Omap::open(&path)?;
        assert_eq!(read.symbol_set.len(), map.symbol_set.len());
        assert!(!temporary_beside(&path)?);
        fs::remove_file(path)?;
        Ok(())
    }
}
