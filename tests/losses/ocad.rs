use geo_types::coord;
use omap::colors::{Cmyk, MixedColor, MixedColorValues, Source, SymbolColor};
use omap::symbols::{
    AreaSymbol, BorderDash, BorderStyle, CapStyle, ClippingOption, CombinedLineSymbol, DashStyle,
    DashSymbol, FillPattern, FramingMode, GroupDashes, JoinStyle, LineSymbol, LineSymbolBorder,
    MidSymbol, MidSymbolPlacement, PointSymbol, PublicOrPrivateSymbol, ShadowFraming, Symbol,
    TextSymbol,
};
use omap::templates::{
    AdjustmentState, ImageTemplate, Template, TemplateCommon, TemplateEntry, TemplateTransform,
    TemplateTransformations,
};
use omap::{Code, Omap, ocd};

use crate::{assert_warns, code, empty_map, mm, symbol_through, through};

/// An empty map with one color. It is not of any ink, as those are read as
/// colors of their own, and handles would change.
fn map() -> (Omap, SymbolColor) {
    let mut map = empty_map();
    let mut black = MixedColor::new("Black", Vec::new());
    let cmyk = Cmyk::new(0., 0., 0., 1.).expect("is CMYK");
    black.values = MixedColorValues::RgbFromCmyk {
        cmyk: Source::Given(cmyk),
    };
    let black = map.color_set.push(black);
    (map, SymbolColor::Color(black))
}

/// Asserts that `symbol` comes through OCAD whole.
#[track_caller]
fn assert_kept(symbol: impl Into<Symbol>, map: &Omap) {
    let symbol = symbol.into();
    let (read, warnings) = symbol_through("ocd", symbol.clone(), map);
    assert_warns(&warnings, &[]);
    assert_eq!(format!("{read:?}"), format!("{symbol:?}"));
}

fn line_through_ocad(line: LineSymbol, map: &Omap) -> (LineSymbol, Vec<String>) {
    match symbol_through("ocd", line, map) {
        (Symbol::Line(line), warnings) => (*line, warnings),
        (other, _) => panic!("not a line: {other:?}"),
    }
}

fn area_through_ocad(area: AreaSymbol, map: &Omap) -> (AreaSymbol, Vec<String>) {
    match symbol_through("ocd", area, map) {
        (Symbol::Area(area), warnings) => (*area, warnings),
        (other, _) => panic!("not an area: {other:?}"),
    }
}

fn dashes(length: f64, gap: f64) -> DashStyle {
    DashStyle::Dashed {
        dash_length: mm(length),
        break_length: mm(gap),
        dash_group: GroupDashes::default(),
    }
}

/// Pairs of dashes.
fn pairs() -> DashStyle {
    DashStyle::Dashed {
        dash_length: mm(3.),
        break_length: mm(1.),
        dash_group: GroupDashes::Grouped {
            dashes_in_group: 2,
            in_group_break_length: mm(0.5),
        },
    }
}

fn border(color: SymbolColor, dashed: Option<(f64, f64)>) -> LineSymbolBorder {
    LineSymbolBorder {
        color,
        width: mm(0.2),
        shift: mm(0.1),
        dashed: dashed.map(|(length, gap)| BorderDash {
            dash_length: mm(length),
            break_length: mm(gap),
        }),
    }
}

fn bordered(color: SymbolColor, border: BorderStyle) -> LineSymbol {
    LineSymbol::new(code(), "bordered")
        .with_color(color)
        .with_line_width(mm(1.))
        .with_border(border)
}

/// The dash length and gap of the line and of its left and right borders.
fn all_dashes(line: &LineSymbol) -> [Option<(f64, f64)>; 3] {
    let own = match &line.dash_style {
        DashStyle::Dashed {
            dash_length,
            break_length,
            ..
        } => Some((dash_length.get(), break_length.get())),
        DashStyle::NotDashed { .. } => None,
    };
    let of = |border: &LineSymbolBorder| {
        let dash = border.dashed.as_ref()?;
        Some((dash.dash_length.get(), dash.break_length.get()))
    };
    match line.border.as_ref().expect("has borders") {
        BorderStyle::SymmetricBorder { both } => [own, of(both), of(both)],
        BorderStyle::AsymmetricBorder { left, right } => [own, of(left), of(right)],
    }
}

/// As in Mapper, the borders of a dashed line follow its dashes.
#[test]
fn a_dashed_line_with_borders_stays_dashed() {
    let (map, black) = map();
    let both = border(black, None);
    let line =
        bordered(black, BorderStyle::SymmetricBorder { both }).with_dash_style(dashes(3., 1.));
    let (read, warnings) = line_through_ocad(line, &map);
    assert_warns(&warnings, &[]);
    assert_eq!(all_dashes(&read), [Some((3., 1.)); 3]);
}

#[test]
fn borders_that_draw_nothing_do_not_hide_the_dashes() {
    let (map, black) = map();
    let both = border(SymbolColor::NoColor, None);
    let line =
        bordered(black, BorderStyle::SymmetricBorder { both }).with_dash_style(dashes(3., 1.));
    let (read, warnings) = line_through_ocad(line, &map);
    assert_warns(&warnings, &[]);
    assert!(matches!(
        read.dash_style,
        DashStyle::Dashed { dash_length, .. } if dash_length == mm(3.)
    ));
}

#[test]
fn dashes_that_differ_are_reported() {
    let (map, black) = map();
    let both = border(black, Some((2., 0.5)));
    let line =
        bordered(black, BorderStyle::SymmetricBorder { both }).with_dash_style(dashes(3., 1.));
    let (read, warnings) = line_through_ocad(line, &map);
    assert_warns(&warnings, &["dashes of a line and its borders differ"]);
    assert_eq!(all_dashes(&read), [Some((2., 0.5)); 3]);

    let sides = BorderStyle::AsymmetricBorder {
        left: border(black, Some((2., 0.5))),
        right: border(black, Some((5., 1.))),
    };
    let (read, warnings) = line_through_ocad(bordered(black, sides), &map);
    assert_warns(&warnings, &["dashes of a line and its borders differ"]);
    assert_eq!(all_dashes(&read), [None, Some((2., 0.5)), Some((2., 0.5))]);

    let right = BorderStyle::AsymmetricBorder {
        left: border(black, None),
        right: border(black, Some((5., 1.))),
    };
    let (_, warnings) = line_through_ocad(bordered(black, right), &map);
    assert_warns(&warnings, &["dashed right border alone"]);
}

#[test]
fn caps_and_groups_of_a_line_with_borders_are_reported() {
    let (map, black) = map();
    let both = border(black, None);
    let line = bordered(black, BorderStyle::SymmetricBorder { both })
        .with_cap_style(CapStyle::Round)
        .with_join_style(JoinStyle::Round)
        .with_dash_style(pairs());
    let (_, warnings) = line_through_ocad(line, &map);
    assert_warns(
        &warnings,
        &["flat caps and miter joins", "groups of dashes"],
    );
}

#[test]
fn caps_that_ocad_lacks_are_reported() {
    let (mut map, black) = map();
    let line = |width| {
        LineSymbol::new(code(), "line")
            .with_color(black)
            .with_line_width(mm(width))
            .with_cap_style(CapStyle::Square)
    };
    let caps = "line's caps and joins";
    assert_warns(&line_through_ocad(line(1.), &map).1, &[caps]);
    let framed = CombinedLineSymbol::new(code(), "framed");
    let framed = map.symbol_set.add_combined_line_symbol(framed);
    for width in [1., 2.] {
        let part = PublicOrPrivateSymbol::Private(line(width));
        let added = map.symbol_set.add_line_component(framed, part);
        added.expect("is no cycle");
    }
    assert_warns(&through("ocd", &map).1, &[caps, "framing's caps and joins"]);
}

fn dot(color: SymbolColor, radius: f64) -> PointSymbol {
    let mut dot = PointSymbol::new(Code::default(), "");
    dot.inner_color = color;
    dot.inner_radius = mm(radius);
    dot
}

/// `symbol` in the middle of the gaps.
fn in_gaps(symbol: PointSymbol) -> MidSymbol {
    MidSymbol {
        mid_symbols_per_spot: 1,
        mid_symbol_distance: mm(0.),
        minimum_mid_symbol_count: 0,
        minimum_mid_symbol_count_when_closed: 0,
        show_at_least_one_mid_symbol: true,
        mid_symbol_placement: MidSymbolPlacement::CenterOfGap,
        mid_symbol: symbol,
    }
}

#[test]
fn the_least_number_of_mid_symbols_is_kept() {
    let (map, black) = map();
    let line = |show_at_least_one, minimum_count, minimum_count_when_closed| {
        LineSymbol::new(code(), "line").with_mid_symbol(MidSymbol {
            show_at_least_one_mid_symbol: show_at_least_one,
            minimum_mid_symbol_count: minimum_count,
            minimum_mid_symbol_count_when_closed: minimum_count_when_closed,
            ..in_gaps(dot(black, 0.2))
        })
    };
    assert_kept(line(false, 0, 0), &map);
    assert_kept(line(true, 0, 0), &map);
    assert_kept(line(true, 3, 3), &map);

    let (_, warnings) = line_through_ocad(line(true, 2, 1), &map);
    assert_warns(&warnings, &["least number of mid symbols"]);
}

#[test]
fn mid_symbols_moved_off_groups_of_dashes_are_reported() {
    let (map, black) = map();
    let line = LineSymbol::new(code(), "line")
        .with_color(black)
        .with_line_width(mm(0.3))
        .with_dash_style(pairs());
    let at = |placement| {
        line.clone().with_mid_symbol(MidSymbol {
            mid_symbol_placement: placement,
            ..in_gaps(dot(black, 0.2))
        })
    };
    let in_gaps = at(MidSymbolPlacement::CenterOfGap);
    assert_warns(&line_through_ocad(in_gaps, &map).1, &[]);
    let in_dashes = at(MidSymbolPlacement::CenterOfDashGroup);
    assert_warns(
        &line_through_ocad(in_dashes, &map).1,
        &["moved to the gaps"],
    );
}

#[test]
fn a_dash_symbol_that_changes_at_the_ends_is_reported() {
    let (map, black) = map();
    let line = |suppress_dash_symbol_at_ends| {
        LineSymbol::new(code(), "line").with_dash_symbol(DashSymbol {
            suppress_dash_symbol_at_ends,
            scale_dash_symbol: true,
            dash_symbol: dot(black, 0.2),
        })
    };
    let ends = |line: LineSymbol| {
        line.with_start_symbol(dot(black, 0.1))
            .with_end_symbol(dot(black, 0.1))
    };
    let warnings = |line| {
        let mut map = map.clone();
        let _id = map.symbol_set.add_line_symbol(line);
        let warnings = ocd::write(&map, Vec::new()).expect("writes");
        warnings.iter().map(ToString::to_string).collect::<Vec<_>>()
    };
    assert_warns(&warnings(line(false)), &[]);
    assert_warns(&warnings(ends(line(true))), &[]);
    assert_warns(&warnings(line(true)), &["drawn at the line ends too"]);
    assert_warns(&warnings(ends(line(false))), &["left out at the line ends"]);
}

/// It draws the same as a dot.
#[test]
fn a_ring_without_a_hole_is_kept_as_a_dot() {
    let (map, black) = map();
    let mut ring = PointSymbol::new(code(), "ring");
    ring.outer_color = black;
    ring.outer_width = mm(0.5);
    let (read, warnings) = symbol_through("ocd", ring, &map);
    assert_warns(&warnings, &[]);
    let Symbol::Point(read) = read else {
        panic!("not a point: {read:?}");
    };
    assert_ne!(read.inner_color, SymbolColor::NoColor);
    assert_eq!(read.inner_radius, mm(0.5));
}

fn hatch(color: SymbolColor, line_offset: f64, angle: f64) -> FillPattern {
    FillPattern::LinePattern {
        angle,
        line_spacing: mm(1.),
        line_offset: mm(line_offset),
        line_color: color,
        line_width: mm(0.1),
        rotatable: true,
    }
}

#[test]
fn a_hatch_that_draws_nothing_does_not_hide_the_next() {
    let (map, black) = map();
    let area = AreaSymbol::new(code(), "area")
        .with_pattern(hatch(SymbolColor::NoColor, 0., 0.))
        .with_pattern(hatch(black, 0., 1.));
    let (read, warnings) = area_through_ocad(area, &map);
    assert_warns(&warnings, &[]);
    assert!(matches!(
        read.patterns.as_slice(),
        [FillPattern::LinePattern { angle, .. }] if (angle - 1.).abs() < 0.001
    ));
}

#[test]
fn the_offset_of_any_hatch_is_reported() {
    let (map, black) = map();
    let area = AreaSymbol::new(code(), "area")
        .with_pattern(hatch(black, 0., 0.))
        .with_pattern(hatch(black, 0.5, 1.));
    assert_warns(&area_through_ocad(area, &map).1, &["hatch's offset"]);
}

#[test]
fn patterns_that_do_not_fit_are_reported() {
    let (map, black) = map();
    let warnings = |patterns: Vec<FillPattern>| {
        let mut area = AreaSymbol::new(code(), "area");
        area.patterns = patterns;
        area_through_ocad(area, &map).1
    };
    let mut wider = hatch(black, 0., 1.);
    if let FillPattern::LinePattern { line_spacing, .. } = &mut wider {
        *line_spacing = mm(2.);
    }
    assert_warns(
        &warnings(vec![hatch(black, 0., 0.), wider]),
        &["unlike the first"],
    );
    let three = [0., 1., 2.].map(|angle| hatch(black, 0., angle));
    assert_warns(&warnings(three.to_vec()), &["beyond two"]);
    assert_warns(
        &warnings(vec![dots(dot(black, 0.1), 0.3)]),
        &["structure's offsets"],
    );
}

fn dots(point: PointSymbol, offset: f64) -> FillPattern {
    FillPattern::PointPattern {
        clip_options: ClippingOption::default(),
        angle: 0.,
        line_spacing: mm(2.),
        line_offset: mm(offset),
        offset_along_line: mm(offset),
        point_distance: mm(2.),
        point,
        rotatable: true,
    }
}

#[test]
fn rows_of_different_dots_are_not_taken_for_shifted_rows() {
    let (map, black) = map();
    let area = |second| {
        AreaSymbol::new(code(), "area")
            .with_pattern(dots(dot(black, 0.1), 0.))
            .with_pattern(dots(dot(black, second), 1.))
    };
    let (read, warnings) = area_through_ocad(area(0.1), &map);
    assert_warns(&warnings, &[]);
    assert_eq!(read.patterns.len(), 2);
    let (read, warnings) = area_through_ocad(area(0.5), &map);
    assert_warns(&warnings, &["structures beyond the first"]);
    assert_eq!(read.patterns.len(), 1);
}

#[test]
fn what_text_symbols_lose_is_reported() {
    let (map, black) = map();
    let text = |code| {
        let mut text = TextSymbol::new(code, "text");
        text.color = black;
        text.kerning = false;
        text
    };
    assert_warns(&symbol_through("ocd", text(code()), &map).1, &[]);

    let mut kerned = text(code());
    kerned.kerning = true;
    kerned.font_family = "A font with a name of over 31 bytes".to_owned();
    assert_warns(
        &symbol_through("ocd", kerned, &map).1,
        &["kerning", "font name"],
    );

    let (read, warnings) = symbol_through("ocd", text(Code::default()), &map);
    assert_warns(&warnings, &["no symbol number 0"]);
    assert_ne!(read.common().code, Code::default());
}

#[test]
fn the_shadow_of_text_is_kept() {
    let (map, black) = map();
    let mut text = TextSymbol::new(code(), "text").with_color(black);
    text.kerning = false;
    // 10 points.
    text.font_size = mm(10. * 25.4 / 72.);
    text.framing_mode = Some(FramingMode::ShadowFraming(ShadowFraming {
        color: black,
        shadow_offset: coord! { x: 0.3, y: -0.2 },
    }));
    assert_kept(text, &map);
}

#[test]
fn scale_factors_and_the_grid_are_reported() {
    let mut map = map().0;
    assert_warns(&through("ocd", &map).1, &[]);
    map.geo_referencing.grid_scale_factor = 0.9996.try_into().expect("is positive");
    map.view.grid.v_spacing *= 2.;
    assert_warns(
        &through("ocd", &map).1,
        &["grid is square", "scale factors"],
    );
}

#[test]
fn what_templates_lose_is_reported() {
    let common = TemplateCommon {
        is_open: true,
        name: "a.png".to_owned(),
        path: "a.png".into(),
        relpath: "a.png".into(),
        is_georeferenced: true,
        group: None,
        transformations: Some(TemplateTransformations {
            adjustment: AdjustmentState::NoAdjustment,
            active_transform: TemplateTransform {
                template_shear: 0.1,
                ..TemplateTransform::default()
            },
            other_transform: TemplateTransform::default(),
            passpoints: Vec::new(),
            map_to_template: None,
            template_to_map: None,
            template_to_map_other: None,
        }),
    };
    let mut map = empty_map();
    map.templates.entries.push(TemplateEntry {
        template: Template::Image(ImageTemplate { common }),
        visibility: Default::default(),
    });
    let expected = ["behind the map", "georeferenced template", "shear"];
    assert_warns(&through("ocd", &map).1, &expected);
}

/// The codes of the symbols of a map.
fn codes(map: &Omap) -> Vec<Code> {
    map.symbol_set.values().map(|s| s.common().code).collect()
}

#[test]
fn symbols_with_the_same_number_are_renumbered() {
    let mut map = empty_map();
    for code in [
        Code::new(1, 0, 0),
        Code::new(1, 0, 0),
        Code::new(1, 0, 7),
        Code::new(1, 1, 0),
    ] {
        let _id = map.symbol_set.add_symbol(PointSymbol::new(code, "point"));
    }
    let (read, warnings) = through("ocd", &map);
    let same = "another symbol has the same number";
    assert_warns(&warnings, &["more than two parts", same, same]);
    // One that no other has is kept.
    let expected = [0, 2, 3, 1].map(|minor| Code::new(1, minor, 0));
    assert_eq!(codes(&read), expected);
}
