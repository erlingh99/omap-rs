//! Combined symbols, and the checks that stop one containing itself.

#![cfg(feature = "xml")]

use omap::symbols::{
    CombinedAreaSymbol, CombinedLineSymbol, CombinedLineSymbolId, Component, LinePathSymbolId,
    LineShape, LineSymbol, LineSymbolId, SymbolKind, SymbolSet,
};
use omap::{Code, Error, Omap};

fn public(id: impl Into<LinePathSymbolId>) -> Component<LineShape> {
    Component::Public(Some(id.into()))
}

/// A line, and a combined line symbol made of it.
fn set() -> (SymbolSet, LineSymbolId, CombinedLineSymbolId) {
    let mut set = SymbolSet::new("test");
    let line = set
        .add(LineSymbol::new(Code::new(101, 0, 0), "line"))
        .expect("adds");
    let combined = set
        .add(CombinedLineSymbol::new(Code::new(102, 0, 0), "combined").with_component(public(line)))
        .expect("adds");
    (set, line, combined)
}

#[test]
fn a_combined_symbol_is_added_with_its_components() {
    let (set, line, combined) = set();

    let added = set.get(combined).expect("was added");
    assert_eq!(added.num_components(), 1);
    assert_eq!(
        added.public_components().collect::<Vec<_>>(),
        [LinePathSymbolId::from(line)]
    );
}

#[test]
fn replace_refuses_a_symbol_that_contains_itself() {
    let (mut set, line, combined) = set();
    let looping = CombinedLineSymbol::new(Code::new(102, 0, 0), "loop")
        .with_component(public(line))
        .with_component(public(combined));

    let refused = set
        .replace(combined, looping)
        .expect_err("would contain itself");

    assert!(matches!(refused.reason(), Error::Cycle));
    assert_eq!(refused.into_value().name(), "loop", "the copy comes back");
    assert_eq!(set.get(combined).expect("unchanged").name(), "combined");
}

#[test]
fn replace_refuses_a_cycle_through_another_symbol() {
    let (mut set, _, inner) = set();
    let outer = set
        .add(CombinedLineSymbol::new(Code::new(103, 0, 0), "outer").with_component(public(inner)))
        .expect("adds");
    let back = CombinedLineSymbol::new(Code::new(102, 0, 0), "back").with_component(public(outer));

    let refused = set.replace(inner, back).expect_err("would contain itself");

    assert!(matches!(refused.reason(), Error::Cycle));
    assert_eq!(set.get(inner).expect("unchanged").name(), "combined");
}

#[test]
fn replace_takes_a_combined_symbol_without_a_cycle() {
    let (mut set, line, combined) = set();
    let other = set
        .add(LineSymbol::new(Code::new(104, 0, 0), "other"))
        .expect("adds");
    let changed = CombinedLineSymbol::new(Code::new(102, 0, 0), "changed")
        .with_component(public(line))
        .with_component(public(other));

    let old = set.replace(combined, changed).expect("no cycle");

    assert_eq!(old.name(), "combined");
    assert_eq!(set.get(combined).expect("replaced").num_components(), 2);
}

#[cfg(feature = "serde")]
#[test]
fn deserializing_a_set_where_a_symbol_contains_itself_fails() {
    let (set, line, combined) = set();
    let json = serde_json::to_string(&set).expect("serializes");
    let line_key = serde_json::to_string(&LinePathSymbolId::from(line)).expect("serializes");
    let combined_key =
        serde_json::to_string(&LinePathSymbolId::from(combined)).expect("serializes");
    let looping = json.replace(
        &format!(r#""Public":{line_key}"#),
        &format!(r#""Public":{combined_key}"#),
    );
    assert_ne!(looping, json, "the component was pointed at its own symbol");

    let error = serde_json::from_str::<SymbolSet>(&looping).expect_err("a cycle");

    assert!(
        error.to_string().contains("contains itself"),
        "refused for the cycle, not for its shape: {error}"
    );
    serde_json::from_str::<SymbolSet>(&json).expect("the set as written reads back");
}

/// The next handle the set will issue, taken from a clone that issued it
/// first. Once the set issues it too, the two name different symbols.
fn handle_not_yet_issued_here(set: &SymbolSet) -> CombinedLineSymbolId {
    let mut fork = set.clone();
    fork.add(CombinedLineSymbol::new(Code::default(), "in the fork"))
        .expect("adds")
}

#[test]
fn add_refuses_a_component_named_by_a_handle_not_yet_issued_here() {
    let (mut set, _, _) = set();
    let foreign = handle_not_yet_issued_here(&set);
    let before = set.len();

    let refused = set
        .add(CombinedLineSymbol::new(Code::default(), "self").with_component(public(foreign)))
        .expect_err("the set has not issued it");

    assert!(matches!(refused.reason(), Error::UnknownComponent));
    assert_eq!(set.len(), before);
    assert_eq!(refused.into_value().name(), "self", "the symbol comes back");
    let next = set
        .add(CombinedLineSymbol::new(Code::default(), "next"))
        .expect("adds");
    assert_eq!(next, foreign, "the handle it named is the one issued next");
    assert_eq!(set.get(next).expect("resolves").num_components(), 0);
}

/// `combined`'s symbol with `component` added at the end.
fn with_added(
    set: &SymbolSet,
    combined: CombinedLineSymbolId,
    component: Component<LineShape>,
) -> CombinedLineSymbol {
    let mut changed = set.get(combined).expect("resolves").clone();
    changed.add_component(component);
    changed
}

#[test]
fn a_component_is_added_by_replacing_with_a_changed_copy() {
    let (mut set, line, combined) = set();
    let other = set
        .add(LineSymbol::new(Code::new(104, 0, 0), "other"))
        .expect("adds");

    let changed = with_added(&set, combined, public(other));
    set.replace(combined, changed).expect("no cycle");

    assert_eq!(
        set.get(combined)
            .expect("replaced")
            .public_components()
            .collect::<Vec<_>>(),
        [LinePathSymbolId::from(line), LinePathSymbolId::from(other)]
    );
}

#[test]
fn a_copy_with_a_component_that_contains_the_symbol_is_refused() {
    let (mut set, _, inner) = set();
    let outer = set
        .add(CombinedLineSymbol::new(Code::new(103, 0, 0), "outer").with_component(public(inner)))
        .expect("adds");

    let looping = with_added(&set, inner, public(outer));

    assert!(matches!(
        set.replace(inner, looping)
            .expect_err("would contain itself")
            .reason(),
        Error::Cycle
    ));
    assert_eq!(set.get(inner).expect("unchanged").num_components(), 1);
}

#[test]
fn replacements_refuse_handles_not_yet_issued_here() {
    let (mut set, _, combined) = set();
    let foreign = handle_not_yet_issued_here(&set);

    let changed = with_added(&set, combined, public(foreign));

    assert!(matches!(
        set.replace(combined, changed)
            .expect_err("names an unknown symbol")
            .reason(),
        Error::UnknownComponent
    ));
    assert_eq!(set.get(combined).expect("unchanged").num_components(), 1);
}

#[test]
fn a_new_component_may_not_name_a_removed_symbol() {
    let (mut set, line, _) = set();
    let _removed = set.remove(line).expect("resolves");

    let refused = set
        .add(CombinedLineSymbol::new(Code::default(), "waits").with_component(public(line)))
        .expect_err("the symbol is gone");
    assert!(matches!(refused.reason(), Error::UnknownComponent));
    // Not the set's combined symbol, which already has `line` as a component.
    let other = set
        .add(CombinedLineSymbol::new(Code::default(), "other"))
        .expect("adds");
    let changed = with_added(&set, other, public(line));
    assert!(matches!(
        set.replace(other, changed)
            .expect_err("names an unknown symbol")
            .reason(),
        Error::UnknownComponent
    ));
}

#[test]
fn a_copy_that_still_names_a_removed_symbol_goes_back() {
    let (mut set, line, combined) = set();
    let other = set
        .add(LineSymbol::new(Code::new(104, 0, 0), "other"))
        .expect("adds");
    let _removed = set.remove(line).expect("resolves");

    let changed = with_added(&set, combined, public(other));
    set.replace(combined, changed)
        .expect("the removed component does not block the new one");

    assert_eq!(set.get(combined).expect("replaced").num_components(), 2);
}

#[test]
fn a_combined_symbol_reads_back_with_its_kind() {
    let mut map = Omap::new(omap::Standard::Isom15000.scale_denominator());
    let (line_set, _, _) = set();
    map.symbol_set = line_set;
    map.symbol_set
        .add(CombinedAreaSymbol::new(Code::new(104, 0, 0), "empty"))
        .expect("adds");
    let mut bytes = Vec::new();
    omap::xml::write(&map, &mut bytes).expect("writes");

    let read = omap::xml::read(bytes.as_slice()).expect("reads");

    let kind = |name| {
        read.symbol_set
            .find_by_name(name)
            .expect("read back")
            .kind()
    };
    assert_eq!(kind("combined"), SymbolKind::CombinedLine, "made of a line");
    assert_eq!(kind("empty"), SymbolKind::CombinedArea, "as it was written");
}
