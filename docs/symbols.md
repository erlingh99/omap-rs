# Symbols, their handles, and how they fit together

A map's symbols live in its [`SymbolSet`]. Everything else, from objects
and combined symbols to other crates' renderers, refers to a symbol
through a **handle**: a small `Copy` value that names one symbol in one
set.

## The symbol types

[`Symbol`] is an enum with one variant per [`SymbolKind`]:

| Kind | Type | Used by |
|---|---|---|
| `Point` | [`PointSymbol`] | point objects |
| `Line` | [`LineSymbol`] | line objects |
| `Area` | [`AreaSymbol`] | area objects |
| `Text` | [`TextSymbol`] | text objects |
| `CombinedLine` | [`CombinedLineSymbol`] | line objects |
| `CombinedArea` | [`CombinedAreaSymbol`] | area objects |

## The handle types

Every kind has a handle of its own, and there are wider handles that name
any of several kinds. A wider handle exists where something may use more
than one kind: a line object may use a line or a combined line symbol, so
it holds a [`LinePathSymbolId`].

```text
SymbolId                        any symbol
├── PointSymbolId               PointSymbol
├── TextSymbolId                TextSymbol
└── PathSymbolId                any line, area or combined symbol
    ├── LinePathSymbolId        for line objects
    │   ├── LineSymbolId            LineSymbol
    │   └── CombinedLineSymbolId    CombinedLineSymbol
    └── AreaPathSymbolId        for area objects
        ├── AreaSymbolId            AreaSymbol
        └── CombinedAreaSymbolId    CombinedAreaSymbol
```

- **Widening** goes up the tree with [`From`] and cannot fail.
- **Narrowing** goes down with [`SymbolSet::narrow`] or
  [`crate::Entry::narrow`], and checks the symbol's kind.

What a lookup returns depends on the handle:

| Handle | [`SymbolSet::get`] returns | [`SymbolSet::get_mut`] returns |
|---|---|---|
| one kind, such as [`LineSymbolId`] | `&LineSymbol` | `&mut LineSymbol` |
| [`CombinedLineSymbolId`], [`CombinedAreaSymbolId`] | the combined symbol | [`CombinedSymbolMut`] |
| several kinds, such as [`LinePathSymbolId`] | `&Symbol` | [`SymbolMut`] |

[`SymbolMut`] and [`CombinedSymbolMut`] are views that cannot replace the
whole symbol, so a symbol never changes kind under a handle that names it.
To swap a symbol, use [`SymbolSet::replace`] with one of the same kind.

```
use omap::Code;
use omap::symbols::{
    LinePathSymbolId, LineSymbol, LineSymbolId, PointSymbolId, SymbolId, SymbolMut, SymbolSet,
};

let mut set = SymbolSet::new("Custom");
let line: LineSymbolId = set
    .add(LineSymbol::new(Code::new(101, 0, 0), "Contour"))
    .expect("adds");

// A handle to one kind returns that type.
let contour: &LineSymbol = set.get(line).expect("was added");
assert_eq!(contour.name(), "Contour");

// Widening cannot fail; narrowing checks the kind.
let path = LinePathSymbolId::from(line);
let any = SymbolId::from(line);
assert_eq!(set.narrow::<LineSymbolId>(any), Some(line));
assert_eq!(set.narrow::<PointSymbolId>(any), None);

// A handle to several kinds returns the enum.
assert!(matches!(set.get_mut(path), Some(SymbolMut::Line(_))));
```

A handle stops resolving once its symbol is removed, and never resolves
again, even if the slot is reused. A handle from another map resolves to
nothing here. See [`crate::Handle`] for what every handle in the crate
shares; colors, parts and objects have handles of their own.

## Combined symbols

A [`CombinedSymbol`] draws several symbols as one. Each of its
[`Component`]s is either:

- **public**: a handle to another symbol in the set. `None` is a component
  whose symbol is gone, which the format writes as `-1`; or
- **private**: a symbol of the combined symbol's own, not in the set.

What the components may be is fixed by the symbol's [`Shape`]:

| Alias | Shape | Public component | Private component |
|---|---|---|---|
| [`CombinedLineSymbol`] | [`LineShape`] | [`LinePathSymbolId`] | [`LineSymbol`] |
| [`CombinedAreaSymbol`] | [`AreaShape`] | [`PathSymbolId`] | [`AreaOrLineSymbol`] |

A combined line symbol holds only lines, at any depth. That is what makes
it safe for a line object's [`LinePathSymbolId`] to name one. A combined
area symbol may hold lines too, such as an area with a border.

The `.omap` format has a single combined symbol type. Reading a file
makes one a [`CombinedLineSymbol`] when it has no private area and all
its public components are line symbols or combined line symbols, and a
[`CombinedAreaSymbol`] otherwise. Both are written back as the one type.

### No combined symbol contains itself

The set guarantees that following public components never leads back to
where it started, so code using this crate can recurse through components
without guarding against cycles. Every way in checks it:
[`SymbolSet::add`], [`SymbolSet::insert`], [`SymbolSet::replace`], reading
a file, and deserializing.

For that reason [`CombinedSymbolMut`] cannot add public components. To add
one to a symbol in the set, change a copy and put it back:

```
use omap::Code;
use omap::symbols::{CombinedLineSymbol, Component, LineSymbol, SymbolSet};

let mut set = SymbolSet::new("Custom");
let line = set.add(LineSymbol::new(Code::default(), "line")).expect("adds");
let combined = set
    .add(CombinedLineSymbol::new(Code::default(), "combined"))
    .expect("adds");

let mut changed = set.get(combined).expect("was added").clone();
changed.add_component(Component::Public(Some(line.into())));
set.replace(combined, changed).expect("no cycle");
```

A new public component must name a symbol in the set. A handle from a clone
is only refused while its slot is free here: once both copies have added
symbols, it may name a different one (see
[handles](crate#handles)). A component already in the symbol
being replaced may name a removed symbol: that is valid, and pruned when
the map is written.

A refused symbol comes back in a [`crate::Refused`] with the
[`Error`](enum@crate::Error) saying why, so the copy can be fixed and tried again.

## The traits

The traits are sealed: other crates use them in bounds, but only this
crate implements them.

- [`crate::Handle`] is a handle. It says what a lookup returns (`Target`)
  and what a lookup to change returns (`Mut`), as in the tables above, and
  which kinds of item it may name. Every set takes any handle to its items,
  as in `I: Handle<Item = Symbol>`.
- [`crate::Kind`] is an item type with a handle of its own: [`LineSymbol`]
  has [`LineSymbolId`]. It lets [`SymbolSet::add`] return the right handle
  and [`SymbolSet::iter_of`] yield one type.
- [`Shape`] is what a combined symbol may be made of: [`LineShape`] or
  [`AreaShape`].
