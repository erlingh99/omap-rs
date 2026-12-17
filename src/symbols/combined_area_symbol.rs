use super::{CombinedAreaSymbol, Component};
use crate::symbols::{AreaOrLineSymbol, Symbol, SymbolId, SymbolSet};

impl CombinedAreaSymbol {
    /// Get the minimum area (in paper dimensions mm²) among all area sub-symbols.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes nothing.
    pub fn minimum_area(&self, symbol_set: &SymbolSet) -> f64 {
        let mut min = f64::MAX;
        for component in self.components() {
            let area = match component {
                Component::Public(id) => match symbol_set
                    .get(SymbolId::from(*id))
                    .map(|symbol| symbol.symbol())
                {
                    Some(Symbol::Area(symbol)) => symbol.minimum_area.get(),
                    Some(Symbol::CombinedArea(symbol)) => symbol.minimum_area(symbol_set),
                    _ => 0.,
                },
                Component::Private(AreaOrLineSymbol::Area(symbol)) => symbol.minimum_area.get(),
                Component::Private(AreaOrLineSymbol::Line(_)) => 0.,
            };
            if area > 0. {
                min = min.min(area);
            }
        }
        if min == f64::MAX { 0. } else { min }
    }
}
