//! Colors: type 9 parameter strings for colors and type 10 for spot color
//! separations.
//!
//! The file names a color by its number, not by its position. The order of
//! the color records is the drawing order, top first, which becomes the
//! colors' priority. Separations become spot colors, placed after every
//! color and sorted by number, as Mapper does; colors become mixed colors of
//! those spot colors.

use std::collections::HashMap;

use crate::colors::{
    Cmyk, Color, ColorComponent, ColorSet, MixedColor, MixedColorValues, Source, SpotColor,
    SpotColorId, SymbolColor,
};
use crate::ocd::strings::{self, ParameterString, kind};
use crate::warning::{Warning, Warnings};
use crate::{NonNegativeF64, UnitF64};

/// The name Mapper and OCAD give the registration color.
const REGISTRATION_BLACK: &str = "Registration black";

/// How far CMYK may differ from the one its spot colors make and still be
/// taken as made by them: half a percent.
const CMYK_TOLERANCE: f64 = 0.005;

/// The file's color numbers, and the colors they name.
#[derive(Debug, Default)]
pub struct ColorNumbers(HashMap<i32, SymbolColor>);

impl ColorNumbers {
    /// The color `number` names. A number the file does not define is no
    /// color, and is reported once.
    pub fn get(&self, number: i32, warnings: &mut Warnings) -> SymbolColor {
        if let Some(color) = self.0.get(&number) {
            return *color;
        }
        warnings.add(Warning::UnknownColor(number));
        SymbolColor::NoColor
    }
}

/// Read the color set from the file's parameter strings.
pub fn read_colors(strings: &[ParameterString]) -> (ColorSet, ColorNumbers) {
    let mut separations: Vec<(i32, SpotColor)> = strings
        .iter()
        .filter(|string| string.kind == kind::SPOT_COLOR)
        .filter_map(read_separation)
        .collect();
    separations.sort_by_key(|(number, _)| *number);

    let mut colors = ColorSet::new();
    let mut spots = SpotIds::new();
    for (_, color) in separations {
        let name = color.spotcolor_name.clone();
        let id = SpotColorId(colors.push(color).0);
        spots.entry(name).or_insert(id);
    }
    let mut numbers = ColorNumbers::default();
    let separation_count = colors.len();
    for string in strings.iter().filter(|string| string.kind == kind::COLOR) {
        let Some((number, mut color, cmyk)) = read_color(string, &spots) else {
            continue;
        };
        let read = if is_registration_black(&color, cmyk, separation_count) {
            SymbolColor::RegistrationBlack
        } else {
            if !color.components.is_empty() && cmyk_close(cmyk, color.cmyk_from_spotcolors(&colors))
            {
                color.values = MixedColorValues::Both {
                    cmyk: Source::SpotColors,
                    rgb: Source::SpotColors,
                };
            }
            SymbolColor::Color(colors.push(color))
        };
        numbers.0.insert(number, read);
    }
    // The spot colors go below all others.
    colors
        .0
        .sort_by_key(|color| matches!(color, Color::Spot(_)));
    (colors, numbers)
}

/// The separations by name.
type SpotIds = HashMap<String, SpotColorId>;

fn cmyk_close(a: Cmyk, b: Cmyk) -> bool {
    [(a.c, b.c), (a.m, b.m), (a.y, b.y), (a.k, b.k)]
        .into_iter()
        .all(|(a, b)| (a.get() - b.get()).abs() <= CMYK_TOLERANCE)
}

/// A percentage field as a fraction, if it is a percentage.
fn percent(value: &str) -> Option<UnitF64> {
    strings::number(value)
        .filter(|value| (0.0..=100.0).contains(value))
        .map(|value| UnitF64::clamped_from(value / 100.))
}

/// Set the CMYK channel `code` names, if it names one.
fn set_channel(cmyk: &mut Cmyk, code: char, value: &str) {
    let Some(value) = percent(value) else {
        return;
    };
    match code {
        'c' => cmyk.c = value,
        'm' => cmyk.m = value,
        'y' => cmyk.y = value,
        'k' => cmyk.k = value,
        _ => (),
    }
}

/// A separation and its number.
fn read_separation(string: &ParameterString) -> Option<(i32, SpotColor)> {
    let name = string.first();
    let mut number = None;
    let mut cmyk = Cmyk::default();
    // Mapper's defaults for a separation that states no screen.
    let mut screen_angle_deg = 45.;
    let mut screen_frequency = 150.;
    for (code, value) in string.fields() {
        match code {
            'n' => number = value.trim().parse().ok(),
            'c' | 'm' | 'y' | 'k' => set_channel(&mut cmyk, code, value),
            'f' => {
                if let Some(tenths) = number_at_least_zero(value) {
                    screen_frequency = tenths / 10.;
                }
            }
            'a' => {
                if let Some(angle) = number_at_least_zero(value) {
                    screen_angle_deg = angle;
                }
            }
            _ => (),
        }
    }
    let mut color = SpotColor::new(name, name, cmyk);
    color.screen_angle_deg = screen_angle_deg;
    color.screen_frequency = NonNegativeF64::clamped_from(screen_frequency);
    Some((number?, color))
}

fn number_at_least_zero(value: &str) -> Option<f64> {
    strings::number(value).filter(|value| *value >= 0.)
}

/// Whether a color is the registration color: so named with full black, or a
/// full share of every separation with full CMYK, as Mapper decides.
fn is_registration_black(color: &MixedColor, cmyk: Cmyk, separation_count: usize) -> bool {
    let full = |channel: UnitF64| channel.get() >= 1.;
    // Mapper writes it with full CMYK, so full black is enough.
    (full(cmyk.k) && color.name == REGISTRATION_BLACK)
        || (!color.components.is_empty()
            && color.components.len() == separation_count
            && full(cmyk.c)
            && full(cmyk.m)
            && full(cmyk.y)
            && full(cmyk.k)
            && color.components.iter().all(|share| full(share.factor)))
}

/// A color, its number and the CMYK the file gives it.
fn read_color(string: &ParameterString, spots: &SpotIds) -> Option<(i32, MixedColor, Cmyk)> {
    let mut number = None;
    let mut cmyk = Cmyk::default();
    let mut opacity = UnitF64::one();
    let mut overprint = false;
    let mut components = Vec::new();
    let mut separation_name = None;
    for (code, value) in string.fields() {
        match code {
            'n' => number = value.trim().parse().ok(),
            'c' | 'm' | 'y' | 'k' => set_channel(&mut cmyk, code, value),
            'o' => overprint = value.trim().parse::<i32>().is_ok_and(|o| o != 0),
            't' => opacity = percent(value).unwrap_or(opacity),
            's' => separation_name = Some(value),
            'p' => {
                // A share belongs to the separation named just before it.
                let Some(&color) = separation_name.take().and_then(|name| spots.get(name)) else {
                    continue;
                };
                let factor = UnitF64::clamped_from(strings::number(value).unwrap_or(0.) / 100.);
                components.push(ColorComponent { factor, color });
            }
            _ => (),
        }
    }
    let mut color = MixedColor::new(string.first(), components);
    color.opacity = opacity;
    color.knockout = !overprint;
    color.values = MixedColorValues::RgbFromCmyk {
        cmyk: Source::Given(cmyk),
    };
    Some((number?, color, cmyk))
}
