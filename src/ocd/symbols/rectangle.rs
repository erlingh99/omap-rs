//! Rectangle symbols: an outline and a grid of numbered cells.

use std::io::Cursor;

use binrw::BinRead as _;

use super::Reader;
use super::raw::RectangleTail;
use super::text::MM_PER_POINT;
use crate::NonNegativeF64;
use crate::ocd::Result;
use crate::ocd::units::length;
use crate::symbols::{GridNumbering, JoinStyle, RectangleGrid, RectangleSymbol, SymbolCommon};

impl Reader<'_> {
    pub(super) fn rectangle_symbol(
        &mut self,
        common: SymbolCommon,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<RectangleSymbol> {
        let tail = RectangleTail::read_le(cursor)?;
        let code = common.code;
        let mut symbol = RectangleSymbol::new(code, "");
        symbol.common = common;
        symbol.line_width = length(tail.line_width);
        if tail.line_width > 0 {
            symbol.color = self.color(tail.line_color);
        }
        symbol.corner_radius = length(tail.corner_radius);
        symbol.join_style = match tail.line_style {
            RectangleTail::ROUND => JoinStyle::Round,
            RectangleTail::BEVEL => JoinStyle::Bevel,
            RectangleTail::MITER => JoinStyle::Miter,
            _ => {
                self.warnings
                    .symbol(code, "an unknown line style was read as round joins");
                JoinStyle::Round
            }
        };
        let has = |flag| tail.grid_flags & flag != 0;
        if has(RectangleTail::GRID_ON) {
            symbol.grid = Some(RectangleGrid {
                cell_width: length(tail.cell_width),
                cell_height: length(tail.cell_height),
                numbering: has(RectangleTail::NUMBERED).then(|| GridNumbering {
                    from_bottom: has(RectangleTail::FROM_BOTTOM),
                    unnumbered_cells: tail.unnumbered_cells,
                    unnumbered_text: tail.unnumbered_text.text(),
                    font_size: NonNegativeF64::clamped_from(
                        f64::from(tail.font_size) / 10. * MM_PER_POINT,
                    ),
                }),
            });
        }
        Ok(symbol)
    }
}
