//! The `<colors>` section: the colors in priority order, and the spot colors.
//!
//! Mapper has both in one table, and symbols can use either. A spot color that a symbol
//! uses is read as a spot color and a color made of all of it. Spot colors are written
//! below all others.

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};

use quick_xml::Writer;
use quick_xml::events::BytesStart;

use crate::NonNegativeF64;
use crate::colors::{
    BlendMode, Cmyk, Color, ColorComponent, ColorDefinition, ColorId, ColorSet, Rgb, SpotColor,
    SymbolColor,
};
use crate::utils::UnitF64;
use crate::warning::{Issue, Warnings};
use crate::xml::Result;
use crate::xml::reader::{XmlReader, attr, attr_or, required};
use crate::xml::tag::{Tag, new_line};
use crate::xml::units::rounded;

/// The colors read from a file, in the order of the file. Symbols refer to a
/// color by its place there, whatever its priority.
#[derive(Debug, Default)]
pub(in crate::xml) struct FileColors {
    colors: Vec<Option<ColorId>>,
    /// The places of spot colors.
    spot_colors: Vec<usize>,
    /// The places that symbols refer to.
    used: RefCell<BTreeSet<usize>>,
}

impl FileColors {
    /// The color at `index` in the file.
    pub(in crate::xml) fn get(&self, index: i32) -> Option<ColorId> {
        let place = usize::try_from(index).ok()?;
        self.used.borrow_mut().insert(place);
        self.colors.get(place).copied().flatten()
    }

    /// To call once the symbols are read. Removes the colors of those spot colors that
    /// no symbol uses itself. Returns the places that symbols refer to and have no
    /// color.
    pub(in crate::xml) fn finish(self, color_set: &mut ColorSet) -> Vec<i32> {
        let used = self.used.into_inner();
        for place in self.spot_colors {
            if let (Some(id), false) = (self.colors[place], used.contains(&place)) {
                let _unused = color_set.remove(id);
            }
        }
        let unknown = used
            .into_iter()
            .filter(|&place| self.colors.get(place).copied().flatten().is_none());
        unknown
            .filter_map(|place| i32::try_from(place).ok())
            .collect()
    }
}

/// Where the file says that the CMYK or RGB value of a color comes from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Source {
    /// It is given.
    Given,
    /// It is calculated from the spot colors.
    SpotColors,
    /// It is converted from the other.
    Other,
}

/// A color as the file has it.
struct FileColor {
    priority: usize,
    name: String,
    opacity: UnitF64,
    knockout: bool,
    cmyk: Cmyk,
    cmyk_source: Source,
    rgb: Rgb,
    rgb_source: Source,
    /// The name of the spot color, its screen angle and its screen frequency, if it is one.
    named_color: Option<(String, f64, f64)>,
    /// The priorities and factors of the spot colors it is made of.
    components: Vec<(i32, f64)>,
}

impl FileColor {
    fn parse<R: std::io::BufRead>(
        reader: &mut XmlReader<R>,
        element: &BytesStart<'_>,
    ) -> Result<Self> {
        let part = |element: &BytesStart<'_>, name: &str| {
            UnitF64::clamped_from(attr_or(element, name, 0.))
        };
        let mut color = Self {
            priority: required(element, "priority")?,
            name: attr_or(element, "name", String::new()),
            opacity: UnitF64::clamped_from(attr_or(element, "opacity", 1.)),
            knockout: false,
            cmyk: Cmyk {
                c: part(element, "c"),
                m: part(element, "m"),
                y: part(element, "y"),
                k: part(element, "k"),
            },
            // Without `<cmyk>` or `<rgb>`, CMYK is given and RGB converted.
            cmyk_source: Source::Given,
            rgb: Rgb::default(),
            rgb_source: Source::Other,
            named_color: None,
            components: Vec::new(),
        };
        reader.children("color", |reader, name, element| {
            let method = attr_or(element, "method", String::new());
            match (name, method.as_str()) {
                ("cmyk", "custom") => color.cmyk_source = Source::Given,
                ("cmyk", "spotcolor") => color.cmyk_source = Source::SpotColors,
                ("cmyk", "rgb") => color.cmyk_source = Source::Other,
                ("rgb", "custom") => {
                    color.rgb_source = Source::Given;
                    color.rgb = Rgb {
                        r: part(element, "r"),
                        g: part(element, "g"),
                        b: part(element, "b"),
                    };
                }
                ("rgb", "spotcolor") => color.rgb_source = Source::SpotColors,
                ("rgb", "cmyk") => color.rgb_source = Source::Other,
                ("spotcolors", _) => color.knockout = attr_or(element, "knockout", false),
                ("namedcolor", _) => {
                    let angle = attr_or(element, "screen_angle", 0.);
                    let frequency = attr_or(element, "screen_frequency", 0.);
                    color.named_color = Some((reader.text()?, angle, frequency));
                }
                ("component", _) => color.components.push((
                    attr(element, "spotcolor")?.unwrap_or(-1),
                    attr(element, "factor")?.unwrap_or(0.),
                )),
                _ => (),
            }
            Ok(())
        })?;
        Ok(color)
    }

    /// The CMYK value it has whatever spot colors it is made of.
    fn own_cmyk(&self) -> Cmyk {
        if self.cmyk_source == Source::Other && self.rgb_source == Source::Given {
            self.rgb.into()
        } else {
            self.cmyk
        }
    }

    /// The spot color, if it is one.
    fn spot_color(&self) -> Option<SpotColor> {
        let (name, screen_angle_deg, frequency) = self.named_color.clone()?;
        Some(SpotColor {
            name,
            cmyk: self.own_cmyk(),
            screen_frequency: NonNegativeF64::clamped_from(frequency),
            screen_angle_deg,
        })
    }

    /// What it is printed with, given those of its spot colors that are in the file.
    fn definition(&self, components: Vec<ColorComponent>) -> ColorDefinition {
        let is_calculated = match self.cmyk_source {
            Source::Given => false,
            Source::SpotColors => true,
            Source::Other => self.rgb_source == Source::SpotColors,
        };
        let is_calculated = is_calculated && !components.is_empty();
        ColorDefinition {
            cmyk: (!is_calculated).then(|| self.own_cmyk()),
            components,
        }
    }

    /// Whether it has an RGB value of its own, other than the one it is `shown` with.
    fn loses_rgb(&self, shown: Rgb) -> bool {
        let parts = |rgb: Rgb| [rgb.r, rgb.g, rgb.b].map(UnitF64::get);
        let mut pairs = parts(shown).into_iter().zip(parts(self.rgb));
        self.rgb_source == Source::Given && pairs.any(|(a, b)| (a - b).abs() > 0.005)
    }
}

impl ColorSet {
    /// Reads the colors, which the set orders by priority, and their order in
    /// the file. The two are the same unless the file's priorities are unusual.
    ///
    /// Each spot color gets a color made of it, until [`FileColors::finish`].
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut XmlReader<R>,
        warnings: &mut Warnings,
    ) -> Result<(Self, FileColors)> {
        let mut read = Vec::new();
        reader.children("colors", |reader, name, element| {
            if name == "color" {
                read.push((read.len(), FileColor::parse(reader, element)?));
            }
            Ok(())
        })?;
        read.sort_by_key(|(_, color)| color.priority);

        let mut color_set = Self::new();
        // Unlike a symbol, a color refers to its spot colors by priority.
        let mut by_priority = HashMap::new();
        let mut spot_colors = HashMap::new();
        for (place, color) in &read {
            let spot = color.spot_color();
            let spot = spot.map(|spot| color_set.spot_colors.add(spot));
            by_priority.entry(color.priority).or_insert(spot);
            if let Some(spot) = spot {
                let _none = spot_colors.insert(*place, spot);
            }
        }

        let mut colors = vec![None; read.len()];
        for (place, color) in read {
            let definition = if let Some(&spot) = spot_colors.get(&place) {
                spot.into()
            } else {
                let components = color.components.iter().filter_map(|&(priority, factor)| {
                    Some(ColorComponent {
                        factor: UnitF64::clamped_from(factor),
                        color: (*by_priority.get(&usize::try_from(priority).ok()?)?)?,
                    })
                });
                color.definition(components.collect())
            };
            let read = Color {
                name: color.name.clone(),
                knockout: color.knockout,
                opacity: color.opacity,
                blend_mode: BlendMode::Normal,
                definition,
            };
            if color.loses_rgb(read.rgb(&color_set)) {
                warnings.map(Issue::RgbOfColors);
            }
            colors[place] = Some(color_set.add(read));
        }
        let mut places: Vec<usize> = spot_colors.into_keys().collect();
        places.sort_unstable();
        let file_colors = FileColors {
            colors,
            spot_colors: places,
            used: RefCell::default(),
        };
        Ok((color_set, file_colors))
    }

    /// Writes the colors, then the spot colors.
    pub(in crate::xml) fn write<W: std::io::Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        let count = self.len() + self.spot_colors.len();
        let colors = Tag::new("colors").attr("count", count);
        colors.content(writer, |writer| {
            new_line(writer)?;
            for (priority, color) in self.values().enumerate() {
                let place = |id| Some(self.len() + self.spot_colors.position(id)?);
                let components: Vec<_> = color
                    .components()
                    .iter()
                    .filter_map(|component| Some((component.factor, place(component.color)?)))
                    .collect();
                let is_calculated = color.definition.cmyk.is_none() && !components.is_empty();
                let method = if is_calculated { "spotcolor" } else { "custom" };
                self.write_color(writer, priority, color, method, |writer| {
                    if components.is_empty() && !color.knockout {
                        return Ok(());
                    }
                    let tag = Tag::new("spotcolors").attr("knockout", color.knockout);
                    tag.content(writer, |writer| {
                        components.iter().try_for_each(|(factor, priority)| {
                            Tag::new("component")
                                .attr("factor", part(*factor))
                                .attr("spotcolor", *priority)
                                .empty(writer)
                        })
                    })
                })?;
                new_line(writer)?;
            }
            for (priority, spot) in (self.len()..).zip(self.spot_colors.values()) {
                let color = Color::new(&spot.name, spot.cmyk);
                self.write_color(writer, priority, &color, "custom", |writer| {
                    let tag = Tag::new("spotcolors").attr("knockout", false);
                    tag.content(writer, |writer| {
                        Tag::new("namedcolor")
                            .attr("screen_angle", spot.screen_angle_deg)
                            .attr("screen_frequency", spot.screen_frequency.get())
                            .text(writer, &spot.name)
                    })
                })?;
                new_line(writer)?;
            }
            Ok(())
        })
    }

    /// Writes `color` with its `spot_colors`. The `method` says where its CMYK comes
    /// from. Its RGB comes from the CMYK.
    fn write_color<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        priority: usize,
        color: &Color,
        method: &str,
        spot_colors: impl FnOnce(&mut Writer<W>) -> Result<()>,
    ) -> Result<()> {
        let cmyk = color.cmyk(self);
        let rgb = color.rgb(self);
        Tag::new("color")
            .attr("priority", priority)
            .attr("name", &color.name)
            .attr("c", part(cmyk.c))
            .attr("m", part(cmyk.m))
            .attr("y", part(cmyk.y))
            .attr("k", part(cmyk.k))
            .attr("opacity", color.opacity.get())
            .content(writer, |writer| {
                spot_colors(writer)?;
                Tag::new("cmyk").attr("method", method).empty(writer)?;
                Tag::new("rgb")
                    .attr("method", "cmyk")
                    .attr("r", part(rgb.r))
                    .attr("g", part(rgb.g))
                    .attr("b", part(rgb.b))
                    .empty(writer)
            })
    }
}

/// A part of a color as it is written.
fn part(value: UnitF64) -> f64 {
    rounded(value.get(), 6)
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

    /// The number that the file has for this color.
    pub(in crate::xml) fn to_index(self, colors: &ColorSet) -> i32 {
        match self {
            Self::Color(id) => colors.position(id).map_or(-1, |place| place as i32),
            Self::RegistrationBlack => -900,
            Self::NoColor => -1,
        }
    }
}

#[cfg(test)]
mod tests {
    use quick_xml::Writer;

    use super::SymbolColor;
    use crate::{
        colors::{Cmyk, Color, ColorSet, Rgb, SpotColor},
        warning::{Issue, Warning, Warnings},
        xml::reader::XmlReader,
    };

    /// What a test returns: any error fails it.
    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    /// Reads colors, of which symbols use those at the places `used`.
    fn parse_set(colors: &str, used: &[i32]) -> TestResult<(ColorSet, Vec<Warning>)> {
        let xml = format!(r#"<colors count="2">{colors}</colors>"#);
        let (mut reader, _) = XmlReader::open(xml.as_bytes())?;
        let mut warnings = Warnings::default();
        let (mut set, file_colors) = ColorSet::parse(&mut reader, &mut warnings)?;
        for place in used {
            let _color = file_colors.get(*place);
        }
        assert_eq!(file_colors.finish(&mut set), Vec::<i32>::new());
        Ok((set, warnings.into_vec()))
    }

    fn spot_xml(cmyk_method: &str, rgb_method: &str) -> String {
        format!(
            r#"<color priority="0" name="Spot" c="0.1" m="0.2" y="0.3" k="0.4"><spotcolors knockout="false"><namedcolor screen_angle="0" screen_frequency="0">S</namedcolor></spotcolors><cmyk method="{cmyk_method}"/><rgb method="{rgb_method}" r="0.5" g="0.25" b="0.75"/></color>"#
        )
    }

    fn mixed_xml(cmyk_method: &str, rgb_method: &str) -> String {
        format!(
            r#"<color priority="1" name="Mixed" c="0.1" m="0.2" y="0.3" k="0.4"><spotcolors knockout="false"><component factor="0.5" spotcolor="0"/></spotcolors><cmyk method="{cmyk_method}"/><rgb method="{rgb_method}" r="0.5" g="0.25" b="0.75"/></color>"#
        )
    }

    #[test]
    fn a_spot_color_that_a_symbol_uses_is_also_a_color() -> TestResult {
        let spot = spot_xml("custom", "cmyk").replace("name=", r#"opacity="0.35" name="#);
        let file = [spot, mixed_xml("spotcolor", "spotcolor")].concat();
        let names = |set: &ColorSet| -> Vec<String> {
            set.values().map(|color| color.name.clone()).collect()
        };
        let (set, _) = parse_set(&file, &[])?;
        assert_eq!(
            (names(&set), set.spot_colors.len()),
            (vec!["Mixed".to_owned()], 1)
        );

        let (set, warnings) = parse_set(&file, &[0])?;
        assert_eq!(warnings, []);
        assert_eq!(
            (names(&set), set.spot_colors.len()),
            (vec!["Spot".to_owned(), "Mixed".to_owned()], 1)
        );
        let spot = set.at(0).ok_or("no color")?;
        assert!((spot.opacity.get() - 0.35).abs() < f64::EPSILON);

        let mut writer = Writer::new(Vec::new());
        set.write(&mut writer)?;
        let written = String::from_utf8(writer.into_inner())?;
        let (_, colors) = written.split_once('>').ok_or("no colors")?;
        let (again, _) = parse_set(colors.trim_end_matches("</colors>"), &[])?;
        assert_eq!(names(&again), names(&set));
        assert_eq!(again.at(0).map(|color| color.opacity), Some(spot.opacity));
        assert!(again.spot_colors.values().eq(set.spot_colors.values()));
        Ok(())
    }

    #[test]
    fn symbols_refer_to_a_color_by_its_place_in_the_file_and_colors_by_priority() -> TestResult {
        let color = |priority: usize, name: &str, spotcolors: &str| {
            format!(
                r#"<color priority="{priority}" name="{name}" c="0" m="0" y="0" k="1" opacity="1"><spotcolors knockout="false">{spotcolors}</spotcolors><cmyk method="spotcolor"/><rgb method="spotcolor"/></color>"#
            )
        };
        let named = |name: &str| format!("<namedcolor>{name}</namedcolor>");
        let xml = format!(
            r#"<colors count="3">{}{}{}</colors>"#,
            color(5, "B", &named("b")),
            color(0, "A", &named("a")),
            color(7, "Mixed", r#"<component factor="1" spotcolor="5"/>"#),
        );
        let (mut reader, _) = XmlReader::open(xml.as_bytes())?;
        let (set, file_colors) = ColorSet::parse(&mut reader, &mut Warnings::default())?;
        let names: Vec<_> = set.values().map(Color::name).collect();
        assert_eq!(names, ["A", "B", "Mixed"], "ordered by priority");
        for (index, name) in [(0, "B"), (1, "A")] {
            let SymbolColor::Color(id) = SymbolColor::from_index(index, &file_colors) else {
                panic!("no color");
            };
            assert_eq!(
                set.get(id).map(Color::name),
                Some(name),
                "B is first in the file"
            );
        }
        assert_eq!(
            SymbolColor::from_index(5, &file_colors),
            SymbolColor::NoColor
        );
        let components = set.values().nth(2).ok_or("no color")?.components();
        let spot = components
            .first()
            .and_then(|part| set.spot_colors.get(part.color));
        assert_eq!(spot.map(|spot| &*spot.name), Some("b"));
        Ok(())
    }

    /// RGB always follows from CMYK, and CMYK from the spot colors if it is not given.
    #[test]
    fn a_color_keeps_its_cmyk_and_its_spot_colors() -> TestResult {
        let given = Cmyk::new(0.1, 0.2, 0.3, 0.4)?;
        let rgb = Rgb {
            r: 0.5.try_into()?,
            g: 0.25.try_into()?,
            b: 0.75.try_into()?,
        };
        let rgb_lost = Issue::RgbOfColors;
        for (cmyk_method, rgb_method, expected, issues) in [
            ("custom", "cmyk", given, vec![]),
            ("custom", "custom", given, vec![rgb_lost]),
            ("rgb", "custom", rgb.into(), vec![]),
            // Values that cannot be computed fall back to the file's CMYK value.
            ("rgb", "cmyk", given, vec![]),
            ("spotcolor", "spotcolor", given, vec![]),
        ] {
            let (set, warnings) = parse_set(&spot_xml(cmyk_method, rgb_method), &[])?;
            let spot = set.spot_colors.values().next();
            assert_eq!(spot, Some(&SpotColor::new("S", expected)));
            assert!(
                warnings
                    .into_iter()
                    .eq(issues.into_iter().map(Warning::Map))
            );
        }

        for (cmyk_method, rgb_method, own, issues) in [
            ("spotcolor", "spotcolor", None, vec![]),
            ("spotcolor", "cmyk", None, vec![]),
            ("rgb", "spotcolor", None, vec![]),
            ("spotcolor", "custom", None, vec![rgb_lost]),
            ("custom", "spotcolor", Some(given), vec![]),
            ("custom", "custom", Some(given), vec![rgb_lost]),
            ("rgb", "custom", Some(rgb.into()), vec![]),
        ] {
            let mixed = mixed_xml(cmyk_method, rgb_method);
            let file = [spot_xml("custom", "cmyk"), mixed].concat();
            let (set, warnings) = parse_set(&file, &[])?;
            let definition = &set.values().next().ok_or("no color")?.definition;
            assert_eq!(definition.cmyk, own, "{cmyk_method} {rgb_method}");
            assert_eq!(definition.components.len(), 1);
            assert!(
                warnings
                    .into_iter()
                    .eq(issues.into_iter().map(Warning::Map))
            );
        }
        Ok(())
    }
}
