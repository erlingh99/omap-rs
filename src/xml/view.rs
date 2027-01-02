//! The `<view>` section, of which the map has the grid and what templates are visible.

use std::str::FromStr;

use quick_xml::Writer;
use quick_xml::events::BytesStart;

use crate::grid::{Grid, GridAlignment, GridDisplay, GridUnit};
use crate::templates::{TemplateVisibility, Templates};
use crate::utils::UnitF64;
use crate::xml::reader::{XmlReader, attr_or};
use crate::xml::tag::Tag;
use crate::xml::{Error, Result};

impl TemplateVisibility {
    fn parse_attrs(element: &BytesStart<'_>) -> Self {
        Self {
            opacity: UnitF64::clamped_from(attr_or(element, "opacity", 1.)),
            visible: attr_or(element, "visible", false),
        }
    }

    fn write<W: std::io::Write>(self, tag: Tag, writer: &mut Writer<W>) -> Result<()> {
        tag.attr("opacity", self.opacity.get())
            .attr("visible", self.visible)
            .empty(writer)
    }
}

impl FromStr for GridDisplay {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "0" => Ok(Self::AllLines),
            "1" => Ok(Self::HorizontalLines),
            "2" => Ok(Self::VerticalLines),
            _ => Err(Error::Malformed(format!("unknown grid display {s:?}"))),
        }
    }
}

impl From<u8> for GridDisplay {
    fn from(value: u8) -> Self {
        match value {
            1 => Self::HorizontalLines,
            2 => Self::VerticalLines,
            _ => Self::AllLines,
        }
    }
}

impl AsRef<str> for GridDisplay {
    fn as_ref(&self) -> &str {
        match self {
            Self::AllLines => "0",
            Self::HorizontalLines => "1",
            Self::VerticalLines => "2",
        }
    }
}

impl FromStr for GridAlignment {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "0" => Ok(Self::MagneticNorth),
            "1" => Ok(Self::GridNorth),
            "2" => Ok(Self::TrueNorth),
            _ => Err(Error::Malformed(format!("unknown grid alignment {s:?}"))),
        }
    }
}

impl From<u8> for GridAlignment {
    fn from(value: u8) -> Self {
        match value {
            1 => Self::GridNorth,
            2 => Self::TrueNorth,
            _ => Self::MagneticNorth,
        }
    }
}

impl AsRef<str> for GridAlignment {
    fn as_ref(&self) -> &str {
        match self {
            Self::MagneticNorth => "0",
            Self::GridNorth => "1",
            Self::TrueNorth => "2",
        }
    }
}

impl FromStr for GridUnit {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s {
            "0" => Ok(Self::MillimetresOnMap),
            "1" => Ok(Self::MetersOnGround),
            _ => Err(Error::Malformed(format!("unknown grid unit {s:?}"))),
        }
    }
}

impl From<u8> for GridUnit {
    fn from(value: u8) -> Self {
        match value {
            0 => Self::MillimetresOnMap,
            _ => Self::MetersOnGround,
        }
    }
}

impl AsRef<str> for GridUnit {
    fn as_ref(&self) -> &str {
        match self {
            Self::MillimetresOnMap => "0",
            Self::MetersOnGround => "1",
        }
    }
}

impl Grid {
    fn parse_attrs(element: &BytesStart<'_>) -> Self {
        let default = Self::default();
        Self {
            visible: false,
            color: attr_or(element, "color", default.color),
            display: attr_or(element, "display", default.display),
            alignment: attr_or(element, "alignment", default.alignment),
            additional_rotation: attr_or(element, "additional_rotation", 0.),
            unit: attr_or(element, "unit", default.unit),
            h_spacing: attr_or(element, "h_spacing", default.h_spacing),
            v_spacing: attr_or(element, "v_spacing", default.v_spacing),
            h_offset: attr_or(element, "h_offset", 0.),
            v_offset: attr_or(element, "v_offset", 0.),
            snapping_enabled: attr_or(element, "snapping_enabled", false),
        }
    }

    fn write<W: std::io::Write>(&self, writer: &mut Writer<W>) -> Result<()> {
        Tag::new("grid")
            .attr("color", self.color)
            .attr("display", self.display.as_ref())
            .attr("alignment", self.alignment.as_ref())
            .attr("additional_rotation", self.additional_rotation)
            .attr("unit", self.unit.as_ref())
            .attr("h_spacing", self.h_spacing)
            .attr("v_spacing", self.v_spacing)
            .attr("h_offset", self.h_offset)
            .attr("v_offset", self.v_offset)
            .attr("snapping_enabled", self.snapping_enabled)
            .empty(writer)
    }
}

/// Reads the grid, and the visibility of each of the `templates`.
pub(super) fn parse<R: std::io::BufRead>(
    reader: &mut XmlReader<R>,
    templates: &mut Templates,
) -> Result<Grid> {
    let mut grid = Grid::default();
    let mut is_grid_visible = false;
    reader.children("view", |reader, name, element| {
        match name {
            "grid" => grid = Grid::parse_attrs(element),
            "map_view" => {
                is_grid_visible = attr_or(element, "grid", false);
                reader.children("map_view", |reader, name, element| {
                    if name == "templates" {
                        templates.all_hidden = attr_or(element, "hidden", false);
                        parse_visibility(reader, templates)?;
                    }
                    Ok(())
                })?;
            }
            _ => (),
        }
        Ok(())
    })?;
    grid.visible = is_grid_visible;
    Ok(grid)
}

/// Reads the visibility of each of the `templates`.
fn parse_visibility<R: std::io::BufRead>(
    reader: &mut XmlReader<R>,
    templates: &mut Templates,
) -> Result<()> {
    reader.children("templates", |_, name, element| {
        let index = attr_or(element, "template", usize::MAX);
        if name == "ref"
            && let Some(entry) = templates.iter_mut().nth(index)
        {
            entry.visibility = TemplateVisibility::parse_attrs(element);
        }
        Ok(())
    })
}

/// Writes the section, with the view that Mapper has of a new map.
pub(super) fn write<W: std::io::Write>(
    writer: &mut Writer<W>,
    grid: &Grid,
    all_hidden: bool,
    visibilities: &[TemplateVisibility],
) -> Result<()> {
    let map_view = Tag::new("map_view")
        .attr("zoom", 1)
        .attr("position_x", 0)
        .attr("position_y", 0)
        .flag("grid", grid.visible);
    let templates = Tag::new("templates")
        .attr("count", visibilities.len())
        .flag("hidden", all_hidden);
    let map = TemplateVisibility {
        visible: true,
        ..TemplateVisibility::default()
    };
    Tag::new("view").content(writer, |writer| {
        grid.write(writer)?;
        map_view.content(writer, |writer| {
            map.write(Tag::new("map"), writer)?;
            templates.content(writer, |writer| {
                for (index, visibility) in visibilities.iter().enumerate() {
                    visibility.write(Tag::new("ref").attr("template", index), writer)?;
                }
                Ok(())
            })
        })
    })
}

#[cfg(test)]
mod tests {
    use crate::grid::{GridDisplay, GridUnit};
    use crate::{Omap, Standard};

    #[test]
    fn the_grid_of_a_standard_map_has_lines_both_ways_every_500_metres() {
        let grid = Omap::from_standard(Standard::Isom15000).grid;
        assert_eq!(grid.display, GridDisplay::AllLines);
        assert_eq!(grid.unit, GridUnit::MetersOnGround);
        assert_eq!((grid.h_spacing, grid.v_spacing), (500., 500.));
    }
}
