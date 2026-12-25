//! The `<view>` section.

use quick_xml::Writer;
use quick_xml::events::{BytesEnd, BytesStart, Event};

use crate::NonNegativeF64;
use crate::templates::Templates;
use crate::utils::UnitF64;
use crate::view::{Grid, GridAlignment, GridDisplay, GridUnit, TemplateVisibility, View};
use crate::xml::Result;
use crate::xml::reader::{XmlReader, attr_or, coord, kind};
use crate::xml::units::to_file_coords;

impl TemplateVisibility {
    fn parse_attrs(element: &BytesStart<'_>) -> Self {
        Self {
            opacity: UnitF64::clamped_from(attr_or(element, "opacity", 1.)),
            visible: attr_or(element, "visible", false),
        }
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
        writer.write_event(Event::Empty(BytesStart::new("grid").with_attributes([
            ("color", self.color.to_string().as_str()),
            ("display", (self.display as u8).to_string().as_str()),
            ("alignment", (self.alignment as u8).to_string().as_str()),
            (
                "additional_rotation",
                self.additional_rotation.to_string().as_str(),
            ),
            ("unit", (self.unit as u8).to_string().as_str()),
            ("h_spacing", self.h_spacing.to_string().as_str()),
            ("v_spacing", self.v_spacing.to_string().as_str()),
            ("h_offset", self.h_offset.to_string().as_str()),
            ("v_offset", self.v_offset.to_string().as_str()),
            (
                "snapping_enabled",
                self.snapping_enabled.to_string().as_str(),
            ),
        ])))?;
        Ok(())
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
        let mut bs = BytesStart::new("view");
        if self.area_hatching_enabled {
            bs.push_attribute(("area_hatching_enabled", "true"));
        }
        if self.baseline_view_enabled {
            bs.push_attribute(("baseline_view_enabled", "true"));
        }
        writer.write_event(Event::Start(bs))?;

        self.grid.write(writer)?;

        let position = to_file_coords(self.view_centre)?;
        let (position_x, position_y) = (position.x, position.y);
        let mut mv = BytesStart::new("map_view").with_attributes([
            ("zoom", self.zoom.get().to_string().as_str()),
            ("position_x", position_x.to_string().as_str()),
            ("position_y", position_y.to_string().as_str()),
        ]);

        if self.rotation != 0.0 {
            mv.push_attribute(("rotation", self.rotation.to_string().as_str()));
        }

        if self.grid_visible {
            mv.push_attribute(("grid", "true"));
        }
        if self.overprinting_simulation_enabled {
            mv.push_attribute(("overprinting_simulation_enabled", "true"));
        }

        writer.write_event(Event::Start(mv))?;

        writer.write_event(Event::Empty(BytesStart::new("map").with_attributes([
            (
                "opacity",
                self.map_visibility.opacity.get().to_string().as_str(),
            ),
            ("visible", self.map_visibility.visible.to_string().as_str()),
        ])))?;

        let mut element = BytesStart::new("templates")
            .with_attributes([("count", visibilities.len().to_string().as_str())]);
        if self.all_templates_hidden {
            element.push_attribute(("hidden", "true"));
        }
        writer.write_event(Event::Start(element))?;
        for (index, vis) in visibilities.into_iter().enumerate() {
            writer.write_event(Event::Empty(BytesStart::new("ref").with_attributes([
                ("template", index.to_string().as_str()),
                ("opacity", vis.opacity.get().to_string().as_str()),
                ("visible", vis.visible.to_string().as_str()),
            ])))?;
        }
        writer.write_event(Event::End(BytesEnd::new("templates")))?;

        writer.write_event(Event::End(BytesEnd::new("map_view")))?;

        writer.write_event(Event::End(BytesEnd::new("view")))?;

        Ok(())
    }
}
