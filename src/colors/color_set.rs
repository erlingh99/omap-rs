use super::{Cmyk, Color, ColorId, Rgb, SpotColor, SpotColorId};

use crate::references::{Live, References as _};
use crate::{Changes, Collection, Entry, Iter, Result};

/// The spot colors that the colors of a map are made of. Their order has no meaning.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct SpotColorSet {
    pub(crate) colors: Collection<SpotColorId>,
}

impl SpotColorSet {
    /// The number of spot colors.
    pub fn len(&self) -> usize {
        self.colors.len()
    }

    /// Whether there are no spot colors.
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }

    /// Whether this set issued `id`, even if the color was since removed.
    pub(crate) fn issued(&self, id: SpotColorId) -> bool {
        self.colors.issued(id)
    }

    /// Whether `id` names a spot color here.
    pub fn contains(&self, id: SpotColorId) -> bool {
        self.colors.contains(id)
    }

    /// The place of the spot color `id` names, or `None` if it was removed.
    pub fn position(&self, id: SpotColorId) -> Option<usize> {
        self.colors.position(id)
    }

    /// The spot color at `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, SpotColorId, SpotColor>> {
        self.colors.at(position)
    }

    /// Adds a spot color at the end.
    pub fn add(&mut self, color: SpotColor) -> SpotColorId {
        self.colors.push(color)
    }

    /// The spot color `id` names, or `None` if it was removed.
    pub fn get(&self, id: SpotColorId) -> Option<&SpotColor> {
        self.colors.get(id)
    }

    /// The spot color `id` names, to change.
    pub fn get_mut(&mut self, id: SpotColorId) -> Option<&mut SpotColor> {
        self.colors.get_mut(id)
    }

    /// Removes and returns `id`'s spot color. Colors made of it keep a handle that no
    /// longer resolves.
    pub fn remove(&mut self, id: SpotColorId) -> Option<SpotColor> {
        self.colors.remove(id)
    }

    /// Every spot color with its handle.
    pub fn iter(&self) -> Iter<'_, SpotColorId> {
        self.colors.iter()
    }

    /// Every spot color.
    pub fn values(
        &self,
    ) -> impl DoubleEndedIterator<Item = &SpotColor> + ExactSizeIterator + Clone {
        self.colors.values()
    }

    /// What changed here since `base`, an earlier clone of these spot colors. See
    /// [`Changes`].
    pub fn changes_since(&self, base: &Self) -> Changes<SpotColorId> {
        self.colors.changes_since(&base.colors)
    }

    /// The first spot color with this name.
    pub fn find_by_name(&self, name: &str) -> Option<Entry<'_, SpotColorId, SpotColor>> {
        self.iter().find(|color| color.name == name)
    }
}

impl<'a> IntoIterator for &'a SpotColorSet {
    type Item = Entry<'a, SpotColorId, SpotColor>;
    type IntoIter = Iter<'a, SpotColorId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

/// The map's colors, in priority order, and the spot colors they can be made of.
///
/// A color's position is its priority: a color is drawn on top of every
/// color after it.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorSet {
    pub(crate) colors: Collection<ColorId>,
    /// The spot colors that colors can be made of.
    pub spot_colors: SpotColorSet,
}

impl ColorSet {
    /// An empty color set.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of colors.
    pub fn len(&self) -> usize {
        self.colors.len()
    }

    /// Whether there are no colors.
    pub fn is_empty(&self) -> bool {
        self.colors.is_empty()
    }

    /// Whether this set issued `id`, even if the color was since removed.
    pub(crate) fn issued(&self, id: ColorId) -> bool {
        self.colors.issued(id)
    }

    /// Whether `id` names a color here.
    pub fn contains(&self, id: ColorId) -> bool {
        self.colors.contains(id)
    }

    /// The priority of the color `id` names, or `None` if it was removed.
    pub fn position(&self, id: ColorId) -> Option<usize> {
        self.colors.position(id)
    }

    /// The color at priority `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, ColorId, Color>> {
        self.colors.at(position)
    }

    /// The color at `position`, to change.
    pub fn at_mut(&mut self, position: usize) -> Option<&mut Color> {
        self.colors.at_mut(position)
    }

    /// Adds a color with the lowest priority.
    pub fn add(&mut self, color: Color) -> ColorId {
        self.colors.push(color)
    }

    /// Inserts a color at priority `position`.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::PositionOutOfRange`] if `position > self.len()`.
    pub fn insert(&mut self, position: usize, color: Color) -> Result<ColorId> {
        self.colors.insert(position, color)
    }

    /// The color `id` names, or `None` if it was removed.
    pub fn get(&self, id: ColorId) -> Option<&Color> {
        self.colors.get(id)
    }

    /// The color `id` names, to change.
    pub fn get_mut(&mut self, id: ColorId) -> Option<&mut Color> {
        self.colors.get_mut(id)
    }

    /// Replaces `id`'s color and returns the old one.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::NotFound`] if `id` names no
    /// color.
    pub fn replace(&mut self, id: ColorId, color: Color) -> Result<Color> {
        self.colors.replace(id, color)
    }

    /// Swaps the priorities of two colors.
    ///
    /// # Errors
    ///
    /// Returns [`crate::Error::PositionOutOfRange`] if either position is past the
    /// end.
    pub fn swap(&mut self, first: usize, second: usize) -> Result<()> {
        self.colors.swap(first, second)
    }

    /// Removes and returns `id`'s color. Symbols that use it keep a handle
    /// that no longer resolves.
    pub fn remove(&mut self, id: ColorId) -> Option<Color> {
        self.colors.remove(id)
    }

    /// Every color with its handle.
    pub fn iter(&self) -> Iter<'_, ColorId> {
        self.colors.iter()
    }

    /// What changed here since `base`, an earlier clone of these colors, but not in
    /// the spot colors. See [`Changes`].
    pub fn changes_since(&self, base: &Self) -> Changes<ColorId> {
        self.colors.changes_since(&base.colors)
    }

    /// Every color.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Color> + ExactSizeIterator + Clone {
        self.colors.values()
    }

    /// Every color, to change.
    pub fn values_mut(
        &mut self,
    ) -> impl DoubleEndedIterator<Item = &mut Color> + ExactSizeIterator {
        self.colors.values_mut()
    }

    /// Every color that `matches`, to change.
    pub fn filter_mut(
        &mut self,
        matches: impl Fn(Entry<'_, ColorId, Color>) -> bool,
    ) -> impl Iterator<Item = &mut Color> {
        self.colors.filter_mut(matches)
    }

    /// Removes and returns every color that `matches`.
    pub fn remove_where(
        &mut self,
        matches: impl Fn(Entry<'_, ColorId, Color>) -> bool,
    ) -> Vec<Color> {
        self.colors.remove_where(matches)
    }

    /// The first color with this name.
    pub fn find_by_name(&self, name: &str) -> Option<Entry<'_, ColorId, Color>> {
        self.iter().find(|color| color.name() == name)
    }

    /// The CMYK value of the color `id` names, or `None` if it was removed.
    pub fn cmyk(&self, id: ColorId) -> Option<Cmyk> {
        Some(self.colors.get(id)?.cmyk(self))
    }

    /// The RGB value of the color `id` names, or `None` if it was removed.
    pub fn rgb(&self, id: ColorId) -> Option<Rgb> {
        Some(self.colors.get(id)?.rgb(self))
    }
}

impl ColorSet {
    /// Removes references to missing spot colors.
    pub(crate) fn prune(&mut self, live: &Live) {
        for color in self.colors.filter_mut(|color| color.dangles(live)) {
            color.prune(live);
        }
    }
}

impl<'a> IntoIterator for &'a ColorSet {
    type Item = Entry<'a, ColorId, Color>;
    type IntoIter = Iter<'a, ColorId>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::ColorSet;
    use crate::colors::{Cmyk, Color};

    #[test]
    fn a_color_is_changed_and_placed_by_its_handle() {
        let mut colors = ColorSet::new();
        let black = colors.add(Color::new("black", Cmyk::default()));
        let grey = colors
            .insert(0, Color::new("grey", Cmyk::default()))
            .expect("in range");
        assert_eq!(colors.position(black), Some(1));
        assert_eq!(colors.at(0).map(|color| color.id()), Some(grey));
        colors.get_mut(black).expect("was added").name = "key".to_owned();
        assert_eq!(colors.get(black).expect("was added").name, "key");
    }
}
