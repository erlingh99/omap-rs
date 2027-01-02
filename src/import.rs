//! Copying symbols and objects from another map, with what they refer to.

use std::collections::{HashMap, HashSet};

use crate::{
    Collection, Error, Handle, Omap, Result,
    collection::sealed::RawHandle,
    colors::{ColorId, SpotColorId},
    objects::ObjectId,
    parts::MapPartId,
    references::{References as _, Rewrite, own_colors},
    symbols::{Symbol, SymbolId},
};

/// What colors and symbols of another map are in this one.
#[derive(Default)]
struct Imported {
    colors: HashMap<ColorId, ColorId>,
    spot_colors: HashMap<SpotColorId, SpotColorId>,
    symbols: HashMap<SymbolId, SymbolId>,
}

impl Rewrite for Imported {
    fn color(&self, id: ColorId) -> Option<ColorId> {
        self.colors.get(&id).copied()
    }

    fn spot_color(&self, id: SpotColorId) -> Option<SpotColorId> {
        self.spot_colors.get(&id).copied()
    }

    fn symbol<I: RawHandle<Item = Symbol>>(&self, id: I) -> Option<I> {
        Some(I::from_key(
            self.symbols.get(&SymbolId::from_key(id.key()))?.key(),
        ))
    }
}

impl Omap {
    /// Copies the symbols `ids` name in `from` to this map, with their colors
    /// and the symbols they are made of. Returns a handle here for each of `ids`,
    /// or `None` for one that names nothing in `from`.
    ///
    /// Colors and symbols this map already has are used as they are, so
    /// importing a symbol twice gives the same handle. A symbol is the same if
    /// everything but whether it is hidden or protected is. New symbols are
    /// added at the end. A new color goes right above every color of this map
    /// that is below it in `from`, or at the end if there is none.
    ///
    /// ```
    /// # use omap::{Code, Omap, symbols::LineSymbol};
    /// # use std::num::NonZeroU32;
    /// # let scale = NonZeroU32::new(15_000).expect("nonzero");
    /// let mut other = Omap::new(scale);
    /// let contour = other
    ///     .symbol_set
    ///     .add(LineSymbol::new(Code::new(101, 0, 0), "Contour"));
    ///
    /// let mut map = Omap::new(scale);
    /// let here = map.import_symbols(&other, [contour]);
    /// let contour = here[0].expect("it is in `other`");
    /// assert!(map.symbol_set.contains(contour));
    /// ```
    pub fn import_symbols<I: Handle<Item = Symbol>>(
        &mut self,
        from: &Self,
        ids: impl IntoIterator<Item = I>,
    ) -> Vec<Option<I>> {
        let ids: Vec<_> = ids
            .into_iter()
            .map(|id| from.symbol_set.contains(id).then_some(id))
            .collect();
        let symbols = ids.iter().flatten().map(|id| SymbolId::from_key(id.key()));
        let imported = self.import_with_what_they_use(from, symbols.collect());
        ids.into_iter().map(|id| imported.symbol(id?)).collect()
    }

    /// Copies objects from another map to `part`, with their symbols as in
    /// [`Self::import_symbols`]. Returns their handles here, in the order of `ids`.
    /// A handle that names nothing in `from` is skipped.
    ///
    /// The objects keep their coordinates on paper. To keep their place on the
    /// ground, reproject a copy of the other map first:
    ///
    /// ```
    /// # use omap::Omap;
    /// # fn import(map: &mut Omap, other: &Omap) -> omap::Result<()> {
    /// let mut other = other.clone();
    /// other.reproject(map.geo_referencing.clone())?;
    /// let ids = other.objects.iter().map(|object| object.id());
    /// let part = map.parts.first().id();
    /// let imported = map.import_objects(&other, ids, part)?;
    /// # assert_eq!(imported.len(), other.objects.len());
    /// # Ok(())
    /// # }
    /// # let empty = |scale| Omap::new(std::num::NonZeroU32::new(scale).expect("nonzero"));
    /// # import(&mut empty(15_000), &empty(10_000)).expect("both are local");
    /// ```
    ///
    /// # Errors
    ///
    /// Changes nothing and returns [`Error::NotFound`] if `part` is not in this map.
    pub fn import_objects(
        &mut self,
        from: &Self,
        ids: impl IntoIterator<Item = ObjectId>,
        part: MapPartId,
    ) -> Result<Vec<ObjectId>> {
        if !self.parts.contains(part) {
            return Err(Error::NotFound);
        }
        let objects: Vec<_> = ids
            .into_iter()
            .filter_map(|id| from.objects.get(id))
            .collect();
        let symbols = objects
            .iter()
            .filter_map(|object| object.symbol())
            .collect();
        let imported = self.import_with_what_they_use(from, symbols);

        objects
            .into_iter()
            .map(|object| {
                let mut object = object.clone();
                object.rewrite(&imported);
                self.add_object(part, object)
            })
            .collect()
    }

    /// Makes sure this map has the symbols `ids` name in `from`, and what they refer
    /// to.
    fn import_with_what_they_use(&mut self, from: &Self, ids: Vec<SymbolId>) -> Imported {
        let mut symbols = HashSet::new();
        let mut colors = HashSet::new();
        for id in ids {
            let Some(symbol) = from.symbol_set.get(id) else {
                continue;
            };
            for (id, symbol) in from.symbol_set.symbols_of(symbol).chain([(id, symbol)]) {
                symbols.insert(id);
                colors.extend(own_colors(symbol));
            }
        }
        let mut imported = Imported::default();
        self.import_colors(from, &colors, &mut imported);

        // In the order of `from`, but each after its components.
        for symbol in &from.symbol_set {
            if !symbols.contains(&symbol.id()) {
                continue;
            }
            let components = from.symbol_set.symbols_of(symbol.value());
            for (id, symbol) in components.chain([(symbol.id(), symbol.value())]) {
                if !imported.symbols.contains_key(&id) {
                    self.import_one(id, symbol, &mut imported);
                }
            }
        }
        imported
    }

    /// Imports a symbol whose components and colors are `imported`.
    fn import_one(&mut self, id: SymbolId, symbol: &Symbol, imported: &mut Imported) {
        let mut symbol = symbol.clone();
        symbol.rewrite(imported);
        // In a clone, the symbol itself comes before others like it.
        let itself = self
            .symbol_set
            .get(id)
            .is_some_and(|existing| is_same_symbol(existing, &symbol));
        let existing = itself.then_some(id).or_else(|| {
            self.symbol_set
                .iter()
                .find(|existing| is_same_symbol(existing, &symbol))
                .map(|existing| existing.id())
        });
        let here = existing.unwrap_or_else(|| self.symbol_set.add(symbol));
        let _new = imported.symbols.insert(id, here);
    }

    /// Makes sure this map has `colors` of `from`, and the spot colors they are
    /// made of. Colors that both maps have are noted even if not in `colors`, as
    /// new colors are placed by them.
    fn import_colors(&mut self, from: &Self, colors: &HashSet<ColorId>, imported: &mut Imported) {
        let spots = &from.color_set.spot_colors;
        imported.spot_colors =
            equal_items(&spots.colors, &self.color_set.spot_colors.colors, |spot| {
                Some(spot.clone())
            });
        let components = colors.iter().filter_map(|&id| from.color_set.get(id));
        let needed: HashSet<SpotColorId> = components
            .flat_map(|color| color.components())
            .map(|component| component.color)
            .collect();
        for spot in spots {
            if needed.contains(&spot.id()) && !imported.spot_colors.contains_key(&spot.id()) {
                let here = self.color_set.spot_colors.add(spot.value().clone());
                let _new = imported.spot_colors.insert(spot.id(), here);
            }
        }

        imported.colors = equal_items(&from.color_set.colors, &self.color_set.colors, |color| {
            let is_missing = |id| spots.contains(id) && !imported.spot_colors.contains_key(&id);
            if color.components().iter().any(|part| is_missing(part.color)) {
                return None;
            }
            let mut color = color.clone();
            color.rewrite(imported);
            Some(color)
        });
        // From the lowest, so each is placed by the ones below it.
        for entry in from.color_set.iter().rev() {
            let id = entry.id();
            if !colors.contains(&id) || imported.colors.contains_key(&id) {
                continue;
            }
            let mut color = entry.value().clone();
            color.rewrite(imported);
            let position = self.position_above_lower(from, id, imported);
            let Ok(here) = self.color_set.insert(position, color) else {
                unreachable!("the position of a color, or the end, is in range")
            };
            let _new = imported.colors.insert(id, here);
        }
    }

    /// The position right above the colors that are below `id` in `from`.
    fn position_above_lower(&self, from: &Self, id: ColorId, imported: &Imported) -> usize {
        from.color_set
            .iter()
            .rev()
            .take_while(|color| color.id() != id)
            .filter_map(|color| self.color_set.position(imported.color(color.id())?))
            .min()
            .unwrap_or(self.color_set.len())
    }
}

/// The items of `from` that `here` has too, with the handle there. `as_here` gives an
/// item as it would be in `here`.
///
/// Equal items are matched one to one while there are enough of them, so that
/// importing twice finds what was added the first time.
fn equal_items<Id: Handle + Eq + std::hash::Hash>(
    from: &Collection<Id>,
    here: &Collection<Id>,
    as_here: impl Fn(&Id::Item) -> Option<Id::Item>,
) -> HashMap<Id, Id>
where
    Id::Item: PartialEq,
{
    let mut found = HashMap::new();
    let mut taken = HashSet::new();
    for entry in from.iter() {
        let Some(item) = as_here(entry.value()) else {
            continue;
        };
        let equal: Vec<Id> = here
            .iter()
            .filter(|existing| *existing.value() == item)
            .map(|existing| existing.id())
            .collect();
        let same = equal
            .iter()
            .find(|&&id| id == entry.id())
            .or_else(|| equal.iter().find(|id| !taken.contains(*id)))
            .or_else(|| equal.first());
        if let Some(&same) = same {
            let _is_new = taken.insert(same);
            let _new = found.insert(entry.id(), same);
        }
    }
    found
}

/// Whether the two are the same symbol. As in Mapper, whether they are hidden
/// or protected makes no difference.
fn is_same_symbol(a: &Symbol, b: &Symbol) -> bool {
    if a.code() != b.code() || a.name() != b.name() {
        return false;
    }
    let mut b = b.clone();
    b.common_mut().is_hidden = a.common().is_hidden;
    b.common_mut().is_protected = a.common().is_protected;
    *a == b
}
