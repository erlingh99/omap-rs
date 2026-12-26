//! Line symbols.
//!
//! One OCAD line symbol can draw a main line, a framing line around it and a
//! double line with borders. The map model draws each with a line symbol of
//! its own, so a symbol that needs more than one becomes a combined line
//! symbol of private components, as Mapper reads it: main line, then double line,
//! then framing.

use std::io::Cursor;

use binrw::BinRead as _;

use super::point::is_empty;
use super::raw::{LineTail, read_elements};
use super::{LINE_STYLES, PLAIN_LINE_STYLES, Reader, read_line_style};
use crate::colors::SymbolColor;
use crate::ocd::Result;
use crate::ocd::units::length;
use crate::symbols::{
    BorderDash, BorderStyle, CapStyle, CombinedLineSymbol, Component, DashStyle, JoinStyle,
    LineSymbol, LineSymbolBorder, MidSymbolPlacement, MidSymbolStyle, OuterDashes, ShrinkTowards,
    Shrinking, SwitchedOffSymbols, Symbol, SymbolCommon,
};
use crate::{Code, NonNegativeF64};

impl Reader<'_> {
    /// A line symbol, or a combined line symbol if it has a framing or double
    /// line besides its main line.
    pub(super) fn line_symbol(
        &mut self,
        common: SymbolCommon,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<Symbol> {
        let tail = LineTail::read_le(cursor)?;
        let code = common.code;
        let mut main = LineSymbol::new(code, common.name.clone());
        main.common = common.clone();
        self.main_line(&mut main, &tail);
        main.shrinking = self.shrinking(code, &tail);
        self.line_point_symbols(&mut main, &tail, cursor)?;

        // While nothing else draws with the main line, it can be the framing or
        // the double line itself.
        let new_line = || LineSymbol::new(code, common.name.clone());
        let mut framing = None;
        if tail.framing_width > 0 {
            framing = draws_on_its_own(&main).then(new_line);
            self.framing_line(framing.as_mut().unwrap_or(&mut main), &tail);
        }
        let mut double = None;
        if is_visible_double_line(&tail) {
            double = (main.is_dashed || draws_on_its_own(&main)).then(new_line);
            self.double_line(double.as_mut().unwrap_or(&mut main), &tail);
        }

        if tail.double_flags & LineTail::DOUBLE_BACKGROUND_ON != 0 {
            self.warnings
                .symbol(code, "the double line's background color is not supported");
        }

        if framing.is_none() && double.is_none() {
            return Ok(main.into());
        }
        let mut combined = CombinedLineSymbol::new(code, common.name.clone());
        combined.common = common;
        let parts = [
            Some((main, " - main line")),
            double.map(|d| (d, " - double line")),
            framing.map(|f| (f, " - framing")),
        ];
        for (mut part, suffix) in parts.into_iter().flatten() {
            part.common.name.push_str(suffix);
            part.common.is_hidden = false;
            part.common.is_protected = false;
            combined.push_component(Component::Private(part));
        }
        Ok(combined.into())
    }

    /// Width, color, caps, joins, offsets and dashes of the main line.
    fn main_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        let code = symbol.common.code;
        symbol.line_width = length(tail.line_width);
        symbol.color = if tail.line_width > 0 {
            self.color(tail.line_color)
        } else {
            SymbolColor::NoColor
        };
        let (cap_style, join_style) = read_line_style(&LINE_STYLES, tail.line_style)
            .unwrap_or_else(|| {
                self.warnings.symbol(
                    code,
                    "an unknown line style was read as bevel joins and flat caps",
                );
                (CapStyle::Flat, JoinStyle::Bevel)
            });
        symbol.cap_style = cap_style;
        // OCAD draws round joins whenever the caps are pointed.
        symbol.join_style = if matches!(cap_style, CapStyle::Pointed) {
            JoinStyle::Round
        } else {
            join_style
        };
        symbol.start_offset = length(tail.distance_from_start);
        symbol.end_offset = length(tail.distance_to_end);
        if tail.main_gap == 0 && tail.secondary_gap == 0 {
            symbol.segment_length = length(tail.main_length);
            symbol.end_length = length(tail.end_length);
        } else if tail.main_length == 0 {
            self.warnings
                .symbol(code, "the dash pattern has no dash length and was not read");
        } else {
            symbol.is_dashed = true;
            symbol.dash_style = self.dash_style(code, tail);
        }
    }

    /// How the symbols along the line get smaller.
    fn shrinking(&mut self, code: Code, tail: &LineTail) -> Option<Shrinking> {
        let towards = match tail.decrease_mode {
            0 => return None,
            LineTail::DECREASE_TO_END => ShrinkTowards::End,
            LineTail::DECREASE_TO_BOTH_ENDS => ShrinkTowards::BothEnds,
            LineTail::DECREASE_TO_START => ShrinkTowards::Start,
            _ => {
                self.warnings.symbol(
                    code,
                    "symbols decrease along the line in an unknown way; they are drawn at full size",
                );
                return None;
            }
        };
        Some(Shrinking {
            towards,
            last_size: NonNegativeF64::clamped_from(f64::from(tail.decrease_symbol_size) / 100.),
            shrinks_distance: tail.decrease_distance != 0,
            shrinks_width: tail.decrease_width != 0,
        })
    }

    /// The dash pattern of a dashed line, read as Mapper reads it.
    fn dash_style(&mut self, code: Code, tail: &LineTail) -> DashStyle {
        let main_length = i32::from(tail.main_length);
        let end_length = i32::from(tail.end_length);
        let end_length_is_half = (main_length - 2 * end_length).abs() <= 1;
        let custom = |end_length: f64, end_gap: i16| OuterDashes::Custom {
            length: length(end_length),
            break_length: length(end_gap),
        };
        if tail.main_gap == 0 {
            // Only the secondary gap: one dash per group, the gap swapped. Half
            // a main length at the ends is what Mapper writes for full dashes.
            if end_length != 0 && tail.end_gap != 0 {
                self.warnings
                    .symbol(code, "the dash pattern's end gap was approximated");
            }
            let dash_length = f64::from(main_length - i32::from(tail.secondary_gap));
            return DashStyle {
                dash_length: length(dash_length),
                break_length: length(tail.secondary_gap),
                outer_dashes: if end_length == 0 || end_length_is_half {
                    OuterDashes::Full
                } else {
                    // The first dash goes on until the gap in the next length.
                    custom(f64::from(end_length) + dash_length / 2., 0)
                },
                ..DashStyle::default()
            };
        }
        let is_full =
            end_length == 0 || (end_length == main_length && tail.end_gap == tail.secondary_gap);
        if tail.secondary_gap == 0 {
            return DashStyle {
                dash_length: length(tail.main_length),
                break_length: length(tail.main_gap),
                outer_dashes: if is_full {
                    OuterDashes::Full
                } else if end_length_is_half && tail.end_gap == 0 {
                    OuterDashes::Half
                } else {
                    custom(f64::from(end_length), tail.end_gap)
                },
                ..DashStyle::default()
            };
        }
        let in_group_break = i32::from(tail.secondary_gap);
        DashStyle {
            dash_length: length(f64::from(main_length - in_group_break) / 2.),
            break_length: length(tail.main_gap),
            dashes_in_group: 2,
            in_group_break_length: length(in_group_break),
            outer_dashes: if is_full {
                OuterDashes::Full
            } else {
                custom(f64::from(end_length), tail.end_gap)
            },
        }
    }

    /// The point symbols along the line, at its corners and at its ends,
    /// which follow the line symbol in the file.
    fn line_point_symbols(
        &mut self,
        symbol: &mut LineSymbol,
        tail: &LineTail,
        cursor: &mut Cursor<&[u8]>,
    ) -> Result<()> {
        let code = symbol.common.code;
        // Each symbol is on, or off, or not there.
        let mut slot = |size, is_on: bool| -> Result<_> {
            let elements = read_elements(cursor, size)?;
            let point = (!elements.is_empty()).then(|| self.point_pattern(code, &elements));
            Ok(if is_on { (point, None) } else { (None, point) })
        };
        let is_active = |flag| tail.active_symbols & flag != 0;
        let (primary, _) = slot(tail.primary_data_size, true)?;
        let (secondary, second_mid) =
            slot(tail.secondary_data_size, is_active(LineTail::USE_SECONDARY))?;
        let (corner, dash) = slot(tail.corner_data_size, is_active(LineTail::USE_CORNER))?;
        let (start, start_off) = slot(tail.start_data_size, is_active(LineTail::USE_START))?;
        let (end, end_off) = slot(tail.end_data_size, is_active(LineTail::USE_END))?;
        let off = SwitchedOffSymbols {
            start: start_off,
            second_mid,
            end: end_off,
            dash,
        };
        symbol.switched_off = (!off.is_empty()).then(|| Box::new(off));

        // With only a secondary gap, Mapper swaps the gaps.
        let gaps_swapped = tail.secondary_gap != 0 && tail.main_gap == 0 && tail.main_length != 0;
        let mut style = mid_symbol_style(tail);
        if primary.is_some() {
            style.symbols_per_spot = u16::try_from(tail.primary_symbol_count).unwrap_or(0);
            style.distance = length(tail.primary_symbol_distance);
        }
        style.placement = if gaps_swapped == primary.is_some() {
            MidSymbolPlacement::CenterOfDashGroup
        } else {
            MidSymbolPlacement::CenterOfGap
        };
        let (mid, second) = match primary {
            Some(primary) => (Some(primary), secondary),
            None => (secondary, None),
        };
        if mid.is_some() {
            symbol.mid_symbol_style = style;
        }
        symbol.mid_symbol = mid.map(Box::new);
        symbol.second_mid_symbol = second.map(Box::new);
        symbol.start_symbol = start.map(Box::new);
        symbol.end_symbol = end.map(Box::new);
        if let Some(corner) = corner {
            // OCAD leaves out the corner symbol at the ends when the line has
            // both a start and an end symbol.
            let suppress = symbol.start_symbol.is_some() && symbol.end_symbol.is_some();
            if suppress && code.major != 799 {
                self.warnings
                    .symbol(code, "the dash symbol is suppressed at the line ends");
            }
            symbol.suppress_dash_symbol_at_ends = suppress;
            symbol.dash_symbol = Some(Box::new(corner));
        }
        Ok(())
    }

    /// Make `symbol` the framing line.
    fn framing_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        symbol.line_width = length(tail.framing_width);
        symbol.color = self.color(tail.framing_color);
        match read_line_style(PLAIN_LINE_STYLES, tail.framing_style) {
            Some(style) => (symbol.cap_style, symbol.join_style) = style,
            None => self.warnings.symbol(
                symbol.common.code,
                "the framing line style is not supported",
            ),
        }
    }

    /// Make `symbol` the double line: its filling, borders and their dashes.
    fn double_line(&mut self, symbol: &mut LineSymbol, tail: &LineTail) {
        symbol.line_width = length(tail.double_width);
        symbol.color = if tail.double_width > 0 && tail.double_flags & LineTail::DOUBLE_FILL_ON != 0
        {
            self.color(tail.double_fill_color)
        } else {
            SymbolColor::NoColor
        };
        symbol.cap_style = CapStyle::Flat;
        symbol.join_style = JoinStyle::Miter;

        let dashed = tail.double_gap > 0 && tail.double_mode != LineTail::DOUBLE_CONTINUOUS;
        let dash = || BorderDash {
            dash_length: length(tail.double_length),
            break_length: length(tail.double_gap),
        };
        let left = LineSymbolBorder {
            color: self.border_color(tail.double_left_width, tail.double_left_color),
            width: length(tail.double_left_width),
            shift: length(f64::from(tail.double_left_width) / 2.),
            dashed: dashed.then(dash),
        };
        let right = LineSymbolBorder {
            color: self.border_color(tail.double_right_width, tail.double_right_color),
            width: length(tail.double_right_width),
            shift: length(f64::from(tail.double_right_width) / 2.),
            dashed: (dashed && tail.double_mode != LineTail::DOUBLE_LEFT_DASHED).then(dash),
        };
        if dashed && tail.double_mode == LineTail::DOUBLE_ALL_DASHED {
            symbol.is_dashed = true;
            symbol.dash_style = DashStyle {
                dash_length: length(tail.double_length),
                break_length: length(tail.double_gap),
                ..DashStyle::default()
            };
        }
        symbol.border = Some(Box::new(if left == right {
            BorderStyle::SymmetricBorder { both: left }
        } else {
            BorderStyle::AsymmetricBorder { left, right }
        }));
    }

    fn border_color(&mut self, width: i16, color: u16) -> SymbolColor {
        if width > 0 {
            self.color(color)
        } else {
            SymbolColor::NoColor
        }
    }
}

/// Whether the main line draws something itself, so another line cannot
/// take its place.
fn draws_on_its_own(symbol: &LineSymbol) -> bool {
    (symbol.line_width.get() > 0. && symbol.color != SymbolColor::NoColor)
        || symbol.mid_symbol.as_ref().is_some_and(|mid| !is_empty(mid))
}

fn is_visible_double_line(tail: &LineTail) -> bool {
    tail.double_mode != LineTail::DOUBLE_OFF
        && (tail.double_width > 0 || tail.double_left_width > 0 || tail.double_right_width > 0)
}

/// Mapper's default placing of mid symbols, and the least number of them `tail`
/// gives: one more than the file says, so none for -1.
fn mid_symbol_style(tail: &LineTail) -> MidSymbolStyle {
    let minimum = match u16::try_from(tail.minimum_symbols) {
        Ok(more @ 1..) => more + 1,
        _ => 0,
    };
    MidSymbolStyle {
        minimum_count: minimum,
        minimum_count_when_closed: minimum,
        show_at_least_one: tail.minimum_symbols >= 0,
        ..MidSymbolStyle::default()
    }
}
