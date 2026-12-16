use std::io::{BufReader, Read, Write};
use std::num::NonZeroU32;

#[cfg(feature = "geo_ref")]
use crate::geo_referencing::CrsType;
use crate::references::{Live, Reference, References as _};

use geo_types::Coord;

use quick_xml::{
    Reader, Writer,
    events::{BytesEnd, Event},
};

use crate::{
    colors::ColorSet,
    format_info::{OmapVersion, XmlDeclaration},
    geo_referencing::{GeoRef, MapTransform},
    notes,
    objects::MapObject,
    parts::MapPart,
    parts::MapParts,
    symbols::SymbolSet,
    templates::Templates,
    view::View,
    {Error, Result, ValidationError},
};

/// A standard map bundled with the crate: its colors and symbols at its scale,
/// with one empty part.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Standard {
    /// ISOM 2017-2 at `1:15_000`.
    Isom15000,
    /// ISOM 2017-2 at `1:10_000`.
    Isom10000,
    /// `ISSprOM` 2019-2 at `1:4_000`.
    Issprom4000,
}

impl Standard {
    /// Every bundled standard.
    #[cfg(test)]
    const ALL: [Self; 3] = [Self::Isom15000, Self::Isom10000, Self::Issprom4000];

    /// The scale denominator the standard is drawn at.
    pub fn scale_denominator(self) -> NonZeroU32 {
        // Unwrapping a const is checked at compile time.
        const SCALE_15_000: NonZeroU32 = NonZeroU32::new(15_000).unwrap();
        const SCALE_10_000: NonZeroU32 = NonZeroU32::new(10_000).unwrap();
        const SCALE_4_000: NonZeroU32 = NonZeroU32::new(4_000).unwrap();
        match self {
            Self::Isom15000 => SCALE_15_000,
            Self::Isom10000 => SCALE_10_000,
            Self::Issprom4000 => SCALE_4_000,
        }
    }

    /// The bundled `.omap` file.
    fn bytes(self) -> &'static [u8] {
        match self {
            Self::Isom15000 => include_bytes!("default_maps/isom_15000.omap"),
            Self::Isom10000 => include_bytes!("default_maps/isom_10000.omap"),
            Self::Issprom4000 => include_bytes!("default_maps/issprom_4000.omap"),
        }
    }
}

/// All objects are in map coordinates i.e given in mm of paper
/// relative the ref point with positive y towards the magnetic north
///
/// The Undo/Redo history and printer information is ignored
#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct Omap {
    /// Free-text notes embedded in the file.
    pub notes: String,
    /// Georeferencing information (scale, CRS, reference points).
    pub geo_referencing: GeoRef,
    /// The ordered set of colors used by symbols.
    pub color_set: ColorSet,
    /// The set of map symbols.
    pub symbol_set: SymbolSet,
    /// The map parts (layers) containing objects.
    pub parts: MapParts,
    /// Background templates attached to the map.
    pub templates: Templates,
    /// View settings (zoom, grid, visibility).
    pub view: View,
}

impl Omap {
    /// Create a new empty map
    pub fn new(scale_denominator: NonZeroU32) -> Self {
        Self {
            notes: Default::default(),
            geo_referencing: GeoRef::new(scale_denominator),
            color_set: ColorSet::new(),
            symbol_set: SymbolSet::new("Custom"),
            parts: MapParts::new_with_default_part(),
            templates: Default::default(),
            view: Default::default(),
        }
    }

    /// A map with the colors and symbols of `standard`, with local
    /// georeferencing.
    #[expect(
        clippy::expect_used,
        reason = "every bundled map is parsed by a test, so a failure is a crate bug"
    )]
    pub fn from_standard(standard: Standard) -> Self {
        Self::read(standard.bytes()).expect("a bundled standard map parses")
    }

    /// A map with the colors and symbols of `standard`, georeferenced at
    /// `projected_ref_point` in `crs`, as in [`GeoRef::initialize`].
    ///
    /// # Errors
    ///
    /// Returns an error if the georeferencing cannot be initialized.
    #[cfg(feature = "geo_ref")]
    pub fn from_standard_georeferenced(
        standard: Standard,
        projected_ref_point: Coord,
        crs: CrsType,
        meters_above_sea: f64,
    ) -> Result<Self> {
        let geo_referencing = GeoRef::initialize(
            projected_ref_point,
            crs,
            meters_above_sea,
            standard.scale_denominator(),
        )?;
        Ok(Self {
            geo_referencing,
            ..Self::from_standard(standard)
        })
    }

    /// Construct an [`Omap`] from anything that implements [`Read`]
    ///
    /// Parsing is intentionally permissive for some sections.
    /// This function falls back to sensible defaults
    /// for `notes`, `templates`, or `view`
    /// if those sections cannot be parsed
    ///
    /// `barrier`s, `undo` and `redo` sections of the file are ignored
    ///
    /// The core sections `georeferencing`, `colors`, `symbols`, and `parts`
    /// must still parse successfully or else loading fails.
    ///
    /// # Errors
    ///
    /// Returns an error if `georeferencing`, `colors`, `symbols` or `parts`
    /// cannot be parsed.
    pub fn read(reader: impl Read) -> Result<Self> {
        let mut reader = Reader::from_reader(BufReader::new(reader));
        reader.config_mut().expand_empty_elements = true;

        let mut georef = None;
        let mut colors = None;
        let mut symbols = None;
        let mut parts = None;

        let mut notes = String::new();
        let mut templates = Templates::default();
        let mut view = View::default();

        let mut xml_buf = Vec::new();
        loop {
            match reader.read_event_into(&mut xml_buf)? {
                Event::Decl(dec) => XmlDeclaration::parse(dec)?,
                Event::Start(bytes_start) => match bytes_start.local_name().as_ref() {
                    "map" => OmapVersion::parse(&bytes_start)?,
                    "notes" => notes = notes::parse(&mut reader).unwrap_or_default(),
                    "georeferencing" => georef = Some(GeoRef::parse(&mut reader, &bytes_start)?),
                    "colors" => colors = Some(ColorSet::parse(&mut reader, &bytes_start)?),
                    "symbols" => {
                        if let Some(colors) = &colors {
                            symbols = Some(SymbolSet::parse(&mut reader, &bytes_start, colors)?);
                        } else {
                            return Err(Error::SectionOutOfOrder {
                                section: crate::OmapSection::Symbols,
                                required_before: crate::OmapSection::Colors,
                            });
                        }
                    }
                    "parts" => {
                        if let Some(symbols) = &symbols {
                            parts = Some(MapParts::parse(&mut reader, symbols)?);
                        } else {
                            return Err(Error::SectionOutOfOrder {
                                section: crate::OmapSection::Parts,
                                required_before: crate::OmapSection::Symbols,
                            });
                        }
                    }
                    "templates" => {
                        templates = Templates::parse(&mut reader, &bytes_start).unwrap_or_default();
                    }
                    "view" => {
                        view = View::parse(&mut reader, &bytes_start, &mut templates)
                            .unwrap_or_default();
                    }
                    _ => (),
                },
                Event::End(bytes_end) => {
                    if bytes_end.local_name().as_ref() == "map" {
                        break;
                    }
                }
                Event::Eof => break,
                _ => (),
            }
        }

        Ok(Self {
            notes,
            geo_referencing: georef.ok_or(Error::MissingRequiredSection(
                crate::OmapSection::Georeferencing,
            ))?,
            color_set: colors.ok_or(Error::MissingRequiredSection(crate::OmapSection::Colors))?,
            symbol_set: symbols
                .ok_or(Error::MissingRequiredSection(crate::OmapSection::Symbols))?,
            parts: parts.ok_or(Error::MissingRequiredSection(crate::OmapSection::Parts))?,
            templates,
            view,
        })
    }

    /// Write the map to anything that implements [`Write`]
    ///
    /// The format cannot hold a reference to a removed color or symbol, so
    /// the map is written as [`Omap::prune_dangling_references`] would leave
    /// it. The map itself is not changed, and is only copied if something
    /// dangles.
    ///
    /// Symbols are written in the order the symbol set holds them. Call
    /// [`crate::symbols::SymbolSet::sort`] first to write them by
    /// [`crate::Code`].
    ///
    /// # Errors
    ///
    /// Returns [`Error::ValidationError`] if [`Omap::validate`] fails, as
    /// writing would lose what it reports, and an error if the map cannot be
    /// serialized or written.
    pub fn write(&self, writer: impl Write) -> Result<()> {
        self.validate()?;
        if !self.dangles() {
            return self.write_pruned(writer);
        }
        let mut pruned = self.clone();
        pruned.prune_dangling_references();
        pruned.write_pruned(writer)
    }

    /// Whether anything refers to a removed color or symbol.
    fn dangles(&self) -> bool {
        let live = Live::of(&self.color_set, &self.symbol_set);
        self.color_set.values().any(|color| color.dangles(&live))
            || self.symbol_set.values().any(|symbol| symbol.dangles(&live))
            || self.iter_all_objects().any(|object| object.dangles(&live))
    }

    /// Writes a map that has no dangling references.
    /// Writes a map that has no dangling references.
    fn write_pruned(&self, writer: impl Write) -> Result<()> {
        let mut writer = Writer::new(writer);

        XmlDeclaration::write(&mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        OmapVersion::write(&mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;

        notes::write(self.notes.as_str(), &mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;

        self.geo_referencing.write(&mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;

        // write colors
        self.color_set.write(&mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        // write symbols
        self.symbol_set.write(&mut writer, &self.color_set)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        // write objects
        self.parts.write(&mut writer, &self.symbol_set)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        // write templates
        let vis = self.templates.write(&mut writer)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        // write view
        self.view.write(&mut writer, vis)?;
        writer.get_mut().write_all(b"\n".as_slice())?;
        // write eof
        writer.write_event(Event::End(BytesEnd::new("map")))?;
        writer.get_mut().flush()?;
        Ok(())
    }

    /// Iterate through all objects of every map part in a flat iterator.
    ///
    /// The whole-map counterpart of [`MapPart::iter_all_objects`]; parts are
    /// visited in order, objects within a part in no particular order.
    pub fn iter_all_objects(&self) -> impl Iterator<Item = &MapObject> {
        self.parts.iter().flat_map(MapPart::iter_all_objects)
    }

    /// Iterate mutably through all objects of every map part in a flat iterator.
    ///
    /// The whole-map counterpart of [`MapPart::iter_all_objects_mut`]; parts are
    /// visited in order, objects within a part in no particular order.
    pub fn iter_all_objects_mut(&mut self) -> impl Iterator<Item = &mut MapObject> {
        self.parts
            .iter_mut()
            .flat_map(MapPart::iter_all_objects_mut)
    }

    /// Transforms every object and non-georeferenced template.
    pub fn transform<F>(&mut self, transform: F)
    where
        F: Fn(Coord) -> Coord,
    {
        for object in self.iter_all_objects_mut() {
            object.transform(&transform);
        }
        self.templates.transform(transform);
    }

    /// Transforms every object and non-georeferenced template, or nothing if
    /// any transform fails.
    ///
    /// # Errors
    ///
    /// Returns any error produced while transforming an object or template.
    pub fn try_transform<E, F>(&mut self, transform: F) -> Result<(), E>
    where
        F: Fn(Coord) -> Result<Coord, E>,
    {
        let mut parts = self.parts.clone();
        for part in &mut parts {
            for object in part.iter_all_objects_mut() {
                object.try_transform(&transform)?;
            }
        }
        let mut templates = self.templates.clone();
        templates.try_transform(transform)?;

        self.parts = parts;
        self.templates = templates;
        Ok(())
    }

    /// Changes the georeferencing to `new` and moves everything so it stays at
    /// the same place on the ground.
    ///
    /// Assigning to [`Self::geo_referencing`] directly keeps everything at the
    /// same place on paper instead. Without the `geo_ref` feature, both must
    /// use the same CRS.
    ///
    /// # Errors
    ///
    /// Returns an error if no transform exists between the two, or a
    /// coordinate cannot be transformed. The map is then unchanged.
    pub fn reproject(&mut self, new: GeoRef) -> Result<()> {
        let transform = MapTransform::transform_between(
            &self.geo_referencing.create_transform(),
            &new.create_transform(),
        )?;
        self.try_transform(transform)?;
        self.geo_referencing = new;
        Ok(())
    }

    /// Removes references to colors and symbols that are not in the map,
    /// whether removed or from another map, as Mapper does:
    ///
    /// - a missing color becomes [`crate::colors::SymbolColor::NoColor`];
    /// - a missing symbol becomes `None`, written as `-1`;
    /// - a missing mixed-color component is removed.
    ///
    /// Only values that change are copied. [`Self::validate`]
    /// passes after this.
    pub fn prune_dangling_references(&mut self) {
        let live = Live::of(&self.color_set, &self.symbol_set);
        self.color_set.prune(&live);
        self.symbol_set.prune(&live);
        for object in self.iter_all_objects_mut() {
            object.prune(&live);
        }
    }

    /// Checks that writing the map loses nothing silently: no color, symbol
    /// or object refers into another map's colors or symbols.
    ///
    /// A reference to a removed color or symbol passes. It is written as none.
    ///
    /// # Errors
    ///
    /// Returns the first problem with the map location of the value holding
    /// it. [`Omap::prune_dangling_references`] fixes every one.
    pub fn validate(&self) -> Result<(), ValidationError> {
        let live = Live::of(&self.color_set, &self.symbol_set);

        for (color_index, color) in self.color_set.values().enumerate() {
            if color.first_foreign(&live).is_some() {
                return Err(ValidationError::ForeignColorComponent { color_index });
            }
        }
        for (symbol_index, symbol) in self.symbol_set.values().enumerate() {
            match symbol.first_foreign(&live) {
                Some(Reference::Color(_)) => {
                    return Err(ValidationError::ForeignSymbolColor { symbol_index });
                }
                Some(Reference::Symbol(_)) => {
                    return Err(ValidationError::ForeignCombinedComponent { symbol_index });
                }
                None => (),
            }
        }
        for (object_index, object) in self.iter_all_objects().enumerate() {
            if object.first_foreign(&live).is_some() {
                return Err(ValidationError::ForeignObjectSymbol { object_index });
            }
        }
        Ok(())
    }
}

/// Reading and writing files. Not on wasm32-unknown-unknown, which has no
/// file system: there, use [`Omap::read`] and [`Omap::write`].
#[cfg(not(all(target_family = "wasm", target_os = "unknown")))]
impl Omap {
    /// Reads the map at `path`, as [`Self::read`] does.
    ///
    /// # Errors
    ///
    /// Returns an error if the file cannot be opened or read.
    pub fn open(path: impl AsRef<std::path::Path>) -> Result<Self> {
        Self::read(std::fs::File::open(path)?)
    }

    /// Write the map to an `.omap` file at the given path.
    ///
    /// The map goes to a temporary file next to `path`, which is synced and
    /// then renamed over `path`. So `path` holds either the old map or the
    /// whole new one.
    ///
    /// # Errors
    ///
    /// Returns an error if writing or renaming fails. The temporary file is
    /// then removed.
    pub fn save(&self, path: impl AsRef<std::path::Path>) -> Result<()> {
        let path = path.as_ref();

        let parent = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let file_name = path.file_name().ok_or_else(|| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidInput,
                "OMAP output path must name a file",
            )
        })?;

        static SAVES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let save = SAVES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut temporary_name = file_name.to_os_string();
        temporary_name.push(format!(".omap-rs-{}-{save}.tmp", std::process::id()));
        let temporary_path = parent.join(temporary_name);

        let saved = self
            .write_to_disk(&temporary_path)
            .and_then(|()| Ok(std::fs::rename(&temporary_path, path)?));
        if saved.is_err() {
            let _cleanup = std::fs::remove_file(&temporary_path);
        }
        saved
    }

    /// Writes the map to a new file at `path` and syncs it to disk.
    fn write_to_disk(&self, path: &std::path::Path) -> Result<()> {
        let mut writer = std::io::BufWriter::new(std::fs::File::create(path)?);
        self.write(&mut writer)?;
        let file = writer.into_inner().map_err(|error| error.into_error())?;
        file.sync_all()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU32;

    use geo_types::{Coord, Point};

    /// [`Omap::from_standard`] is infallible because this holds.
    #[test]
    fn every_standard_parses_at_its_scale() -> Result<()> {
        for standard in Standard::ALL {
            let map = Omap::read(standard.bytes())?;
            assert_eq!(
                map.geo_referencing.scale_denominator,
                standard.scale_denominator(),
                "{standard:?} is drawn at its scale"
            );
            map.validate()
                .unwrap_or_else(|error| panic!("{standard:?} dangles: {error}"));
        }
        Ok(())
    }

    use super::{Omap, Standard};
    use crate::{
        Code, Error, Result, UnitF64, ValidationError,
        colors::{Cmyk, ColorComponent, MixedColor, SpotColor, SymbolColor},
        objects::PointObject,
        symbols::{LineSymbol, PointSymbol},
    };

    fn point_positions(map: &Omap) -> Vec<Coord> {
        map.iter_all_objects()
            .filter_map(|object| match object {
                crate::objects::MapObject::Point(point) => Some(point.geometry.0),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn try_transform_is_transactional() -> Result<()> {
        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let part = map.parts.get_mut(0).ok_or(Error::ObjectError)?;
        part.add_object(PointObject::new(None, Point::new(1.0, 2.0)));
        part.add_object(PointObject::new(None, Point::new(10.0, 20.0)));
        let before = point_positions(&map);

        let result = map.try_transform(|coord| {
            if coord.x > 5.0 {
                Err(Error::ObjectError)
            } else {
                Ok(Coord {
                    x: coord.x + 100.0,
                    y: coord.y,
                })
            }
        });

        assert!(matches!(result, Err(Error::ObjectError)));
        assert_eq!(point_positions(&map), before);
        Ok(())
    }

    fn dot() -> PointSymbol {
        PointSymbol::new(Code::new(1, 0, 0), "dot")
    }

    #[test]
    fn validate_passes_a_removed_symbol_and_reports_a_foreign_one() {
        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let point = map.symbol_set.add(dot()).expect("adds");
        let foreign = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"))
            .symbol_set
            .add(dot())
            .expect("adds");
        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(Some(point), Point::new(1.0, 2.0)));
        assert!(map.validate().is_ok(), "a live handle must validate");

        let _removed = map.symbol_set.remove(point);
        assert!(
            map.validate().is_ok(),
            "a removed symbol is written as none"
        );

        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(Some(foreign), Point::new(1.0, 2.0)));
        assert_eq!(
            map.validate(),
            Err(ValidationError::ForeignObjectSymbol { object_index: 1 })
        );
    }

    #[test]
    fn validate_reports_colors_from_another_map() {
        let mut other = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let spot = other
            .color_set
            .add(SpotColor::new("Black", "K", Cmyk::default()));

        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let _id = map
            .symbol_set
            .add(
                LineSymbol::new(Code::new(2, 0, 0), "line")
                    .with_color(SymbolColor::Color(spot.into())),
            )
            .expect("adds");
        assert_eq!(
            map.validate(),
            Err(ValidationError::ForeignSymbolColor { symbol_index: 0 })
        );

        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let _id = map.color_set.add(MixedColor::new(
            "Grey",
            vec![ColorComponent {
                factor: UnitF64::one(),
                color: spot,
            }],
        ));
        assert_eq!(
            map.validate(),
            Err(ValidationError::ForeignColorComponent { color_index: 0 })
        );
    }

    #[test]
    fn writing_refuses_a_foreign_reference_until_it_is_pruned() -> Result<()> {
        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        let foreign = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"))
            .symbol_set
            .add(dot())
            .expect("adds");
        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(Some(foreign), Point::new(1.0, 2.0)));

        assert!(matches!(
            map.write(&mut Vec::new()),
            Err(Error::ValidationError(
                ValidationError::ForeignObjectSymbol { object_index: 0 }
            ))
        ));

        map.prune_dangling_references();
        map.write(&mut Vec::new())?;
        assert_eq!(
            map.iter_all_objects()
                .next()
                .and_then(|object| object.symbol()),
            None
        );
        Ok(())
    }

    #[test]
    fn an_object_without_a_symbol_validates() {
        let mut map = Omap::new(NonZeroU32::new(10_000).expect("the scale is nonzero"));
        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(None, Point::new(1.0, 2.0)));

        assert!(map.validate().is_ok());
    }

    /// A missing symbol prunes to `None`.
    #[test]
    fn pruning_drops_references_to_removed_symbols() {
        let mut map = Omap::from_standard(Standard::Isom15000);
        let point = map
            .symbol_set
            .iter_of::<PointSymbol>()
            .next()
            .map(|symbol| symbol.id())
            .expect("the default map contains a point symbol");

        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(Some(point), Point::new(1.0, 2.0)));

        let _removed = map.symbol_set.remove(point);
        assert!(map.validate().is_ok(), "a removed symbol is valid");

        map.prune_dangling_references();

        let object = map
            .iter_all_objects()
            .last()
            .expect("the added point object remains after pruning");
        assert_eq!(
            object.symbol(),
            None,
            "a dangling reference must prune to None"
        );
        assert!(map.validate().is_ok());
    }

    /// A map with a point object whose symbol was removed, and a removed color
    /// that a symbol used.
    fn dangling_map() -> Omap {
        let mut map = Omap::from_standard(Standard::Isom15000);
        let point = map
            .symbol_set
            .iter_of::<PointSymbol>()
            .next()
            .map(|symbol| symbol.id())
            .expect("the default map contains a point symbol");
        map.parts
            .get_mut(0)
            .expect("a new map has a part")
            .add_object(PointObject::new(Some(point), Point::new(1.0, 2.0)));
        let _removed = map.symbol_set.remove(point);
        let color = map
            .color_set
            .at(0)
            .expect("the default map has a first color")
            .id();
        let _removed = map.color_set.remove(color);
        assert!(map.dangles());
        map
    }

    #[test]
    fn writing_a_dangling_map_writes_it_as_pruned() -> Result<()> {
        let map = dangling_map();
        let mut pruned = map.clone();
        pruned.prune_dangling_references();

        let mut written = Vec::new();
        map.write(&mut written)?;
        let mut expected = Vec::new();
        pruned.write(&mut expected)?;

        assert_eq!(written, expected);
        Ok(())
    }

    #[test]
    fn writing_leaves_the_map_as_it_was() -> Result<()> {
        let map = dangling_map();

        map.write(&mut Vec::new())?;

        assert!(map.dangles(), "the map still dangles");
        assert!(
            map.iter_all_objects()
                .last()
                .is_some_and(|object| object.symbol().is_some()),
            "the object keeps its handle"
        );
        Ok(())
    }
}

#[cfg(all(test, not(all(target_family = "wasm", target_os = "unknown"))))]
mod file_tests {
    use std::{fs, num::NonZeroU32, path::Path};

    use geo_types::Point;

    use super::{Omap, Standard};
    use crate::{Error, Result, objects::PointObject};

    #[test]
    fn save_preserves_existing_file_when_serialization_fails() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "omap-rs-atomic-write-test-{}.omap",
            std::process::id(),
        ));
        fs::write(&path, b"previous map")?;

        let mut map = Omap::new(NonZeroU32::new(10_000).ok_or(Error::ObjectError)?);
        let part = map.parts.get_mut(0).ok_or(Error::ObjectError)?;
        part.add_object(PointObject::new(None, Point::new(3_000_000.0, 0.0)));

        let result = map.save(&path);
        assert!(
            matches!(result, Err(Error::MapCoordOutOfBounds)),
            "the write error, not a cleanup error: {result:?}"
        );
        assert_eq!(fs::read(&path)?, b"previous map");
        assert!(!temporary_beside(&path)?, "the temporary is removed");
        fs::remove_file(path)?;
        Ok(())
    }

    /// Whether a temporary file [`Omap::save`] writes is left beside `path`,
    /// which is in the temporary directory.
    fn temporary_beside(path: &Path) -> Result<bool> {
        let prefix = format!("{}.omap-rs-", path.to_string_lossy());
        for entry in fs::read_dir(std::env::temp_dir())? {
            if entry?.path().to_string_lossy().starts_with(&prefix) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[test]
    fn save_replaces_the_file_and_leaves_no_temporary() -> Result<()> {
        let path =
            std::env::temp_dir().join(format!("omap-rs-save-test-{}.omap", std::process::id()));
        fs::write(&path, b"previous map")?;
        let map = Omap::from_standard(Standard::Isom15000);

        map.save(&path)?;

        let read = Omap::open(&path)?;
        assert_eq!(read.symbol_set.len(), map.symbol_set.len());
        assert!(!temporary_beside(&path)?);
        fs::remove_file(path)?;
        Ok(())
    }
}
