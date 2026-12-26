//! Text symbols, and line text symbols for text along a path.
//!
//! OCAD aligns text by symbol, the map model by object, so a text symbol's
//! alignment is kept beside it for its objects.

use std::io::Cursor;

use binrw::BinRead as _;
use geo_types::Coord;

use super::raw::{BaseSymbol, BasicText, Framing as FileFraming, LineTextTail, TextTail};
use super::{ReadSymbol, Reader};
use crate::colors::SymbolColor;
use crate::objects::{HorizontalAlign, VerticalAlign};
use crate::ocd::Result;
use crate::ocd::units::{length, mm};
use crate::symbols::{
    Framing, FramingMode, JoinStyle, LineBelow, SymbolCommon, TextMargins, TextSymbol,
};
use crate::{Code, NonNegativeF64};

/// Millimetres in a typographic point.
pub(super) const MM_PER_POINT: f64 = 25.4 / 72.;

impl Reader<'_> {
    pub(super) fn text_symbol(
        &mut self,
        common: SymbolCommon,
        base: &BaseSymbol,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<ReadSymbol> {
        let tail = TextTail::read_le(cursor)?;
        let (mut symbol, alignment) = self.basic_text(common, base, &tail.basic, &tail.framing);

        // The file's line spacing is a percentage of the font size.
        symbol.line_spacing = NonNegativeF64::clamped_from(f64::from(tail.line_spacing) / 100.);
        symbol.paragraph_spacing = mm(tail.paragraph_spacing);
        if tail.line_below_on != 0 {
            symbol.line_below = Some(LineBelow {
                color: if tail.line_below_width > 0 {
                    self.color(tail.line_below_color)
                } else {
                    SymbolColor::NoColor
                },
                width: length(tail.line_below_width),
                distance: length(tail.line_below_offset),
            });
        }
        let tab_count = usize::from(tail.tab_count).min(tail.tabs.len());
        symbol.custom_tabs = tail.tabs[..tab_count]
            .iter()
            .map(|&tab| length(tab))
            .collect();
        symbol.first_line_indent = length(tail.indent_first_line);
        symbol.other_lines_indent = length(tail.indent_other_lines);
        let mut read = ReadSymbol::new(symbol);
        if tail.framing.point_symbol_on != 0 {
            let number = i32::try_from(tail.framing.point_symbol_number);
            read.refers_to = Some(number.unwrap_or(i32::MAX));
        }
        read.text_alignment = Some(alignment);
        Ok(read)
    }

    /// A line text symbol: a text symbol for text along a path.
    pub(super) fn line_text_symbol(
        &mut self,
        common: SymbolCommon,
        base: &BaseSymbol,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<ReadSymbol> {
        let tail = LineTextTail::read_le(cursor)?;
        let (mut symbol, alignment) = self.basic_text(common, base, &tail.basic, &tail.framing);
        symbol.follows_path = true;
        let mut read = ReadSymbol::new(symbol);
        read.text_alignment = Some(alignment);
        Ok(read)
    }

    /// A symbol with what both kinds of text have, and the alignment its objects
    /// get.
    fn basic_text(
        &mut self,
        common: SymbolCommon,
        base: &BaseSymbol,
        basic: &BasicText,
        framing: &FileFraming,
    ) -> (TextSymbol, (HorizontalAlign, VerticalAlign)) {
        let code = common.code;
        let mut symbol = TextSymbol::new(code, "");
        symbol.common = common;
        symbol.is_rotatable = base.flags & BaseSymbol::ROTATABLE != 0;
        symbol.font_family = basic.font_name.text();
        symbol.color = self.color(basic.color);
        symbol.font_size =
            NonNegativeF64::clamped_from(f64::from(basic.font_size) / 10. * MM_PER_POINT);
        symbol.weight = basic.weight;
        symbol.italic = basic.italic != 0;
        symbol.underline = false;
        symbol.kerning = false;
        symbol.character_spacing = f64::from(basic.character_spacing) / 100.;
        symbol.word_spacing = NonNegativeF64::clamped_from(f64::from(basic.word_spacing) / 100.);

        let horizontal = match basic.alignment & BasicText::HORIZONTAL_MASK {
            BasicText::LEFT => HorizontalAlign::Left,
            BasicText::RIGHT => HorizontalAlign::Right,
            BasicText::CENTER => HorizontalAlign::HCenter,
            // All that is left of the two bits.
            _ => HorizontalAlign::Justified,
        };
        let vertical = match basic.alignment & BasicText::VERTICAL_MASK {
            BasicText::TOP => VerticalAlign::Top,
            BasicText::MIDDLE => VerticalAlign::VCenter,
            BasicText::BOTTOM => VerticalAlign::Baseline,
            _ => {
                self.warnings
                    .symbol(code, "an unknown vertical alignment is read as baseline");
                VerticalAlign::Baseline
            }
        };
        symbol.framing = self.framing(code, framing);
        (symbol, (horizontal, vertical))
    }

    fn framing(&mut self, code: Code, framing: &FileFraming) -> Option<Framing> {
        let mode = match framing.mode {
            FileFraming::NONE => return None,
            FileFraming::SHADOW => FramingMode::Shadow,
            FileFraming::LINE => FramingMode::Line,
            FileFraming::RECTANGLE => FramingMode::Rectangle,
            _ => {
                self.warnings
                    .symbol(code, "an unknown framing of text was skipped");
                return None;
            }
        };
        let line_join = match framing.line_style {
            // 0 is OCAD 8's default, miter.
            0 | FileFraming::MITER => JoinStyle::Miter,
            FileFraming::ROUND => JoinStyle::Round,
            FileFraming::BEVEL => JoinStyle::Bevel,
            _ => {
                self.warnings.symbol(
                    code,
                    "an unknown join of the framing line was read as mitered",
                );
                JoinStyle::Miter
            }
        };
        Some(Framing {
            mode,
            color: self.color(framing.color),
            line_half_width: length(framing.line_width),
            line_join,
            shadow_offset: Coord {
                x: mm(framing.offset_x),
                y: mm(framing.offset_y),
            },
            margins: TextMargins {
                left: length(framing.border_left),
                bottom: length(framing.border_bottom),
                right: length(framing.border_right),
                top: length(framing.border_top),
            },
        })
    }
}
