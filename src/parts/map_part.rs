use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};

use crate::objects::MapObject;
use crate::symbols::SymbolSet;
use crate::utils::try_get_attr;
use crate::{Error, OmapSection, Result};

/// A map part (layer). Its objects are in [`crate::Omap::objects`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MapPart {
    /// The name of this map part.
    pub name: String,
}

impl MapPart {
    /// Create a new empty map part with the given name.
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }

    /// Reads a `part` element and its objects. Objects without geometry are
    /// skipped.
    pub(super) fn parse<R: std::io::BufRead>(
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
                        if !object.geometry_is_empty() {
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
                    return Err(Error::UnexpectedEof(OmapSection::MapPart));
                }
                _ => (),
            }
        }
        Ok((Self { name }, objects))
    }

    /// Writes this part with `objects`, except those without geometry.
    pub(super) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        objects: &[&MapObject],
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        let objects: Vec<_> = objects
            .iter()
            .filter(|object| !object.geometry_is_empty())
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

#[cfg(test)]
mod tests {
    use geo_types::{LineString, coord};
    use quick_xml::{Reader, Writer, events::Event};

    use super::MapPart;
    use crate::{
        Result,
        objects::{LineObject, MapObject, MapObjects},
        parts::MapParts,
        symbols::SymbolSet,
    };

    fn empty_symbols() -> SymbolSet {
        SymbolSet::new("test")
    }

    #[test]
    fn parsed_objects_without_geometry_are_ignored() -> Result<()> {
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
    fn empty_objects_are_retained_in_memory_and_skipped_on_write() -> Result<()> {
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
