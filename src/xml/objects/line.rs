//! Line objects.

use quick_xml::events::{BytesEnd, BytesStart, Event};
use quick_xml::{Reader, Writer};

use super::{
    add_file_coords, parse_file_coords, parse_tags, paths_from_file_coords, write_file_coords,
    write_tags,
};
use crate::objects::{LineObject, ObjectExtras, PatternRotation};
use crate::symbols::{LinePathSymbolId, SymbolSet};
use crate::xml::attrs::try_get_attr_raw;
use crate::xml::{Error, Result, Section};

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

        write_tags(writer, self.tags())?;

        let mut coords = Vec::new();
        for path in self.geometry.iter() {
            add_file_coords(path, &mut coords)?;
        }
        write_file_coords(writer, &coords)?;
        self.pattern_rotation().write(writer)?;
        writer.write_event(Event::End(BytesEnd::new("object")))?;
        Ok(())
    }

    /// Parse a line object through its closing `object` element.
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        symbol: Option<LinePathSymbolId>,
    ) -> Result<Self> {
        let mut extras = ObjectExtras::default();
        let mut pattern_rotation = PatternRotation::default();
        let mut file_coords = Vec::new();
        let mut buf = Vec::new();

        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(start) => match start.local_name().as_ref() {
                    "coords" => {
                        let count = try_get_attr_raw(&start, "count")
                            .ok()
                            .flatten()
                            .unwrap_or(0);
                        file_coords.reserve(count);
                    }
                    "tags" => parse_tags(reader, &mut extras)?,
                    _ => pattern_rotation.parse(&start)?,
                },
                Event::End(end) if end.local_name().as_ref() == "object" => break,
                Event::Text(text) => parse_file_coords(text.as_ref(), &mut file_coords)?,
                Event::Eof => return Err(Error::UnexpectedEof(Section::LineObject)),
                _ => (),
            }
        }

        let mut line = Self {
            extras,
            symbol,
            geometry: paths_from_file_coords(&file_coords).into_iter().collect(),
            pattern_rotation: None,
        };
        line.set_pattern_rotation(pattern_rotation);
        Ok(line)
    }
}

#[cfg(test)]
mod tests {

    use quick_xml::{Reader, Writer, events::Event};

    use super::LineObject;
    use crate::{
        NonNegativeF64,
        objects::{BezierPath, BezierSegment, VertexMarks},
    };

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    #[test]
    fn parsed_line_owns_exact_beziers_and_dash_points() -> TestResult {
        let mut reader = Reader::from_str(
            r#"<object><coords count="4">0 0 33;0 1000;1000 1000;1000 0 32;</coords></object>"#,
        );
        assert!(matches!(reader.read_event()?, Event::Start(_)));

        let line = LineObject::parse(&mut reader, None)?;
        assert!(matches!(
            line.geometry.first().geometry().segments().next(),
            Some(BezierSegment::Bezier(_))
        ));
        assert_eq!(
            line.geometry.first().vertex_marks(),
            [VertexMarks::BOTH, VertexMarks::BOTH]
        );
        assert_eq!(
            line.geometry.first().num_vertices(),
            line.geometry.first().num_segments() + 1
        );

        let flattened = &line.flatten(NonNegativeF64::clamped_from(0.1))?[0];
        assert_eq!(flattened.vertex_marks().len(), flattened.geometry().0.len());
        assert_eq!(flattened.num_vertices(), flattened.num_segments() + 1);
        assert_eq!(flattened.vertex_marks().first(), Some(&VertexMarks::BOTH));
        assert_eq!(flattened.vertex_marks().last(), Some(&VertexMarks::BOTH));

        let mut writer = Writer::new(Vec::new());
        line.write_content(&mut writer, None)?;
        let output = String::from_utf8(writer.into_inner())?;
        assert!(output.contains("0 0 33;0 1000;1000 1000;1000 0 32;"));
        Ok(())
    }

    #[test]
    fn a_line_keeps_its_paths_apart_and_its_pattern() -> TestResult {
        let object = r#"<object type="1"><coords count="5">0 0;1000 0;0 0 18;5 5;7 7 16;</coords><pattern rotation="0.5"><coord x="3" y="4"/></pattern></object>"#;
        let mut reader = Reader::from_str(object);
        reader.config_mut().expand_empty_elements = true;
        assert!(matches!(reader.read_event()?, Event::Start(_)));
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
        let mut reader = Reader::from_str(r#"<object><coords count="1">0 0;</coords></object>"#);
        assert!(matches!(reader.read_event()?, Event::Start(_)));
        let line = LineObject::parse(&mut reader, None)?;

        assert!(line.geometry.is_empty());
        Ok(())
    }
}
