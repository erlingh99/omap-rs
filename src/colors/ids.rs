use super::{Color, ColorMut, MixedColor, SpotColor};
use crate::collection::Key;
use crate::collection::sealed::{RawHandle, RawKind};

/// The kind of a color.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ColorKind {
    /// A [`crate::colors::SpotColor`].
    Spot,
    /// A [`crate::colors::MixedColor`].
    Mixed,
}

/// Defines the color handles. A typed handle converts into [`ColorId`] with
/// `From`. To go the other way, use [`crate::colors::ColorSet::narrow`] or
/// [`crate::Entry::narrow`].
macro_rules! color_ids {
    ($(
        $(#[$meta:meta])*
        $name:ident => [$($wider:ident),* $(,)?];
    )+) => {
        $(
            $(#[$meta])*
            ///
            /// Stops resolving once the color is removed, and resolves in no
            /// other map: there it is like a handle to a removed color.
            #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
            #[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
            pub struct $name(pub(crate) Key);

            $(
                impl From<$name> for $wider {
                    fn from(value: $name) -> Self {
                        Self(value.0)
                    }
                }
            )*
        )+
    };
}

color_ids! {
    /// A handle to a color of any kind.
    ColorId => [];

    /// A handle to a [`crate::colors::SpotColor`].
    SpotColorId => [ColorId];

    /// A handle to a [`crate::colors::MixedColor`].
    MixedColorId => [ColorId];
}

macro_rules! one_kind {
    ($($id:ident => $color:ident :: $variant:ident),+ $(,)?) => {$(
        impl RawHandle for $id {
            type Item = Color;
            type Target = $color;
            type Mut<'a> = &'a mut $color;

            fn from_key(key: Key) -> Self {
                Self(key)
            }

            fn key(self) -> Key {
                self.0
            }
            fn narrow(color: &Color) -> Option<&$color> {
                match color {
                    Color::$variant(color) => Some(color),
                    _ => None,
                }
            }

            fn narrow_mut(color: &mut Color) -> Option<&mut $color> {
                match color {
                    Color::$variant(color) => Some(color),
                    _ => None,
                }
            }
        }

        impl RawKind for $color {
            type Id = $id;

            fn into_item(self) -> Color {
                self.into()
            }

            fn from_item(color: Color) -> Option<Self> {
                match color {
                    Color::$variant(color) => Some(color),
                    _ => None,
                }
            }
        }
    )+};
}

one_kind! {
    SpotColorId => SpotColor::Spot,
    MixedColorId => MixedColor::Mixed,
}

/// Resolves to a [`Color`], or to a [`ColorMut`] to change, which cannot
/// change the kind.
impl RawHandle for ColorId {
    type Item = Color;
    type Target = Color;
    type Mut<'a> = ColorMut<'a>;

    fn from_key(key: Key) -> Self {
        Self(key)
    }

    fn key(self) -> Key {
        self.0
    }
    fn narrow(color: &Color) -> Option<&Color> {
        Some(color)
    }

    fn narrow_mut(color: &mut Color) -> Option<ColorMut<'_>> {
        Some(color.as_mut())
    }
}
