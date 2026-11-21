//! Make sure that the `Omap` type and its components are `Send`, `Sync` and `Clone`.

#![cfg(feature = "xml")]

use omap::Omap;

fn assert_send<T: Send>() {}
fn assert_sync<T: Sync>() {}
fn assert_clone<T: Clone>() {}

#[test]
fn a_parsed_map_is_send_sync_and_clone() {
    assert_send::<Omap>();
    assert_sync::<Omap>();
    assert_clone::<Omap>();
}

#[test]
fn handles_are_copy_and_hashable() {
    fn assert_handle<T: Copy + Eq + std::hash::Hash + Send + Sync>() {}

    assert_handle::<omap::symbols::SymbolId>();
    assert_handle::<omap::symbols::PointSymbolId>();
    assert_handle::<omap::symbols::LinePathSymbolId>();
    assert_handle::<omap::symbols::AreaPathSymbolId>();
    assert_handle::<omap::symbols::PathSymbolId>();
    assert_handle::<omap::colors::ColorId>();
    assert_handle::<omap::colors::SpotColorId>();
    assert_handle::<omap::objects::ObjectId>();
    assert_handle::<omap::parts::MapPartId>();
}
