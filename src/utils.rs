use std::{convert::Infallible, f64::consts::PI, str::FromStr};

use geo_types::Coord;

use crate::{Error, Result};

/// A symbol code of the form `A.B.C`, where `C` and `B` can be left out.
///
/// `101` and `101.0` are equal, but each is displayed and written as it was
/// parsed. The default is the empty code, which equals `0`.
#[derive(Debug, Default, Clone, Copy)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Code {
    /// Major version / code component.
    pub major: u16,
    /// Minor version / code component.
    pub minor: u16,
    /// Patch version / code component.
    pub patch: u16,
    /// How many components to display, even if zero.
    #[cfg_attr(feature = "serde", serde(default))]
    components: u8,
}

impl Code {
    /// Construct a new Code. Trailing zeros are left out when it is displayed.
    pub const fn new(major: u16, minor: u16, patch: u16) -> Self {
        Self {
            major,
            minor,
            patch,
            components: 1,
        }
    }

    /// What codes are compared by.
    fn key(self) -> (u16, u16, u16) {
        (self.major, self.minor, self.patch)
    }
}

impl PartialEq for Code {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Code {}

impl std::hash::Hash for Code {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.key().hash(state);
    }
}

impl PartialOrd for Code {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Code {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

impl FromStr for Code {
    type Err = Error;
    fn from_str(value: &str) -> Result<Self> {
        let mut code = Self::default();
        if value.is_empty() {
            return Ok(code);
        }
        let mut numbers = [0; 3];
        for (index, part) in value.split('.').enumerate() {
            *numbers.get_mut(index).ok_or(Error::BadCode)? = part.parse()?;
            code.components += 1;
        }
        [code.major, code.minor, code.patch] = numbers;
        Ok(code)
    }
}

impl std::fmt::Display for Code {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let needed = match self.key() {
            (0, 0, 0) => 0,
            (_, 0, 0) => 1,
            (_, _, 0) => 2,
            _ => 3,
        };
        match self.components.max(needed) {
            0 => Ok(()),
            1 => write!(f, "{}", self.major),
            2 => write!(f, "{}.{}", self.major, self.minor),
            _ => write!(f, "{}.{}.{}", self.major, self.minor, self.patch),
        }
    }
}

/// A f64, but only allowed to be in the unit interval 0.0..=1.0
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct UnitF64(f64);

impl UnitF64 {
    /// Get the inner `f64` value.
    pub fn get(self) -> f64 {
        self.0
    }

    /// Get `UnitF64` from a f64, clamp values outside of the unit interval and map NaN to 0.
    pub fn clamped_from(value: f64) -> Self {
        if value.is_nan() {
            Self(0.)
        } else {
            Self(value.clamp(0., 1.))
        }
    }

    /// Get the unit value
    pub fn one() -> Self {
        Self(1.)
    }

    /// Get the zero value
    pub fn zero() -> Self {
        Self(0.)
    }
}

/// Tries to create a `UnitF64` from a f64, but succeeds only for values in the unit interval
impl TryFrom<f64> for UnitF64 {
    type Error = Error;

    fn try_from(v: f64) -> Result<Self, Self::Error> {
        if v.is_finite() && (0.0..=1.0).contains(&v) {
            Ok(Self(v))
        } else {
            Err(Error::NotInUnitInterval)
        }
    }
}

/// A f64, but not allowed to be 0 or less
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PositiveF64(f64);

impl Default for PositiveF64 {
    fn default() -> Self {
        Self::one()
    }
}

impl PositiveF64 {
    /// Get the inner `f64` value.
    pub fn get(self) -> f64 {
        self.0
    }

    /// Get the unit value
    pub fn one() -> Self {
        Self(1.)
    }
}

/// Tries to create a [`PositiveF64`] from a f64, but succeeds only for strictly positive values
impl TryFrom<f64> for PositiveF64 {
    type Error = Error;

    fn try_from(v: f64) -> Result<Self> {
        if v.is_finite() && v > 0. {
            Ok(Self(v))
        } else {
            Err(Error::NotPositiveF64)
        }
    }
}

/// A f64, but not allowed to be negative
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct NonNegativeF64(f64);

impl NonNegativeF64 {
    /// Get the inner f64
    pub fn get(self) -> f64 {
        self.0
    }

    /// Get `NonNegativeF64` from a f64, clamp negative values to 0. and non-finite values to 0..
    pub fn clamped_from(value: f64) -> Self {
        if !value.is_finite() {
            Self(0.)
        } else {
            Self(value.max(0.))
        }
    }

    /// Get the unit value
    pub fn one() -> Self {
        Self(1.)
    }

    /// Get the zero value
    pub fn zero() -> Self {
        Self(0.)
    }
}

/// Tries to create a `NonNegativeF64` from a f64, but succeeds only for non-negative values
impl TryFrom<f64> for NonNegativeF64 {
    type Error = Error;

    fn try_from(v: f64) -> Result<Self> {
        if v.is_finite() && v >= 0. {
            Ok(Self(v))
        } else {
            Err(Error::NotNonNegativeF64)
        }
    }
}

/// How a mirrored text lies around its anchor compared to before, seen along
/// the text.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TextMirror {
    /// What was left of the anchor is right of it.
    Horizontal,
    /// What was above the anchor is below it.
    Vertical,
}

/// A transformed position, and what the transform does around it.
pub(crate) struct LocalTransform {
    pub(crate) position: Coord,
    /// What a step along the x-axis becomes.
    pub(crate) x_axis: Coord,
    /// What a step along the y-axis becomes.
    pub(crate) y_axis: Coord,
}

impl LocalTransform {
    pub(crate) fn is_mirrored(&self) -> bool {
        self.x_axis.x * self.y_axis.y < self.x_axis.y * self.y_axis.x
    }

    /// The rotation of something that cannot be mirrored, such as a point
    /// symbol, from its rotation before. If mirrored, the direction it faces
    /// is mirrored.
    pub(crate) fn rotate(&self, rotation: f64) -> f64 {
        let (x, y) = (self.x_axis, self.y_axis);
        if self.is_mirrored() {
            (x.y + y.x).atan2(x.x - y.y) - PI - rotation
        } else {
            (x.y - y.x).atan2(x.x + y.y) + rotation
        }
    }

    /// The rotation of a text, from its rotation before, and which way it is
    /// mirrored. If mirrored, it runs along the mirrored line, but not upside
    /// down if it was not before. A vertical text keeps its direction.
    pub(crate) fn rotate_text(&self, rotation: f64) -> (f64, Option<TextMirror>) {
        let rotated = self.rotate(rotation);
        if !self.is_mirrored() {
            return (rotated, None);
        }
        // Which way is up: by the sine if the text is vertical, so that its
        // cosine is only a rounding error.
        let is_turned = if rotation.cos().abs() > 1e-9 {
            rotated.cos() * rotation.cos() < 0.
        } else {
            rotated.sin() * rotation.sin() < 0.
        };
        if is_turned {
            (rotated + PI, Some(TextMirror::Vertical))
        } else {
            (rotated, Some(TextMirror::Horizontal))
        }
    }

    /// Transform `position` and estimate the transform around it.
    pub(crate) fn at<F>(position: Coord, transform: F) -> Self
    where
        F: Fn(Coord) -> Coord,
    {
        match Self::try_at(position, |coord| Ok::<_, Infallible>(transform(coord))) {
            Ok(transformed) => transformed,
            Err(never) => match never {},
        }
    }

    /// Try to transform `position` and estimate the transform around it.
    pub(crate) fn try_at<E, F>(position: Coord, transform: F) -> Result<Self, E>
    where
        F: Fn(Coord) -> Result<Coord, E>,
    {
        const D: f64 = 1.;
        let delta = |half: Coord| -> Result<Coord, E> {
            Ok((transform(position + half)? - transform(position - half)?) / D)
        };
        let x_axis = delta(Coord { x: D / 2., y: 0. })?;
        let y_axis = delta(Coord { x: 0., y: D / 2. })?;
        Ok(Self {
            position: transform(position)?,
            x_axis,
            y_axis,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::Code;

    #[test]
    fn a_code_is_displayed_as_parsed_but_compares_by_its_numbers() {
        for text in ["", "0", "101", "101.0", "101.2", "101.0.0", "101.0.3"] {
            let code: Code = text.parse().expect("is a code");
            assert_eq!(code.to_string(), text);
        }
        let parse = |text: &str| text.parse::<Code>().expect("is a code");
        assert_eq!(parse("101.0"), Code::new(101, 0, 0));
        assert_eq!(Code::new(101, 0, 0).to_string(), "101");
        assert!(parse("101.0") < parse("101.1"));
        assert!("1.2.3.4".parse::<Code>().is_err());
        assert!("101.".parse::<Code>().is_err());
    }
}
