//! DBPF package reading. See `docs/formats/dbpf.md` for the layout.

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::Path;

use thiserror::Error;

use crate::key::{ResourceKey, TypeId};
use crate::refpack::{self, RefPackError};

pub const HEADER_LEN: usize = 96;
pub const MAGIC: &[u8; 4] = b"DBPF";

#[derive(Debug, Error)]
pub enum DbpfError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("file is shorter than the 96-byte DBPF header")]
    TruncatedHeader,
    #[error("not a DBPF file (magic {0:?})")]
    BadMagic([u8; 4]),
    #[error("unsupported DBPF version {0}.{1}")]
    UnsupportedVersion(u32, u32),
    #[error("{what} at 0x{offset:X} (+{len}) lies outside the {file_len}-byte file")]
    OutOfBounds {
        what: &'static str,
        offset: u64,
        len: u64,
        file_len: usize,
    },
    #[error("resource {key}: {source}")]
    Decompress { key: ResourceKey, source: RefPackError },
}

/// Index entry layout. The long form adds a fourth key word ("resource ID" / "instance high").
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize)]
pub enum IndexFormat {
    /// 5 words per entry: type, group, instance, offset, size.
    Short,
    /// 6 words per entry: type, group, instance, resource, offset, size.
    Long,
}

impl IndexFormat {
    pub const fn entry_len(self) -> usize {
        match self {
            Self::Short => 20,
            Self::Long => 24,
        }
    }

    /// Length of one compression directory record (the key plus the uncompressed size).
    pub const fn dir_entry_len(self) -> usize {
        self.entry_len() - 4
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Header {
    pub major_version: u32,
    pub minor_version: u32,
    pub created: u32,
    pub modified: u32,
    /// Always 7 in Sims 2 packages.
    pub index_major_version: u32,
    pub index_count: u32,
    pub index_offset: u32,
    pub index_len: u32,
    pub hole_count: u32,
    pub hole_offset: u32,
    pub hole_len: u32,
    /// Only present in DBPF 1.1 and later; zero otherwise. 1 = short index, 2 = long index.
    pub index_minor_version: u32,
    /// The original header bytes, including the reserved fields.
    pub raw: [u8; HEADER_LEN],
}

impl Header {
    pub fn parse(data: &[u8]) -> Result<Self, DbpfError> {
        let raw: [u8; HEADER_LEN] = data
            .get(..HEADER_LEN)
            .ok_or(DbpfError::TruncatedHeader)?
            .try_into()
            .unwrap();
        let magic: [u8; 4] = raw[0..4].try_into().unwrap();
        if &magic != MAGIC {
            return Err(DbpfError::BadMagic(magic));
        }
        let word = |offset: usize| u32::from_le_bytes(raw[offset..offset + 4].try_into().unwrap());
        let (major_version, minor_version) = (word(4), word(8));
        if major_version != 1 || minor_version > 2 {
            return Err(DbpfError::UnsupportedVersion(major_version, minor_version));
        }
        Ok(Self {
            major_version,
            minor_version,
            created: word(24),
            modified: word(28),
            index_major_version: word(32),
            index_count: word(36),
            index_offset: word(40),
            index_len: word(44),
            hole_count: word(48),
            hole_offset: word(52),
            hole_len: word(56),
            index_minor_version: if minor_version >= 1 { word(60) } else { 0 },
            raw,
        })
    }

    pub fn index_format(&self) -> IndexFormat {
        if self.minor_version >= 1 && self.index_minor_version >= 2 {
            IndexFormat::Long
        } else {
            IndexFormat::Short
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub key: ResourceKey,
    pub offset: u32,
    pub size: u32,
    /// Uncompressed size from the compression directory, if the package declares the entry
    /// compressed.
    pub dir_size: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hole {
    pub offset: u32,
    pub size: u32,
}

/// Non-fatal irregularities found while reading a package.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub enum Anomaly {
    /// `index_len` in the header disagrees with `index_count * entry_len`.
    IndexLenMismatch { declared: u32, expected: u32 },
    /// The compression directory used the other index format than the package header.
    DirFormatSwapped,
    /// The compression directory length is not a whole number of records.
    DirLenUneven { len: u32 },
    /// More than one compression directory resource.
    MultipleDirs,
    /// The compression directory lists a key that is not in the index.
    DirKeyMissing(ResourceKey),
    /// The directory lists a resource but its data lacks a RefPack header.
    DirEntryNotCompressed(ResourceKey),
    /// A resource has a RefPack header but is not listed in the directory.
    UndeclaredCompression(ResourceKey),
    /// The directory's uncompressed size disagrees with the RefPack header's.
    DirSizeMismatch { key: ResourceKey, dir: u32, header: u32 },
    /// The same key occurs more than once in the index.
    DuplicateKey(ResourceKey),
}

/// A DBPF package held in memory.
pub struct Package {
    pub header: Header,
    pub entries: Vec<Entry>,
    pub holes: Vec<Hole>,
    pub anomalies: Vec<Anomaly>,
    data: Vec<u8>,
}

impl Package {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DbpfError> {
        Self::parse(std::fs::read(path)?)
    }

    pub fn parse(data: Vec<u8>) -> Result<Self, DbpfError> {
        let header = Header::parse(&data)?;
        let format = header.index_format();
        let mut anomalies = Vec::new();

        let expected_len = header.index_count * format.entry_len() as u32;
        if header.index_len != expected_len {
            anomalies.push(Anomaly::IndexLenMismatch {
                declared: header.index_len,
                expected: expected_len,
            });
        }
        let index = slice(&data, "index", header.index_offset, expected_len)?;
        let mut entries: Vec<Entry> = index
            .chunks_exact(format.entry_len())
            .map(|chunk| {
                let w: Vec<u32> = words(chunk).collect();
                let (resource, rest) = match format {
                    IndexFormat::Short => (0, &w[3..]),
                    IndexFormat::Long => (w[3], &w[4..]),
                };
                Entry {
                    key: ResourceKey::new(TypeId(w[0]), w[1], w[2], resource),
                    offset: rest[0],
                    size: rest[1],
                    dir_size: None,
                }
            })
            .collect();
        for entry in &entries {
            slice(&data, "resource", entry.offset, entry.size)?;
        }

        let holes = slice(&data, "hole index", header.hole_offset, header.hole_count * 8)?
            .as_chunks::<8>()
            .0
            .iter()
            .map(|c| {
                let mut w = words(c);
                Hole {
                    offset: w.next().unwrap(),
                    size: w.next().unwrap(),
                }
            })
            .collect();

        let mut seen = HashMap::with_capacity(entries.len());
        for entry in &entries {
            if seen.insert(entry.key, ()).is_some() {
                anomalies.push(Anomaly::DuplicateKey(entry.key));
            }
        }

        apply_compression_directory(&data, format, &mut entries, &mut anomalies);

        Ok(Self {
            header,
            entries,
            holes,
            anomalies,
            data,
        })
    }

    /// The bytes of a resource as stored, compressed or not.
    pub fn raw(&self, entry: &Entry) -> &[u8] {
        &self.data[entry.offset as usize..(entry.offset + entry.size) as usize]
    }

    /// True if the game will decompress this resource on load.
    pub fn is_compressed(&self, entry: &Entry) -> bool {
        entry.dir_size.is_some() && refpack::has_header(self.raw(entry))
    }

    /// The resource's contents, decompressed if the package declares it compressed.
    pub fn read(&self, entry: &Entry) -> Result<Cow<'_, [u8]>, DbpfError> {
        let raw = self.raw(entry);
        if self.is_compressed(entry) {
            refpack::decompress(raw)
                .map(Cow::Owned)
                .map_err(|source| DbpfError::Decompress { key: entry.key, source })
        } else {
            Ok(Cow::Borrowed(raw))
        }
    }

    pub fn find(&self, key: &ResourceKey) -> Option<&Entry> {
        self.entries.iter().find(|e| e.key == *key)
    }

    pub fn entries_of_type(&self, type_id: TypeId) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(move |e| e.key.type_id == type_id)
    }

    pub fn file_len(&self) -> usize {
        self.data.len()
    }
}

fn words(bytes: &[u8]) -> impl Iterator<Item = u32> + '_ {
    bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b))
}

fn slice<'a>(data: &'a [u8], what: &'static str, offset: u32, len: u32) -> Result<&'a [u8], DbpfError> {
    let (start, end) = (offset as u64, offset as u64 + len as u64);
    if end > data.len() as u64 {
        return Err(DbpfError::OutOfBounds {
            what,
            offset: start,
            len: len as u64,
            file_len: data.len(),
        });
    }
    Ok(&data[start as usize..end as usize])
}

/// Parses the compression directory records in the given format.
fn parse_dir(dir: &[u8], format: IndexFormat) -> Vec<(ResourceKey, u32)> {
    dir.chunks_exact(format.dir_entry_len())
        .map(|chunk| {
            let w: Vec<u32> = words(chunk).collect();
            match format {
                IndexFormat::Short => (ResourceKey::new(TypeId(w[0]), w[1], w[2], 0), w[3]),
                IndexFormat::Long => (ResourceKey::new(TypeId(w[0]), w[1], w[2], w[3]), w[4]),
            }
        })
        .collect()
}

fn apply_compression_directory(data: &[u8], format: IndexFormat, entries: &mut [Entry], anomalies: &mut Vec<Anomaly>) {
    let mut dirs = entries.iter().filter(|e| e.key.type_id == TypeId::DIR);
    let Some(dir_entry) = dirs.next().copied() else { return };
    if dirs.next().is_some() {
        anomalies.push(Anomaly::MultipleDirs);
    }
    let dir = &data[dir_entry.offset as usize..(dir_entry.offset + dir_entry.size) as usize];

    // Keys match ignoring the resource word when either side uses the short format.
    let short_key = |k: &ResourceKey| (k.type_id, k.group, k.instance);
    let mut by_short_key: HashMap<_, Vec<(usize, ResourceKey)>> = HashMap::new();
    for (i, e) in entries.iter().enumerate() {
        by_short_key.entry(short_key(&e.key)).or_default().push((i, e.key));
    }
    let resolve = |key: &ResourceKey, record_format: IndexFormat| -> Vec<usize> {
        by_short_key
            .get(&short_key(key))
            .map(|candidates| {
                candidates
                    .iter()
                    .filter(|(_, k)| record_format == IndexFormat::Short || format == IndexFormat::Short || k == key)
                    .map(|&(i, _)| i)
                    .collect()
            })
            .unwrap_or_default()
    };
    let hits = |records: &[(ResourceKey, u32)], f| records.iter().filter(|(k, _)| !resolve(k, f).is_empty()).count();

    // Some tools write the directory in the other format than the index. Pick the format whose
    // records resolve better, preferring the header's format on a tie.
    let other = match format {
        IndexFormat::Short => IndexFormat::Long,
        IndexFormat::Long => IndexFormat::Short,
    };
    let preferred = parse_dir(dir, format);
    let alternative = parse_dir(dir, other);
    let preferred_fits = dir.len().is_multiple_of(format.dir_entry_len());
    let alternative_fits = dir.len().is_multiple_of(other.dir_entry_len());
    let use_alternative = (!preferred_fits && alternative_fits)
        || (alternative_fits && hits(&alternative, other) > hits(&preferred, format));
    let (records, record_format) = if use_alternative {
        anomalies.push(Anomaly::DirFormatSwapped);
        (alternative, other)
    } else {
        if !preferred_fits {
            anomalies.push(Anomaly::DirLenUneven { len: dir.len() as u32 });
        }
        (preferred, format)
    };

    for (key, size) in records {
        let matched = resolve(&key, record_format);
        if matched.is_empty() {
            anomalies.push(Anomaly::DirKeyMissing(key));
        }
        for i in matched {
            entries[i].dir_size = Some(size);
        }
    }

    for entry in entries.iter() {
        if entry.key.type_id == TypeId::DIR {
            continue;
        }
        let raw = &data[entry.offset as usize..(entry.offset + entry.size) as usize];
        match (entry.dir_size, refpack::Header::parse(raw)) {
            (Some(_), Err(_)) => anomalies.push(Anomaly::DirEntryNotCompressed(entry.key)),
            (None, Ok(_)) => anomalies.push(Anomaly::UndeclaredCompression(entry.key)),
            (Some(dir), Ok(h)) if dir != h.uncompressed_len => anomalies.push(Anomaly::DirSizeMismatch {
                key: entry.key,
                dir,
                header: h.uncompressed_len,
            }),
            _ => {}
        }
    }
}
