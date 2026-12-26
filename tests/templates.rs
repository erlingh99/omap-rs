//! Templates: their order around the map, their pass points, and mirroring.

#![cfg(feature = "xml")]

use std::f64::consts::{PI, TAU};

use geo_types::{Coord, Point, coord};
use omap::objects::{MapObject, PointObject, TextGeometry, TextObject};
use omap::templates::{
    ImageTemplate, PassPoint, Template, TemplateCommon, TemplateEntry, TemplateTransform,
    TemplateTransformations, Templates,
};
use omap::{Omap, Standard, UnitF64};

fn image(name: &str) -> TemplateEntry {
    TemplateEntry {
        template: Template::Image(ImageTemplate {
            crs_spec: None,
            common: TemplateCommon {
                is_open: true,
                name: name.to_owned(),
                path: name.into(),
                relpath: name.into(),
                is_georeferenced: false,
                group: None,
                transformations: Some(TemplateTransformations {
                    is_adjusted: false,
                    is_adjustment_dirty: false,
                    active_transform: TemplateTransform::default(),
                    other_transform: TemplateTransform::default(),
                    passpoints: Vec::new(),
                    map_to_template: None,
                    template_to_map: None,
                    template_to_map_other: None,
                }),
            },
        }),
        visibility: Default::default(),
    }
}

fn transformations(entry: &mut TemplateEntry) -> &mut TemplateTransformations {
    entry
        .template
        .common_mut()
        .transformations
        .as_mut()
        .expect("`image` sets them")
}

fn round_trip(map: &Omap) -> Omap {
    let mut bytes = Vec::new();
    omap::xml::write(map, &mut bytes).expect("writes");
    omap::xml::read(bytes.as_slice()).expect("reads back")
}

/// The names back-to-front, with `|` for the map.
fn order(templates: &Templates) -> String {
    let names: Vec<_> = templates
        .iter()
        .map(|entry| entry.template.common().name.as_str())
        .collect();
    let (behind, in_front) = names.split_at(templates.first_in_front());
    format!("{}|{}", behind.concat(), in_front.concat())
}

/// `ab|cd`
fn four() -> Templates {
    let mut templates = Templates::default();
    templates.add_behind_map(image("a"));
    templates.add_behind_map(image("b"));
    templates.add_in_front(image("c"));
    templates.add_in_front(image("d"));
    templates
}

#[test]
fn templates_read_back_in_order_with_their_visibility() {
    let mut map = Omap::from_standard(Standard::Isom15000);
    map.templates = four();
    map.templates
        .get_mut(2)
        .expect("there are four")
        .visibility
        .opacity = UnitF64::clamped_from(0.25);

    let read = round_trip(&map).templates;

    assert_eq!(order(&read), "ab|cd");
    let opacity: Vec<_> = read.iter().map(|e| e.visibility.opacity.get()).collect();
    assert_eq!(opacity, [1., 1., 0.25, 1.]);
}

#[test]
fn inserting_and_removing_leaves_the_others_on_their_side_of_the_map() {
    for (position, expected) in ["xab|cd", "axb|cd", "ab|xcd", "ab|cxd", "ab|cdx"]
        .into_iter()
        .enumerate()
    {
        let mut templates = four();
        templates.insert(position, image("x")).expect("in range");
        assert_eq!(order(&templates), expected);
    }
    for (position, expected) in ["b|cd", "a|cd", "ab|d", "ab|c"].into_iter().enumerate() {
        let mut templates = four();
        assert!(templates.remove(position).is_some());
        assert_eq!(order(&templates), expected);
    }
    assert!(four().insert(5, image("x")).is_err());
    assert!(four().remove(4).is_none());
}

#[test]
fn moving_a_template_leaves_the_others_on_their_side_of_the_map() {
    for (from, to, expected) in [
        (0, 0, "ab|cd"),
        (0, 1, "ba|cd"),
        (0, 2, "b|cad"),
        (0, 3, "b|cda"),
        (3, 0, "dab|c"),
        (3, 1, "adb|c"),
        (3, 2, "ab|dc"),
        (2, 3, "ab|dc"),
    ] {
        let mut templates = four();
        templates.move_to(from, to).expect("in range");
        assert_eq!(order(&templates), expected, "{from} to {to}");
    }
    assert!(four().move_to(0, 4).is_err());
}

#[test]
fn the_map_moves_between_the_templates() {
    let mut templates = four();
    templates.set_first_in_front(3).expect("in range");
    assert_eq!(order(&templates), "abc|d");
    templates.set_first_in_front(4).expect("in range");
    assert_eq!(order(&templates), "abcd|");
    assert!(templates.set_first_in_front(5).is_err());
}

#[test]
fn a_dragged_pass_point_keeps_its_position_but_has_no_error() {
    let mut map = Omap::from_standard(Standard::Isom15000);
    let mut entry = image("a");
    let point = |x, is_calculated| PassPoint {
        src_coord: coord! { x: 1., y: 1. },
        dest_coord: coord! { x: 3., y: 4. },
        calculated_coord: coord! { x: x, y: 0. },
        is_calculated,
    };
    transformations(&mut entry).passpoints =
        vec![point(0., true), point(0., false), point(6., false)];
    map.templates.add_behind_map(entry);

    let mut read = round_trip(&map);

    let points: Vec<_> = transformations(read.templates.get_mut(0).expect("was written"))
        .passpoints
        .iter()
        .map(|point| (point.calculated_coord.x, point.error()))
        .collect();
    assert_eq!(points, [(0., Some(5.)), (0., None), (6., None)]);
}

/// Mapper counts only the open templates to find the first in front of the map.
#[test]
fn closed_templates_are_written_last_and_not_counted() {
    let mut map = Omap::from_standard(Standard::Isom15000);
    map.templates = four();
    let closed = map.templates.get_mut(0).expect("there are four");
    closed.template.common_mut().is_open = false;
    let last = map.templates.get_mut(3).expect("there are four");
    last.visibility.visible = true;

    let read = round_trip(&map).templates;

    assert_eq!(order(&read), "b|cda");
    let visible: Vec<_> = read.iter().map(|e| e.visibility.visible).collect();
    assert_eq!(visible, [false, false, true, false]);
}

/// Where Mapper puts a point of the template, with the y-axes pointing up.
fn apply(transform: &TemplateTransform, point: Coord) -> Coord {
    let (sin, cos) = transform.template_rotation.sin_cos();
    let x = point.x * transform.template_scale.x - point.y * transform.template_shear;
    let y = point.y * transform.template_scale.y - point.x * transform.template_shear;
    transform.template_pos + coord! { x: x * cos - y * sin, y: x * sin + y * cos }
}

#[test]
fn templates_follow_the_map_when_it_is_moved_scaled_mirrored_or_stretched() {
    let (sin, cos) = 0.7_f64.sin_cos();
    type Transform<'a> = (&'a str, bool, &'a dyn Fn(Coord) -> Coord);
    let transforms: [Transform<'_>; 4] = [
        ("scaled", true, &|c| c * 2.),
        ("mirrored", true, &|c| coord! { x: -c.x, y: c.y }),
        ("mirrored in a slanted line, scaled and moved", true, &|c| {
            coord! { x: 2. * (c.x * cos + c.y * sin) + 5., y: 2. * (c.x * sin - c.y * cos) - 3. }
        }),
        (
            "stretched",
            false,
            &|c| coord! { x: 3. * c.x + c.y, y: c.y },
        ),
    ];
    for (name, keeps_angles, transform) in transforms {
        for (scale, shear) in [((0.5, 0.5), 0.), ((0.5, 0.8), 0.), ((0.5, 0.8), 0.2)] {
            let before = TemplateTransform {
                template_pos: coord! { x: 10., y: 20. },
                template_rotation: 0.3,
                template_scale: scale.into(),
                template_shear: shear,
            };
            let mut transformed = image("a");
            transformations(&mut transformed).active_transform = before.clone();
            let mut tried = transformed.clone();

            transformed.template.transform(transform);
            tried
                .template
                .try_transform(|c| Ok::<_, ()>(transform(c)))
                .expect("does not fail");

            for mut entry in [transformed, tried] {
                let after = &transformations(&mut entry).active_transform;
                for point in [coord! { x: 1., y: 0. }, coord! { x: 0., y: 1. }] {
                    let expected = transform(apply(&before, point));
                    let difference = expected - apply(after, point);
                    assert!(
                        difference.x.hypot(difference.y) < 1e-9,
                        "{name}, {scale:?}, shear {shear}: {difference:?}"
                    );
                }
                if shear == 0. && keeps_angles {
                    assert_eq!(after.template_shear, 0., "{name}, {scale:?}");
                }
            }
        }
    }
}

/// An arrow symbol points up at rotation 0. Its mirror image cannot be drawn,
/// but the direction it points in is mirrored.
#[test]
fn mirroring_the_map_mirrors_the_direction_a_point_object_faces() {
    let mirror_x = |c: Coord| coord! { x: -c.x, y: c.y };
    let mirror_y = |c: Coord| coord! { x: c.x, y: -c.y };
    let rotation_after = |mirror: fn(Coord) -> Coord| {
        let mut point = PointObject::new(None, Point::new(1., 2.));
        point.rotation = 0.3;
        let mut object = MapObject::from(point);
        object.transform(mirror);
        match object {
            MapObject::Point(point) => point.rotation.rem_euclid(TAU),
            _ => unreachable!("a point object stays one"),
        }
    };

    assert!((rotation_after(mirror_x) - (TAU - 0.3)).abs() < 1e-9);
    assert!((rotation_after(mirror_y) - (PI - 0.3)).abs() < 1e-9);
}

/// Text that is mirrored runs along the mirrored line, and can still be read.
#[test]
fn mirrored_text_is_not_upside_down() {
    let mirror_x = |c: Coord| coord! { x: -c.x, y: c.y };
    let mirror_y = |c: Coord| coord! { x: c.x, y: -c.y };
    let mirrors: [fn(Coord) -> Coord; 2] = [mirror_x, mirror_y];
    for mirror in mirrors {
        for rotation in [0., 0.3, -1.2, PI - 0.3] {
            let mut text = TextObject::new(None, TextGeometry::SingleAnchor(Coord::zero()), "a");
            text.rotation = rotation;
            text.transform(mirror);
            let turn = (text.rotation + rotation).rem_euclid(TAU);
            assert!(
                turn.min(TAU - turn) < 1e-9,
                "{rotation} became {}",
                text.rotation
            );
        }
    }
}

/// The text covers the mirrored place, so it is on the other side of its anchor.
#[test]
fn mirrored_text_stays_beside_its_anchor() {
    use omap::objects::HorizontalAlign::{Left, Right};
    use omap::objects::VerticalAlign::{Bottom, Top};
    use std::f64::consts::FRAC_PI_2;
    let mirror_x = |c: Coord| coord! { x: -c.x, y: c.y };
    let mirror_y = |c: Coord| coord! { x: c.x, y: -c.y };
    let mirrored = |rotation: f64, mirror: fn(Coord) -> Coord| {
        let anchor = TextGeometry::SingleAnchor(coord! { x: 10., y: 5. });
        let mut text = TextObject::new(None, anchor, "a");
        text.rotation = rotation;
        text.h_align = Left;
        text.v_align = Top;
        text.transform(mirror);
        let quarters = (text.rotation / FRAC_PI_2).round() as i32;
        (quarters.rem_euclid(4), text.h_align, text.v_align)
    };
    assert_eq!(mirrored(0., mirror_x), (0, Right, Top));
    assert_eq!(mirrored(0., mirror_y), (0, Left, Bottom));
    // Up the page, and it still is.
    assert_eq!(mirrored(FRAC_PI_2, mirror_x), (1, Left, Bottom));
    assert_eq!(mirrored(FRAC_PI_2, mirror_y), (1, Right, Top));
    assert_eq!(mirrored(-FRAC_PI_2, mirror_y), (3, Right, Top));

    let turn = |c: Coord| coord! { x: -c.y, y: c.x };
    assert_eq!(mirrored(0., turn), (1, Left, Top), "not mirrored");
}

#[cfg(feature = "serde")]
#[test]
fn templates_with_the_map_out_of_range_are_not_deserialized() {
    let mut templates = Templates::default();
    templates.add_behind_map(image("a"));
    let mut json = serde_json::to_value(&templates).expect("serializes");
    let read = |json: &serde_json::Value| serde_json::from_value::<Templates>(json.clone());
    assert_eq!(read(&json).expect("is valid").first_in_front(), 1);
    json["first_in_front"] = 2.into();
    assert!(read(&json).is_err());
}
