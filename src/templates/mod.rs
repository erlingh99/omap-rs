use crate::Error;
mod template;
mod template_transform;

use crate::view::TemplateVisibility;
use crate::{NonNegativeF64, Refused, Result};
pub use template::{
    GdalTemplate, ImageTemplate, MapTemplate, OgrTemplate, Template, TemplateCommon, TrackTemplate,
};
pub use template_transform::{
    AdjustmentState, Matrix3x3, PassPoint, TemplateTransform, TemplateTransformations,
};

impl<'a> IntoIterator for &'a Templates {
    type Item = &'a TemplateEntry;
    type IntoIter = std::slice::Iter<'a, TemplateEntry>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a> IntoIterator for &'a mut Templates {
    type Item = &'a mut TemplateEntry;
    type IntoIter = std::slice::IterMut<'a, TemplateEntry>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

/// Default display settings for newly added templates.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TemplateDefaults {
    /// Whether to use metres-per-pixel (instead of DPI).
    pub use_meters_per_pixel: bool,
    /// Metres per pixel when `use_meters_per_pixel` is true.
    pub meters_per_pixel: NonNegativeF64,
    /// Dots per inch when `use_meters_per_pixel` is false.
    pub dpi: NonNegativeF64,
    /// The map scale used for templates.
    pub scale: u32,
}

impl Default for TemplateDefaults {
    fn default() -> Self {
        Self {
            use_meters_per_pixel: true,
            meters_per_pixel: NonNegativeF64::default(),
            dpi: NonNegativeF64::default(),
            scale: 0,
        }
    }
}

/// A template entry pairing a template with its visibility settings.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TemplateEntry {
    /// The template data.
    pub template: Template,
    /// The visibility settings for this template.
    pub visibility: TemplateVisibility,
}

/// All templates attached to the map, plus default display settings.
#[derive(Debug, Default, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(try_from = "UncheckedTemplates")
)]
pub struct Templates {
    /// Ordered back-to-front.
    pub(crate) entries: Vec<TemplateEntry>,
    /// The position of the first template in front of the map.
    pub(crate) first_in_front: usize,
    /// Default rendering parameters shown in the template setup dialog.
    pub defaults: TemplateDefaults,
}

/// [`Templates`] as deserialized, with a place for the map that may be out of
/// range.
#[cfg(feature = "serde")]
#[derive(serde::Deserialize)]
struct UncheckedTemplates {
    entries: Vec<TemplateEntry>,
    first_in_front: usize,
    defaults: TemplateDefaults,
}

#[cfg(feature = "serde")]
impl TryFrom<UncheckedTemplates> for Templates {
    type Error = Error;

    fn try_from(unchecked: UncheckedTemplates) -> Result<Self> {
        let mut templates = Self {
            entries: unchecked.entries,
            first_in_front: 0,
            defaults: unchecked.defaults,
        };
        templates.set_first_in_front(unchecked.first_in_front)?;
        Ok(templates)
    }
}

impl Templates {
    /// The number of templates.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// Whether there are no templates.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// The template at `position`.
    pub fn get(&self, position: usize) -> Option<&TemplateEntry> {
        self.entries.get(position)
    }

    /// The template at `position`, to change.
    pub fn get_mut(&mut self, position: usize) -> Option<&mut TemplateEntry> {
        self.entries.get_mut(position)
    }

    /// Every template, ordered back-to-front.
    pub fn iter(&self) -> std::slice::Iter<'_, TemplateEntry> {
        self.entries.iter()
    }

    /// Every template, ordered back-to-front, to change.
    pub fn iter_mut(&mut self) -> std::slice::IterMut<'_, TemplateEntry> {
        self.entries.iter_mut()
    }

    /// The position of the first template in front of the map. Those before it
    /// are behind the map.
    pub fn first_in_front(&self) -> usize {
        self.first_in_front
    }

    /// Moves the map in between the templates, so that the one at `position`
    /// is the first in front of it.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if `position > self.len()`.
    pub fn set_first_in_front(&mut self, position: usize) -> Result<()> {
        let len = self.len();
        if position > len {
            return Err(Error::PositionOutOfRange { position, len });
        }
        self.first_in_front = position;
        Ok(())
    }

    /// Adds a template right behind the map.
    pub fn add_behind_map(&mut self, entry: TemplateEntry) {
        self.entries.insert(self.first_in_front, entry);
        self.first_in_front += 1;
    }

    /// Adds a template in front of the map and every other template.
    pub fn add_in_front(&mut self, entry: TemplateEntry) {
        self.entries.push(entry);
    }

    /// Inserts a template at `position`. The others stay on their side of the
    /// map. At [`Self::first_in_front`] it goes in front of the map.
    ///
    /// # Errors
    ///
    /// Returns `entry` in a [`Refused`] if `position > self.len()`.
    pub fn insert(
        &mut self,
        position: usize,
        entry: TemplateEntry,
    ) -> Result<(), Refused<TemplateEntry>> {
        let len = self.len();
        if position > len {
            return Err(Refused::new(
                entry,
                Error::PositionOutOfRange { position, len },
            ));
        }
        self.entries.insert(position, entry);
        if position < self.first_in_front {
            self.first_in_front += 1;
        }
        Ok(())
    }

    /// Removes and returns the template at `position`. The others stay on
    /// their side of the map.
    pub fn remove(&mut self, position: usize) -> Option<TemplateEntry> {
        if position >= self.len() {
            return None;
        }
        if position < self.first_in_front {
            self.first_in_front -= 1;
        }
        Some(self.entries.remove(position))
    }

    /// Moves the template at `from` so that it is at `to`. The others stay on
    /// their side of the map. Next to the map, the moved one does too: use
    /// [`Self::set_first_in_front`] to change its side.
    ///
    /// # Errors
    ///
    /// Returns [`Error::PositionOutOfRange`] if there is no template at either
    /// position.
    pub fn move_to(&mut self, from: usize, to: usize) -> Result<()> {
        let len = self.len();
        if let Some(position) = [from, to].into_iter().find(|&p| p >= len) {
            return Err(Error::PositionOutOfRange { position, len });
        }
        let was_behind = from < self.first_in_front;
        let entry = self.entries.remove(from);
        self.entries.insert(to, entry);

        let others_behind = self.first_in_front - usize::from(was_behind);
        let is_behind = to < others_behind || (to == others_behind && was_behind);
        self.first_in_front = others_behind + usize::from(is_behind);
        Ok(())
    }

    /// Transform all non-georeferenced templates in map coordinates.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(geo_types::Coord) -> geo_types::Coord,
    {
        for entry in self.iter_mut() {
            entry.template.transform(&transform);
        }
    }

    /// Try to transform all non-georeferenced templates in map coordinates.
    ///
    /// # Errors
    ///
    /// Returns any error produced by `transform`. The collection is unchanged
    /// on failure.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(geo_types::Coord) -> Result<geo_types::Coord, E>,
    {
        let mut transformed = self.clone();
        for entry in &mut transformed {
            entry.template.try_transform(&transform)?;
        }
        *self = transformed;
        Ok(())
    }
}
