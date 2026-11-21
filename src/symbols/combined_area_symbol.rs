use super::{CombinedAreaSymbol, combined_symbol::smallest_nonzero};
#[cfg(feature = "xml")]
use super::{CombinedLineSymbol, Component};
#[cfg(feature = "xml")]
use crate::Result;
use crate::symbols::{AreaOrLineSymbol, Symbol, SymbolSet};

impl CombinedAreaSymbol {
    /// The smallest nonzero minimum area (in paper mm²) of the area symbols
    /// this symbol reaches, at any depth. `0` if none has one.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes nothing.
    pub fn minimum_area(&self, symbol_set: &SymbolSet) -> f64 {
        let reached = symbol_set
            .symbols_reached_by(self)
            .map(|(_, symbol)| match symbol {
                Symbol::Area(area) => area.minimum_area.get(),
                Symbol::CombinedArea(combined) => combined.own_minimum_area(),
                _ => 0.,
            });
        smallest_nonzero(std::iter::once(self.own_minimum_area()).chain(reached))
    }

    /// The smallest nonzero minimum area of the private area components.
    fn own_minimum_area(&self) -> f64 {
        smallest_nonzero(
            self.private_components()
                .filter_map(|component| match component {
                    AreaOrLineSymbol::Area(area) => Some(area.minimum_area.get()),
                    AreaOrLineSymbol::Line(_) => None,
                }),
        )
    }

    /// Whether a private component is an area, which a line symbol cannot hold.
    #[cfg(feature = "xml")]
    pub(crate) fn has_private_area(&self) -> bool {
        self.private_components()
            .any(|component| matches!(component, AreaOrLineSymbol::Area(_)))
    }

    /// This symbol, read from a file, as a combined line symbol. Public
    /// components are not resolved yet, so only their places carry over.
    ///
    /// # Errors
    ///
    /// Returns the symbol unchanged if it has a private area, which a line
    /// symbol cannot hold.
    #[cfg(feature = "xml")]
    pub(crate) fn into_line(self) -> Result<CombinedLineSymbol, Self> {
        if self.has_private_area() {
            return Err(self);
        }
        let (common, components) = self.into_components();
        // Without a private area, every component carries over.
        let components = components
            .into_iter()
            .filter_map(|component| match component {
                Component::Private(AreaOrLineSymbol::Line(line)) => Some(Component::Private(line)),
                Component::Private(AreaOrLineSymbol::Area(_)) => None,
                Component::Public(_) => Some(Component::Public(None)),
            })
            .collect();
        Ok(CombinedLineSymbol::from_components(common, components))
    }
}
