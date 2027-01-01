use super::{Cmyk, ColorId, ColorSet, Rgb, SpotColorId};
use crate::NonNegativeF64;
use crate::utils::UnitF64;

/// How a color is put on those below it.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum BlendMode {
    /// It covers them, as far as it is opaque.
    #[default]
    Normal,
    /// It is multiplied with them, so they show through and get darker, as when
    /// one spot color is printed on another.
    Multiply,
}

/// A premixed color that a map can be printed with, on a plate of its own. Symbols cannot
/// use it directly, but a [`Color`] made of it.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct SpotColor {
    /// The name.
    pub name: String,
    /// What it looks like, for when the map is not printed with it.
    pub cmyk: Cmyk,
    /// Screen ruling frequency (lines per inch).
    pub screen_frequency: NonNegativeF64,
    /// Screen ruling angle in degrees.
    pub screen_angle_deg: f64,
}

impl SpotColor {
    /// A spot color without screen settings.
    pub fn new(name: impl Into<String>, cmyk: Cmyk) -> Self {
        Self {
            name: name.into(),
            cmyk,
            screen_frequency: NonNegativeF64::default(),
            screen_angle_deg: 0.0,
        }
    }

    /// The RGB value, converted from CMYK.
    pub fn rgb(&self) -> Rgb {
        self.cmyk.into()
    }
}

/// A share of a spot color in a [`Color`].
#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorComponent {
    /// in range [0, 1]
    pub factor: UnitF64,
    /// the spot color being mixed in
    pub color: SpotColorId,
}

/// What a [`Color`] is printed with: CMYK, spot colors or both.
///
/// The two are for different ways to print, and need not look the same. What it looks
/// like on a screen follows from the CMYK value, see [`Color::cmyk`].
#[derive(Debug, Clone, Default, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ColorDefinition {
    /// The CMYK value, or `None` to calculate it from the spot colors.
    pub cmyk: Option<Cmyk>,
    /// Shares of spot colors. A color without any is left out when a map is printed with
    /// spot colors only.
    pub components: Vec<ColorComponent>,
}

impl From<Cmyk> for ColorDefinition {
    fn from(value: Cmyk) -> Self {
        Self {
            cmyk: Some(value),
            components: Vec::new(),
        }
    }
}

impl From<Vec<ColorComponent>> for ColorDefinition {
    fn from(components: Vec<ColorComponent>) -> Self {
        Self {
            cmyk: None,
            components,
        }
    }
}

/// All of one spot color.
impl From<SpotColorId> for ColorDefinition {
    fn from(color: SpotColorId) -> Self {
        let factor = UnitF64::one();
        vec![ColorComponent { factor, color }].into()
    }
}

/// A color that symbols can use.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Color {
    /// The name.
    pub name: String,
    /// Whether this color knocks out colors below it.
    pub knockout: bool,
    /// How much this color covers those below it.
    pub opacity: UnitF64,
    /// How this color is put on those below it.
    pub blend_mode: BlendMode,
    /// What it is printed with.
    pub definition: ColorDefinition,
}

impl Color {
    /// An opaque color of a [`Cmyk`], a spot color, shares of several, or a
    /// [`ColorDefinition`] of both.
    pub fn new(name: impl Into<String>, definition: impl Into<ColorDefinition>) -> Self {
        Self {
            name: name.into(),
            knockout: false,
            opacity: UnitF64::one(),
            blend_mode: BlendMode::Normal,
            definition: definition.into(),
        }
    }

    /// The shares of spot colors it is made of.
    pub fn components(&self) -> &[ColorComponent] {
        &self.definition.components
    }

    /// The CMYK value. If it has none of its own, it is calculated from its spot colors.
    /// They are looked up in `color_set`, and one that was removed is skipped.
    pub fn cmyk(&self, color_set: &ColorSet) -> Cmyk {
        let own = self.definition.cmyk;
        own.unwrap_or_else(|| blend_cmyk(&self.definition.components, color_set))
    }

    /// The RGB value, converted from [`Self::cmyk`].
    pub fn rgb(&self, color_set: &ColorSet) -> Rgb {
        self.cmyk(color_set).into()
    }

    /// The name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The name, to change.
    pub fn name_mut(&mut self) -> &mut String {
        &mut self.name
    }

    /// Whether this color knocks out colors below it.
    pub fn is_knockout(&self) -> bool {
        self.knockout
    }

    /// Sets whether this color knocks out colors below it.
    pub fn set_knockout(&mut self, knockout: bool) {
        self.knockout = knockout;
    }

    /// How much this color covers those below it.
    pub fn opacity(&self) -> UnitF64 {
        self.opacity
    }

    /// Sets how much this color covers those below it.
    pub fn set_opacity(&mut self, opacity: UnitF64) {
        self.opacity = opacity;
    }

    /// How this color is put on those below it.
    pub fn blend_mode(&self) -> BlendMode {
        self.blend_mode
    }

    /// Sets how this color is put on those below it.
    pub fn set_blend_mode(&mut self, blend_mode: BlendMode) {
        self.blend_mode = blend_mode;
    }
}

/// The CMYK value of `components` printed on each other.
fn blend_cmyk(components: &[ColorComponent], color_set: &ColorSet) -> Cmyk {
    let blend = |acc: UnitF64, factor: f64, other: UnitF64| {
        UnitF64::clamped_from(acc.get() + factor * other.get() * (1.0 - acc.get()))
    };
    let spots = &color_set.spot_colors;
    let resolved = components
        .iter()
        .filter_map(|component| Some((component.factor.get(), spots.get(component.color)?.cmyk)));
    resolved.fold(Cmyk::default(), |cmyk, (factor, other)| Cmyk {
        c: blend(cmyk.c, factor, other.c),
        m: blend(cmyk.m, factor, other.m),
        y: blend(cmyk.y, factor, other.y),
        k: blend(cmyk.k, factor, other.k),
    })
}

/// A color reference used by symbols: a regular color, registration black, or no color.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum SymbolColor {
    /// A reference to a map color.
    Color(ColorId),
    /// Registration black (prints on all separations).
    RegistrationBlack,
    /// No color (transparent).
    #[default]
    NoColor,
}

impl SymbolColor {
    /// The color this refers to, if it is a map color.
    pub fn id(&self) -> Option<ColorId> {
        match self {
            Self::Color(id) => Some(*id),
            Self::RegistrationBlack | Self::NoColor => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Color, ColorComponent, SpotColor};
    use crate::{
        Result,
        colors::{Cmyk, ColorSet},
        utils::UnitF64,
    };

    #[test]
    fn a_removed_component_is_left_out_of_the_blend() -> Result<()> {
        let mut colors = ColorSet::new();
        let cyan = colors
            .spot_colors
            .add(SpotColor::new("Cyan", Cmyk::new(1., 0., 0., 0.)?));
        let black = colors
            .spot_colors
            .add(SpotColor::new("Black", Cmyk::new(0., 0., 0., 1.)?));
        let half = |color| ColorComponent {
            factor: UnitF64::clamped_from(0.5),
            color,
        };
        let components = vec![half(cyan), half(black)];
        let mixed = colors.add(Color::new("Mix", components));
        assert_eq!(colors.cmyk(mixed), Some(Cmyk::new(0.5, 0., 0., 0.5)?));

        let _removed = colors.spot_colors.remove(black);

        assert_eq!(colors.cmyk(mixed), Some(Cmyk::new(0.5, 0., 0., 0.)?));
        Ok(())
    }
}
