//! What a format has no place for is reported when a map is written, and what it
//! has is kept.

#![cfg(feature = "ocd")]

mod ocad;

use omap::symbols::Symbol;
use omap::{Code, NonNegativeF64, Omap, ocd};

fn mm(value: f64) -> NonNegativeF64 {
    NonNegativeF64::clamped_from(value)
}

fn code() -> Code {
    Code::new(101, 0, 0)
}

fn empty_map() -> Omap {
    Omap::new(std::num::NonZeroU32::new(10_000).expect("not zero"))
}

/// `map` written to a file with `extension` and read again, and the warnings of
/// writing it.
fn through(extension: &str, map: &Omap) -> (Omap, Vec<String>) {
    assert_eq!(extension, "ocd");
    let mut written = Vec::new();
    let warnings = ocd::write(map, &mut written).expect("writes");
    let reading = ocd::read(written.as_slice()).expect("reads");
    assert_eq!(reading.warnings, [], "of reading what was written");
    let warnings = warnings.iter().map(ToString::to_string).collect();
    (reading.map, warnings)
}

/// `symbol`, as the only one of `map`, through a file with `extension`.
fn symbol_through(extension: &str, symbol: impl Into<Symbol>, map: &Omap) -> (Symbol, Vec<String>) {
    let mut map = map.clone();
    let _id = map.symbol_set.add_symbol(symbol);
    let (map, warnings) = through(extension, &map);
    assert_eq!(map.symbol_set.len(), 1);
    let symbol = map.symbol_set.values().next().expect("has a symbol");
    (symbol.clone(), warnings)
}

#[track_caller]
fn assert_warns(warnings: &[String], expected: &[&str]) {
    assert_eq!(warnings.len(), expected.len(), "{warnings:?}");
    for (warning, expected) in warnings.iter().zip(expected) {
        assert!(warning.contains(expected), "{warning:?}, not {expected:?}");
    }
}
