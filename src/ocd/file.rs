//! The file as a whole: its header, and the index blocks that list where its
//! parameter strings, symbols and objects lie.

use std::cell::Cell;
use std::collections::HashSet;
use std::io::Cursor;

use binrw::{BinRead, BinWrite, binrw};

use crate::ocd::{Error, Result};
use crate::warning::Warnings;

/// The mark every OCAD file starts with.
pub const OCAD_MARK: u16 = 0x0cad;

/// The number of entries in one index block.
pub const ENTRIES_PER_BLOCK: usize = 256;

/// How many times its own size a file may be read. Records do not share bytes
/// in a sound file, so each kind of record adds up to at most the size of the
/// file. This leaves room for all kinds, but keeps a small file from describing
/// a huge map.
const MAX_TIMES_READ: usize = 4;

/// The file header, 60 bytes at the start of the file.
#[binrw]
#[brw(little)]
#[derive(Debug, Clone, Default)]
pub struct FileHeader {
    pub mark: u16,
    pub file_type: u8,
    pub file_status: u8,
    pub version: u16,
    pub subversion: u8,
    pub subsubversion: u8,
    pub first_symbol_block: u32,
    pub first_object_block: u32,
    pub offline_sync_serial: u32,
    pub current_file_version: u32,
    pub internal: [u32; 2],
    pub first_string_block: u32,
    pub file_name_pos: u32,
    pub file_name_size: u32,
    pub internal_2: u32,
    pub reserved: [u32; 2],
    pub first_multi_rep_block: u32,
}

impl FileHeader {
    /// The header's size in the file.
    pub const SIZE: usize = 60;

    /// The file versions this crate reads, which share one layout.
    pub const VERSIONS: [u16; 2] = [12, 2018];

    /// File type: a map, the only kind this crate reads.
    pub const MAP: u8 = 0;
}

/// An index entry: the fixed-size record an index block holds for each
/// parameter string, symbol or object.
pub trait IndexEntry:
    for<'a> BinRead<Args<'a> = ()> + for<'a> BinWrite<Args<'a> = ()> + Default + Clone
{
    /// The entry's size in the file.
    const SIZE: usize;

    /// The file position of the entity this entry lists, 0 if unused.
    fn position(&self) -> u32;

    /// Whether the entity is part of the map.
    fn is_live(&self) -> bool {
        true
    }
}

/// A file read into memory, which entities are read from by file position.
pub struct OcdFile {
    bytes: Vec<u8>,
    header: FileHeader,
    /// How many bytes have been read as records.
    bytes_read: Cell<usize>,
}

impl OcdFile {
    /// Check the header of `bytes` and keep them for reading.
    pub fn new(bytes: Vec<u8>) -> Result<Self> {
        if bytes.len() < FileHeader::SIZE {
            return Err(Error::NotOcad);
        }
        let header = FileHeader::read(&mut Cursor::new(&bytes))?;
        if header.mark != OCAD_MARK {
            return Err(Error::NotOcad);
        }
        if !FileHeader::VERSIONS.contains(&header.version) {
            return Err(Error::UnsupportedVersion(header.version));
        }
        if header.file_type != FileHeader::MAP {
            return Err(Error::NotAMap(header.file_type));
        }
        Ok(Self {
            bytes,
            header,
            bytes_read: Cell::new(0),
        })
    }

    pub fn header(&self) -> &FileHeader {
        &self.header
    }

    /// The bytes from `position` to the end of the file.
    pub fn bytes_from(&self, position: u32) -> Result<&[u8]> {
        self.bytes
            .get(position as usize..)
            .filter(|rest| !rest.is_empty())
            .ok_or(Error::PositionOutOfBounds {
                position: position.into(),
                len: self.bytes.len(),
            })
    }

    /// Count `size` more bytes as read, before or after reading them.
    ///
    /// # Errors
    ///
    /// Returns [`Error::OverlappingRecords`] if that is more than the file can
    /// hold.
    pub fn count_read(&self, size: usize) -> Result<()> {
        let total = self.bytes_read.get().saturating_add(size);
        self.bytes_read.set(total);
        if total > self.bytes.len().saturating_mul(MAX_TIMES_READ) {
            return Err(Error::OverlappingRecords);
        }
        Ok(())
    }

    /// Every used and live entry of the index whose first block is at `first_block`,
    /// in file order.
    ///
    /// An entry is used when it names a position. One outside the file is
    /// skipped with a warning. The chain ends at a next-block position of 0.
    pub fn index<E: IndexEntry>(
        &self,
        first_block: u32,
        warnings: &mut Warnings,
    ) -> Result<Vec<E>> {
        let mut entries = Vec::new();
        let mut visited = HashSet::new();
        let mut block = first_block;
        while block != 0 {
            if !visited.insert(block) {
                return Err(Error::IndexLoop(block));
            }
            self.count_read(4 + ENTRIES_PER_BLOCK * E::SIZE)?;
            let mut cursor = Cursor::new(self.bytes_from(block)?);
            let next = u32::read_le(&mut cursor)?;
            for _ in 0..ENTRIES_PER_BLOCK {
                let entry = E::read_le(&mut cursor)?;
                let position = entry.position();
                if position == 0 || !entry.is_live() {
                    continue;
                }
                if (position as usize) < self.bytes.len() {
                    entries.push(entry);
                } else {
                    warnings.map("the file is damaged: it lists something outside the file, which was skipped");
                }
            }
            block = next;
        }
        Ok(entries)
    }
}
