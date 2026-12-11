use knife_core::asset_pack::{Pack, VOLUME_NAMES};
use std::{fs, io::{Read, Seek, SeekFrom}, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!("knife-pack-{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
        fs::create_dir(&root).unwrap();
        let rows = [("a", 0u16, 4u64), ("fonts/b", 0, 3), ("movie/c.mp4", 1, 5)];
        let index_len: u32 = rows.iter().map(|r| 52 + r.0.len() as u32).sum();
        let begin = 40 + u64::from(index_len);
        let mut next = [begin; 3];
        let mut index = Vec::new();
        for (name, volume, len) in rows {
            index.extend(volume.to_le_bytes());
            index.extend((name.len() as u16).to_le_bytes());
            index.extend(next[volume as usize].to_le_bytes());
            index.extend(len.to_le_bytes());
            index.extend([0; 32]);
            index.extend(name.as_bytes());
            next[volume as usize] += len;
        }
        for (i, (name, data)) in VOLUME_NAMES.iter().zip([&b"abcdXYZ"[..], &b"movie"[..], &b""[..]]).enumerate() {
            let mut out = b"TSIKPAK1".to_vec();
            for v in [i as u32, 3, 3, index_len] { out.extend(v.to_le_bytes()); }
            out.extend(next[i].to_le_bytes());
            out.extend(crc32fast::hash(&index).to_le_bytes());
            out.extend(0u32.to_le_bytes());
            out.extend(&index);
            out.extend(data);
            fs::write(root.join(name), out).unwrap();
        }
        Self(root)
    }
}
impl Drop for Fixture { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

#[test]
fn reads_are_relative_and_cannot_run_into_the_next_asset() {
    let dir = Fixture::new();
    let pack = Pack::open(&dir.0).unwrap().unwrap();
    let mut a = pack.range("a").unwrap().open().unwrap();
    let mut b = pack.range("fonts/b").unwrap().open().unwrap();
    let mut out = [0; 8];
    a.seek(SeekFrom::End(-2)).unwrap();
    assert_eq!(a.read(&mut out).unwrap(), 2);
    assert_eq!(&out[..2], b"cd");
    assert_eq!(a.read(&mut out).unwrap(), 0);
    assert!(a.seek(SeekFrom::Start(5)).is_err());
    assert!(a.seek(SeekFrom::End(-5)).is_err());
    let mut bytes = Vec::new();
    b.read_to_end(&mut bytes).unwrap();
    assert_eq!(bytes, b"XYZ");
    assert!(pack.range("../a").is_none());
}

#[test]
fn missing_or_truncated_volume_is_not_treated_as_loose() {
    let dir = Fixture::new();
    fs::remove_file(dir.0.join(VOLUME_NAMES[0])).unwrap();
    let err = Pack::open(&dir.0).err().expect("missing volume must fail");
    assert_eq!(err.volume, VOLUME_NAMES[0]);
    let dir = Fixture::new();
    let path = dir.0.join(VOLUME_NAMES[1]);
    let mut data = fs::read(&path).unwrap();
    data.pop();
    fs::write(path, data).unwrap();
    let err = Pack::open(&dir.0).err().expect("truncated volume must fail");
    assert_eq!(err.volume, VOLUME_NAMES[1]);
}

#[test]
fn crc_damage_is_rejected() {
    let dir = Fixture::new();
    let path = dir.0.join(VOLUME_NAMES[2]);
    let mut data = fs::read(&path).unwrap();
    data[40] ^= 1;
    fs::write(path, data).unwrap();
    let err = Pack::open(&dir.0).err().expect("bad CRC must fail");
    assert_eq!(err.volume, VOLUME_NAMES[2]);
}
use knife_core::file_io::{self, ReadFile, file_len};

#[test]
fn packed_mount_blocks_loose_fallback_and_preserves_other_paths() {
    let dir = Fixture::new();
    let loose = dir.0.join("loose.txt");
    fs::write(&loose, b"physical only").unwrap();
    let logical = dir.0.join("virtual-assets");
    fs::create_dir(&logical).unwrap();
    fs::write(logical.join("a"), b"shadow").unwrap();
    fs::write(logical.join("extra"), b"loose fallback forbidden").unwrap();
    file_io::mount(&logical, Pack::open(&dir.0).unwrap().unwrap()).unwrap();
    assert_eq!(file_io::read(logical.join("a")).unwrap(), b"abcd");
    assert!(!file_io::is_file(logical.join("extra")));
    assert_eq!(ReadFile::open(logical.join("extra")).err().unwrap().kind(), std::io::ErrorKind::NotFound);
    assert_eq!(file_io::read(loose).unwrap(), b"physical only");
    let mut file = ReadFile::open(logical.join("movie/c.mp4")).unwrap();
    file.seek(SeekFrom::Start(1)).unwrap();
    assert_eq!(file_len(&mut file).unwrap(), 5);
    let mut buf = Vec::new();
    file.read_to_end(&mut buf).unwrap();
    assert_eq!(buf, b"ovie");
    fs::remove_file(logical.join("a")).unwrap();
    fs::remove_file(logical.join("extra")).unwrap();
    fs::remove_dir(&logical).unwrap();
}
