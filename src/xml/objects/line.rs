//! Line objects.

use quick_xml::Writer;

use super::{parse_path_object, write_path_object};
use crate::objects::{LineObject, PatternRotation};
use crate::symbols::LinePathSymbolId;
use crate::xml::Result;
use crate::xml::reader::XmlReader;

impl LineObject {
    /// Writes the object. Only one in the map names its `symbol`.
    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol: Option<i32>,
    ) -> Result<()> {
        write_path_object(
            writer,
            symbol,
            &self.extras.tags,
            self.geometry.iter(),
            // Mapper writes one for lines too, where it has no effect.
            &PatternRotation::default(),
        )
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
        line.write(&mut writer, None)?;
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
