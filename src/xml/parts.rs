//! The `<parts>` section: map parts and their objects.

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::Collection;
use crate::objects::{MapObject, MapObjects};
use crate::parts::{MapPart, MapPartId, MapParts};
use crate::symbols::SymbolSet;
use crate::xml::attrs::{try_get_attr, try_get_attr_raw};
use crate::xml::objects::geometry_is_empty;
use crate::xml::{Error, Result, Section};

impl MapPart {
    /// Reads a `part` element and its objects. Objects without geometry are
    /// skipped.
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        element: &BytesStart<'_>,
        symbol_set: &SymbolSet,
    ) -> Result<(Self, Vec<MapObject>)> {
        let name = try_get_attr(element, "name")
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut objects = Vec::new();

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(bytes_start) => {
                    if matches!(bytes_start.local_name().as_ref(), "object") {
                        let object = MapObject::parse(reader, &bytes_start, symbol_set, false)?;
                        if !geometry_is_empty(&object) {
                            objects.push(object);
                        }
                    }
                }
                Event::End(bytes_end) => {
                    if matches!(bytes_end.local_name().as_ref(), "part") {
                        break;
                    }
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::MapPart));
                }
                _ => (),
            }
        }
        Ok((Self { name }, objects))
    }

    /// Writes this part with `objects`, except those without geometry.
    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        objects: &[&MapObject],
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        let objects: Vec<_> = objects
            .iter()
            .filter(|object| !geometry_is_empty(object))
            .collect();

        writer.write_event(Event::Start(
            BytesStart::new("part").with_attributes([("name", self.name.as_str())]),
        ))?;
        writer.write_event(Event::Start(
            BytesStart::new("objects")
                .with_attributes([("count", objects.len().to_string().as_str())]),
        ))?;
        writer.get_mut().write_all(b"\n")?;
        for object in objects {
            object.write(writer, symbol_set)?;
            writer.get_mut().write_all(b"\n")?;
        }
        writer.write_event(Event::End(BytesEnd::new("objects")))?;
        writer.write_event(Event::End(BytesEnd::new("part")))?;
        Ok(())
    }
}

impl MapParts {
    /// Writes the parts and their objects. Objects in missing parts are left
    /// out.
    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        objects: &MapObjects,
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        let mut by_part: Vec<Vec<&MapObject>> = vec![Vec::new(); self.len()];
        for placed in objects.placed() {
            if let Some(position) = self.position(placed.part) {
                by_part[position].push(&placed.object);
            }
        }

        let current = self.position(self.current).unwrap_or_default();
        writer.write_event(Event::Start(BytesStart::new("parts").with_attributes([
            ("count", self.len().to_string().as_str()),
            ("current", current.to_string().as_str()),
        ])))?;
        writer.get_mut().write_all(b"\n")?;

        for (part, objects) in self.parts.values().zip(by_part) {
            part.write(writer, &objects, symbol_set)?;
            writer.get_mut().write_all(b"\n")?;
        }

        writer.write_event(Event::End(BytesEnd::new("parts")))?;
        Ok(())
    }

    /// Read the parts and their objects. A missing or unreadable current
    /// part reads as the first.
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        start: &BytesStart<'_>,
        symbol_set: &SymbolSet,
    ) -> Result<(Self, MapObjects)> {
        let current_position: usize = try_get_attr_raw(start, "current")
            .ok()
            .flatten()
            .unwrap_or_default();
        let mut parts = Collection::<MapPartId>::new();
        let mut objects = MapObjects::new();

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(bytes_start) => {
                    if matches!(bytes_start.local_name().as_ref(), "part") {
                        let (part, part_objects) =
                            MapPart::parse(reader, &bytes_start, symbol_set)?;
                        let id = parts.push(part);
                        for object in part_objects {
                            objects.add(id, object);
                        }
                    }
                }
                Event::End(bytes_end) if bytes_end.local_name().as_ref() == "parts" => break,
                Event::Eof => {
                    return Err(Error::UnexpectedEof(Section::Parts));
                }
                _ => (),
            }
        }

        // Mapper always writes a part. Read a file without one as one empty part.
        let Some(first) = parts.at(0).map(|part| part.id()) else {
            return Ok((Self::new(), objects));
        };
        let current = parts.at(current_position).map_or(first, |part| part.id());
        Ok((Self { parts, current }, objects))
    }
}

#[cfg(test)]
mod tests {
    use super::MapPart;
    use crate::{
        objects::{LineObject, MapObject, MapObjects},
        parts::MapParts,
        symbols::SymbolSet,
    };
    use geo_types::{LineString, coord};
    use quick_xml::{Reader, Writer, events::Event};

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn empty_symbols() -> SymbolSet {
        SymbolSet::new("test")
    }

    #[test]
    fn parsed_objects_without_geometry_are_ignored() -> TestResult {
        let mut reader = Reader::from_str(
            r#"<part name="Map"><objects count="1"><object type="1"><coords count="0"></coords></object></objects></part>"#,
        );
        let Event::Start(start) = reader.read_event()? else {
            panic!("expected part start");
        };
        let (part, objects) = MapPart::parse(&mut reader, &start, &empty_symbols())?;

        assert_eq!(part.name, "Map");
        assert!(objects.is_empty());
        Ok(())
    }

    #[test]
    fn empty_objects_are_retained_in_memory_and_skipped_on_write() -> TestResult {
        let parts = MapParts::new();
        let part = parts.first().id();
        let mut objects = MapObjects::new();
        let _id = objects.add(part, LineObject::new(None, LineString::new(Vec::new())));
        let line = objects.add(
            part,
            LineObject::new(
                None,
                LineString::new(vec![coord! { x: 0., y: 0. }, coord! { x: 1., y: 0. }]),
            ),
        );
        let Some(MapObject::Line(line)) = objects.get_mut(line) else {
            panic!("expected line object");
        };
        line.geometry = crate::objects::BezierPath::empty();
        assert_eq!(objects.len(), 2);

        let mut writer = Writer::new(Vec::new());
        let all: Vec<_> = objects.values().collect();
        MapPart::new("Map").write(&mut writer, &all, &empty_symbols())?;
        let output = String::from_utf8(writer.into_inner())?;

        assert!(output.contains(r#"<objects count="0">"#));
        assert!(!output.contains("<object "));
        Ok(())
    }
}
