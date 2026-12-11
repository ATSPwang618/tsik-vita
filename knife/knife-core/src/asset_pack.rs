//! Read-only TSIKPAK1 asset volumes. Payload verification is deliberately offline.
use crate::file_io::{PhysicalFile, physical_len};
use std::{collections::BTreeMap, io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}};

pub const VOLUME_NAMES: [&str; 3] = ["tsik-assets.001.pak", "tsik-assets.002.pak", "tsik-assets.003.pak"];
const HEADER: usize = 40;
const RECORD: usize = 52;
const MAX_INDEX: usize = 1024 * 1024;
const MAX_VOLUME: u64 = 1 << 31;

#[derive(Debug)]
pub struct PackError {
    pub volume: &'static str,
    pub source: io::Error,
}
impl std::fmt::Display for PackError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.volume, self.source)
    }
}
impl std::error::Error for PackError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> { Some(&self.source) }
}
fn invalid(message: &'static str) -> io::Error { io::Error::new(io::ErrorKind::InvalidData, message) }

struct Entry { vol: usize, offset: u64, len: u64 }
pub struct Pack { root: PathBuf, entries: BTreeMap<String, Entry> }

impl Pack {
    /// None only if ALL three canonical volume names are absent.
    pub fn open(root: &Path) -> Result<Option<Self>, PackError> {
        let mut files = Vec::with_capacity(VOLUME_NAMES.len());
        for name in VOLUME_NAMES { files.push(PhysicalFile::open(root.join(name))); }
        if files.iter().all(|r| matches!(r, Err(e) if e.kind() == io::ErrorKind::NotFound)) {
            return Ok(None);
        }
        let mut ends = [0; 3];
        let mut common = None;
        let mut count = 0;
        for (v, file) in files.into_iter().enumerate() {
            let result = (|| -> io::Result<()> {
                let mut file = file?;
                let end = physical_len(&mut file)?;
                let mut header = [0; HEADER];
                file.read_exact(&mut header)?;
                let word = |i| u32::from_le_bytes(header[i..i+4].try_into().unwrap()) as usize;
                let entries = word(16);
                let bytes = word(20);
                if &header[..8] != b"TSIKPAK1" || word(8) != v || word(12) != ends.len()
                    || !(1..=4096).contains(&entries) || !(1..=MAX_INDEX).contains(&bytes) || word(36) != 0 {
                    return Err(invalid("invalid pack header"));
                }
                if end != u64::from_le_bytes(header[24..32].try_into().unwrap())
                    || end < (HEADER + bytes) as u64 || end >= MAX_VOLUME {
                    return Err(invalid("wrong physical volume size"));
                }
                let mut index = vec![0; bytes];
                file.read_exact(&mut index)?;
                if crc32fast::hash(&index) != word(32) as u32 {
                    return Err(invalid("index checksum mismatch"));
                }
                if let Some(first) = &common {
                    if first != &index || count != entries { return Err(invalid("volume indexes do not match")); }
                } else {
                    common = Some(index);
                    count = entries;
                }
                ends[v] = end;
                Ok(())
            })();
            result.map_err(|source| PackError { volume: VOLUME_NAMES[v], source })?;
        }
        let index = common.expect("three volumes checked");
        let begin = (HEADER + index.len()) as u64;
        let entries = parse(&index, count, begin, ends)?;
        Ok(Some(Self { root: root.to_owned(), entries }))
    }

    pub fn contains(&self, key: &str) -> bool { self.entries.contains_key(key) }

    pub fn range(&self, key: &str) -> Option<AssetRange> {
        let e = self.entries.get(key)?;
        Some(AssetRange { path: self.root.join(VOLUME_NAMES[e.vol]), offset: e.offset, len: e.len })
    }
}

fn parse(mut bytes: &[u8], count: usize, begin: u64, ends: [u64; 3]) -> Result<BTreeMap<String, Entry>, PackError> {
    let index_err = |msg| PackError { volume: VOLUME_NAMES[0], source: invalid(msg) };
    let mut entries = BTreeMap::new();
    let mut spans = [Vec::new(), Vec::new(), Vec::new()];
    let mut previous = "";
    for _ in 0..count {
        let (raw, rest) = bytes.split_at_checked(RECORD).ok_or_else(|| index_err("truncated pack entry"))?;
        let short = |i| u16::from_le_bytes(raw[i..i+2].try_into().unwrap()) as usize;
        let vol = short(0);
        let offset = u64::from_le_bytes(raw[4..12].try_into().unwrap());
        let len = u64::from_le_bytes(raw[12..20].try_into().unwrap());
        let (name, rest) = rest.split_at_checked(short(2)).ok_or_else(|| index_err("truncated asset name"))?;
        let name = std::str::from_utf8(name).map_err(|_| index_err("invalid asset name"))?;
        if vol >= ends.len() || !valid_name(name) || name <= previous || len == 0 || offset < begin
            || offset.checked_add(len).is_none_or(|end| end > ends[vol]) {
            return Err(index_err("invalid pack entry"));
        }
        spans[vol].push((offset, len));
        entries.insert(name.to_owned(), Entry { vol, offset, len });
        previous = name;
        bytes = rest;
    }
    if !bytes.is_empty() { return Err(index_err("unexpected index bytes")); }
    for (v, ranges) in spans.iter_mut().enumerate() {
        let err = || PackError { volume: VOLUME_NAMES[v], source: invalid("overlapping ranges, gaps or trailing bytes") };
        ranges.sort_unstable();
        let mut next = begin;
        for &(pos, len) in ranges.iter() {
            if pos != next { return Err(err()); }
            next += len;
        }
        if next != ends[v] { return Err(err()); }
    }
    Ok(entries)
}

fn valid_name(name: &str) -> bool {
    (1..=255).contains(&name.len()) && name.split('/').all(|part| {
        !part.is_empty() && !matches!(part, "." | "..")
            && part.bytes().all(|b| b.is_ascii_alphanumeric() || b"_.() -".contains(&b))
    })
}

/// A range of one validated volume, passed to native streaming APIs when needed.
pub struct AssetRange { path: PathBuf, offset: u64, len: u64 }
impl AssetRange {
    pub fn location(&self) -> (&Path, u64, u64) { (&self.path, self.offset, self.len) }
    pub fn open(&self) -> io::Result<RangeReader> {
        let mut file = PhysicalFile::open(&self.path)?;
        if physical_len(&mut file)? < self.offset + self.len { return Err(invalid("pack volume truncated")); }
        file.seek(SeekFrom::Start(self.offset))?;
        Ok(RangeReader { file, offset: self.offset, len: self.len, pos: 0 })
    }
}

pub struct RangeReader { file: PhysicalFile, offset: u64, len: u64, pos: u64 }
impl RangeReader {
    pub fn length(&self) -> u64 { self.len }
}
impl Read for RangeReader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let limit = (self.len - self.pos).min(out.len() as u64) as usize;
        if limit == 0 { return Ok(0); }
        let len = self.file.read(&mut out[..limit])?;
        if len == 0 { return Err(io::ErrorKind::UnexpectedEof.into()); }
        self.pos += len as u64;
        Ok(len)
    }
}
impl Seek for RangeReader {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        let pos = match from {
            SeekFrom::Start(pos) => Some(pos),
            SeekFrom::Current(delta) => self.pos.checked_add_signed(delta),
            SeekFrom::End(delta) => self.len.checked_add_signed(delta),
        }.filter(|&p| p <= self.len).ok_or(io::ErrorKind::InvalidInput)?;
        if self.pos != pos { self.file.seek(SeekFrom::Start(self.offset + pos))?; }
        self.pos = pos;
        Ok(pos)
    }
    fn stream_position(&mut self) -> io::Result<u64> { Ok(self.pos) }
}
