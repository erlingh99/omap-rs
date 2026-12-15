//! Narrowing symbol and color handles to a kind.

#![cfg(feature = "xml")]

use omap::{
    Code, Omap,
    colors::{ColorId, ColorKind, MixedColorId, SpotColorId},
    symbols::{
        AreaSymbolId, CombinedLineSymbolId, LinePathSymbolId, LineSymbolId, PathSymbolId,
        PointSymbolId, SymbolId, TextSymbolId,
    },
};

/// What a test returns: any error fails it.
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn isom() -> TestResult<Omap> {
    Ok(omap::xml::read(
        include_bytes!("../src/default_maps/isom_15000.omap").as_slice(),
    )?)
}

#[test]
fn a_line_narrows_to_every_handle_that_may_name_a_line_and_no_other() -> TestResult {
    let map = isom()?;
    let gully = map
        .symbol_set
        .find_by_code(Code::new(107, 0, 0))
        .expect("ISOM has an erosion gully");

    assert_eq!(gully.code(), Code::new(107, 0, 0));
    let line: LineSymbolId = gully.narrow().expect("a line");
    let line_path: LinePathSymbolId = gully.narrow().expect("a line");
    let path: PathSymbolId = gully.narrow().expect("a line");
    assert_eq!(SymbolId::from(line), gully.id());
    assert_eq!(SymbolId::from(line_path), gully.id());
    assert_eq!(SymbolId::from(path), gully.id());

    assert!(gully.narrow::<PointSymbolId>().is_none());
    assert!(gully.narrow::<TextSymbolId>().is_none());
    assert!(gully.narrow::<AreaSymbolId>().is_none());
    assert!(gully.narrow::<CombinedLineSymbolId>().is_none());
    Ok(())
}

#[test]
fn a_narrowed_color_handle_names_the_same_color() -> TestResult {
    let map = isom()?;
    let spot = map
        .color_set
        .iter()
        .find(|color| color.kind() == ColorKind::Spot)
        .expect("ISOM has a spot color");
    let mixed = map
        .color_set
        .iter()
        .find(|color| color.kind() == ColorKind::Mixed)
        .expect("ISOM has a mixed color");

    let spot_id: SpotColorId = spot.narrow().expect("a spot color");
    let mixed_id: MixedColorId = mixed.narrow().expect("a mixed color");
    assert_eq!(ColorId::from(spot_id), spot.id());
    assert_eq!(ColorId::from(mixed_id), mixed.id());
    assert_eq!(spot.narrow::<MixedColorId>(), None);
    Ok(())
}
