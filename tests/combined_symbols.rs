//! Combined symbols read back from a file.

#![cfg(feature = "xml")]

use omap::geo_types::LineString;
use omap::objects::{LineObject, MapObject};
use omap::symbols::{
    AreaSymbol, CombinedAreaSymbol, CombinedLineSymbol, Component, LineSymbol, Symbol, SymbolId,
    SymbolKind,
};
use omap::{Code, Omap, xml};

#[test]
fn a_combined_symbol_reads_back_with_its_kind() {
    let mut map = Omap::new(omap::Standard::Isom15000.scale_denominator());
    let symbols = &mut map.symbol_set;
    let line = symbols.add_line_symbol(LineSymbol::new(Code::new(101, 0, 0), "line"));
    let combined =
        symbols.add_combined_line_symbol(CombinedLineSymbol::new(Code::new(102, 0, 0), "combined"));
    symbols
        .add_line_component(combined, Component::Public(Some(line.into())))
        .expect("is no cycle");
    let _empty =
        symbols.add_combined_area_symbol(CombinedAreaSymbol::new(Code::new(104, 0, 0), "empty"));
    let area = symbols.add_area_symbol(AreaSymbol::new(Code::new(105, 0, 0), "area"));
    let removed =
        symbols.add_combined_area_symbol(CombinedAreaSymbol::new(Code::new(106, 0, 0), "removed"));
    symbols
        .add_area_component(removed, Component::Public(Some(area.into())))
        .expect("is no cycle");
    let _removed = symbols.remove(SymbolId::from(area));
    let mut bytes = Vec::new();
    xml::write(&map, &mut bytes).expect("writes");

    let read = xml::read(bytes.as_slice()).expect("reads");

    let kind = |name| {
        read.symbol_set
            .find_by_name(name)
            .expect("read back")
            .kind()
    };
    assert_eq!(kind("combined"), SymbolKind::CombinedLine, "made of a line");
    assert_eq!(kind("empty"), SymbolKind::CombinedArea, "as it was written");
    assert_eq!(kind("removed"), SymbolKind::CombinedArea, "nothing left");
}

/// An empty component says nothing about what the others make.
#[test]
fn a_line_with_an_empty_component_reads_back_with_its_objects() {
    let mut map = Omap::new(omap::Standard::Isom15000.scale_denominator());
    let symbols = &mut map.symbol_set;
    let line = symbols.add_line_symbol(LineSymbol::new(Code::new(101, 0, 0), "line"));
    let empty =
        symbols.add_combined_line_symbol(CombinedLineSymbol::new(Code::new(102, 0, 0), "empty"));
    let combined =
        symbols.add_combined_line_symbol(CombinedLineSymbol::new(Code::new(103, 0, 0), "combined"));
    for component in [
        Component::Public(Some(empty.into())),
        Component::Public(Some(line.into())),
    ] {
        symbols
            .add_line_component(combined, component)
            .expect("is no cycle");
    }
    let path = LineString::from(vec![(0., 0.), (1., 0.)]);
    map.parts
        .get_mut(0)
        .expect("a map has a part")
        .add_object(LineObject::new(Some(combined.into()), path));
    let mut bytes = Vec::new();
    xml::write(&map, &mut bytes).expect("writes");

    let read = xml::read(bytes.as_slice()).expect("reads");

    let kinds: Vec<_> = read.symbol_set.values().map(Symbol::kind).collect();
    assert_eq!(
        kinds,
        [
            SymbolKind::Line,
            SymbolKind::CombinedLine,
            SymbolKind::CombinedLine
        ]
    );
    let object = read.iter_all_objects().next().expect("is kept");
    assert!(matches!(object, MapObject::Line(_)), "{object:?}");
}
