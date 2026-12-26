//! Scale and georeferencing: the type 1039 parameter string.
//!
//! The file gives the real-world coordinates of the paper origin and the
//! grid's rotation (grivation), so the reference point is the paper origin.
//! The file has no declination or latitude and longitude of its own. With
//! the `geo_ref` feature, the reference point's latitude and longitude and
//! the convergence there are computed, and the declination is the grivation
//! plus that convergence, as Mapper reads it. Without it, the latitude and
//! longitude stay 0, 0, and the grivation is read as the declination with no
//! convergence, which gives the same grivation; so they do, with a warning,
//! for a system the projection library cannot compute. Its
//! coordinate reference system is a grid and zone code, which a table
//! translates to EPSG codes where one exists.

mod grids;

use std::num::NonZeroU32;

use geo_types::Coord;

use crate::geo_referencing::{CrsType, GaussKrueger, GeoRef, UtmCode};
use crate::ocd::strings::{ParameterString, kind, number};
use crate::warning::Warnings;
use grids::GRID_ZONES;

/// Grid numbers with a meaning of their own.
mod grid {
    pub(super) const LOCAL: u16 = 1;
    pub(super) const UTM: u16 = 2;
    pub(super) const GERMANY: u16 = 8;
}

/// The scale and georeferencing, and the grid spacing in metres if the file
/// states one.
pub fn read_georef(
    strings: &[ParameterString],
    default_scale: NonZeroU32,
    warnings: &mut Warnings,
) -> (GeoRef, Option<f64>) {
    let mut georef = GeoRef::new(default_scale);
    let mut grid_spacing = None;
    let Some(string) = strings.iter().find(|string| string.kind == kind::SCALE) else {
        return (georef, grid_spacing);
    };
    let mut real_world = false;
    let mut code = None;
    let mut offset = Coord::zero();
    for (field, value) in string.fields() {
        let Some(value) = number(value) else {
            continue;
        };
        match field {
            'm' => {
                if let Some(scale) =
                    NonZeroU32::new(value.round().clamp(0., f64::from(u32::MAX)) as u32)
                {
                    georef.scale_denominator = scale;
                }
            }
            'a' => georef.declination_deg = value,
            'x' => offset.x = value,
            'y' => offset.y = value,
            'i' => code = Some(value.round() as i32),
            'r' => real_world = value.round() as i32 != 0,
            'b' | 'c' if value != 0. => {
                warnings.map("an additional local coordinate offset was ignored");
            }
            'd' if value >= 0.001 => grid_spacing = Some(value),
            _ => (),
        }
    }
    georef.projected_ref_point = offset;
    if real_world && let Some(code) = code {
        match crs(code) {
            Some(crs) => georef.crs_type = crs,
            None => warnings.map("the coordinate reference system is not known; read as local"),
        }
    }
    #[cfg(feature = "geo_ref")]
    locate(&mut georef, warnings);
    (georef, grid_spacing)
}

/// The reference point's latitude and longitude and the convergence there,
/// keeping the file's grivation and scale.
#[cfg(feature = "geo_ref")]
fn locate(georef: &mut GeoRef, warnings: &mut Warnings) {
    if matches!(georef.crs_type, CrsType::Local) {
        return;
    }
    // Only the declination depends on the date, and it is not used.
    const DATE: chrono::NaiveDate =
        chrono::NaiveDate::from_ymd_opt(2025, 1, 1).expect("it is a date");
    match GeoRef::initialize(
        georef.projected_ref_point,
        georef.crs_type.clone(),
        0.,
        georef.scale_denominator,
        DATE,
    ) {
        Ok(located) => {
            let grivation = georef.grivation_deg();
            georef.geographic_ref_point_deg = located.geographic_ref_point_deg;
            georef.convergence_deg = located.convergence_deg;
            georef.declination_deg = grivation + located.convergence_deg;
        }
        Err(_cannot_locate) => warnings.map(
            "the reference point's latitude and longitude could not be computed; left at 0, 0",
        ),
    }
}

/// The coordinate reference system a grid and zone code names. A negative
/// code is in the southern hemisphere.
fn crs(code: i32) -> Option<CrsType> {
    let grid = u16::try_from(code.unsigned_abs() / 1000).ok()?;
    let zone = u16::try_from(code.unsigned_abs() % 1000).ok()?;
    match grid {
        grid::LOCAL => return Some(CrsType::Local),
        grid::UTM => {
            let zone = i8::try_from(zone).ok()?;
            let zone = if code < 0 { -zone } else { zone };
            return UtmCode::new(zone).ok().map(CrsType::Utm);
        }
        grid::GERMANY if (2..=5).contains(&zone) => {
            return GaussKrueger::new(u8::try_from(zone).ok()?)
                .ok()
                .map(CrsType::GaussKrueger);
        }
        _ => (),
    }
    if code < 0 {
        return None;
    }
    GRID_ZONES
        .iter()
        .find(|&&(g, first, _, count)| g == grid && (first..first + count).contains(&zone))
        .map(|&(_, first, epsg, _)| CrsType::Epsg(epsg + zone - first))
}

#[cfg(test)]
mod tests {
    use super::crs;
    use crate::geo_referencing::{CrsType, GaussKrueger, UtmCode};

    #[test]
    fn grid_and_zone_codes_name_systems() -> crate::Result<()> {
        assert_eq!(crs(1000), Some(CrsType::Local));
        assert_eq!(crs(2032), Some(CrsType::Utm(UtmCode::new(32)?)));
        assert_eq!(crs(-2033), Some(CrsType::Utm(UtmCode::new(-33)?)));
        assert_eq!(
            crs(8003),
            Some(CrsType::GaussKrueger(GaussKrueger::new(3)?))
        );
        assert_eq!(crs(8007), Some(CrsType::Epsg(25832)));
        assert_eq!(crs(13002), Some(CrsType::Epsg(3006)));
        assert_eq!(crs(2061), None);
        assert_eq!(crs(99001), None);
        Ok(())
    }
}
