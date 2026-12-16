use super::symbol::common_accessors;

use quick_xml::{
    Writer,
    events::{BytesEnd, BytesStart, Event},
};

use super::{AreaOrLineSymbol, LineSymbol, SymbolCommon, symbol::SymbolPosition};
use crate::{
    Code, Result,
    colors::{ColorId, ColorSet},
    symbols::{LinePathSymbolId, PathSymbolId, SymbolId, SymbolSet},
};

/// The trait behind [`Shape`]. It is public so it can bound [`Shape`], and
/// in a private module so only this crate implements it.
pub(crate) mod sealed {
    use quick_xml::Writer;

    use crate::{Result, colors::ColorSet, references::References, symbols::SymbolId};

    /// What makes a type a [`super::Shape`].
    pub trait RawShape: 'static {
        /// The handle a public component holds.
        type Public: Copy + Into<SymbolId> + std::fmt::Debug;
        /// The symbol a private component is.
        type Private: References + Clone + std::fmt::Debug;

        /// Writes a private component.
        fn write_private<W: std::io::Write>(
            private: &Self::Private,
            writer: &mut Writer<W>,
            color_set: &ColorSet,
        ) -> Result<()>;
    }
}

/// What a combined symbol may be made of: [`LineShape`] or [`AreaShape`].
pub trait Shape: sealed::RawShape {}

impl<T: sealed::RawShape> Shape for T {}

/// The shape of a [`CombinedLineSymbol`]: a line or combined line public, a
/// line private. Only lines, so a line object can use it.
#[derive(Debug, Clone, Copy)]
pub struct LineShape;

/// The shape of a [`CombinedAreaSymbol`]: any path symbol public, an area or
/// line private.
#[derive(Debug, Clone, Copy)]
pub struct AreaShape;

impl sealed::RawShape for LineShape {
    type Public = LinePathSymbolId;
    type Private = LineSymbol;

    fn write_private<W: std::io::Write>(
        private: &LineSymbol,
        writer: &mut Writer<W>,
        color_set: &ColorSet,
    ) -> Result<()> {
        private.write(writer, color_set, SymbolPosition::Private)
    }
}

impl sealed::RawShape for AreaShape {
    type Public = PathSymbolId;
    type Private = AreaOrLineSymbol;

    fn write_private<W: std::io::Write>(
        private: &AreaOrLineSymbol,
        writer: &mut Writer<W>,
        color_set: &ColorSet,
    ) -> Result<()> {
        match private {
            AreaOrLineSymbol::Area(symbol) => {
                symbol.write(writer, color_set, SymbolPosition::Private)
            }
            AreaOrLineSymbol::Line(symbol) => {
                symbol.write(writer, color_set, SymbolPosition::Private)
            }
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
    ///
    /// `None` is a component whose symbol is gone, which the format writes as
    /// `-1`. It keeps its place among the components, as in Mapper.
    Public(Option<S::Public>),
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
    common: SymbolCommon,
    /// The components. The [`SymbolSet`] refuses a symbol whose public
    /// components would make it contain itself.
    components: Vec<Component<S>>,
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

    pub(super) fn from_components(common: SymbolCommon, components: Vec<Component<S>>) -> Self {
        Self { common, components }
    }

    pub(super) fn into_components(self) -> (SymbolCommon, Vec<Component<S>>) {
        (self.common, self.components)
    }

    /// The components, in order.
    pub fn components(&self) -> impl Iterator<Item = &Component<S>> {
        self.components.iter()
    }

    pub(crate) fn components_mut(&mut self) -> impl Iterator<Item = &mut Component<S>> {
        self.components.iter_mut()
    }

    /// The symbols the public components name, skipping components whose
    /// symbol is gone.
    pub fn public_components(&self) -> impl Iterator<Item = S::Public> {
        self.components
            .iter()
            .filter_map(|component| match component {
                Component::Public(id) => *id,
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

    /// Point the public component at `position` at `id`. Does nothing if
    /// there is no public component there.
    pub(crate) fn set_public(&mut self, position: usize, id: S::Public) {
        if let Some(Component::Public(slot)) = self.components.get_mut(position) {
            *slot = Some(id);
        }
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

    /// Adds a component at the end.
    ///
    /// For a symbol already in a [`SymbolSet`], change a copy and put it back
    /// with [`SymbolSet::replace`], which refuses a component the set never
    /// issued or one that would make the symbol contain itself.
    pub fn add_component(&mut self, component: Component<S>) {
        self.components.push(component);
    }

    /// Adds a component at the end, as [`Self::add_component`].
    pub fn with_component(mut self, component: Component<S>) -> Self {
        self.components.push(component);
        self
    }

    common_accessors!(field);
    common_accessors!(getters);
    common_accessors!(setters);

    /// Get the number of components in this combined symbol.
    pub fn num_components(&self) -> usize {
        self.components.len()
    }

    /// Marks the symbol as a helper symbol.
    pub fn as_helper_symbol(mut self) -> Self {
        self.common.is_helper_symbol = true;
        self
    }

    /// Whether this symbol references `other`, directly or through a
    /// component, at any depth.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set references nothing.
    pub fn contains_symbol(&self, symbol_set: &SymbolSet, other: SymbolId) -> bool {
        symbol_set
            .symbols_reached_by(self)
            .any(|(id, _)| id == other)
    }

    /// Every color used in this symbol definition.
    ///
    /// Takes the [`SymbolSet`] that owns the public components. A component no
    /// longer in the set contributes no colors.
    pub fn colors<'a>(&'a self, symbol_set: &'a SymbolSet) -> impl Iterator<Item = ColorId> {
        crate::references::colors_through(self, symbol_set)
    }

    pub(super) fn write_body<W: std::io::Write>(
        &self,
        writer: &mut Writer<W>,
        symbol_set: &SymbolSet,
        color_set: &ColorSet,
    ) -> Result<()> {
        let mut cs = BytesStart::new("combined_symbol");
        cs.push_attribute(("parts", self.components.len().to_string().as_str()));
        writer.write_event(Event::Start(cs))?;

        for component in &self.components {
            match component {
                Component::Public(id) => {
                    let sym_index = symbol_set.file_index(*id);
                    writer.write_event(Event::Empty(
                        BytesStart::new("part")
                            .with_attributes([("symbol", sym_index.to_string().as_str())]),
                    ))?;
                }
                Component::Private(symbol) => {
                    writer.write_event(Event::Start(
                        BytesStart::new("part").with_attributes([("private", "true")]),
                    ))?;
                    S::write_private(symbol, writer, color_set)?;
                    writer.write_event(Event::End(BytesEnd::new("part")))?;
                }
            }
        }

        writer.write_event(Event::End(BytesEnd::new("combined_symbol")))?;
        Ok(())
    }
}

/// A combined symbol in a [`SymbolSet`], to change.
///
/// It can change everything except add public components, so a symbol in a
/// set never contains itself. To add one, change a copy and put it back with
/// [`SymbolSet::replace`], which checks.
///
/// ```compile_fail
/// # use omap::{Code, symbols::{CombinedLineSymbol, SymbolSet}};
/// let mut set = SymbolSet::new("Custom");
/// let id = set
///     .add(CombinedLineSymbol::new(Code::default(), "combined"))
///     .expect("adds");
/// let mut symbol = set.get_mut(id).expect("was just added");
/// // There is no `&mut CombinedLineSymbol` to assign through.
/// *symbol = CombinedLineSymbol::new(Code::default(), "swapped");
/// ```
#[derive(Debug)]
pub struct CombinedSymbolMut<'a, S: Shape>(&'a mut CombinedSymbol<S>);

/// A combined area symbol in a [`SymbolSet`], to change.
pub type CombinedAreaSymbolMut<'a> = CombinedSymbolMut<'a, AreaShape>;

/// A combined line symbol in a [`SymbolSet`], to change.
pub type CombinedLineSymbolMut<'a> = CombinedSymbolMut<'a, LineShape>;

impl<'a, S: Shape> CombinedSymbolMut<'a, S> {
    pub(crate) fn new(symbol: &'a mut CombinedSymbol<S>) -> Self {
        Self(symbol)
    }

    /// The [`SymbolCommon`] properties: name, code, description and flags.
    pub fn common_mut(&mut self) -> &mut SymbolCommon {
        &mut self.0.common
    }

    common_accessors!(setters);

    /// The private component at `index`, to change. `None` if it is public or
    /// missing.
    pub fn private_component_mut(&mut self, index: usize) -> Option<&mut S::Private> {
        match self.0.components.get_mut(index)? {
            Component::Private(private) => Some(private),
            Component::Public(_) => None,
        }
    }

    /// Removes and returns the component at `index`, keeping the order.
    pub fn remove_component(&mut self, index: usize) -> Option<Component<S>> {
        self.0.remove_component(index)
    }

    /// Removes and returns the component at `index`, moving the last one into
    /// its place.
    pub fn swap_remove_component(&mut self, index: usize) -> Option<Component<S>> {
        self.0.swap_remove_component(index)
    }
}

impl<S: Shape> std::ops::Deref for CombinedSymbolMut<'_, S> {
    type Target = CombinedSymbol<S>;

    fn deref(&self) -> &Self::Target {
        self.0
    }
}

/// The smallest of `values` above zero, or `0` if there is none.
pub(super) fn smallest_nonzero(values: impl Iterator<Item = f64>) -> f64 {
    values
        .filter(|value| *value > 0.)
        .reduce(f64::min)
        .unwrap_or(0.)
}
