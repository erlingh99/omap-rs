//! Clones of a map share their contents until one side changes them.

#![cfg(feature = "xml")]

use omap::Omap;
use omap::objects::{MapObject, ObjectId};
use omap::symbols::{Symbol, SymbolId};

/// What a test returns: any error fails it.
type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const FROM_PATH: &[u8] = include_bytes!("../example_data/from_path.omap");
const ISOM_15000: &[u8] = include_bytes!("../src/default_maps/isom_15000.omap");

fn from_path() -> Omap {
    omap::xml::read(FROM_PATH).expect("from_path.omap parses")
}

fn object_ids(map: &Omap) -> Vec<ObjectId> {
    map.objects.iter().map(|entry| entry.id()).collect()
}

fn mark(object: &mut MapObject, value: &str) {
    let _previous = object
        .tags_mut()
        .insert("edited".to_owned(), value.to_owned());
}

fn marked(map: &Omap, id: ObjectId) -> Option<&str> {
    map.objects
        .get(id)
        .expect("the object is in the part")
        .tags()
        .get("edited")
        .map(String::as_str)
}

#[test]
fn editing_a_clone_leaves_the_original_unchanged() {
    let mut original = from_path();
    let ids = object_ids(&original);
    let symbol = original
        .symbol_set
        .iter()
        .map(|symbol| symbol.id())
        .next()
        .expect("the map has symbols");
    let symbol_name = original
        .symbol_set
        .get(symbol)
        .expect("the symbol resolves")
        .name()
        .to_owned();
    let part = original.parts.first().id();
    let part_name = original.parts.first().name.clone();

    let mut copy = original.clone();
    mark(copy.objects.get_mut(ids[0]).expect("resolves"), "copy");
    copy.symbol_set
        .get_mut(symbol)
        .expect("resolves")
        .common_mut()
        .name = "renamed".to_owned();
    copy.parts.get_mut(part).expect("resolves").name = "renamed".to_owned();

    assert_eq!(marked(&original, ids[0]), None);
    assert_eq!(
        original.symbol_set.get(symbol).expect("resolves").name(),
        symbol_name
    );
    assert_eq!(original.parts.first().name, part_name);

    mark(
        original.objects.get_mut(ids[1]).expect("resolves"),
        "original",
    );
    assert_eq!(marked(&copy, ids[0]), Some("copy"));
    assert_eq!(marked(&copy, ids[1]), None);
    assert_eq!(marked(&original, ids[1]), Some("original"));
}

/// How many objects use the symbol with `code` after a write and read.
fn written_objects_with(map: &Omap, code: omap::Code) -> TestResult<usize> {
    let mut bytes = Vec::new();
    omap::xml::write(map, &mut bytes)?;
    let read = omap::xml::read(bytes.as_slice())?;
    Ok(read
        .objects
        .values()
        .filter_map(MapObject::symbol)
        .filter_map(|symbol| read.symbol_set.get(symbol))
        .filter(|symbol| symbol.common().code == code)
        .count())
}

#[test]
fn going_back_to_a_clone_undoes_a_symbol_removal() -> TestResult {
    let mut map = from_path();
    let symbol = map
        .objects
        .values()
        .find_map(MapObject::symbol)
        .expect("an object has a symbol");
    let code = map.symbol_set.get(symbol).expect("resolves").common().code;
    let index = map.symbol_set.position(symbol).expect("resolves");
    let before = written_objects_with(&map, code)?;
    assert!(before > 0);
    let snapshot = map.clone();

    let removed = map.symbol_set.remove(symbol).expect("resolves");
    assert_eq!(removed.common().code, code);
    assert_eq!(written_objects_with(&map, code)?, 0);

    map = snapshot;

    assert_eq!(map.symbol_set.position(symbol), Some(index));
    assert_eq!(written_objects_with(&map, code)?, before);
    Ok(())
}

#[test]
fn pruning_copies_only_what_held_a_dangling_reference() {
    let mut map = from_path();
    let objects: Vec<(ObjectId, Option<SymbolId>)> = map
        .objects
        .iter()
        .map(|object| (object.id(), object.symbol()))
        .collect();
    let gone = objects
        .iter()
        .find_map(|&(_, symbol)| symbol)
        .expect("an object has a symbol");
    let kept = map
        .symbol_set
        .iter()
        .map(|symbol| symbol.id())
        .find(|&id| {
            id != gone
                && !matches!(
                    map.symbol_set.get(id).expect("resolves"),
                    Symbol::CombinedArea(_) | Symbol::CombinedLine(_)
                )
        })
        .expect("another symbol that is not combined");
    let _removed = map.symbol_set.remove(gone).expect("resolves");
    let copy = map.clone();

    map.prune_dangling_references();
    map.validate().expect("nothing dangles after pruning");

    let shared = |map: &Omap, id| {
        std::ptr::eq(
            map.objects.get(id).expect("resolves"),
            copy.objects.get(id).expect("resolves"),
        )
    };
    for &(id, symbol) in &objects {
        assert_eq!(shared(&map, id), symbol != Some(gone), "{symbol:?}");
    }
    assert!(std::ptr::eq(
        map.symbol_set.get(kept).expect("resolves"),
        copy.symbol_set.get(kept).expect("resolves"),
    ));

    let again = map.clone();
    map.prune_dangling_references();
    for &(id, _) in &objects {
        assert!(std::ptr::eq(
            map.objects.get(id).expect("resolves"),
            again.objects.get(id).expect("resolves"),
        ));
    }
}

/// A combined symbol with only public components, its first component, and a color of that component.
fn combined_of_public_components(
    map: &Omap,
) -> Option<(SymbolId, SymbolId, omap::colors::ColorId)> {
    use omap::symbols::{Component, Symbol};
    map.symbol_set
        .iter()
        .map(|symbol| symbol.id())
        .find_map(|id| {
            let symbol = map.symbol_set.get(id)?;
            let components: Vec<SymbolId> = match symbol {
                Symbol::CombinedArea(c) => c
                    .components()
                    .map(|p| match p {
                        Component::Public(id) => id.map(Into::into),
                        Component::Private(_) => None,
                    })
                    .collect::<Option<_>>()?,
                Symbol::CombinedLine(c) => c
                    .components()
                    .map(|p| match p {
                        Component::Public(id) => id.map(Into::into),
                        Component::Private(_) => None,
                    })
                    .collect::<Option<_>>()?,
                _ => return None,
            };
            let component = *components.first()?;
            let color = map
                .symbol_set
                .get(component)?
                .colors(&map.symbol_set)
                .next()?;
            Some((id, component, color))
        })
}

#[test]
fn pruning_a_color_gone_from_a_public_part_leaves_the_combined_symbol_shared() {
    let mut map = omap::xml::read(ISOM_15000).expect("bundled map parses");
    let (combined, component, color) =
        combined_of_public_components(&map).expect("a combined symbol of public components");
    let _removed = map.color_set.remove(color).expect("resolves");
    let copy = map.clone();

    map.prune_dangling_references();
    map.validate().expect("nothing dangles after pruning");
    assert!(
        !map.symbol_set
            .get(component)
            .expect("resolves")
            .colors(&map.symbol_set)
            .any(|used| used == color)
    );

    assert!(
        std::ptr::eq(
            map.symbol_set.get(combined).expect("resolves"),
            copy.symbol_set.get(combined).expect("resolves"),
        ),
        "the combined symbol names no color itself"
    );
    assert!(
        !std::ptr::eq(
            map.symbol_set.get(component).expect("resolves"),
            copy.symbol_set.get(component).expect("resolves"),
        ),
        "the component drew with the color"
    );
}

/// As in Mapper, a component whose symbol is gone stays in its place, empty, and
/// is written as `-1`.
#[test]
fn pruning_empties_a_removed_public_part_in_place() {
    use omap::symbols::{Component, Symbol};

    let mut map = omap::xml::read(ISOM_15000).expect("bundled map parses");
    let (combined, component, _) =
        combined_of_public_components(&map).expect("a combined symbol of public components");
    // Whether each component names a symbol, in order.
    let components = |map: &Omap, combined: SymbolId| -> Vec<bool> {
        match map.symbol_set.get(combined).expect("resolves") {
            Symbol::CombinedArea(c) => c
                .components()
                .map(|p| !matches!(p, Component::Public(None)))
                .collect(),
            Symbol::CombinedLine(c) => c
                .components()
                .map(|p| !matches!(p, Component::Public(None)))
                .collect(),
            _ => unreachable!("a combined symbol"),
        }
    };
    let before = components(&map, combined);
    let _removed = map.symbol_set.remove(component).expect("resolves");
    map.validate()
        .expect("a removed component is valid, and written as none");
    let copy = map.clone();

    map.prune_dangling_references();

    map.validate().expect("nothing dangles after pruning");
    let after = components(&map, combined);
    assert_eq!(after.len(), before.len(), "the component keeps its place");
    assert!(!after[0], "the first component was the removed one");
    assert!(!std::ptr::eq(
        map.symbol_set.get(combined).expect("resolves"),
        copy.symbol_set.get(combined).expect("resolves"),
    ));

    let mut bytes = Vec::new();
    omap::xml::write(&map, &mut bytes).expect("writes");
    let reread = omap::xml::read(bytes.as_slice()).expect("reads back");
    let reread_combined = reread
        .symbol_set
        .iter()
        .nth(map.symbol_set.position(combined).expect("resolves"))
        .expect("same place")
        .id();
    assert_eq!(
        components(&reread, reread_combined),
        after,
        "an empty component survives a round trip"
    );
}

#[test]
fn an_object_moved_to_another_part_is_changed_since_the_clone() -> TestResult {
    let mut map = from_path();
    let ids = object_ids(&map);
    let base = map.clone();

    let part = map.parts.add(omap::parts::MapPart::new("Second"));
    map.move_object(ids[1], part)?;
    let changes = map.objects.changes_since(&base.objects);

    assert_eq!(changes.changed, [ids[1]]);
    assert!(changes.added.is_empty() && changes.removed.is_empty());
    Ok(())
}
