//! The `<object>` element, whichever kind it holds.

use crate::objects::{
    AreaObject, HorizontalAlign, LineObject, MapObject, ObjectKind, PointObject, TextObject,
    VerticalAlign,
};
use crate::symbols::{
    AreaPathSymbolId, LinePathSymbolId, PointSymbolId, Symbol, SymbolId, SymbolSet, TextSymbolId,
};
use crate::xml::attrs::parse_attr_raw;
use crate::xml::{Error, Result};
use quick_xml::events::BytesStart;
use quick_xml::{Reader, Writer};

/// Narrows the symbol of an object read from a file to the kind the object
/// needs.
fn narrow<I: crate::Handle<Item = Symbol>>(
    symbol: Option<crate::Entry<'_, SymbolId, Symbol>>,
    object: ObjectKind,
) -> Result<Option<I>> {
    symbol
        .map(|symbol| {
            symbol.narrow().ok_or(Error::SymbolKindMismatch {
                object,
                found: symbol.kind(),
            })
        })
        .transpose()
}

impl MapObject {
    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_set: &SymbolSet,
    ) -> Result<()> {
        if super::geometry_is_empty(self) {
            return Ok(());
        }

        match self {
            Self::Point(point_object) => point_object.write(writer, symbol_set)?,
            Self::Line(line_object) => line_object.write(writer, symbol_set)?,
            Self::Area(area_object) => area_object.write(writer, symbol_set)?,
            Self::Text(text_object) => text_object.write(writer, symbol_set)?,
        }
        Ok(())
    }
}

impl MapObject {
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        bytes_start: &BytesStart<'_>,
        symbol_set: &SymbolSet,
        is_line_element: bool,
    ) -> Result<Self> {
        let mut object_type = None;
        let mut symbol_id = None;
        let mut rotation = 0.;
        let mut h_align = HorizontalAlign::default();
        let mut v_align = VerticalAlign::default();

        for attr in bytes_start.attributes().filter_map(Result::ok) {
            match attr.key.local_name().as_ref() {
                "type" => match attr.value.as_ref() {
                    "0" => object_type = Some(ObjectKind::Point),
                    "1" => object_type = Some(ObjectKind::Area),
                    "4" => object_type = Some(ObjectKind::Text),
                    _ => (),
                },
                "symbol" => symbol_id = parse_attr_raw::<i32>(attr.value).ok(),
                "rotation" => rotation = parse_attr_raw(attr.value).unwrap_or(rotation),
                "h_align" => h_align = parse_attr_raw(attr.value).unwrap_or(h_align),
                "v_align" => v_align = parse_attr_raw(attr.value).unwrap_or(v_align),
                _ => (),
            }
        }

        let Some(mut object_type) = object_type else {
            return Err(Error::MissingObjectType);
        };

        if is_line_element {
            object_type = ObjectKind::Line;
        }

        // An inline element symbol, or the format's -1, both mean `None`.
        let symbol = if let Some(sid) = symbol_id
            && sid >= 0
        {
            Some(
                symbol_set
                    .at(usize::try_from(sid)?)
                    .ok_or(Error::UnknownObjectSymbolId(sid))?,
            )
        } else {
            None
        };

        // Mapper does not distinguish area from line objects; the symbol does.
        if object_type == ObjectKind::Area
            && symbol.is_some_and(|symbol| symbol.narrow::<LinePathSymbolId>().is_some())
        {
            object_type = ObjectKind::Line;
        }

        match object_type {
            ObjectKind::Point => Ok(Self::Point(PointObject::parse(
                reader,
                narrow::<PointSymbolId>(symbol, ObjectKind::Point)?,
                rotation,
            )?)),
            ObjectKind::Line => Ok(Self::Line(LineObject::parse(
                reader,
                narrow::<LinePathSymbolId>(symbol, ObjectKind::Line)?,
            )?)),
            // Areas get their rotation from the pattern rotation.
            ObjectKind::Area => Ok(Self::Area(AreaObject::parse(
                reader,
                narrow::<AreaPathSymbolId>(symbol, ObjectKind::Area)?,
            )?)),
            ObjectKind::Text => Ok(Self::Text(TextObject::parse(
                reader,
                narrow::<TextSymbolId>(symbol, ObjectKind::Text)?,
                h_align,
                v_align,
                rotation,
            )?)),
        }
    }
}

#[cfg(test)]
mod tests {

    use super::MapObject;

    /// An object with a symbol of the wrong kind is refused.
    #[test]
    fn reading_a_point_object_with_a_line_symbol_names_both_kinds() {
        use crate::symbols::{LineSymbol, SymbolKind, SymbolSet};
        use crate::xml::Error;
        use crate::{Code, objects::ObjectKind};

        let mut symbol_set = SymbolSet::new("test");
        let _line = symbol_set
            .add(LineSymbol::new(Code::new(101, 0, 0), "line"))
            .expect("adds");
        let mut reader = quick_xml::Reader::from_str(
            r#"<object type="0" symbol="0"><coords count="1">0 0;</coords></object>"#,
        );
        let quick_xml::events::Event::Start(start) = reader.read_event().expect("reads") else {
            panic!("expected an object start");
        };

        let result = MapObject::parse(&mut reader, &start, &symbol_set, false);

        assert!(matches!(
            result,
            Err(Error::SymbolKindMismatch {
                object: ObjectKind::Point,
                found: SymbolKind::Line,
            })
        ));
    }
}
