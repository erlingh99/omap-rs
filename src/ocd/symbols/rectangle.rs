//! Rectangle symbols, read as the line symbols of their outlines.

use std::io::Cursor;

use binrw::BinRead as _;

use super::Reader;
use super::raw::RectangleTail;
use crate::ocd::Result;
use crate::ocd::units::length;
use crate::symbols::{CapStyle, JoinStyle, LineSymbol, SymbolCommon};

impl Reader<'_> {
    pub(super) fn rectangle_symbol(
        &mut self,
        common: SymbolCommon,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<LineSymbol> {
        let tail = RectangleTail::read_le(cursor)?;
        let code = common.code;
        let mut symbol = LineSymbol::new(code, "")
            .with_line_width(length(tail.line_width))
            .with_cap_style(CapStyle::Round)
            .with_join_style(JoinStyle::Round);
        symbol.common = common;
        if tail.line_width > 0 {
            symbol.color = self.color(tail.line_color);
        }
        if tail.corner_radius > 0 {
            self.warnings
                .symbol(code, "the rectangle's rounded corners are drawn square");
        }
        if tail.grid_flags & RectangleTail::GRID_ON != 0 {
            self.warnings
                .symbol(code, "the rectangle's grid was skipped");
        }
        Ok(symbol)
    }
}
