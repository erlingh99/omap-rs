use geo_types::Coord;

use super::SymbolCommon;
use crate::{
    Code, NonNegativeF64,
    colors::{ColorId, SymbolColor},
};

/// How a text symbol is framed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum FramingMode {
    /// An outline around each character, [`Framing::line_half_width`] wide.
    Line = 1,
    /// A shadow behind the text, moved by [`Framing::shadow_offset`].
    Shadow = 2,
}

/// Framing around or behind text characters. The setting of the other mode has
/// no effect, but is kept.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Framing {
    /// Whether the framing is a line or a shadow.
    pub mode: FramingMode,
    /// Color of the line or shadow.
    pub color: SymbolColor,
    /// Half-width of the framing line in mm.
    pub line_half_width: NonNegativeF64,
    /// Offset of the shadow from the text in mm, with positive y upwards.
    pub shadow_offset: Coord,
}

/// A line drawn below the text (underline).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct LineBelow {
    /// Color of the line.
    pub color: SymbolColor,
    /// Width of the line.
    pub width: NonNegativeF64,
    /// Distance between the text and the line.
    pub distance: NonNegativeF64,
}

/// A text symbol definition.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TextSymbol {
    /// The common symbol fields
    pub common: SymbolCommon,
    /// f.ex Arial
    pub font_family: String,
    /// Should not be more than 3 chars long
    pub icon_text: String,
    /// Color of the text
    pub color: SymbolColor,

    /// OCD custom tab positions in mm
    pub custom_tabs: Vec<NonNegativeF64>,
    /// OCD underlining
    pub line_below: Option<LineBelow>,

    /// as factor of original line spacing
    pub line_spacing: NonNegativeF64,
    /// as a factor of the space character width
    pub character_spacing: f64,
    /// this defines the font size in mm. How big the letters really are depends on the design of the font though
    pub font_size: NonNegativeF64,
    /// Spacing between paragraphs in mm.
    pub paragraph_spacing: f64,
    /// The framing mode (outline or shadow), or `None` for no framing.
    pub framing: Option<Framing>,

    /// is the text allowed to be rotated
    pub is_rotatable: bool,
    /// bold text
    pub bold: bool,
    /// italix text
    pub italic: bool,
    /// underlined text
    pub underline: bool,
    /// kerning (adaptive character spacing for better readability)
    pub kerning: bool,
}

impl TextSymbol {
    /// Create a new text symbol with the given code, name, and font family.
    pub fn new(code: Code, name: impl Into<String>) -> Self {
        let common = SymbolCommon {
            code,
            name: name.into(),
            ..Default::default()
        };
        Self {
            common,
            font_family: String::from("Arial"),
            icon_text: String::new(),
            color: SymbolColor::NoColor,
            custom_tabs: Vec::new(),
            line_below: None,
            line_spacing: NonNegativeF64::one(),
            character_spacing: 0.0,
            font_size: NonNegativeF64::clamped_from(4.0),
            paragraph_spacing: 0.0,
            framing: None,
            is_rotatable: false,
            bold: false,
            italic: false,
            underline: false,
            kerning: true,
        }
    }

    /// Get the display name of this text symbol.
    pub fn name(&self) -> &str {
        &self.common.name
    }

    /// Set the font family (builder-style).
    pub fn with_font_family(mut self, family: impl Into<String>) -> Self {
        self.font_family = family.into();
        self
    }

    /// Set the font size in mm (builder-style).
    pub fn with_font_size(mut self, size: NonNegativeF64) -> Self {
        self.font_size = size;
        self
    }

    /// Set the text colour (builder-style).
    pub fn with_color(mut self, color: SymbolColor) -> Self {
        self.color = color;
        self
    }

    /// Set bold style (builder-style).
    pub fn with_bold(mut self, bold: bool) -> Self {
        self.bold = bold;
        self
    }

    /// Set italic style (builder-style).
    pub fn with_italic(mut self, italic: bool) -> Self {
        self.italic = italic;
        self
    }

    /// Set whether the symbol is rotatable (builder-style).
    pub fn with_rotatable(mut self, rotatable: bool) -> Self {
        self.is_rotatable = rotatable;
        self
    }

    /// Set line spacing as factor of original (builder-style).
    pub fn with_line_spacing(mut self, spacing: NonNegativeF64) -> Self {
        self.line_spacing = spacing;
        self
    }

    /// Mark as a helper symbol (builder-style).
    pub fn as_helper_symbol(mut self) -> Self {
        self.common.is_helper_symbol = true;
        self
    }

    /// Every color used in this symbol definition.
    pub fn colors(&self) -> Vec<ColorId> {
        crate::references::own_colors(self)
    }
}
