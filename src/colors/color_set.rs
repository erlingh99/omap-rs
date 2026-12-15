use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, BytesStart, Event},
};

use super::{Cmyk, Color, ColorComponent, ColorId, ColorMut, Rgb, SpotColorId};

use crate::references::{Live, References as _};
use crate::utils::{UnitF64, try_get_attr_raw};
use crate::{Changes, Collection, Entry, Error, Handle, Iter, Kind, OmapSection, Refused, Result};

/// The map's colors, in priority order.
///
/// A color's position is its priority: a color is drawn on top of every
/// color after it.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
#[cfg_attr(feature = "serde", serde(transparent))]
pub struct ColorSet {
    colors: Collection<ColorId>,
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
    pub(crate) fn issued<I: Handle<Item = Color>>(&self, id: I) -> bool {
        self.colors.issued(id)
    }

    /// Whether `id` names a color here of its kind.
    pub fn contains<I: Handle<Item = Color>>(&self, id: I) -> bool {
        self.colors.contains(id)
    }

    /// The priority of the color `id` names, or `None` if it was removed.
    pub fn position(&self, id: impl Handle<Item = Color>) -> Option<usize> {
        self.colors.position(id)
    }

    /// The color at priority `position`.
    pub fn at(&self, position: usize) -> Option<Entry<'_, ColorId, Color>> {
        self.colors.at(position)
    }

    /// The color at `position`, to change. Its kind cannot change.
    pub fn at_mut(&mut self, position: usize) -> Option<ColorMut<'_>> {
        self.colors.at_mut(position).map(Color::as_mut)
    }

    /// Adds a color with the lowest priority and returns its typed handle.
    pub fn add<C: Kind>(&mut self, color: C) -> C::Id
    where
        C::Id: Handle<Item = Color>,
    {
        self.colors.push(color)
    }

    /// Inserts a color at priority `position`.
    ///
    /// # Errors
    ///
    /// Returns `color` in an [`Refused`] if `position > self.len()`.
    pub fn insert<C: Kind>(&mut self, position: usize, color: C) -> Result<C::Id, Refused<C>>
    where
        C::Id: Handle<Item = Color>,
    {
        self.colors.insert(position, color)
    }

    /// The color `id` names, or `None` if it was removed.
    pub fn get<I: Handle<Item = Color>>(&self, id: I) -> Option<&I::Target> {
        self.colors.get(id)
    }

    /// `id` as a handle of type `I`, or `None` if its color was removed or is
    /// of the other kind.
    pub fn narrow<I: Handle<Item = Color>>(&self, id: impl Handle<Item = Color>) -> Option<I> {
        self.colors.narrow(id)
    }

    /// The color `id` names, to change. A [`ColorId`] returns a
    /// [`super::ColorMut`], which cannot change the kind.
    pub fn get_mut<I: Handle<Item = Color>>(&mut self, id: I) -> Option<I::Mut<'_>> {
        self.colors.get_mut(id)
    }

    /// Replaces `id`'s color with one of the same kind and returns the old one.
    ///
    /// # Errors
    ///
    /// Returns `color` with [`crate::Error::NotFound`] if `id` names no
    /// color.
    pub fn replace<C: Kind>(&mut self, id: C::Id, color: C) -> Result<C, Refused<C>>
    where
        C::Id: Handle<Item = Color>,
    {
        self.colors.replace(id, color)
    }

    /// Swaps the priorities of two colors.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if either position is past the
    /// end.
    pub fn swap(&mut self, first: usize, second: usize) -> Result<()> {
        self.colors.swap(first, second)
    }

    /// Removes and returns `id`'s color. Symbols that use it keep a handle
    /// that no longer resolves.
    pub fn remove(&mut self, id: impl Handle<Item = Color>) -> Option<Color> {
        self.colors.remove(id)
    }

    /// Every color with its handle.
    pub fn iter(&self) -> Iter<'_, ColorId> {
        self.colors.iter()
    }

    /// What changed here since `base`, an earlier clone of these colors. See
    /// [`Changes`].
    pub fn changes_since(&self, base: &Self) -> Changes<ColorId> {
        self.colors.changes_since(&base.colors)
    }

    /// Every color.
    pub fn values(&self) -> impl DoubleEndedIterator<Item = &Color> + ExactSizeIterator + Clone {
        self.colors.values()
    }

    /// Every color, to change. Kinds cannot change.
    pub fn values_mut(&mut self) -> impl Iterator<Item = ColorMut<'_>> {
        self.colors.values_mut().map(Color::as_mut)
    }

    /// Every color that `matches`, to change.
    pub fn filter_mut(
        &mut self,
        matches: impl Fn(&Color) -> bool,
    ) -> impl Iterator<Item = ColorMut<'_>> {
        self.colors.values_mut_where(matches).map(Color::as_mut)
    }

    /// Removes and returns every color that `matches`.
    pub fn remove_where(&mut self, matches: impl Fn(&Color) -> bool) -> Vec<Color> {
        self.colors.remove_where(matches)
    }

    /// Every color of type `C` with its typed handle.
    pub fn iter_of<C: Kind>(&self) -> impl Iterator<Item = Entry<'_, C::Id, C>>
    where
        C::Id: Handle<Item = Color>,
    {
        self.colors.iter_of()
    }

    /// The first color with this name.
    pub fn find_by_name(&self, name: &str) -> Option<Entry<'_, ColorId, Color>> {
        self.iter().find(|color| color.name() == name)
    }

    /// The CMYK value of the color `id` names, or `None` if it was removed.
    pub fn cmyk(&self, id: impl Into<ColorId>) -> Option<Cmyk> {
        Some(self.colors.get(id.into())?.cmyk(self))
    }

    /// The RGB value of the color `id` names, or `None` if it was removed.
    pub fn rgb(&self, id: impl Into<ColorId>) -> Option<Rgb> {
        Some(self.colors.get(id.into())?.rgb(self))
    }
}

impl ColorSet {
    /// Removes references to missing colors.
    pub(crate) fn prune(&mut self, live: &Live) {
        for color in self.colors.values_mut_where(|color| color.dangles(live)) {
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

/// The colors read from a file, by the priority the file gives them. A
/// file's priorities may have gaps, so a priority is not always a position.
#[derive(Debug, Default)]
pub(crate) struct FileColors(Vec<(usize, ColorId)>);

impl FileColors {
    /// The color the file gives `priority`.
    pub(crate) fn get(&self, priority: i32) -> Option<ColorId> {
        let priority = usize::try_from(priority).ok()?;
        let index = self.0.binary_search_by_key(&priority, |&(p, _)| p).ok()?;
        Some(self.0[index].1)
    }
}

impl ColorSet {
    /// Reads the colors, and how the file numbers them.
    pub(crate) fn parse<R: std::io::BufRead>(
        reader: &mut Reader<R>,
        element: &BytesStart<'_>,
    ) -> Result<(Self, FileColors)> {
        let num_colors = try_get_attr_raw(element, "count")?.ok_or(Error::ColorError)?;
        let mut colors_and_components = Vec::with_capacity(num_colors);

        let mut buf = Vec::new();
        loop {
            match reader.read_event_into(&mut buf)? {
                Event::Start(bytes_start) => {
                    if matches!(bytes_start.local_name().as_ref(), "color") {
                        colors_and_components.push(Color::parse(reader, &bytes_start)?);
                    }
                }
                Event::End(bytes_end) => {
                    if matches!(bytes_end.local_name().as_ref(), "colors") {
                        break;
                    }
                }
                Event::Eof => {
                    return Err(Error::UnexpectedEof(OmapSection::ColorSet));
                }
                _ => (),
            }
        }

        colors_and_components.sort_by_key(|(priority, _, _)| *priority);
        let mut colors: Collection<ColorId> =
            Collection::with_capacity(colors_and_components.len());
        let mut file_colors = Vec::with_capacity(colors_and_components.len());
        let mut all_components = Vec::with_capacity(colors_and_components.len());
        for (priority, color, components) in colors_and_components {
            file_colors.push((priority, colors.push_item(color)));
            all_components.push(components);
        }
        let file_colors = FileColors(file_colors);

        for (position, components) in all_components.into_iter().enumerate() {
            if components.is_empty() {
                continue;
            }
            let resolved: Vec<ColorComponent> = components
                .into_iter()
                .filter_map(|(priority, factor)| {
                    let color = colors.narrow::<SpotColorId>(file_colors.get(priority)?)?;
                    Some(ColorComponent {
                        factor: UnitF64::clamped_from(factor),
                        color,
                    })
                })
                .collect();
            if let Some(Color::Mixed(color)) = colors.at_mut(position) {
                color.components = resolved;
            }
        }

        Ok((Self { colors }, file_colors))
    }

    pub(crate) fn write<W: std::io::Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        writer.write_event(Event::Start(
            BytesStart::new("colors").with_attributes([("count", self.len().to_string().as_str())]),
        ))?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        for (priority, color) in self.colors.values().enumerate() {
            match color {
                Color::Spot(color) => color.write(writer, priority)?,
                Color::Mixed(color) => color.write(writer, priority, self)?,
            }
            writer.get_mut().write_all(b"\n".as_slice())?;
        }
        writer.write_event(Event::End(BytesEnd::new("colors")))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::ColorSet;
    use crate::colors::{
        Cmyk, Color, ColorId, ColorMut, MixedColor, MixedColorId, SpotColor, SpotColorId,
    };

    fn black() -> SpotColor {
        SpotColor::new(
            "black",
            "black",
            Cmyk::new(0., 0., 0., 1.).expect("in range"),
        )
    }

    #[test]
    fn a_handle_resolves_to_the_type_of_its_kind() {
        let mut colors = ColorSet::new();
        let spot = colors.add(black());
        let mixed = colors.add(MixedColor::new("grey", Vec::new()));

        let black: &SpotColor = colors.get(spot).expect("was added");
        assert_eq!(black.name, "black");
        assert_eq!(colors.get(mixed).expect("was added").name, "grey");
        assert!(matches!(
            colors.get(ColorId::from(spot)),
            Some(Color::Spot(_))
        ));
        assert_eq!(colors.position(mixed), Some(1));
    }

    #[test]
    fn a_color_id_changes_the_color_but_not_its_kind() {
        let mut colors = ColorSet::new();
        let spot = colors.add(black());
        let Some(ColorMut::Spot(color)) = colors.get_mut(ColorId::from(spot)) else {
            panic!("a spot color stays a spot color");
        };
        color.name = "key".to_owned();
        assert_eq!(colors.get(spot).expect("was added").name, "key");
    }

    #[test]
    fn insert_narrow_and_iter_of_respect_kind_and_priority() {
        let mut colors = ColorSet::new();
        let spot = colors.add(black());
        let mixed = colors
            .insert(0, MixedColor::new("grey", Vec::new()))
            .expect("in range");
        assert_eq!(colors.position(spot), Some(1));
        assert_eq!(
            colors.at(0).map(|color| color.id()),
            Some(ColorId::from(mixed))
        );

        let any = ColorId::from(spot);
        assert_eq!(colors.narrow::<SpotColorId>(any), Some(spot));
        assert_eq!(colors.narrow::<MixedColorId>(any), None);

        let spots: Vec<SpotColorId> = colors
            .iter_of::<SpotColor>()
            .map(|color| color.id())
            .collect();
        assert_eq!(spots, [spot]);
    }
}
