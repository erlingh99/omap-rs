//! The `<colors>` section: the color set in priority order.

use super::read_text;
use crate::NonNegativeF64;
use crate::collection::Collection;
use crate::colors::{
    Cmyk, Color, ColorComponent, ColorId, ColorSet, ColorValues, MixedColor, Rgb, Source,
    SpotColor, SpotColorId, SymbolColor,
};
use crate::utils::UnitF64;
use crate::xml::attrs::{parse_attr, parse_attr_raw, try_get_attr_raw};
use crate::xml::{Error, Result, Section};
use quick_xml::events::{BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer};

/// The colors read from a file, by the priority the file gives them. A
/// file's priorities may have gaps, so a priority is not always a position.
#[derive(Debug, Default)]
pub(in crate::xml) struct FileColors(Vec<(usize, ColorId)>);

impl FileColors {
    /// The color the file gives `priority`.
    pub(in crate::xml) fn get(&self, priority: i32) -> Option<ColorId> {
        let priority = usize::try_from(priority).ok()?;
        let index = self.0.binary_search_by_key(&priority, |&(p, _)| p).ok()?;
        Some(self.0[index].1)
    }
}

/// A mixed color's component as the file stores it: (priority, factor).
type UnresolvedComponent = (i32, f64);

/// Reads the colors, and how the file numbers them.
pub(in crate::xml) fn read_color_set<R: std::io::BufRead>(
    reader: &mut Reader<R>,
    element: &BytesStart<'_>,
) -> Result<(ColorSet, FileColors)> {
    let num_colors = try_get_attr_raw(element, "count")?.ok_or(Error::ColorError)?;
    let mut colors_and_components = Vec::with_capacity(num_colors);

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(bytes_start) => {
                if matches!(bytes_start.local_name().as_ref(), "color") {
                    colors_and_components.push(read_color(reader, &bytes_start)?);
                }
            }
            Event::End(bytes_end) => {
                if matches!(bytes_end.local_name().as_ref(), "colors") {
                    break;
                }
            }
            Event::Eof => {
                return Err(Error::UnexpectedEof(Section::ColorSet));
            }
            _ => (),
        }
    }

    colors_and_components.sort_by_key(|(priority, _, _)| *priority);
    let mut colors: Collection<ColorId> = Collection::with_capacity(colors_and_components.len());
    let mut file_colors = Vec::with_capacity(colors_and_components.len());
    let mut all_components = Vec::with_capacity(colors_and_components.len());
    for (priority, color, components) in colors_and_components {
        file_colors.push((priority, colors.push_item(color)));
        all_components.push(components);
    }
    let file_colors = FileColors(file_colors);

    for (position, components) in all_components.into_iter().enumerate() {
        if components.is_empty() {
            continue;
        }
        let resolved: Vec<ColorComponent> = components
            .into_iter()
            .filter_map(|(priority, factor)| {
                let color = colors.narrow::<SpotColorId>(file_colors.get(priority)?)?;
                Some(ColorComponent {
                    factor: UnitF64::clamped_from(factor),
                    color,
                })
            })
            .collect();
        if let Some(Color::Mixed(color)) = colors.at_mut(position) {
            color.components = resolved;
        }
    }

    Ok((ColorSet { colors }, file_colors))
}

pub(in crate::xml) fn write_color_set<W: std::io::Write>(
    color_set: &ColorSet,
    writer: &mut Writer<W>,
) -> Result<()> {
    writer.write_event(Event::Start(
        BytesStart::new("colors")
            .with_attributes([("count", color_set.len().to_string().as_str())]),
    ))?;
    writer.get_mut().write_all(b"\n".as_slice())?;
    for (priority, color) in color_set.colors.values().enumerate() {
        match color {
            Color::Spot(color) => write_spot_color(color, writer, priority)?,
            Color::Mixed(color) => write_mixed_color(color, writer, priority, color_set)?,
        }
        writer.get_mut().write_all(b"\n".as_slice())?;
    }
    writer.write_event(Event::End(BytesEnd::new("colors")))?;
    Ok(())
}

/// The color's priority, the color, and its components as (priority,
/// factor). Components may name colors not yet read, so the set resolves
/// them once it is read.
#[expect(
    clippy::too_many_lines,
    reason = "color parsing follows the nested OMAP XML structure"
)]
fn read_color<R: std::io::BufRead>(
    reader: &mut Reader<R>,
    element: &BytesStart<'_>,
) -> Result<(usize, Color, Vec<UnresolvedComponent>)> {
    let mut name = String::new();
    let mut cmyk = Cmyk::default();
    let mut id = usize::MAX;

    for attr in element.attributes().filter_map(Result::ok) {
        match attr.key.local_name().as_ref() {
            "name" => {
                if let Ok(n) = parse_attr::<String>(attr) {
                    name.push_str(&n);
                }
            }
            "c" => {
                cmyk.c = UnitF64::clamped_from(
                    parse_attr_raw(attr.value).unwrap_or_else(|_| cmyk.c.get()),
                );
            }
            "m" => {
                cmyk.m = UnitF64::clamped_from(
                    parse_attr_raw(attr.value).unwrap_or_else(|_| cmyk.m.get()),
                );
            }
            "y" => {
                cmyk.y = UnitF64::clamped_from(
                    parse_attr_raw(attr.value).unwrap_or_else(|_| cmyk.y.get()),
                );
            }
            "k" => {
                cmyk.k = UnitF64::clamped_from(
                    parse_attr_raw(attr.value).unwrap_or_else(|_| cmyk.k.get()),
                );
            }
            "priority" => id = parse_attr_raw(attr.value).unwrap_or(id),
            _ => (),
        }
    }

    let mut is_spotcolor = false;
    // Where each value comes from; `None` if converted from the other.
    // Without `<cmyk>` or `<rgb>`, CMYK is given and RGB converted.
    let mut cmyk_side = Some(Source::Given(cmyk));
    let mut rgb_side = None;

    let mut spot_angle = 0.;
    let mut spot_frequency = 0.;
    let mut spotcolor_name = String::new();
    let mut spotcolor_components = Vec::new();
    let mut knockout = false;

    let mut buf = Vec::new();
    loop {
        match reader.read_event_into(&mut buf)? {
            Event::Start(bytes_start) => match bytes_start.local_name().as_ref() {
                "cmyk" => {
                    if let Some(side) = bytes_start
                        .try_get_attribute("method")
                        .ok()
                        .flatten()
                        .and_then(|s| match s.value.as_ref() {
                            "custom" => Some(Some(Source::Given(cmyk))),
                            "spotcolor" => Some(Some(Source::SpotColors)),
                            "rgb" => Some(None),
                            _ => None,
                        })
                    {
                        cmyk_side = side;
                    }
                }
                "rgb" => {
                    if let Some(side) = bytes_start
                        .try_get_attribute("method")?
                        .map(|s| -> Result<Option<Option<Source<Rgb>>>> {
                            match s.value.as_ref() {
                                "custom" => {
                                    let r = UnitF64::clamped_from(
                                        try_get_attr_raw(&bytes_start, "r")?.unwrap_or(0.),
                                    );
                                    let g = UnitF64::clamped_from(
                                        try_get_attr_raw(&bytes_start, "g")?.unwrap_or(0.),
                                    );
                                    let b = UnitF64::clamped_from(
                                        try_get_attr_raw(&bytes_start, "b")?.unwrap_or(0.),
                                    );
                                    Ok(Some(Some(Source::Given(Rgb { r, g, b }))))
                                }
                                "spotcolor" => Ok(Some(Some(Source::SpotColors))),
                                "cmyk" => Ok(Some(None)),
                                _ => Ok(None),
                            }
                        })
                        .transpose()?
                        .flatten()
                    {
                        rgb_side = side;
                    }
                }
                "spotcolors" => {
                    knockout = try_get_attr_raw(&bytes_start, "knockout")
                        .ok()
                        .flatten()
                        .unwrap_or(false);

                    loop {
                        match reader.read_event_into(&mut buf)? {
                            Event::Start(bytes_start) => {
                                // if the next event is called namedcolor we've got a new spotcolor
                                match bytes_start.local_name().as_ref() {
                                    "namedcolor" => {
                                        is_spotcolor = true;
                                        spot_angle = try_get_attr_raw(&bytes_start, "screen_angle")
                                            .ok()
                                            .flatten()
                                            .unwrap_or(0.);
                                        spot_frequency =
                                            try_get_attr_raw(&bytes_start, "screen_frequency")
                                                .ok()
                                                .flatten()
                                                .unwrap_or(0.);
                                        spotcolor_name = read_text(reader)?;
                                    }
                                    // Components may reference colors not yet read, so
                                    // they are resolved once the whole set is parsed.
                                    "component" => {
                                        let factor =
                                            try_get_attr_raw(&bytes_start, "factor")?.unwrap_or(0.);

                                        let spotcolor_id =
                                            try_get_attr_raw(&bytes_start, "spotcolor")?
                                                .unwrap_or(-1);
                                        spotcolor_components.push((spotcolor_id, factor));
                                    }
                                    _ => (),
                                }
                            }
                            Event::End(bytes_end)
                                if bytes_end.local_name().as_ref() == "spotcolors" =>
                            {
                                break;
                            }
                            Event::Eof => {
                                return Err(Error::UnexpectedEof(Section::Color));
                            }
                            _ => (),
                        }
                    }
                }
                _ => (),
            },
            Event::End(bytes_end) if bytes_end.local_name().as_ref() == "color" => {
                break;
            }
            Event::Eof => return Err(Error::UnexpectedEof(Section::Color)),
            _ => (),
        }
    }

    if id == usize::MAX {
        return Err(Error::MissingColorId);
    }

    if is_spotcolor {
        // A spot color has no components. Use the file's CMYK value, and
        // convert RGB from it.
        let cmyk_side = cmyk_side.map(|side| match side {
            Source::Given(given) => given,
            Source::SpotColors => cmyk,
        });
        let rgb_side = rgb_side.and_then(|side| match side {
            Source::Given(given) => Some(given),
            Source::SpotColors => None,
        });

        let color = SpotColor {
            name,
            knockout,
            values: from_sides(cmyk_side, rgb_side, cmyk),
            spotcolor_name,
            screen_frequency: NonNegativeF64::clamped_from(spot_frequency),
            screen_angle_deg: spot_angle,
        };
        Ok((id, color.into(), Vec::new()))
    } else {
        // Without components, handle it as a spot color.
        let no_components = spotcolor_components.is_empty();
        let cmyk_side = cmyk_side.map(|side| match side {
            Source::SpotColors if no_components => Source::Given(cmyk),
            side => side,
        });
        let rgb_side =
            rgb_side.filter(|side| !(no_components && matches!(side, Source::SpotColors)));

        let color = MixedColor {
            name,
            knockout,
            values: from_sides(cmyk_side, rgb_side, Source::Given(cmyk)),
            components: Vec::new(),
        };
        Ok((id, color.into(), spotcolor_components))
    }
}

fn write_spot_color<W: std::io::Write>(
    color: &SpotColor,
    writer: &mut Writer<W>,
    priority: usize,
) -> Result<()> {
    let cmyk = color.cmyk();
    writer.write_event(Event::Start(BytesStart::new("color").with_attributes([
        ("priority", priority.to_string().as_str()),
        ("name", color.name.as_str()),
        ("c", format!("{:.3}", cmyk.c.get()).as_str()),
        ("m", format!("{:.3}", cmyk.m.get()).as_str()),
        ("y", format!("{:.3}", cmyk.y.get()).as_str()),
        ("k", format!("{:.3}", cmyk.k.get()).as_str()),
        ("opacity", "1"),
    ])))?;
    writer
        .write_event(Event::Start(BytesStart::new("spotcolors").with_attributes(
            [("knockout", color.knockout.to_string().as_str())],
        )))?;
    writer.write_event(Event::Start(BytesStart::new("namedcolor").with_attributes(
        [
            (
                "screen_angle",
                format!("{:.1}", color.screen_angle_deg).as_str(),
            ),
            (
                "screen_frequency",
                format!("{:.1}", color.screen_frequency.get()).as_str(),
            ),
        ],
    )))?;
    writer.write_event(Event::Text(BytesText::new(&color.spotcolor_name)))?;
    writer.write_event(Event::End(BytesEnd::new("namedcolor")))?;
    writer.write_event(Event::End(BytesEnd::new("spotcolors")))?;
    let (cmyk, rgb) = sides(color.values);
    write_sides(writer, cmyk.map(Source::Given), rgb.map(Source::Given))?;
    writer.write_event(Event::End(BytesEnd::new("color")))?;
    Ok(())
}

fn write_mixed_color<W: std::io::Write>(
    color: &MixedColor,
    writer: &mut Writer<W>,
    priority: usize,
    color_set: &ColorSet,
) -> Result<()> {
    let cmyk = color.cmyk(color_set);

    writer.write_event(Event::Start(BytesStart::new("color").with_attributes([
        ("priority", priority.to_string().as_str()),
        ("name", color.name.as_str()),
        ("c", format!("{:.3}", cmyk.c.get()).as_str()),
        ("m", format!("{:.3}", cmyk.m.get()).as_str()),
        ("y", format!("{:.3}", cmyk.y.get()).as_str()),
        ("k", format!("{:.3}", cmyk.k.get()).as_str()),
        ("opacity", "1"),
    ])))?;
    writer
        .write_event(Event::Start(BytesStart::new("spotcolors").with_attributes(
            [("knockout", color.knockout.to_string().as_str())],
        )))?;

    for component in &color.components {
        if let Some(priority) = color_set.position(component.color) {
            writer.write_event(Event::Empty(BytesStart::new("component").with_attributes(
                [
                    ("factor", format!("{:.3}", component.factor.get()).as_str()),
                    ("spotcolor", priority.to_string().as_str()),
                ],
            )))?;
        }
    }
    writer.write_event(Event::End(BytesEnd::new("spotcolors")))?;
    let (cmyk, rgb) = sides(color.values);
    write_sides(writer, cmyk, rgb)?;
    writer.write_event(Event::End(BytesEnd::new("color")))?;
    Ok(())
}

/// The two values as the file stores them. `None` when converted from the
/// other.
fn sides<C, R>(values: ColorValues<C, R>) -> (Option<C>, Option<R>) {
    match values {
        ColorValues::Both { cmyk, rgb } => (Some(cmyk), Some(rgb)),
        ColorValues::RgbFromCmyk { cmyk } => (Some(cmyk), None),
        ColorValues::CmykFromRgb { rgb } => (None, Some(rgb)),
    }
}

/// The inverse of [`sides`]. If both are converted from each other,
/// `fallback` is used as the CMYK value.
fn from_sides<C, R>(cmyk: Option<C>, rgb: Option<R>, fallback: C) -> ColorValues<C, R> {
    match (cmyk, rgb) {
        (Some(cmyk), Some(rgb)) => ColorValues::Both { cmyk, rgb },
        (Some(cmyk), None) => ColorValues::RgbFromCmyk { cmyk },
        (None, Some(rgb)) => ColorValues::CmykFromRgb { rgb },
        (None, None) => ColorValues::RgbFromCmyk { cmyk: fallback },
    }
}

/// Writes the `<cmyk>` and `<rgb>` elements, which say where each value comes
/// from. A value is `None` when converted from the other.
fn write_sides<W: std::io::Write>(
    writer: &mut Writer<W>,
    cmyk: Option<Source<Cmyk>>,
    rgb: Option<Source<Rgb>>,
) -> Result<()> {
    // A given CMYK value is written on the `<color>` element instead.
    let cmyk_method = match cmyk {
        None => "rgb",
        Some(Source::SpotColors) => "spotcolor",
        Some(Source::Given(_)) => "custom",
    };
    writer.write_event(Event::Empty(
        BytesStart::new("cmyk").with_attributes([("method", cmyk_method)]),
    ))?;

    let element = BytesStart::new("rgb");
    let element = match rgb {
        None => element.with_attributes([("method", "cmyk")]),
        Some(Source::SpotColors) => element.with_attributes([("method", "spotcolor")]),
        Some(Source::Given(rgb)) => element.with_attributes([
            ("method", "custom"),
            ("r", format!("{:.3}", rgb.r.get()).as_str()),
            ("g", format!("{:.3}", rgb.g.get()).as_str()),
            ("b", format!("{:.3}", rgb.b.get()).as_str()),
        ]),
    };
    writer.write_event(Event::Empty(element))?;
    Ok(())
}

impl SymbolColor {
    /// Create a `SymbolColor` from a file color index.
    /// -1 or missing => `NoColor`, -900 => `RegistrationBlack`, >= 0 => Color lookup.
    pub(in crate::xml) fn from_index(index: i32, colors: &FileColors) -> Self {
        match index {
            -900 => Self::RegistrationBlack,
            _ => colors.get(index).map_or(Self::NoColor, Self::Color),
        }
    }

    /// Get the priority index of this color in the color set.
    /// Returns -1 for `NoColor`, -900 for `RegistrationBlack`.
    pub(in crate::xml) fn priority(&self, color_set: &ColorSet) -> i32 {
        match self {
            Self::Color(id) => color_set.position(*id).map_or(-1, |p| p as i32),
            Self::RegistrationBlack => -900,
            Self::NoColor => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, ColorComponent, MixedColor, SpotColor, SymbolColor};
    use crate::colors::{ColorId, SpotColorId};
    use crate::{
        colors::{Cmyk, ColorSet, MixedColorValues, Rgb, Source, SpotColorValues},
        utils::UnitF64,
    };
    use quick_xml::{Reader, Writer, events::Event};

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn cmyk() -> TestResult<Cmyk> {
        Ok(Cmyk::new(0.1, 0.2, 0.3, 0.4)?)
    }

    fn rgb() -> TestResult<Rgb> {
        Ok(Rgb {
            r: 0.5.try_into()?,
            g: 0.25.try_into()?,
            b: 0.75.try_into()?,
        })
    }

    fn parse_set(colors: &str) -> TestResult<ColorSet> {
        let xml = format!(r#"<colors count="2">{colors}</colors>"#);
        let mut reader = Reader::from_str(&xml);
        reader.config_mut().expand_empty_elements = true;
        let Event::Start(start) = reader.read_event()? else {
            panic!("expected colors start");
        };
        Ok(super::read_color_set(&mut reader, &start)?.0)
    }

    fn spot_xml(cmyk_method: &str, rgb_method: &str) -> String {
        format!(
            r#"<color priority="0" name="Spot" c="0.1" m="0.2" y="0.3" k="0.4"><spotcolors knockout="false"><namedcolor screen_angle="0" screen_frequency="0">S</namedcolor></spotcolors><cmyk method="{cmyk_method}"/><rgb method="{rgb_method}" r="0.5" g="0.25" b="0.75"/></color>"#
        )
    }

    fn mixed_xml(cmyk_method: &str, rgb_method: &str, component: bool) -> String {
        let component = if component {
            r#"<component factor="1" spotcolor="0"/>"#
        } else {
            ""
        };
        format!(
            r#"<color priority="1" name="Mixed" c="0.1" m="0.2" y="0.3" k="0.4"><spotcolors knockout="false">{component}</spotcolors><cmyk method="{cmyk_method}"/><rgb method="{rgb_method}" r="0.5" g="0.25" b="0.75"/></color>"#
        )
    }

    fn spot_values(cmyk_method: &str, rgb_method: &str) -> TestResult<SpotColorValues> {
        let set = parse_set(&spot_xml(cmyk_method, rgb_method))?;
        let Some(Color::Spot(color)) = set.values().next() else {
            panic!("expected a spot color");
        };
        Ok(color.values)
    }

    fn mixed_values(
        cmyk_method: &str,
        rgb_method: &str,
        component: bool,
    ) -> TestResult<MixedColorValues> {
        let colors = format!(
            "{}{}",
            spot_xml("custom", "cmyk"),
            mixed_xml(cmyk_method, rgb_method, component)
        );
        let set = parse_set(&colors)?;
        let Some(Color::Mixed(color)) = set.values().nth(1) else {
            panic!("expected a mixed color");
        };
        Ok(color.values)
    }

    #[test]
    fn colors_resolve_by_the_priority_the_file_gives_them() -> TestResult {
        let color = |priority: usize, name: &str, spotcolors: &str| {
            format!(
                r#"<color priority="{priority}" name="{name}" c="0" m="0" y="0" k="1" opacity="1"><spotcolors knockout="false">{spotcolors}</spotcolors><cmyk method="spotcolor"/><rgb method="spotcolor"/></color>"#
            )
        };
        let named = r#"<namedcolor screen_angle="0" screen_frequency="0">S</namedcolor>"#;
        let xml = format!(
            r#"<colors count="3">{}{}{}</colors>"#,
            color(0, "A", named),
            color(5, "B", named),
            color(7, "Mixed", r#"<component factor="1" spotcolor="5"/>"#),
        );
        let mut reader = Reader::from_str(&xml);
        reader.config_mut().expand_empty_elements = true;
        let Event::Start(start) = reader.read_event()? else {
            panic!("expected colors start");
        };
        let (set, file_colors) = super::read_color_set(&mut reader, &start)?;
        let b = set
            .iter()
            .find(|color| color.name() == "B")
            .expect("read")
            .id();

        assert_eq!(
            SymbolColor::from_index(5, &file_colors),
            SymbolColor::Color(b)
        );
        assert_eq!(
            SymbolColor::from_index(1, &file_colors),
            SymbolColor::NoColor,
            "B is second, but no color has priority 1"
        );
        let Some(Color::Mixed(mixed)) = set.values().nth(2) else {
            panic!("expected a mixed color");
        };
        let components: Vec<ColorId> = mixed.components.iter().map(|c| c.color.into()).collect();
        assert_eq!(components, [b]);
        Ok(())
    }

    #[test]
    fn spot_color_methods_parse_to_values() -> TestResult {
        let (cmyk, rgb) = (cmyk()?, rgb()?);
        for (cmyk_method, rgb_method, expected) in [
            ("custom", "custom", SpotColorValues::Both { cmyk, rgb }),
            ("custom", "cmyk", SpotColorValues::RgbFromCmyk { cmyk }),
            ("rgb", "custom", SpotColorValues::CmykFromRgb { rgb }),
            // Values that cannot be computed fall back to the file's CMYK value.
            ("rgb", "cmyk", SpotColorValues::RgbFromCmyk { cmyk }),
            (
                "spotcolor",
                "spotcolor",
                SpotColorValues::RgbFromCmyk { cmyk },
            ),
            ("spotcolor", "custom", SpotColorValues::Both { cmyk, rgb }),
            ("rgb", "spotcolor", SpotColorValues::RgbFromCmyk { cmyk }),
        ] {
            assert_eq!(
                spot_values(cmyk_method, rgb_method)?,
                expected,
                "cmyk {cmyk_method}, rgb {rgb_method}"
            );
        }
        Ok(())
    }

    #[test]
    fn mixed_color_methods_parse_to_values() -> TestResult {
        let cmyk = Source::Given(cmyk()?);
        for (cmyk_method, rgb_method, component, expected) in [
            (
                "spotcolor",
                "spotcolor",
                true,
                MixedColorValues::Both {
                    cmyk: Source::SpotColors,
                    rgb: Source::SpotColors,
                },
            ),
            (
                "rgb",
                "spotcolor",
                true,
                MixedColorValues::CmykFromRgb {
                    rgb: Source::SpotColors,
                },
            ),
            (
                "spotcolor",
                "cmyk",
                true,
                MixedColorValues::RgbFromCmyk {
                    cmyk: Source::SpotColors,
                },
            ),
            ("rgb", "cmyk", true, MixedColorValues::RgbFromCmyk { cmyk }),
            // Without components, it falls back as a spot color does.
            (
                "spotcolor",
                "spotcolor",
                false,
                MixedColorValues::RgbFromCmyk { cmyk },
            ),
            (
                "rgb",
                "spotcolor",
                false,
                MixedColorValues::RgbFromCmyk { cmyk },
            ),
        ] {
            assert_eq!(
                mixed_values(cmyk_method, rgb_method, component)?,
                expected,
                "cmyk {cmyk_method}, rgb {rgb_method}, component {component}"
            );
        }
        Ok(())
    }

    #[test]
    fn values_survive_a_write_and_parse() -> TestResult {
        let (cmyk, rgb) = (cmyk()?, rgb()?);
        let mut colors = ColorSet::new();
        for values in [
            SpotColorValues::Both { cmyk, rgb },
            SpotColorValues::RgbFromCmyk { cmyk },
            SpotColorValues::CmykFromRgb { rgb },
        ] {
            let mut color = SpotColor::new("Spot", "S", cmyk);
            color.values = values;
            let _id = colors.add(color);
        }
        let spot = colors
            .at(0)
            .and_then(|entry| entry.narrow::<SpotColorId>())
            .expect("the first color is a spot color");
        for values in [
            MixedColorValues::Both {
                cmyk: Source::SpotColors,
                rgb: Source::Given(rgb),
            },
            MixedColorValues::Both {
                cmyk: Source::Given(cmyk),
                rgb: Source::SpotColors,
            },
            MixedColorValues::RgbFromCmyk {
                cmyk: Source::SpotColors,
            },
            MixedColorValues::CmykFromRgb {
                rgb: Source::SpotColors,
            },
            MixedColorValues::CmykFromRgb {
                rgb: Source::Given(rgb),
            },
        ] {
            let mut color = MixedColor::new(
                "Mixed",
                vec![ColorComponent {
                    factor: UnitF64::one(),
                    color: spot,
                }],
            );
            color.values = values;
            let _id = colors.add(color);
        }

        let mut writer = Writer::new(Vec::new());
        super::write_color_set(&colors, &mut writer)?;
        let xml = String::from_utf8(writer.into_inner())?;
        let mut reader = Reader::from_str(&xml);
        reader.config_mut().expand_empty_elements = true;
        let Event::Start(start) = reader.read_event()? else {
            panic!("expected colors start");
        };
        let (parsed, _) = super::read_color_set(&mut reader, &start)?;

        assert_eq!(parsed.len(), colors.len());
        for (written, read) in colors.values().zip(parsed.values()) {
            match (written, read) {
                (Color::Mixed(written), Color::Mixed(read)) => {
                    // A read set issues new handles, so compare what each
                    // component's handle points at.
                    let components = |set: &ColorSet, mixed: &MixedColor| {
                        mixed
                            .components
                            .iter()
                            .map(|component| (component.factor, set.position(component.color)))
                            .collect::<Vec<_>>()
                    };
                    assert_eq!(components(&colors, written), components(&parsed, read));
                    let without_components = |mixed: &MixedColor| MixedColor {
                        components: Vec::new(),
                        ..mixed.clone()
                    };
                    assert_eq!(without_components(written), without_components(read));
                }
                _ => assert_eq!(written, read),
            }
        }
        Ok(())
    }
}
