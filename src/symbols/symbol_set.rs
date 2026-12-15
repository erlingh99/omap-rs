use std::collections::HashSet;

use super::{Symbol, SymbolMut};
use crate::collection::sealed::RawHandle as _;
use crate::references::{Live, Reference, References};
use crate::{
    Changes, Code, Collection, Entry, Error, Handle, Iter, Kind, Refused, Result, symbols::SymbolId,
};

/// The map's symbols, in file order.
///
/// A symbol's position is its index in the file and in Mapper's symbol pane.
/// A handle to a removed symbol is written as `-1`. A [`SymbolId`] keeps
/// naming the same symbol across [`SymbolSet::sort`], and stops resolving
/// once that symbol is removed.
///
/// A typed handle returns its symbol's own type:
///
/// ```
/// # use omap::{Code, symbols::{LineSymbol, SymbolSet}};
/// let mut symbol_set = SymbolSet::new("Custom");
/// let line = symbol_set.add(LineSymbol::new(Code::new(101, 0, 0), "Contour")).expect("adds");
/// let contour: &LineSymbol = symbol_set.get(line).expect("was just added");
/// # let _ = contour;
/// ```
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize))]
pub struct SymbolSet {
    /// The name, such as `ISOM 2017-2`.
    pub name: String,
    pub(crate) symbols: Symbols,
}

/// The symbols of a [`SymbolSet`].
pub(crate) type Symbols = Collection<SymbolId>;

/// Refuses a symbol set where a combined symbol contains itself.
#[cfg(feature = "serde")]
impl<'de> serde::Deserialize<'de> for SymbolSet {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(serde::Deserialize)]
        struct Repr {
            name: String,
            symbols: Symbols,
        }
        let Repr { name, symbols } = Repr::deserialize(deserializer)?;
        if symbols.has_cycle() {
            return Err(serde::de::Error::custom(
                "a combined symbol contains itself",
            ));
        }
        Ok(Self { name, symbols })
    }
}

impl SymbolSet {
    /// An empty symbol set.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            symbols: Symbols::new(),
        }
    }

    /// The number of symbols.
    pub fn len(&self) -> usize {
        self.symbols.len()
    }

    /// Whether there are no symbols.
    pub fn is_empty(&self) -> bool {
        self.symbols.is_empty()
    }

    /// Whether this set issued `id`, even if the symbol was since removed.
    pub(crate) fn issued<I: Handle<Item = Symbol>>(&self, id: I) -> bool {
        self.symbols.issued(id)
    }

    /// Whether `id` names a symbol here of its kind.
    pub fn contains<I: Handle<Item = Symbol>>(&self, id: I) -> bool {
        self.symbols.contains(id)
    }

    /// The file index of `id`'s symbol, or `None` if it was removed.
    pub fn position(&self, id: impl Handle<Item = Symbol>) -> Option<usize> {
        self.symbols.position(id)
    }

    /// The symbol at file index `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, SymbolId, Symbol>> {
        self.symbols.at(position)
    }

    /// The symbol at `position`, to change. Its kind cannot change.
    pub fn at_mut(&mut self, position: usize) -> Option<SymbolMut<'_>> {
        self.symbols.at_mut(position).map(Symbol::as_mut)
    }

    /// Adds a symbol at the end and returns its typed handle.
    ///
    /// # Errors
    ///
    /// Returns `symbol` with [`Error::UnknownComponent`] if it is a
    /// combined symbol with a public component that is not in this set.
    pub fn add<S: Kind>(&mut self, symbol: S) -> Result<S::Id, Refused<S>>
    where
        S::Id: Handle<Item = Symbol>,
    {
        let symbol = self.admit(None, symbol)?;
        Ok(self.symbols.push(symbol))
    }

    /// Inserts a symbol at file index `position`.
    ///
    /// # Errors
    ///
    /// Returns `symbol` in a [`Refused`] if `position > self.len()`, or for
    /// the reasons in [`Self::add`].
    pub fn insert<S: Kind>(&mut self, position: usize, symbol: S) -> Result<S::Id, Refused<S>>
    where
        S::Id: Handle<Item = Symbol>,
    {
        let symbol = self.admit(None, symbol)?;
        self.symbols.insert(position, symbol)
    }

    /// Swaps the symbols at two file indices.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if either position is past the
    /// end.
    pub fn swap(&mut self, first: usize, second: usize) -> Result<()> {
        self.symbols.swap(first, second)
    }

    /// The symbol `id` names, or `None` if it was removed.
    pub fn get<I: Handle<Item = Symbol>>(&self, id: I) -> Option<&I::Target> {
        self.symbols.get(id)
    }

    /// `id` as a handle of type `I`, or `None` if its symbol was removed or is
    /// of a kind `I` cannot name.
    ///
    /// ```
    /// # use omap::{Code, symbols::{LinePathSymbolId, LineSymbol, SymbolId, SymbolSet}};
    /// let mut symbol_set = SymbolSet::new("Custom");
    /// let any = SymbolId::from(symbol_set.add(LineSymbol::new(Code::new(101, 0, 0), "Contour")).expect("adds"));
    /// let line: Option<LinePathSymbolId> = symbol_set.narrow(any);
    /// assert!(line.is_some());
    /// ```
    pub fn narrow<I: Handle<Item = Symbol>>(&self, id: impl Handle<Item = Symbol>) -> Option<I> {
        self.symbols.narrow(id)
    }

    /// The symbol `id` names, to change. A handle to several kinds returns a
    /// [`SymbolMut`], which cannot change the kind.
    pub fn get_mut<I: Handle<Item = Symbol>>(&mut self, id: I) -> Option<I::Mut<'_>> {
        self.symbols.get_mut(id)
    }

    /// Replaces `id`'s symbol with one of the same kind and returns the old one.
    /// Objects using the symbol use the new one.
    ///
    /// This is how a symbol in the set gets a new public component: change a
    /// copy, then put it back here.
    ///
    /// ```
    /// # use omap::{Code, symbols::{CombinedLineSymbol, LineSymbol, Component, SymbolSet}};
    /// let mut set = SymbolSet::new("Custom");
    /// let line = set.add(LineSymbol::new(Code::default(), "line")).expect("adds");
    /// let combined = set
    ///     .add(CombinedLineSymbol::new(Code::default(), "combined"))
    ///     .expect("adds");
    ///
    /// let mut changed = set.get(combined).expect("was added").clone();
    /// changed.add_component(Component::Public(Some(line.into())));
    /// set.replace(combined, changed).expect("no cycle");
    /// # assert_eq!(set.get(combined).expect("was added").num_components(), 1);
    /// ```
    ///
    /// # Errors
    ///
    /// Returns `symbol` in a [`Refused`]:
    /// - [`Error::NotFound`] if `id` names no symbol here.
    /// - [`Error::Cycle`] if `symbol` would contain itself.
    /// - [`Error::UnknownComponent`] if it has a public component that is
    ///   neither in this set nor already a component of the symbol it
    ///   replaces.
    pub fn replace<S: Kind>(&mut self, id: S::Id, symbol: S) -> Result<S, Refused<S>>
    where
        S::Id: Handle<Item = Symbol>,
    {
        if !self.symbols.contains(id) {
            return Err(Refused::new(symbol, Error::NotFound));
        }
        let symbol = self.admit(Some(SymbolId(id.key())), symbol)?;
        self.symbols.replace(id, symbol)
    }

    /// Checks `symbol` with [`Symbols::admit`], and returns it in a
    /// [`Refused`] if the set refuses it.
    fn admit<S: Kind>(&self, target: Option<SymbolId>, symbol: S) -> Result<S, Refused<S>>
    where
        S::Id: Handle<Item = Symbol>,
    {
        let symbol = symbol.into_item();
        let verdict = self.symbols.admit(target, &symbol);
        let symbol = of_kind::<S>(symbol);
        match verdict {
            Ok(()) => Ok(symbol),
            Err(reason) => Err(Refused::new(symbol, reason)),
        }
    }

    /// Removes and returns `id`'s symbol. Objects that use it keep a handle
    /// that no longer resolves.
    pub fn remove(&mut self, id: impl Handle<Item = Symbol>) -> Option<Symbol> {
        self.symbols.remove(id)
    }

    /// Every symbol with its handle.
    pub fn iter(&self) -> Iter<'_, SymbolId> {
        self.symbols.iter()
    }

    /// What changed here since `base`, an earlier clone of these symbols. See
    /// [`Changes`].
    pub fn changes_since(&self, base: &Self) -> Changes<SymbolId> {
        self.symbols.changes_since(&base.symbols)
    }

    /// Every symbol.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Symbol> + ExactSizeIterator + Clone {
        self.symbols.values()
    }

    /// Every symbol, to change. Kinds cannot change.
    pub fn values_mut(&mut self) -> impl Iterator<Item = SymbolMut<'_>> {
        self.symbols.values_mut().map(Symbol::as_mut)
    }

    /// Every symbol that `matches`, to change.
    pub fn filter_mut(
        &mut self,
        matches: impl Fn(&Symbol) -> bool,
    ) -> impl Iterator<Item = SymbolMut<'_>> {
        self.symbols.values_mut_where(matches).map(Symbol::as_mut)
    }

    /// Removes and returns every symbol that `matches`.
    pub fn remove_where(&mut self, matches: impl Fn(&Symbol) -> bool) -> Vec<Symbol> {
        self.symbols.remove_where(matches)
    }

    /// Every symbol of type `S` with its typed handle.
    pub fn iter_of<S: Kind>(&self) -> impl Iterator<Item = Entry<'_, S::Id, S>>
    where
        S::Id: Handle<Item = Symbol>,
    {
        self.symbols.iter_of()
    }

    /// The first symbol with this [`Code`].
    pub fn find_by_code(&self, code: Code) -> Option<Entry<'_, SymbolId, Symbol>> {
        self.iter().find(|symbol| symbol.common().code == code)
    }

    /// The first symbol with this name.
    pub fn find_by_name(&self, name: &str) -> Option<Entry<'_, SymbolId, Symbol>> {
        self.iter().find(|symbol| symbol.common().name == name)
    }

    /// Sorts the symbols by [`Code`].
    pub fn sort(&mut self) {
        self.symbols.sort_by_key(|symbol| symbol.common().code);
    }
}

/// Converts `symbol` back to `S`, the type it was made from.
fn of_kind<S: Kind>(symbol: Symbol) -> S
where
    S::Id: Handle<Item = Symbol>,
{
    match S::from_item(symbol) {
        Some(symbol) => symbol,
        None => unreachable!(
            "`one_kind!` builds `into_item` and `from_item` from one variant, so they round-trip"
        ),
    }
}

/// The symbols a value reaches through public combined-symbol components, at
/// any depth.
///
/// Each symbol comes once, however many paths lead to it, so the walk ends
/// even if the components form a cycle. A component no longer in the set is
/// skipped.
pub(crate) struct Reached<'a> {
    symbols: &'a Symbols,
    pending: Vec<SymbolId>,
    visited: HashSet<SymbolId>,
}

impl<'a> Iterator for Reached<'a> {
    type Item = (SymbolId, &'a Symbol);

    fn next(&mut self) -> Option<Self::Item> {
        while let Some(id) = self.pending.pop() {
            if !self.visited.insert(id) {
                continue;
            }
            let Some(symbol) = self.symbols.get(id) else {
                continue;
            };
            push_public_components(symbol, &mut self.pending);
            return Some((id, symbol));
        }
        None
    }
}

/// Pushes every symbol `value` names through a public component.
fn push_public_components(value: &impl References, pending: &mut Vec<SymbolId>) {
    value.references(&mut |reference| {
        if let Reference::Symbol(id) = reference {
            pending.push(id);
        }
    });
}

impl Symbols {
    /// The symbols `value` reaches. See [`Reached`].
    fn reached_by(&self, value: &impl References) -> Reached<'_> {
        let mut pending = Vec::new();
        push_public_components(value, &mut pending);
        Reached {
            symbols: self,
            pending,
            visited: HashSet::new(),
        }
    }

    /// Whether some combined symbol contains itself.
    #[cfg(any(feature = "serde", feature = "xml"))]
    pub(crate) fn has_cycle(&self) -> bool {
        self.iter().any(|symbol| {
            self.reached_by(symbol.value())
                .any(|(id, _)| id == symbol.id())
        })
    }

    /// Checks that `symbol` may be in this set: as a new symbol, or in place
    /// of `target`. Each public component must name a symbol in the set, or
    /// already be a component of `target`'s symbol.
    ///
    /// # Errors
    ///
    /// Returns [`Error::UnknownComponent`] if a public component breaks
    /// that rule, or [`Error::Cycle`] if `symbol` would reach `target`.
    fn admit(&self, target: Option<SymbolId>, symbol: &Symbol) -> Result<()> {
        let mut kept = Vec::new();
        if let Some(old) = target.and_then(|target| self.get(target)) {
            push_public_components(old, &mut kept);
        }
        let mut unknown = false;
        symbol.references(&mut |reference| {
            if let Reference::Symbol(id) = reference {
                unknown |= !self.contains(id) && !kept.contains(&id);
            }
        });
        if unknown {
            return Err(Error::UnknownComponent);
        }
        if let Some(target) = target
            && self.reached_by(symbol).any(|(id, _)| id == target)
        {
            return Err(Error::Cycle);
        }
        Ok(())
    }
}

impl SymbolSet {
    /// The symbols `value` reaches through public combined-symbol components,
    /// at any depth. See [`Reached`].
    pub(crate) fn symbols_reached_by(&self, value: &impl References) -> Reached<'_> {
        self.symbols.reached_by(value)
    }

    /// Removes references to missing colors and symbols.
    pub(crate) fn prune(&mut self, live: &Live) {
        for symbol in self.symbols.values_mut_where(|symbol| symbol.dangles(live)) {
            symbol.prune(live);
        }
    }
}

impl<'a> IntoIterator for &'a SymbolSet {
    type Item = Entry<'a, SymbolId, Symbol>;
    type IntoIter = Iter<'a, SymbolId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::SymbolSet;
    use crate::{
        Code, NonNegativeF64,
        symbols::{
            AreaOrLineSymbol, AreaSymbol, CombinedAreaSymbol, LinePathSymbolId, LineSymbol,
            PointSymbol, PointSymbolId, SymbolId, SymbolMut,
        },
    };

    use crate::symbols::{CombinedLineSymbol, CombinedLineSymbolId, Component, Symbol};

    /// A combined line symbol named `name` made of `components`.
    fn combined(name: &str, components: &[LinePathSymbolId]) -> CombinedLineSymbol {
        components.iter().fold(
            CombinedLineSymbol::new(Code::default(), name),
            |symbol, &id| symbol.with_component(Component::Public(Some(id))),
        )
    }

    /// Adds `component` to `target` without any checks.
    fn force_component(
        set: &mut SymbolSet,
        target: CombinedLineSymbolId,
        component: LinePathSymbolId,
    ) {
        let position = set.position(target).expect("resolves");
        let Some(Symbol::CombinedLine(symbol)) = set.symbols.at_mut(position) else {
            panic!("a combined line symbol");
        };
        symbol.add_component(Component::Public(Some(component)));
    }

    /// `a` contains `b`, and `b` was forced to contain `a`.
    fn cycle() -> (SymbolSet, CombinedLineSymbolId) {
        let mut set = SymbolSet::new("cycle");
        let line = set.add(line_of_length(2.)).expect("adds");
        let b = set.add(combined("b", &[line.into()])).expect("adds");
        let a = set.add(combined("a", &[b.into()])).expect("adds");
        force_component(&mut set, b, a.into());
        (set, a)
    }

    /// A line symbol with this minimum length.
    fn line_of_length(length: f64) -> LineSymbol {
        let mut line = LineSymbol::new(Code::default(), "line");
        line.minimum_length = NonNegativeF64::try_from(length).expect("non-negative");
        line
    }

    #[test]
    fn walking_a_forced_cycle_ends_with_the_right_answers() {
        let (mut set, a) = cycle();
        // A symbol outside the cycle, so the search walks all of it.
        let elsewhere = SymbolId::from(
            set.add(LineSymbol::new(Code::default(), "elsewhere"))
                .expect("adds"),
        );
        let symbol = set.get(a).expect("resolves");

        assert!(!symbol.contains_symbol(&set, elsewhere));
        assert!(
            symbol.contains_symbol(&set, SymbolId::from(a)),
            "a reaches itself"
        );
        assert!((symbol.minimum_length(&set) - 2.).abs() < f64::EPSILON);
    }

    #[test]
    fn the_minimum_length_is_the_smallest_reached_at_any_depth() {
        let mut set = SymbolSet::new("nested");
        let short = set.add(line_of_length(2.)).expect("adds");
        let long = set.add(line_of_length(5.)).expect("adds");
        let inner = set.add(combined("inner", &[short.into()])).expect("adds");
        let mut outer = combined("outer", &[long.into(), inner.into()]);
        outer.add_component(Component::Private(line_of_length(3.)));
        let outer = set.add(outer).expect("adds");

        let length = set.get(outer).expect("resolves").minimum_length(&set);

        assert!((length - 2.).abs() < f64::EPSILON, "{length}");
    }

    #[test]
    fn the_minimum_area_is_the_smallest_reached_at_any_depth() {
        let area_of = |area: f64| {
            AreaSymbol::new(Code::default(), "area")
                .with_minimum_area(NonNegativeF64::try_from(area).expect("non-negative"))
        };
        let mut set = SymbolSet::new("nested");
        let large = set.add(area_of(9.)).expect("adds");
        let small = set.add(area_of(4.)).expect("adds");
        let line = set.add(line_of_length(1.)).expect("adds");
        let inner = set
            .add(
                CombinedAreaSymbol::new(Code::default(), "inner")
                    .with_component(Component::Public(Some(small.into())))
                    .with_component(Component::Public(Some(line.into()))),
            )
            .expect("adds");
        let outer = set
            .add(
                CombinedAreaSymbol::new(Code::default(), "outer")
                    .with_component(Component::Public(Some(large.into())))
                    .with_component(Component::Public(Some(inner.into())))
                    .with_component(Component::Private(AreaOrLineSymbol::Area(area_of(6.)))),
            )
            .expect("adds");

        let area = set.get(outer).expect("resolves").minimum_area(&set);

        assert!((area - 4.).abs() < f64::EPSILON, "{area}");
    }

    #[test]
    fn reaching_a_symbol_by_two_paths_is_no_cycle() {
        let mut set = SymbolSet::new("diamond");
        let line = set.add(line_of_length(4.)).expect("adds");
        let shared = set.add(combined("shared", &[line.into()])).expect("adds");
        let left = set.add(combined("left", &[shared.into()])).expect("adds");
        let right = set.add(combined("right", &[shared.into()])).expect("adds");
        let top = set
            .add(combined("top", &[left.into(), right.into()]))
            .expect("adds");
        let symbol = set.get(top).expect("resolves");

        assert!(symbol.contains_symbol(&set, SymbolId::from(line)));
        assert!((symbol.minimum_length(&set) - 4.).abs() < f64::EPSILON);
    }

    fn set() -> (SymbolSet, crate::symbols::LineSymbolId, PointSymbolId) {
        let mut symbol_set = SymbolSet::new("test");
        let line = symbol_set
            .add(LineSymbol::new(Code::new(101, 0, 0), "contour"))
            .expect("adds");
        let point = symbol_set
            .add(PointSymbol::new(Code::new(115, 0, 0), "knoll"))
            .expect("adds");
        (symbol_set, line, point)
    }

    #[test]
    fn a_handle_resolves_to_the_type_of_its_kind() {
        let (symbol_set, line, point) = set();
        let contour: &LineSymbol = symbol_set.get(line).expect("was added");
        assert_eq!(contour.name(), "contour");

        let any = symbol_set.get(SymbolId::from(point)).expect("was added");
        assert_eq!(any.common().name, "knoll");

        let path = LinePathSymbolId::from(line);
        assert!(symbol_set.get(path).is_some());
        assert!(symbol_set.contains(path));
    }

    #[test]
    fn a_handle_to_several_kinds_changes_the_symbol_but_not_its_kind() {
        let (mut symbol_set, line, _) = set();
        let mut symbol = symbol_set.get_mut(SymbolId::from(line)).expect("was added");
        assert!(matches!(symbol, SymbolMut::Line(_)));
        symbol.common_mut().name = "index contour".to_owned();

        let contour = symbol_set.get(line).expect("was added");
        assert_eq!(contour.name(), "index contour");
    }

    #[test]
    fn replace_keeps_the_handle_and_the_position() {
        let (mut symbol_set, line, point) = set();
        let old = symbol_set
            .replace(line, LineSymbol::new(Code::new(102, 0, 0), "index contour"))
            .expect("a line symbol cannot cycle");
        assert_eq!(old.name(), "contour");

        let order: Vec<SymbolId> = symbol_set.iter().map(|symbol| symbol.id()).collect();
        assert_eq!(order, [SymbolId::from(line), SymbolId::from(point)]);
        let new = symbol_set.get(line).expect("still resolves");
        assert_eq!(new.name(), "index contour");
    }

    #[test]
    fn replace_of_a_removed_symbol_adds_nothing() {
        let (mut symbol_set, line, _) = set();
        let _removed = symbol_set.remove(line);
        let refused = symbol_set
            .replace(line, LineSymbol::new(Code::default(), "x"))
            .expect_err("the symbol is gone");
        assert!(matches!(refused.reason(), crate::Error::NotFound));
        assert_eq!(symbol_set.len(), 1);
    }

    #[test]
    fn iter_of_yields_only_that_type_with_typed_handles() {
        let (symbol_set, _, point) = set();
        let points: Vec<_> = symbol_set
            .iter_of::<PointSymbol>()
            .map(|symbol| symbol.id())
            .collect();
        assert_eq!(points, [point]);
    }

    #[test]
    fn get_mut_through_a_wrong_or_foreign_handle_copies_nothing() {
        let (mut symbol_set, line, _) = set();
        let copy = symbol_set.clone();
        // A point handle to `line`'s slot, which holds a line symbol.
        let wrong_kind = PointSymbolId(SymbolId::from(line).0);
        // A point handle from another set, in the same slot as `line`.
        let foreign: PointSymbolId = SymbolSet::new("other")
            .add(PointSymbol::new(Code::default(), "foreign"))
            .expect("adds");

        assert!(symbol_set.get_mut(wrong_kind).is_none());
        assert!(symbol_set.get_mut(foreign).is_none());
        assert!(std::ptr::eq(
            symbol_set.get(line).expect("was added"),
            copy.get(line).expect("was added"),
        ));
    }
}
