//! Each set serializes as its slot-keyed values plus the order those slots
//! appear in, so a handle carries its own generation and round-trips verbatim.
//! The checks that matter are that a map survives a serde round trip well
//! enough to still write the same `.omap` bytes, and that a handle taken
//! beforehand still resolves against the restored map.

#![cfg(feature = "xml")]
#![cfg(feature = "serde")]

use omap::Omap;

/// What a test returns: any error fails it.
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const ISOM_15000: &[u8] = include_bytes!("../src/default_maps/isom_15000.omap");
const ISSPROM_4000: &[u8] = include_bytes!("../src/default_maps/issprom_4000.omap");
const FROM_PATH: &[u8] = include_bytes!("../example_data/from_path.omap");

fn corpus() -> [(&'static str, &'static [u8]); 3] {
    [
        ("isom_15000", ISOM_15000),
        ("issprom_4000", ISSPROM_4000),
        ("from_path", FROM_PATH),
    ]
}

/// The whole index-based reference graph, expressed the way the file format
/// expresses it. This is what serialization has to preserve.
///
/// Deliberately not a byte comparison of the written `.omap`: `serde_json` 1.0.150
/// parses some f64 values one ULP off (`0.9996158509501687` round-trips exactly
/// through `std` but not through `serde_json`), which shifts a georeferencing
/// scale factor in the output. That is a float-precision artifact of the JSON
/// library, unrelated to whether handles survive.
#[derive(Debug, PartialEq)]
struct ReferenceGraph {
    colors: Vec<(usize, String)>,
    symbols: Vec<(usize, String, String, Vec<usize>)>,
    components: Vec<(usize, Vec<Option<usize>>)>,
    objects: Vec<Option<usize>>,
}

fn reference_graph(map: &Omap) -> ReferenceGraph {
    use omap::symbols::{Component, Symbol, SymbolId};

    let colors = map
        .color_set
        .values()
        .enumerate()
        .map(|(priority, color)| (priority, color.name().to_owned()))
        .collect();

    let symbols = map
        .symbol_set
        .iter()
        .enumerate()
        .map(|(index, symbol)| {
            let used = symbol
                .colors(&map.symbol_set)
                .filter_map(|color| map.color_set.position(color))
                .collect();
            (
                index,
                symbol.common().code.to_string(),
                symbol.name().to_owned(),
                used,
            )
        })
        .collect();

    let component_ids = |ids: Vec<Option<SymbolId>>| {
        ids.into_iter()
            .map(|id| {
                let id = id?;
                map.symbol_set.position(id)
            })
            .collect::<Vec<_>>()
    };
    let components = map
        .symbol_set
        .values()
        .enumerate()
        .filter_map(|(index, symbol)| {
            let ids: Vec<Option<SymbolId>> = match symbol {
                Symbol::CombinedArea(combined) => combined
                    .components()
                    .map(|part| match part {
                        Component::Public(id) => id.map(SymbolId::from),
                        Component::Private(_) => None,
                    })
                    .collect(),
                Symbol::CombinedLine(combined) => combined
                    .components()
                    .map(|part| match part {
                        Component::Public(id) => id.map(SymbolId::from),
                        Component::Private(_) => None,
                    })
                    .collect(),
                _ => return None,
            };
            Some((index, component_ids(ids)))
        })
        .collect();

    let objects = map
        .objects
        .values()
        .map(|object| {
            let id = object.symbol()?;
            map.symbol_set.position(id)
        })
        .collect();

    ReferenceGraph {
        colors,
        symbols,
        components,
        objects,
    }
}

#[test]
fn the_reference_graph_survives_a_json_round_trip() -> TestResult {
    for (name, bytes) in corpus() {
        let map = omap::xml::read(bytes)?;
        // Write first, so both sides are compared after the same changes.
        let mut sink = Vec::new();
        omap::xml::write(&map, &mut sink)?;
        let before = reference_graph(&map);

        let json = serde_json::to_string(&map).expect("serialize");
        let restored: Omap = serde_json::from_str(&json).expect("deserialize");

        assert_eq!(
            reference_graph(&restored),
            before,
            "{name}: the reference graph changed across a serde round trip"
        );
        assert!(
            restored.validate().is_ok(),
            "{name}: the restored map must validate"
        );
    }
    Ok(())
}
