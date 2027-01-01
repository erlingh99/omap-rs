use super::{Color, SpotColor};
use crate::collection::{handles, kinds, resolves_to};

handles! {
    /// A handle to a [`crate::colors::Color`].
    ColorId => [];

    /// A handle to a [`crate::colors::SpotColor`].
    SpotColorId => [];
}

resolves_to! {
    ColorId: Color => Color, color => color;
    SpotColorId: SpotColor => SpotColor, color => color;
}

kinds! {
    Color => ColorId;
    SpotColor => SpotColorId;
}
