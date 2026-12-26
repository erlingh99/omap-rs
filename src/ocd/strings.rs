//! Parameter strings: the tab-separated records that hold colors,
//! georeferencing, templates, notes and display settings.
//!
//! A record's first field runs up to the first tab. Each later field is a
//! one-character code followed by its value, up to the next tab.

use binrw::binrw;

use crate::ocd::Result;
use crate::ocd::file::{IndexEntry, OcdFile};
use crate::warning::Warnings;

/// The record types this crate reads or writes.
pub mod kind {
    /// A background map (template).
    pub const TEMPLATE: i32 = 8;
    /// A color.
    pub const COLOR: i32 = 9;
    /// A spot color separation.
    pub const SPOT_COLOR: i32 = 10;
    /// The name of a layer of imported objects.
    pub const IMPORT_LAYER: i32 = 13;
    /// The view: center, zoom and display modes.
    pub const VIEW: i32 = 1030;
    /// Scale and georeferencing.
    pub const SCALE: i32 = 1039;
    /// The map notes.
    pub const NOTES: i32 = 1061;
}

/// A string index entry.
#[binrw]
#[brw(little)]
#[derive(Debug, Clone, Default)]
pub struct StringIndexEntry {
    pub position: u32,
    pub size: u32,
    pub kind: i32,
    pub object_index: u32,
}

impl IndexEntry for StringIndexEntry {
    const SIZE: usize = 16;

    fn position(&self) -> u32 {
        self.position
    }

    /// A deleted string has a negative kind.
    fn is_live(&self) -> bool {
        self.kind >= 0
    }
}

/// One parameter string.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParameterString {
    pub kind: i32,
    pub text: String,
}

impl ParameterString {
    /// The first field, up to the first tab.
    pub fn first(&self) -> &str {
        self.text.split('\t').next().unwrap_or_default()
    }

    /// The coded fields after the first, in order, as code and value.
    pub fn fields(&self) -> impl Iterator<Item = (char, &str)> {
        self.text.split('\t').skip(1).filter_map(|field| {
            let mut chars = field.chars();
            let code = chars.next()?;
            Some((code, chars.as_str()))
        })
    }
}

/// Every parameter string in `file` that is not deleted, in file order.
pub fn read_strings(file: &OcdFile, warnings: &mut Warnings) -> Result<Vec<ParameterString>> {
    let entries: Vec<StringIndexEntry> = file.index(file.header().first_string_block, warnings)?;
    let mut strings = Vec::with_capacity(entries.len());
    for entry in entries {
        let bytes = file.bytes_from(entry.position)?;
        let room = bytes.get(..entry.size as usize);
        let is_cut = room.is_none();
        let bytes = room.unwrap_or(bytes);
        let end = bytes.iter().position(|&b| b == 0);
        if is_cut && end.is_none() {
            warnings.map("the file is damaged: a color or setting ends too early");
        }
        let end = end.unwrap_or(bytes.len());
        file.count_read(end)?;
        strings.push(ParameterString {
            kind: entry.kind,
            text: String::from_utf8_lossy(&bytes[..end]).into_owned(),
        });
    }
    Ok(strings)
}

/// The value of a field as a number, if it is one.
pub fn number(value: &str) -> Option<f64> {
    value.trim().parse().ok().filter(|v: &f64| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::ParameterString;

    #[test]
    fn fields_follow_the_first_field_and_skip_empty_ones() {
        let string = ParameterString {
            kind: 9,
            text: "Black\tn0\t\tc0\tk100".to_owned(),
        };
        assert_eq!(string.first(), "Black");
        assert_eq!(
            string.fields().collect::<Vec<_>>(),
            [('n', "0"), ('c', "0"), ('k', "100")]
        );
    }
}
