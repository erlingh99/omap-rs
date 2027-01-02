//! Reprojecting keeps objects in place on the ground; assigning a new
//! georeferencing keeps them in place on paper.

use std::num::NonZeroU32;

use geo_types::{Coord, Point};
use omap::Omap;
use omap::geo_referencing::GeoRef;
use omap::objects::{MapObject, PointObject};

const SCALE: NonZeroU32 = NonZeroU32::new(10_000).expect("nonzero");

/// A map with one point object at `(10, 20)` mm on paper.
fn map() -> Omap {
    let mut map = Omap::new(SCALE);
    map.geo_referencing.projected_ref_point = Coord {
        x: 500_000.,
        y: 6_000_000.,
    };
    map.add_object(
        map.parts.first().id(),
        PointObject::new(None, Point::new(10., 20.)),
    )
    .expect("the part is in the map");
    map
}

fn on_paper(map: &Omap) -> Coord {
    match map
        .objects
        .values()
        .next()
        .expect("the map holds an object")
    {
        MapObject::Point(point) => point.geometry.0,
        _ => unreachable!("the map holds a point"),
    }
}

fn on_ground(map: &Omap) -> Coord {
    map.geo_referencing
        .create_transform()
        .to_projected(on_paper(map))
}

fn moved(georef: &GeoRef) -> GeoRef {
    let mut moved = georef.clone();
    moved.projected_ref_point.x += 250.;
    moved.projected_ref_point.y -= 100.;
    moved
}

fn close(a: Coord, b: Coord) -> bool {
    (a.x - b.x).abs() < 1e-6 && (a.y - b.y).abs() < 1e-6
}

#[test]
fn reproject_keeps_objects_on_the_ground() {
    let mut map = map();
    let ground = on_ground(&map);
    let new = moved(&map.geo_referencing);

    map.reproject(new.clone()).expect("same CRS");

    assert_eq!(
        map.geo_referencing.projected_ref_point,
        new.projected_ref_point
    );
    assert!(close(on_ground(&map), ground));
    assert!(!close(on_paper(&map), Coord { x: 10., y: 20. }));
}

/// The whole map, as after an update of magnetic north, or objects alone.
#[test]
fn only_what_is_rotatable_turns() {
    use omap::Code;
    use omap::objects::{TextGeometry, TextObject};
    use omap::symbols::{PointSymbol, TextSymbol};

    let mut map = map();
    let part = map.parts.first().id();
    for is_rotatable in [true, false] {
        let point = PointSymbol::new(Code::default(), "").with_rotatable(is_rotatable);
        let point = map.symbol_set.add(point);
        let text = TextSymbol::new(Code::default(), "").with_rotatable(is_rotatable);
        let text = map.symbol_set.add(text);
        map.add_object(part, PointObject::new(Some(point), Point::new(1., 2.)))
            .expect("the part is in the map");
        let anchor = TextGeometry::SingleAnchor(Coord { x: 3., y: 4. });
        let mut text = TextObject::new(Some(text), anchor, "name");
        text.rotation = 0.5;
        map.add_object(part, text).expect("the part is in the map");
    }
    let mut new = map.geo_referencing.clone();
    new.declination_deg += 1.;

    let mut whole = map.clone();
    whole.reproject(new).expect("same CRS");
    let degree = 1_f64.to_radians();
    let (sin, cos) = degree.sin_cos();
    for object in map.objects.values_mut() {
        object.transform_with_symbol(&map.symbol_set, |Coord { x, y }| Coord {
            x: cos * x - sin * y,
            y: sin * x + cos * y,
        });
    }

    for map in [whole, map] {
        let turned = map.objects.values().map(|object| match object {
            MapObject::Point(point) => point.rotation.abs(),
            MapObject::Text(text) => (text.rotation - 0.5).abs(),
            _ => unreachable!("the map holds points and texts"),
        });
        for (turned, expected) in turned.zip([degree, degree, degree, 0., 0.]) {
            let is_close = (turned - expected).abs() < 1e-6;
            assert!(is_close, "{turned} is not {expected}");
        }
    }
}

#[test]
fn assigning_a_georeferencing_keeps_objects_on_paper() {
    let mut map = map();
    let ground = on_ground(&map);

    map.geo_referencing = moved(&map.geo_referencing);

    assert_eq!(on_paper(&map), Coord { x: 10., y: 20. });
    assert!(!close(on_ground(&map), ground));
}

#[cfg(not(feature = "geo_ref"))]
#[test]
fn reprojecting_to_another_crs_needs_geo_ref_and_changes_nothing() {
    let mut map = map();
    let before = map.geo_referencing.clone();
    let mut other = moved(&before);
    other.crs_type = omap::geo_referencing::CrsType::Epsg(25832);

    let result = map.reproject(other);

    assert!(matches!(
        result,
        Err(omap::Error::CannotGetTransformBetweenDifferentGeoRef)
    ));
    assert_eq!(
        map.geo_referencing.projected_ref_point,
        before.projected_ref_point
    );
    assert_eq!(map.geo_referencing.crs_type, before.crs_type);
    assert_eq!(on_paper(&map), Coord { x: 10., y: 20. });
}
