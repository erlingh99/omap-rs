//! Rectangle symbols, which are read as line symbols: an outline, but not the grid of
//! numbered cells there can be in it.

use std::io::Cursor;

use binrw::BinRead as _;

use super::raw::{RectangleLineStyle, RectangleTail};
use super::{ReadSymbol, Reader};
use crate::ocd::Result;
use crate::ocd::units::length;
use crate::symbols::{CapStyle, JoinStyle, LineSymbol, SymbolCommon};
use crate::warning::Issue;

impl Reader<'_> {
    pub(super) fn rectangle_symbol(
        &mut self,
        common: SymbolCommon,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<ReadSymbol> {
        let tail = RectangleTail::read_le(cursor)?;
        let code = common.code;
        let mut line = LineSymbol::new(code, "");
        line.common = common;
        line.line_width = length(tail.line_width);
        if tail.line_width > 0 {
            line.color = self.color(tail.line_color);
        }
        // The outline has no ends, but OCAD has round joins only with round caps.
        (line.cap_style, line.join_style) = match tail.line_style {
            RectangleLineStyle::Round => (CapStyle::Round, JoinStyle::Round),
            RectangleLineStyle::Bevel => (CapStyle::Flat, JoinStyle::Bevel),
            RectangleLineStyle::Miter => (CapStyle::Flat, JoinStyle::Miter),
            RectangleLineStyle::Unknown(_) => {
                self.warnings.symbol(code, Issue::UnknownRectangleJoin);
                (CapStyle::Round, JoinStyle::Round)
            }
        };
        if tail.grid_flags & RectangleTail::GRID_ON != 0 {
            self.warnings.symbol(code, Issue::RectangleGrid);
        }
        Ok(ReadSymbol {
            corner_radius: Some(length(tail.corner_radius).get()),
            ..ReadSymbol::new(line)
        })
    }
}
