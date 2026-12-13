# Using the crate from another crate

The crate is a domain model of an orienteering map. Other crates read and
write other formats, such as `.ocd`, or render maps, through the same
model. `.omap` reading and writing are built in.

## The model

An [`Omap`] is plain data with public fields. Each set keeps its items in
order and hands out a handle for each:

| Field | Holds | Order means | Handle |
|---|---|---|---|
| [`Omap::color_set`] | spot and mixed colors | drawing priority, first on top | [`colors::ColorId`] |
| [`Omap::symbol_set`] | symbols | file and symbol-pane order | [`symbols::SymbolId`] and narrower |
| [`Omap::parts`] | map parts (layers) | file order | [`parts::MapPartId`] |
| [`Omap::objects`] | objects, each in one part | file order | [`objects::ObjectId`] |

The model is a graph of handles:

```text
object ──symbol──▶ symbol ──color──▶ color
  │                  │                 ▲
  └──part──▶ part    ├─public component──▶ symbol
                     └─private component (owned, may name colors)
mixed color ──component──▶ spot color
```

The kinds of symbol handle, and which object may use which, are covered in
[`symbols`].

## Handles

A handle is a small `Copy + Eq + Hash` value. It names one item:

- **across reordering**: it keeps naming the same item after a sort,
  swap, or insert;
- **until removal**: once its item is removed, it never resolves again,
  even if the slot is reused. A reference to a removed item is valid, and
  pruned when the map is written;
- **in one map**: a clone of the map shares its handles, but in any other
  map a handle resolves to nothing, as if its item were removed. Once a map
  and its clone have both changed, a handle created in one after the clone
  was taken belongs to that one only: in the other it may name a different
  item.

Lookups take any handle that may name the item's kind and return `None`
instead of panicking. See [`Handle`] and [`Kind`].

## Building a map from another format

Start from [`Omap::new`], or [`Omap::from_standard`] for a bundled symbol
set. Add items in dependency order, so each handle exists before something
names it: colors, then symbols, then parts, then objects. Keep a lookup
from the other format's indices to the handles you got back.

```
use std::{collections::HashMap, num::NonZeroU32};

use geo_types::{Coord, LineString};
use omap::{
    Code, Omap,
    colors::{Cmyk, SpotColor, SymbolColor},
    objects::LineObject,
    symbols::LineSymbol,
};

let mut map = Omap::new(NonZeroU32::new(15_000).expect("nonzero"));

// The other format's color 7 is black.
let black = map.color_set.add(SpotColor::new(
    "Black",
    "Black",
    Cmyk::new(0., 0., 0., 1.).expect("in range"),
));
let colors = HashMap::from([(7, black)]);

let mut contour = LineSymbol::new(Code::new(101, 0, 0), "Contour");
contour.color = SymbolColor::Color(colors[&7].into());
let contour = map.symbol_set.add(contour).expect("names no components");

let line = LineString::from(vec![Coord { x: 0., y: 0. }, Coord { x: 10., y: 5. }]);
map.add_object(LineObject::new(Some(contour.into()), line));
# assert_eq!(map.objects.len(), 1);
```

Objects go in through [`Omap::add_object`] or [`Omap::add_object_to`], so
an object is always in a part of the map. Symbols go in through
[`symbols::SymbolSet::add`], which refuses a combined symbol with a public
component not in the set. A set that refuses an item hands it back in a
[`Refused`], with the [`Error`](enum@Error) saying why.

## Reading a map, such as to render it

Walk [`Omap::objects`], or [`objects::MapObjects::iter_in`] for one part,
and resolve each object's symbol in [`Omap::symbol_set`] and each symbol's
colors in [`Omap::color_set`]. Some things a renderer can rely on:

- a combined symbol never contains itself, so recursing through its
  components ends;
- a combined line symbol holds only lines, at any depth;
- coordinates are in millimetres on paper. [`geo_referencing`] converts
  them to projected or geographic coordinates;
- line and area geometry is exact Bézier paths, and `flatten` gives
  straight segments.

## Changing a map

Change items in place through each set's `get_mut`. A color or symbol
cannot change its kind in place, so a typed handle never names the wrong
type; to swap one, use the set's `replace` with one of the same kind. An
[`objects::ObjectId`] names any kind of object, so an object can change
kind, in place or through [`objects::MapObjects::replace`].

Cloning an [`Omap`] is cheap, as clones share every item until one
changes. Keep a clone to undo, or send one to another thread: the map is
`Send + Sync`. When you go back to a clone to undo, drop the handles
created since it was taken.

To find what changed since a clone, such as to redraw or to send edits to
other editors, call `changes_since` with the clone on each set, e.g.
[`objects::MapObjects::changes_since`]. It returns the handles added,
changed and removed, as a [`Changes`], in time linear in the number of
items. Handles mean nothing outside the map that issued them, so an
editor shared between machines keeps its own table from its IDs to each
copy's handles.

## Writing, and checking before you write

[`Omap::write`] and [`Omap::save`] write `.omap`. They first run
[`Omap::validate`], which reports references to another map's items, such
as a handle copied from a second map without remapping, and refuse the map
if it fails. References to removed items are dropped as they are written.
[`Omap::prune_dangling_references`] makes both explicit.

Another format's writer can do the same: call [`Omap::validate`], then
skip any reference that no longer resolves.

## Features

- `geo_ref`: georeferencing from a projected center, magnetic declination,
  and conversion to and from WGS84. Without it, set the georeferencing by
  hand.
- `serde`: serialize and deserialize the whole model. Handles in the
  serialized map still resolve once it is read back.
