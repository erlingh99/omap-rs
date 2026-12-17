use super::{CombinedLineSymbol, Component, SymbolSet};
use crate::symbols::{Symbol, SymbolId};

impl CombinedLineSymbol {
    /// Get the minimum length (in paper dimensions mm) among all line sub-symbols.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes nothing.
    pub fn minimum_length(&self, symbol_set: &SymbolSet) -> f64 {
        let mut min = f64::MAX;
        for component in self.components() {
            let length = match component {
                Component::Public(id) => match symbol_set
                    .get(SymbolId::from(*id))
                    .map(|symbol| symbol.symbol())
                {
                    Some(Symbol::Line(symbol)) => symbol.minimum_length.get(),
                    Some(Symbol::CombinedLine(symbol)) => symbol.minimum_length(symbol_set),
                    _ => 0.,
                },
                Component::Private(symbol) => symbol.minimum_length.get(),
            };
            if length > 0. {
                min = min.min(length);
            }
        }
        if min == f64::MAX { 0. } else { min }
    }
}
