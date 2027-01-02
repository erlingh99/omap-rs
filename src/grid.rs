use crate::colors::Argb;
use crate::utils::UnitF64;

/// Which lines the grid has.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GridDisplay {
    /// All grid lines are shown.
    #[default]
    AllLines = 0,
    /// Only horizontal lines are shown.
    HorizontalLines = 1,
    /// Only vertical lines are shown.
    VerticalLines = 2,
}

/// Grid alignment reference direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GridAlignment {
    /// Aligned to magnetic north.
    #[default]
    MagneticNorth = 0,
    /// Aligned to grid north.
    GridNorth = 1,
    /// Aligned to true north.
    TrueNorth = 2,
}

/// Grid spacing unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum GridUnit {
    /// Millimetres on the map.
    MillimetresOnMap = 0,
    /// Meters on the ground.
    #[default]
    MetersOnGround = 1,
}

/// A grid over the map, to draw and snap to.
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Grid {
    /// Whether the grid is visible.
    pub visible: bool,
    /// Rgb Grid colour parsed from a hex string, e.g. `"#646464"`.
    pub color: Argb,
    /// Display mode.
    pub display: GridDisplay,
    /// Grid alignment reference direction.
    pub alignment: GridAlignment,
    /// Additional rotation in radians.
    pub additional_rotation: f64,
    /// Grid spacing unit.
    pub unit: GridUnit,
    /// Horizontal spacing.
    pub h_spacing: f64,
    /// Vertical spacing.
    pub v_spacing: f64,
    /// Horizontal offset.
    pub h_offset: f64,
    /// Vertical offset.
    pub v_offset: f64,
    /// Whether snapping to the grid is enabled.
    pub snapping_enabled: bool,
}

impl Default for Grid {
    fn default() -> Self {
        Self {
            visible: false,
            color: Argb {
                a: UnitF64::one(),
                r: UnitF64::clamped_from(100. / 255.),
                g: UnitF64::clamped_from(100. / 255.),
                b: UnitF64::clamped_from(100. / 255.),
            },
            display: Default::default(),
            alignment: Default::default(),
            additional_rotation: 0.0,
            unit: Default::default(),
            h_spacing: 500.0,
            v_spacing: 500.0,
            h_offset: 0.0,
            v_offset: 0.0,
            snapping_enabled: false,
        }
    }
}
