//! Line objects.

use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, Event};

use super::{add_file_coords, parse_path_object, write_file_coords, write_tags};
use crate::objects::{LineObject, PatternRotation};
use crate::symbols::{LinePathSymbolId, SymbolSet};
use crate::xml::Result;
use crate::xml::reader::XmlReader;

impl LineObject {
    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        let index = symbol_set.file_index(self.symbol);

        self.write_content(writer, Some(index))
    }

    /// Write a full object element for use inside a point symbol.
    pub(in crate::xml) fn write_as_element<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
    ) -> Result<()> {
        self.write_content(writer, None)
    }

    pub(super) fn write_content<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_index: Option<i32>,
    ) -> Result<()> {
        let mut start = BytesStart::new("object").with_attributes([("type", "1")]);
        if let Some(symbol_index) = symbol_index {
            start.push_attribute(("symbol", symbol_index.to_string().as_str()));
        }
        writer.write_event(Event::Start(start))?;

        write_tags(writer, &self.extras.tags)?;

        let mut coords = Vec::new();
        for path in self.geometry.iter() {
            add_file_coords(path, &mut coords)?;
        }
        write_file_coords(writer, &coords)?;
        // Mapper writes one for lines too, where it has no effect.
        PatternRotation::default().write(writer)?;
        writer.write_event(Event::End(BytesEnd::new("object")))?;
        Ok(())
    }

    /// Parse a line object through its closing `object` element.
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut XmlReader<R>,
        symbol: Option<LinePathSymbolId>,
    ) -> Result<Self> {
        // Lines have a pattern in the file too, where it has no effect.
        let (extras, paths, _pattern) = parse_path_object(reader)?;
        Ok(Self {
            extras,
            symbol,
            geometry: paths.into_iter().collect(),
        })
    }
}

#[cfg(test)]
mod tests {

    use quick_xml::Writer;

    use super::LineObject;
    use crate::{objects::BezierPath, xml::reader::XmlReader};

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn a_line_keeps_its_paths_apart() -> TestResult {
        let object = r#"<object type="1"><coords count="5">0 0;1000 0;0 0 18;5 5;7 7 16;</coords><pattern rotation="0"><coord x="0" y="0"/></pattern></object>"#;
        let (mut reader, _) = XmlReader::open(object.as_bytes())?;
        let line = LineObject::parse(&mut reader, None)?;

        let closed: Vec<_> = line.geometry.iter().map(BezierPath::is_closed).collect();
        assert_eq!(closed, [true, false]);
        let mut writer = Writer::new(Vec::new());
        line.write_content(&mut writer, None)?;
        assert_eq!(String::from_utf8(writer.into_inner())?, object);
        Ok(())
    }

    #[test]
    fn a_path_of_a_single_point_is_left_out() -> TestResult {
        let (mut reader, _) =
            XmlReader::open(r#"<object><coords count="1">0 0;</coords></object>"#.as_bytes())?;
        let line = LineObject::parse(&mut reader, None)?;

        assert!(line.geometry.is_empty());
        Ok(())
    }
}
