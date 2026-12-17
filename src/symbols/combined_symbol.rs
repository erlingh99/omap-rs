use super::symbol::common_accessors;
use super::{AreaOrLineSymbol, LineSymbol, SymbolCommon, SymbolSet};
use crate::Code;
use crate::colors::ColorId;
use crate::symbols::{LinePathSymbolId, PathSymbolId, Symbol, SymbolId};

/// The trait behind [`Shape`]. It is public so it can bound [`Shape`], and
/// in a private module so only this crate implements it.
pub(crate) mod sealed {
    use crate::{colors::ColorId, symbols::SymbolId};

    /// What makes a type a [`super::Shape`].
    pub trait RawShape: Copy + PartialEq + std::fmt::Debug + 'static {
        /// The handle a public component holds.
        type Public: Copy + Into<SymbolId> + std::fmt::Debug;
        /// The symbol a private component is.
        type Private: Clone + std::fmt::Debug;

        /// The colors a private component uses.
        fn private_colors(private: &Self::Private) -> Vec<ColorId>;
    }
}

/// What a combined symbol may be made of: [`LineShape`] or [`AreaShape`].
pub trait Shape: sealed::RawShape {}

impl<T: sealed::RawShape> Shape for T {}

/// The shape of a [`CombinedLineSymbol`]: a [`LinePathSymbolId`] public, a
/// [`LineSymbol`] private. Only lines, so a line object can use it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineShape;

/// The shape of a [`CombinedAreaSymbol`]: a [`PathSymbolId`] public, an
/// [`AreaOrLineSymbol`] private.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AreaShape;

impl sealed::RawShape for LineShape {
    type Public = LinePathSymbolId;
    type Private = LineSymbol;

    fn private_colors(private: &LineSymbol) -> Vec<ColorId> {
        private.colors()
    }
}

impl sealed::RawShape for AreaShape {
    type Public = PathSymbolId;
    type Private = AreaOrLineSymbol;

    fn private_colors(private: &AreaOrLineSymbol) -> Vec<ColorId> {
        match private {
            AreaOrLineSymbol::Area(symbol) => symbol.colors(),
            AreaOrLineSymbol::Line(symbol) => symbol.colors(),
        }
    }
}

/// A component of a combined symbol: a reference to a symbol in the set, or
/// a symbol of its own.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(
        serialize = "S::Public: serde::Serialize, S::Private: serde::Serialize",
        deserialize = "S::Public: serde::Deserialize<'de>, S::Private: serde::Deserialize<'de>"
    ))
)]
pub enum Component<S: Shape> {
    /// A reference to another symbol in the symbol set.
    Public(S::Public),
    /// A symbol of this combined symbol's own.
    Private(S::Private),
}

/// A symbol built from other symbols, public or private.
#[derive(Debug, Clone)]
#[cfg_attr(
    feature = "serde",
    derive(serde::Serialize, serde::Deserialize),
    serde(bound(
        serialize = "S::Public: serde::Serialize, S::Private: serde::Serialize",
        deserialize = "S::Public: serde::Deserialize<'de>, S::Private: serde::Deserialize<'de>"
    ))
)]
pub struct CombinedSymbol<S: Shape> {
    /// Common symbol properties.
    pub(crate) common: SymbolCommon,
    /// The components.
    /// Public components are added through [`SymbolSet::add_area_component`]
    /// and [`SymbolSet::add_line_component`], which reject any component that
    /// would make the definition cyclic.
    pub(crate) components: Vec<Component<S>>,
}

/// A combined area symbol: any path symbol public, an area or line private.
pub type CombinedAreaSymbol = CombinedSymbol<AreaShape>;

/// A combined line symbol: a line or combined line public, a line private.
pub type CombinedLineSymbol = CombinedSymbol<LineShape>;

impl<S: Shape> CombinedSymbol<S> {
    /// Create a new empty combined symbol with the given code and name.
    pub fn new(code: Code, name: impl Into<String>) -> Self {
        Self {
            common: SymbolCommon {
                code,
                name: name.into(),
                ..Default::default()
            },
            components: Vec::new(),
        }
    }

    /// The components, in order.
    pub fn components(&self) -> impl Iterator<Item = &Component<S>> {
        self.components.iter()
    }

    /// The symbols the public components name.
    pub fn public_components(&self) -> impl Iterator<Item = S::Public> {
        self.components
            .iter()
            .filter_map(|component| match component {
                Component::Public(id) => Some(*id),
                Component::Private(_) => None,
            })
    }

    /// The private components, in order.
    pub fn private_components(&self) -> impl Iterator<Item = &S::Private> {
        self.components
            .iter()
            .filter_map(|component| match component {
                Component::Private(private) => Some(private),
                Component::Public(_) => None,
            })
    }

    /// Removes and returns the component at `index`, keeping the order.
    pub fn remove_component(&mut self, index: usize) -> Option<Component<S>> {
        (index < self.components.len()).then(|| self.components.remove(index))
    }

    /// Removes and returns the component at `index`, moving the last one into
    /// its place.
    pub fn swap_remove_component(&mut self, index: usize) -> Option<Component<S>> {
        (index < self.components.len()).then(|| self.components.swap_remove(index))
    }

    pub(crate) fn push_component(&mut self, component: Component<S>) {
        self.components.push(component);
    }

    common_accessors!(field);
    common_accessors!(properties);

    /// Get the number of components in this combined symbol.
    pub fn num_components(&self) -> usize {
        self.components.len()
    }

    /// Marks the symbol as a helper symbol.
    pub fn as_helper_symbol(mut self) -> Self {
        self.common.is_helper_symbol = true;
        self
    }

    /// Does this symbol reference `other`, directly or through a component?
    ///
    /// Takes the [`SymbolSet`] that owns the public components.
    pub fn contains_symbol(&self, symbol_set: &SymbolSet, other: SymbolId) -> bool {
        self.public_components().any(|component| {
            let component = component.into();
            if component == other {
                return true;
            }
            match symbol_set.get(component).map(|symbol| symbol.symbol()) {
                Some(Symbol::CombinedArea(symbol)) => symbol.contains_symbol(symbol_set, other),
                Some(Symbol::CombinedLine(symbol)) => symbol.contains_symbol(symbol_set, other),
                _ => false,
            }
        })
    }

    pub(crate) fn retain_map_components<F>(&mut self, f: F)
    where
        F: FnMut(Component<S>) -> Option<Component<S>>,
    {
        self.components = std::mem::take(&mut self.components)
            .into_iter()
            .filter_map(f)
            .collect();
    }

    /// Every color used in this symbol definition.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes no colors.
    pub fn colors(&self, symbol_set: &SymbolSet) -> Vec<ColorId> {
        let mut colors = Vec::new();
        for component in self.components() {
            match component {
                Component::Public(id) => {
                    if let Some(symbol) = symbol_set.get((*id).into()) {
                        colors.extend(symbol.colors(symbol_set));
                    }
                }
                Component::Private(symbol) => colors.extend(S::private_colors(symbol)),
            }
        }
        colors
    }
}
