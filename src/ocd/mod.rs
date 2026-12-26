//! Reading the OCAD format (`.ocd`), versions 12 and 2018.
//!
//! The domain types know nothing of the format: everything about how a map is
//! laid out in an OCAD file, including how handles become the file's color and
//! symbol numbers, lives here.
//!
//! OCAD and the map model do not describe exactly the same things. Reading
//! and writing never fail on a feature only one side has: they skip or
//! approximate it, and report a [`Warning`] for what the map draws
//! differently. What only OCAD's own settings hold, such as print and export
//! settings or display options the map has no place for, is left out
//! without one, as Mapper leaves it out.

mod colors;
mod error;
mod file;
mod geometry;
mod georef;
mod objects;
mod strings;
mod symbols;
mod templates;
mod units;
mod view;

pub use crate::format::{Reading, Warning};
pub use error::{Error, Result};

use std::io::Read;
use std::num::NonZeroU32;

use crate::Omap;
use crate::warning::Warnings;
use file::OcdFile;

/// The symbol set name a map read from OCAD gets, as Mapper names it.
const SYMBOL_SET_NAME: &str = "OCD";

/// The scale a map gets when its file does not state one.
const DEFAULT_SCALE: NonZeroU32 = NonZeroU32::new(15_000).expect("15000 is not zero");

/// Read a map in the OCAD format, versions 12 or 2018.
///
/// # Errors
///
/// Returns an error if the input cannot be read, is not an OCAD file, is of
/// another OCAD version, or is damaged.
pub fn read(mut reader: impl Read) -> Result<Reading> {
    let mut bytes = Vec::new();
    reader.read_to_end(&mut bytes)?;
    let file = OcdFile::new(bytes)?;
    let mut warnings = Warnings::default();

    let strings = strings::read_strings(&file, &mut warnings)?;
    let (colors, color_numbers) = colors::read_colors(&strings);
    let (symbols, symbol_numbers) = symbols::read_symbols(&file, &color_numbers, &mut warnings)?;
    let objects = objects::read_objects(&file, &strings, &symbols, &symbol_numbers, &mut warnings)?;

    let (geo_referencing, grid_spacing) =
        georef::read_georef(&strings, DEFAULT_SCALE, &mut warnings);

    let mut map = Omap::new(DEFAULT_SCALE);
    map.notes = view::read_notes(&strings);
    map.geo_referencing = geo_referencing;
    map.color_set = colors;
    map.symbol_set = symbols;
    map.symbol_set.name = SYMBOL_SET_NAME.to_owned();
    if let Some(part) = map.parts.get_mut(0) {
        for object in objects {
            part.add_object(object);
        }
    }
    map.templates = templates::read_templates(&strings, &mut warnings);
    map.view = view::read_view(&strings, grid_spacing);
    Ok(Reading {
        map,
        warnings: warnings.into_vec(),
    })
}
