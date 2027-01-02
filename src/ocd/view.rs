//! The map notes (type 1061) and the view (type 1030), which is not read.

use crate::ocd::strings::{ParameterString, kind};

/// The map notes, with OCAD's CR LF line breaks as LF.
pub(super) fn read_notes(strings: &[ParameterString]) -> String {
    strings
        .iter()
        .filter(|string| string.kind == kind::NOTES)
        .map(|string| string.text.replace("\r\n", "\n"))
        .collect()
}

/// The notes string, if there are notes.
pub(super) fn write_notes(notes: &str) -> Option<ParameterString> {
    (!notes.is_empty())
        .then(|| ParameterString::free_text(kind::NOTES, &notes.replace('\n', "\r\n")))
}

/// The view string, with the fields Mapper writes, for the view of a new map.
pub(super) fn write_view() -> ParameterString {
    let mut string = ParameterString::new(kind::VIEW, "");
    string.push('x', 0);
    string.push('y', 0);
    string.push('z', 1);
    string.push('v', 0);
    string.push('m', 50);
    string.push('t', 50);
    string.push('b', 50);
    string.push('c', 50);
    string.push('h', 0);
    string.push('d', 0);
    string.push('k', 0);
    string
}
