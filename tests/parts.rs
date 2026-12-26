//! Reading and merging map parts.

use omap::geo_types::Point;
use omap::objects::{MapObject, PointObject};
use omap::parts::MapPart;

#[cfg(feature = "xml")]
#[test]
fn parts_after_an_unknown_element_are_read() {
    let mut map = omap::Omap::new(omap::Standard::Isom15000.scale_denominator());
    map.parts.push(MapPart::new("Second"));
    let mut bytes = Vec::new();
    omap::xml::write(&map, &mut bytes).expect("writes");
    let text = String::from_utf8(bytes).expect("utf-8");
    let first_part = text.find("<part ").expect("a part is written");
    let text = format!(
        "{}<unknown><child/></unknown>{}",
        &text[..first_part],
        &text[first_part..]
    );

    let read = omap::xml::read(text.as_bytes()).expect("reads");

    assert_eq!(read.parts.len(), 2);
}

#[test]
fn a_merged_part_comes_last() {
    let part = |name, x| {
        let mut part = MapPart::new(name);
        part.add_object(PointObject::new(None, Point::new(x, 0.)));
        part
    };
    let mut merged = part("a", 0.);

    merged.merge(part("b", 1.));

    assert_eq!(merged.name, "a");
    let places = merged.iter_all_objects().map(|object| match object {
        MapObject::Point(point) => point.geometry.x(),
        other => panic!("not a point: {other:?}"),
    });
    assert_eq!(places.collect::<Vec<_>>(), [0., 1.]);
}
