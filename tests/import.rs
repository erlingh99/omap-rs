//! Copying symbols and objects from one map to another.

#![cfg(feature = "xml")]

use std::num::NonZeroU32;

use geo_types::{LineString, Point};
use omap::colors::{Cmyk, Color, ColorId, SpotColor, SpotColorId, SymbolColor};
use omap::objects::{LineObject, PointObject};
use omap::symbols::{CombinedLineSymbol, Component, LineSymbol, PointSymbol, Symbol, SymbolId};
use omap::{Code, Omap, Standard};

fn empty() -> Omap {
    Omap::new(NonZeroU32::new(15_000).expect("nonzero"))
}

fn color(name: &str) -> Color {
    Color::new(name, Cmyk::default())
}

fn add_spot(map: &mut Omap, name: &str) -> SpotColorId {
    let spot = SpotColor::new(name, Cmyk::default());
    map.color_set.spot_colors.add(spot)
}

fn color_names(map: &Omap) -> Vec<&str> {
    map.color_set.values().map(|color| color.name()).collect()
}

fn line(name: &str, color: ColorId) -> LineSymbol {
    LineSymbol::new(Code::new(1, 0, 0), name).with_color(SymbolColor::Color(color))
}

#[test]
fn every_symbol_of_a_standard_imports_into_an_empty_map() {
    let isom = Omap::from_standard(Standard::Isom15000);
    let mut map = empty();

    for symbol in &isom.symbol_set {
        let here = map.import_symbols(&isom, [symbol.id()])[0].expect("it is in isom");
        let copy = map.symbol_set.get(here).expect("was imported");
        assert_eq!(copy.name(), symbol.name());
        let colors = |map: &Omap, symbol: &Symbol| -> Vec<String> {
            symbol
                .colors(&map.symbol_set)
                .into_iter()
                .map(|id| map.color_set.get(id).expect("resolves").name().to_owned())
                .collect()
        };
        assert_eq!(colors(&map, copy), colors(&isom, &symbol));
    }

    assert_eq!(map.symbol_set.len(), isom.symbol_set.len());
    map.validate().expect("nothing refers to the other map");
    let order: Vec<_> = color_names(&isom)
        .into_iter()
        .filter(|name| color_names(&map).contains(name))
        .collect();
    assert_eq!(color_names(&map), order, "the colors keep their order");
    omap::xml::write(&map, &mut Vec::new()).expect("writes");
}

#[test]
fn what_the_map_already_has_is_not_added_again() {
    let isom = Omap::from_standard(Standard::Isom15000);
    let mut map = Omap::from_standard(Standard::Isom15000);
    let first = map.symbol_set.at(0).expect("ISOM has symbols").id();
    map.symbol_set
        .get_mut(first)
        .expect("was found")
        .common_mut()
        .is_hidden = true;

    let ids = isom.symbol_set.iter().map(|symbol| symbol.id());
    let here = map.import_symbols(&isom, ids);
    assert!(here.iter().all(Option::is_some));

    assert_eq!(map.symbol_set.len(), isom.symbol_set.len());
    assert_eq!(map.color_set.len(), isom.color_set.len());
    assert!(
        map.symbol_set
            .get(first)
            .expect("still here")
            .common()
            .is_hidden
    );
}

#[test]
fn a_new_color_goes_above_the_colors_below_it_in_the_other_map() {
    let mut from = empty();
    let _top = from.color_set.add(color("top"));
    let spot = add_spot(&mut from, "spot");
    let new = from.color_set.add(Color::new("new", spot));
    let _unused = add_spot(&mut from, "unused");
    let _bottom = from.color_set.add(color("bottom"));
    let symbol = from.symbol_set.add(line("line", new));
    let mut map = empty();
    for name in ["top", "own", "bottom"] {
        let _id = map.color_set.add(color(name));
    }

    let symbol = map.import_symbols(&from, [symbol])[0].expect("it is there");

    assert_eq!(color_names(&map), ["top", "own", "new", "bottom"]);
    let spots = map.color_set.spot_colors.values();
    assert!(spots.map(|spot| &*spot.name).eq(["spot"]));
    let colors: Vec<_> = map.symbol_set.get(symbol).expect("was imported").colors();
    assert_eq!(colors, [map.color_set.at(2).expect("new").id()]);
    map.validate()
        .expect("the color uses this map's spot color");
}

/// The spot color is there, so the color made of it can be found too.
#[test]
fn a_color_made_of_a_spot_color_that_the_map_has_is_used_as_it_is() {
    let with_grey = || {
        let mut map = empty();
        let black = add_spot(&mut map, "black");
        let grey = map.color_set.add(Color::new("grey", black));
        (map, grey)
    };
    let (mut from, grey) = with_grey();
    let symbol = from.symbol_set.add(line("line", grey));
    let (mut map, grey) = with_grey();

    let symbol = map.import_symbols(&from, [symbol])[0].expect("it is there");

    let colors = map.symbol_set.get(symbol).expect("was imported").colors();
    assert_eq!(colors, [grey]);
    assert_eq!(
        (map.color_set.len(), map.color_set.spot_colors.len()),
        (1, 1)
    );
}

/// Two colors, or two symbols, that are equal but not the same.
#[test]
fn equal_colors_and_symbols_are_not_mixed_up() {
    let mut from = empty();
    let _first = from.color_set.add(color("twin"));
    let second = from.color_set.add(color("twin"));
    let _first = from.symbol_set.add(line("line", second));
    let symbol = from.symbol_set.add(line("line", second));

    let mut same = from.clone();
    assert_eq!(same.import_symbols(&from, [symbol])[0], Some(symbol));
    assert_eq!((same.color_set.len(), same.symbol_set.len()), (2, 2));

    let mut map = empty();
    let here = map.import_symbols(&from, [symbol])[0];
    assert_eq!(map.import_symbols(&from, [symbol])[0], here);
    assert_eq!((map.color_set.len(), map.symbol_set.len()), (1, 1));
}

#[test]
fn objects_come_with_their_symbols() {
    let mut from = Omap::from_standard(Standard::Isom15000);
    let mut combined = CombinedLineSymbol::new(Code::new(2, 0, 0), "combined");
    let black = from.color_set.at(0).expect("ISOM has colors").id();
    let part = from.symbol_set.add(line("part", black));
    combined.components.push(Component::Public(Some(part)));
    let combined = from.symbol_set.add(combined);
    let path = LineString::from(vec![(0., 0.), (1., 1.)]);
    let removed = from
        .add_object(
            from.parts.first().id(),
            PointObject::new(None, Point::new(0., 0.)),
        )
        .expect("the part is in the map");
    let ids = [
        from.add_object(
            from.parts.first().id(),
            LineObject::new(Some(combined.into()), path.clone()),
        )
        .expect("the part is in the map"),
        removed,
        from.add_object(
            from.parts.first().id(),
            PointObject::new(None, Point::new(3., 4.)),
        )
        .expect("the part is in the map"),
        from.add_object(
            from.parts.first().id(),
            LineObject::new(Some(combined.into()), path),
        )
        .expect("the part is in the map"),
    ];
    let _object = from.objects.remove(removed);
    let mut map = empty();

    let here = map
        .import_objects(&from, ids, map.parts.first().id())
        .expect("the part is in the map");

    assert_eq!(here.len(), 3, "the removed object is skipped");
    let symbols: Vec<Option<SymbolId>> = here
        .iter()
        .map(|&id| map.objects.get(id).expect("was imported").symbol())
        .collect();
    assert!(symbols[0].is_some());
    assert_eq!(symbols, [symbols[0], None, symbols[0]]);
    let names: Vec<_> = map.symbol_set.values().map(Symbol::name).collect();
    assert_eq!(names, ["part", "combined"], "a component comes first");
    assert_eq!(color_names(&map).len(), 1);
    map.validate().expect("nothing refers to the other map");
}

#[test]
fn a_symbol_of_the_other_map_that_is_gone_is_not_imported() {
    let mut from = empty();
    let gone = from
        .symbol_set
        .add(PointSymbol::new(Code::default(), "gone"));
    let _removed = from.symbol_set.remove(gone);

    let mut map = empty();

    assert_eq!(map.import_symbols(&from, [gone])[0], None);
    assert!(map.symbol_set.is_empty());
}

#[test]
fn a_symbol_of_any_kind_can_be_added() {
    let mut map = empty();
    let symbol = Symbol::from(PointSymbol::new(Code::default(), "point"));

    let id: SymbolId = map.symbol_set.add(symbol.clone());

    assert_eq!(map.symbol_set.get(id), Some(&symbol));
}
