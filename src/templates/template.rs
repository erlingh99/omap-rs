use std::path::PathBuf;

use super::template_transform::TemplateTransformations;
use crate::{
    Result,
    geo_referencing::GeoRef,
    templates::template_transform::{PassPoint, TemplateTransform},
};

/// A template attached to the map. Each variant carries type-specific data.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum Template {
    /// A raster image template.
    Image(ImageTemplate),
    /// A map file template.
    Map(MapTemplate),
    /// A GPS track template.
    Track(TrackTemplate),
    /// A geospatial raster data template via GDAL.
    Gdal(GdalTemplate),
    /// A geospatial vector data template via OGR.
    Ogr(OgrTemplate),
}

/// A raster image template.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct ImageTemplate {
    /// Fields shared by every template kind.
    pub common: TemplateCommon,
    /// Coordinate reference system of the image, if georeferenced.
    pub crs_spec: Option<String>,
}

/// A map file template.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct MapTemplate {
    /// Fields shared by every template kind.
    pub common: TemplateCommon,
}

/// A GPS track template.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TrackTemplate {
    /// Fields shared by every template kind.
    pub common: TemplateCommon,
    /// How the track is georeferenced.
    pub georeferencing: VectorGeoreferencing,
}

/// A geospatial raster data template (via GDAL).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct GdalTemplate {
    /// Fields shared by every template kind.
    pub common: TemplateCommon,
    /// Coordinate reference system of the raster data, if georeferenced.
    pub crs_spec: Option<String>,
}

/// A geospatial vector data template (via OGR).
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct OgrTemplate {
    /// Fields shared by every template kind.
    pub common: TemplateCommon,
    /// How the data is georeferenced.
    pub georeferencing: VectorGeoreferencing,
}

/// How a track or other vector data is georeferenced, if other than as the map.
#[derive(Debug, Clone, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct VectorGeoreferencing {
    /// Coordinate reference system of the data.
    pub crs_spec: Option<String>,
    /// Projected coordinate reference system used for the data.
    pub projected_crs_spec: Option<String>,
    /// A georeferencing of its own.
    pub explicit: Option<Box<GeoRef>>,
}

impl Template {
    /// Get the common properties shared by all template types.
    pub fn common(&self) -> &TemplateCommon {
        match self {
            Self::Image(t) => &t.common,
            Self::Map(t) => &t.common,
            Self::Track(t) => &t.common,
            Self::Gdal(t) => &t.common,
            Self::Ogr(t) => &t.common,
        }
    }

    /// Get the mutable common properties shared by all template types.
    pub fn common_mut(&mut self) -> &mut TemplateCommon {
        match self {
            Self::Image(t) => &mut t.common,
            Self::Map(t) => &mut t.common,
            Self::Track(t) => &mut t.common,
            Self::Gdal(t) => &mut t.common,
            Self::Ogr(t) => &mut t.common,
        }
    }

    /// Transform a non-georeferenced template in map coordinates.
    ///
    /// Georeferenced templates are left unchanged because their placement is
    /// derived from CRS metadata. For non-georeferenced templates, map-space
    /// transform parameters and passpoint map coordinates are transformed, and
    /// the adjustment state is marked dirty.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(geo_types::Coord) -> geo_types::Coord,
    {
        if self.common().is_georeferenced {
            return;
        }
        if let Some(transformations) = &mut self.common_mut().transformations {
            transformations.transform(transform);
        }
    }

    /// Try to transform a non-georeferenced template in map coordinates.
    ///
    /// Georeferenced templates are left unchanged because their placement is
    /// derived from CRS metadata. The template is unchanged on failure.
    ///
    /// # Errors
    ///
    /// Returns any error produced by `transform`.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(geo_types::Coord) -> Result<geo_types::Coord, E>,
    {
        if self.common().is_georeferenced {
            return Ok(());
        }
        if let Some(transformations) = &mut self.common_mut().transformations {
            transformations.try_transform(transform)?;
        }
        Ok(())
    }

    /// Returns the template type name as used in the XML format.
    pub fn type_name(&self) -> &'static str {
        match self {
            Self::Image(_) => "TemplateImage",
            Self::Map(_) => "TemplateMap",
            Self::Track(_) => "TemplateTrack",
            Self::Gdal(_) => "GdalTemplate",
            Self::Ogr(_) => "OgrTemplate",
        }
    }
}

/// The common properties shared by all template types.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TemplateCommon {
    /// Whether the template file was open (loaded) when the file was saved. The
    /// `.omap` format does not keep the place of a closed one among the others,
    /// nor on which side of the map it is.
    pub is_open: bool,
    /// The filename without path, e.g. `"map.bmp"`.
    pub name: String,
    /// Absolute path to the template file.
    pub path: PathBuf,
    /// Path relative to the map file.
    pub relpath: PathBuf,
    /// Whether the template is in georeferenced mode.
    pub is_georeferenced: bool,
    /// Template group number (None = ungrouped).
    pub group: Option<i32>,
    /// Transformation data for non-georeferenced templates.
    pub transformations: Option<TemplateTransformations>,
}

impl TemplateCommon {
    /// Returns the active template transform, if present.
    pub fn active_transform(&self) -> Option<&TemplateTransform> {
        self.transformations.as_ref().map(|t| &t.active_transform)
    }

    /// Returns the other (inactive) template transform.
    pub fn other_transform(&self) -> Option<&TemplateTransform> {
        self.transformations.as_ref().map(|t| &t.other_transform)
    }

    /// Returns the pass-points, if any.
    pub fn passpoints(&self) -> &[PassPoint] {
        self.transformations.as_ref().map_or(&[], |t| &t.passpoints)
    }
}
