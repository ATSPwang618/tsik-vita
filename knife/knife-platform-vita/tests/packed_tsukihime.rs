//! Optional real-pack smoke: no device, no extraction, no save files.
use knife_core::{asset_pack::Pack, file_io, format::archive::Archive};
use knife_platform_vita::{asset_check, movie_geometry};
use std::{io::{Read, Seek, SeekFrom}, path::{Path, PathBuf}};

#[test]
fn real_packed_tsukihime_boot_resources_match_loose() {
    let Some(pack) = std::env::var_os("TSIK_PAK_TEST_DIR").map(PathBuf::from) else { return };
    let loose = PathBuf::from(std::env::var_os("TSIK_LOOSE_TEST_DIR").expect("TSIK_LOOSE_TEST_DIR"));
    assert!(cfg!(feature = "tsukihime"), "enable tsukihime");
    file_io::mount(&pack, Pack::open(&pack).unwrap().expect("pack present")).unwrap();
    let (actual, banks) = asset_check::check_assets_with_audio(&pack).unwrap();
    let (expected, loose_banks) = asset_check::check_assets_with_audio(&loose).unwrap();
    assert_eq!(actual, expected);
    assert_eq!(banks.unwrap().counts(), loose_banks.unwrap().counts());
    for key in ["allscr.mrg", "script_text.mrg", "fonts/main.ttf", "fonts/fallback.otf", "language-profile.txt"] {
        assert_eq!(file_io::read(pack.join(key)).unwrap(), file_io::read(loose.join(key)).unwrap(), "{key}");
    }
    let logical = Archive::open_file(&pack, "w_allpac").unwrap();
    let original = Archive::open_file(&loose, "w_allpac").unwrap();
    assert_eq!(logical.entries().len(), original.entries().len());
    let mut found = [false; 3];
    for (i, e) in logical.entries().iter().enumerate() {
        let vol = (e.offset / (1u64 << 30)) as usize;
        if vol < found.len() && !found[vol] {
            let got = logical.read(i).unwrap();
            assert_eq!(got, original.read(i).unwrap(), "archive entry {i}");
            found[vol] = true;
        }
    }
    assert!(found.into_iter().all(|v| v));
    for file in std::fs::read_dir(loose.join("movie")).unwrap() {
        let file = file.unwrap();
        let rel = Path::new("movie").join(file.file_name());
        let original = movie_geometry::read_file(file.path().to_str().unwrap());
        let packed = movie_geometry::read_file(pack.join(&rel).to_str().unwrap());
        assert_eq!(packed.map_err(|e| e.to_string()), original.map_err(|e| e.to_string()), "{rel:?}");
    }
    let mut audio = file_io::ReadFile::open(pack.join("voice.mrg")).unwrap();
    let mut original = file_io::ReadFile::open(loose.join("voice.mrg")).unwrap();
    let mut x = [0; 4096]; let mut y = [0; 4096];
    for pos in [SeekFrom::Start(0), SeekFrom::Start(512 * 1024 * 1024), SeekFrom::End(-4096)] {
        audio.seek(pos).unwrap(); original.seek(pos).unwrap();
        audio.read_exact(&mut x).unwrap(); original.read_exact(&mut y).unwrap(); assert_eq!(x, y);
    }
}
