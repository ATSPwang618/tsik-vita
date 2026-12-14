//! Seekable, read-only game assets. Vita uses SDK 64-bit offsets.
use crate::asset_pack::{AssetRange, Pack, RangeReader};
use std::{io::{self, Read, Seek, SeekFrom}, path::{Path, PathBuf}, sync::OnceLock};

#[cfg(any(target_os = "vita", test))]
#[path = "file_io_native.rs"]
mod native;

#[cfg(target_os = "vita")]
pub(crate) use native::{NativeFile as PhysicalFile, read_asset_range};
#[cfg(not(target_os = "vita"))]
pub(crate) use std::fs::File as PhysicalFile;

pub(crate) fn physical_len(file: &mut PhysicalFile) -> io::Result<u64> {
    #[cfg(target_os = "vita")]
    { file.len64() }
    #[cfg(not(target_os = "vita"))]
    { file.metadata().map(|metadata| metadata.len()) }
}

struct Mount { root: PathBuf, pack: Pack }
static MOUNT: OnceLock<Mount> = OnceLock::new();

/// Mount once at Vita startup. The path is the original logical assets root;
/// other paths (including saves) are never routed through the pack.
pub fn mount(root: &Path, pack: Pack) -> io::Result<()> {
    MOUNT.set(Mount { root: root.to_owned(), pack }).map_err(|_| io::Error::other("asset pack already mounted"))
}

fn mounted_path(path: &Path) -> Option<(&'static Pack, &Path)> {
    let m = MOUNT.get()?;
    Some((&m.pack, path.strip_prefix(&m.root).ok()?))
}

fn pack_key(rel: &Path) -> Option<String> {
    let mut key = String::new();
    for part in rel.components() {
        let std::path::Component::Normal(part) = part else { return None; };
        if !key.is_empty() { key.push('/'); }
        key.push_str(part.to_str()?);
    }
    Some(key)
}

/// None means a physical path; a missing member must not fall back to loose data.
pub fn packed_range(path: impl AsRef<Path>) -> io::Result<Option<AssetRange>> {
    let Some((pack, rel)) = mounted_path(path.as_ref()) else { return Ok(None); };
    pack_key(rel).and_then(|k| pack.range(&k)).map(Some).ok_or_else(|| io::ErrorKind::NotFound.into())
}

pub fn is_file(path: impl AsRef<Path>) -> bool {
    let path = path.as_ref();
    match mounted_path(path) {
        Some((pack, rel)) => pack_key(rel).is_some_and(|k| pack.contains(&k)),
        None => path.is_file(),
    }
}

pub fn is_packed(path: &Path) -> bool { mounted_path(path).is_some() }

pub enum ReadFile { Physical(PhysicalFile), Packed(RangeReader) }
impl ReadFile {
    pub fn open(path: impl AsRef<Path>) -> io::Result<Self> {
        let path = path.as_ref();
        match packed_range(path)? {
            Some(range) => Ok(Self::Packed(range.open()?)),
            None => Ok(Self::Physical(PhysicalFile::open(path)?)),
        }
    }
    #[cfg(not(target_os = "vita"))]
    pub(crate) fn physical(&self) -> Option<&std::fs::File> {
        match self { Self::Physical(file) => Some(file), Self::Packed(_) => None }
    }
}
impl Read for ReadFile {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        match self { Self::Physical(file) => file.read(out), Self::Packed(file) => file.read(out) }
    }
}
impl Seek for ReadFile {
    fn seek(&mut self, from: SeekFrom) -> io::Result<u64> {
        match self { Self::Physical(file) => file.seek(from), Self::Packed(file) => file.seek(from) }
    }
    fn stream_position(&mut self) -> io::Result<u64> {
        match self { Self::Physical(file) => file.stream_position(), Self::Packed(file) => file.stream_position() }
    }
}
pub fn file_len(file: &mut ReadFile) -> io::Result<u64> {
    match file { ReadFile::Physical(file) => physical_len(file), ReadFile::Packed(file) => Ok(file.length()) }
}
pub fn read(path: impl AsRef<Path>) -> io::Result<Vec<u8>> {
    let path = path.as_ref();
    if !is_packed(path) { return std::fs::read(path); }
    let mut file = ReadFile::open(path)?;
    // Whole-file consumers are metadata/font/script loaders. Large assets
    // must use the streaming/range API regardless of index claims.
    let size = usize::try_from(file_len(&mut file)?).map_err(io::Error::other)?;
    if size > 32 * 1024 * 1024 { return Err(io::Error::new(io::ErrorKind::InvalidData, "packed asset exceeds whole-file budget")); }
    let mut out = Vec::new();
    out.try_reserve_exact(size).map_err(io::Error::other)?;
    out.resize(size, 0);
    file.read_exact(&mut out)?;
    Ok(out)
}
pub fn read_to_string(path: impl AsRef<Path>) -> io::Result<String> {
    String::from_utf8(read(path)?).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}
