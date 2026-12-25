//! The `<view>` section.

use quick_xml::Writer;
use quick_xml::events::BytesStart;

use crate::NonNegativeF64;
use crate::templates::Templates;
use crate::utils::UnitF64;
use crate::view::{Grid, GridAlignment, GridDisplay, GridUnit, TemplateVisibility, View};
use crate::xml::Result;
use crate::xml::reader::{XmlReader, attr_or, coord, kind};
use crate::xml::tag::Tag;
use crate::xml::units::to_file_coords;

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

impl Grid {
    fn parse_attrs(element: &BytesStart<'_>) -> Self {
        let default = Self::default();
        let displays = [
            GridDisplay::Hidden,
            GridDisplay::AllLines,
            GridDisplay::HorizontalLines,
            GridDisplay::VerticalLines,
        ];
        let alignments = [
            GridAlignment::MagneticNorth,
            GridAlignment::GridNorth,
            GridAlignment::TrueNorth,
        ];
        let units = [
            GridUnit::MetersOnGround,
            GridUnit::MillimetresOnMap,
            GridUnit::PixelsOnScreen,
        ];
        Self {
            color: attr_or(element, "color", default.color),
            display: kind(element, "display", &displays).unwrap_or_default(),
            alignment: kind(element, "alignment", &alignments).unwrap_or_default(),
            additional_rotation: attr_or(element, "additional_rotation", 0.),
            unit: kind(element, "unit", &units).unwrap_or_default(),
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
            .attr("display", self.display as u8)
            .attr("alignment", self.alignment as u8)
            .attr("additional_rotation", self.additional_rotation)
            .attr("unit", self.unit as u8)
            .attr("h_spacing", self.h_spacing)
            .attr("v_spacing", self.v_spacing)
            .attr("h_offset", self.h_offset)
            .attr("v_offset", self.v_offset)
            .attr("snapping_enabled", self.snapping_enabled)
            .empty(writer)
    }
}

impl View {
    /// Reads the view, and the visibility of each of the `templates`.
    pub(in crate::xml) fn parse<R: std::io::BufRead>(
        reader: &mut XmlReader<R>,
        element: &BytesStart<'_>,
        templates: &mut Templates,
    ) -> Result<Self> {
        let mut view = Self {
            area_hatching_enabled: attr_or(element, "area_hatching_enabled", false),
            baseline_view_enabled: attr_or(element, "baseline_view_enabled", false),
            ..Self::default()
        };
        reader.children("view", |_, name, element| {
            match name {
                "grid" => view.grid = Grid::parse_attrs(element),
                "map_view" => {
                    view.grid_visible = attr_or(element, "grid", false);
                    view.overprinting_simulation_enabled =
                        attr_or(element, "overprinting_simulation_enabled", false);
                    view.zoom = NonNegativeF64::clamped_from(attr_or(element, "zoom", 1.));
                    view.rotation = attr_or(element, "rotation", 0.);
                    view.view_centre =
                        coord(element, "position_x", "position_y").unwrap_or_default();
                }
                "map" => view.map_visibility = TemplateVisibility::parse_attrs(element),
                "templates" => view.all_templates_hidden = attr_or(element, "hidden", false),
                "ref" => {
                    if let Some(entry) =
                        templates
                            .iter_mut()
                            .nth(attr_or(element, "template", usize::MAX))
                    {
                        entry.visibility = TemplateVisibility::parse_attrs(element);
                    }
                }
                _ => (),
            }
            Ok(())
        })?;
        Ok(view)
    }

    pub(in crate::xml) fn write<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        visibilities: Vec<TemplateVisibility>,
    ) -> Result<()> {
        let position = to_file_coords(self.view_centre)?;
        let map_view = Tag::new("map_view")
            .attr("zoom", self.zoom.get())
            .attr("position_x", position.x)
            .attr("position_y", position.y)
            .nonzero("rotation", self.rotation)
            .flag("grid", self.grid_visible)
            .flag(
                "overprinting_simulation_enabled",
                self.overprinting_simulation_enabled,
            );
        let templates = Tag::new("templates")
            .attr("count", visibilities.len())
            .flag("hidden", self.all_templates_hidden);

        Tag::new("view")
            .flag("area_hatching_enabled", self.area_hatching_enabled)
            .flag("baseline_view_enabled", self.baseline_view_enabled)
            .content(writer, |writer| {
                self.grid.write(writer)?;
                map_view.content(writer, |writer| {
                    self.map_visibility.write(Tag::new("map"), writer)?;
                    templates.content(writer, |writer| {
                        for (index, visibility) in visibilities.iter().enumerate() {
                            visibility.write(Tag::new("ref").attr("template", index), writer)?;
                        }
                        Ok(())
                    })
                })
            })
    }
}
