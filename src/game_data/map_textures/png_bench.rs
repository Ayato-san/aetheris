//! Opt-in measurements on a read-only published catalogue; no test output files.
use image::{
    ImageEncoder,
    codecs::png::{CompressionType, FilterType, PngEncoder},
};
use std::{collections::BTreeMap, path::PathBuf, time::Instant};

#[test]
#[ignore = "requires AETHERIS_TEST_BASELINE_DB; compares lossless PNG encoders on real published images"]
fn real_png_compression_profiles() {
    let path = PathBuf::from(std::env::var_os("AETHERIS_TEST_BASELINE_DB").unwrap());
    let db =
        rusqlite::Connection::open_with_flags(&path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
            .unwrap();
    let full = std::env::var_os("AETHERIS_TEST_PNG_FULL").is_some();
    let requested = std::env::var("AETHERIS_TEST_PNG_PROFILE").ok();
    let profiles = [
        (
            "default_adaptive",
            CompressionType::Default,
            FilterType::Adaptive,
        ),
        (
            "level1_adaptive",
            CompressionType::Level(1),
            FilterType::Adaptive,
        ),
        (
            "level3_adaptive",
            CompressionType::Level(3),
            FilterType::Adaptive,
        ),
        ("fast_adaptive", CompressionType::Fast, FilterType::Adaptive),
        ("default_paeth", CompressionType::Default, FilterType::Paeth),
        ("level3_paeth", CompressionType::Level(3), FilterType::Paeth),
        ("fast_paeth", CompressionType::Fast, FilterType::Paeth),
    ];
    if let Some(name) = &requested {
        assert!(name == "comparison" || profiles.iter().any(|p| p.0 == name));
    }
    let mut groups = BTreeMap::<(bool, usize), usize>::new();
    let mut ids = Vec::new();
    let mut query = db.prepare("SELECT id,reference,length(image) FROM catalogue_icons WHERE image IS NOT NULL ORDER BY id").unwrap();
    let mut rows = query.query([]).unwrap();
    while let Some(row) = rows.next().unwrap() {
        let id: i64 = row.get(0).unwrap();
        let reference: String = row.get(1).unwrap();
        let bytes = usize::try_from(row.get::<_, i64>(2).unwrap()).unwrap();
        let map = reference.starts_with("WorldMaps/Textures/");
        let bucket = [1024, 16384, 262144, 1048576]
            .iter()
            .filter(|&&limit| bytes >= limit)
            .count();
        let count = groups.entry((map, bucket)).or_default();
        if full || *count < 4 {
            ids.push((id, map));
            *count += 1;
        }
    }
    drop(rows);
    drop(query);
    eprintln!(
        "PNG benchmark full={full}, {} images, strata={groups:?}",
        ids.len()
    );
    let mut totals = BTreeMap::<(String, bool), (u64, u64, f64, u64)>::new();
    let mut query = db
        .prepare("SELECT image FROM catalogue_icons WHERE id=?1")
        .unwrap();
    for (index, (id, map)) in ids.iter().enumerate() {
        let original: Vec<u8> = query.query_row([id], |r| r.get(0)).unwrap();
        let image = image::load_from_memory(&original).unwrap().into_rgba8();
        for (name, compression, filter) in profiles {
            if requested.as_ref().is_some_and(|p| {
                p != name
                    && !(p == "comparison" && matches!(name, "default_adaptive" | "level3_paeth"))
            }) {
                continue;
            }
            let start = Instant::now();
            let png = if name == "level3_paeth" {
                assert_eq!(super::png::COMPRESSION, compression);
                assert_eq!(super::png::FILTER, filter);
                super::png::encode(image.as_raw(), image.width(), image.height()).unwrap()
            } else {
                let mut png = Vec::new();

                PngEncoder::new_with_quality(&mut png, compression, filter)
                    .write_image(
                        image.as_raw(),
                        image.width(),
                        image.height(),
                        image::ExtendedColorType::Rgba8,
                    )
                    .unwrap();
                png
            };
            let elapsed = start.elapsed().as_secs_f64();
            assert!(
                png.len() <= 16 * 1024 * 1024,
                "{name}: image {id} exceeds PNG bound"
            );
            assert_eq!(
                image::load_from_memory(&png).unwrap().into_rgba8(),
                image,
                "{name}: image {id}"
            );
            let total = totals.entry((name.into(), *map)).or_default();
            total.0 += original.len() as u64;
            total.1 += png.len() as u64;
            total.2 += elapsed;
            total.3 += 1;
        }
        if (index + 1) % 500 == 0 {
            eprintln!("PNG benchmark {}/{}", index + 1, ids.len());
        }
    }
    if full {
        for ((_, maps), (_, encoded, _, _)) in &totals {
            if *maps {
                assert!(
                    *encoded <= 1024 * 1024 * 1024,
                    "map PNGs exceed extraction bound"
                );
            }
        }
    }
    for ((profile, maps), (original, encoded, seconds, count)) in &totals {
        eprintln!(
            "PNG_RESULT profile={profile} maps={maps} count={count} original_bytes={original} encoded_bytes={encoded} ratio={:.5} encode_seconds={seconds:.6}",
            *encoded as f64 / *original as f64
        );
    }
}
