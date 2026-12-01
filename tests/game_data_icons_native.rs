use serde_json::Value;
use std::{collections::BTreeMap, fs, path::PathBuf};

#[test]
#[ignore = "requires AETHERIS_IMAGE_REFERENCE and AETHERIS_IMAGE_NATIVE"]
fn native_catalogue_images_match_offline_reference() -> Result<(), Box<dyn std::error::Error>> {
    let reference =
        PathBuf::from(std::env::var_os("AETHERIS_IMAGE_REFERENCE").ok_or("missing reference")?);
    let native =
        PathBuf::from(std::env::var_os("AETHERIS_IMAGE_NATIVE").ok_or("missing native images")?);
    let mut files = BTreeMap::new();
    let mut names: BTreeMap<String, Vec<PathBuf>> = BTreeMap::new();
    let mut dirs = vec![native.clone()];
    while let Some(dir) = dirs.pop() {
        for entry in fs::read_dir(dir)? {
            let path = entry?.path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|s| s == "png") {
                files.insert(
                    path.strip_prefix(&native)?
                        .with_extension("")
                        .to_string_lossy()
                        .replace('\\', "/")
                        .to_lowercase(),
                    path.clone(),
                );
                names
                    .entry(path.file_stem().unwrap().to_string_lossy().to_lowercase())
                    .or_default()
                    .push(path);
            }
        }
    }
    let report: Value = serde_json::from_slice(&fs::read(reference.join("extraction.json"))?)?;
    let sprites: Value = serde_json::from_slice(&fs::read(native.join("ui-sprites.json"))?)?;
    let sprite_aliases = sprites["aliases"]
        .as_array()
        .ok_or("missing sprite aliases")?
        .iter()
        .filter_map(|r| r["key"].as_str().map(str::to_lowercase))
        .collect::<std::collections::BTreeSet<_>>();
    let mut missing = Vec::new();
    let mut different = Vec::new();
    let mut matched = 0;
    for row in report["results"]
        .as_array()
        .ok_or("missing reference results")?
    {
        if row["state"] != "available" {
            continue;
        }
        let name = row["reference"].as_str().ok_or("missing image reference")?;
        let path = PathBuf::from(format!("{name}.png"));
        let lower = name.to_lowercase();
        let resolved = files.get(&lower).cloned().or_else(|| {
            let candidates = names.get(lower.rsplit('/').next().unwrap())?;
            if candidates.len() > 16 {
                return None;
            }
            let first = candidates.first()?;
            let bytes = fs::read(first).ok()?;
            candidates
                .iter()
                .all(|p| fs::read(p).ok().as_ref() == Some(&bytes))
                .then(|| first.clone())
        });
        let Some(resolved) = resolved else {
            missing.push(name);
            continue;
        };
        let a = image::load_from_memory(&fs::read(reference.join(&path))?)?.into_rgba8();
        let b = image::load_from_memory(&fs::read(resolved)?)?.into_rgba8();
        // The offline Skia sprite path premultiplies the atlas before cropping.
        // Native PNGs retain straight RGB; compare sprites after compositing to
        // account for that reference's alpha rounding, without losing precision.
        let same = a.dimensions() == b.dimensions()
            && if name.starts_with("UI/Sprite/") || sprite_aliases.contains(&lower) {
                a.pixels().zip(b.pixels()).all(|(a, b)| {
                    a[3] == b[3]
                        && (0..3).all(|c| {
                            if a[3] == 255 {
                                a[c] == b[c]
                            } else {
                                (i32::from(a[c]) * i32::from(a[3])
                                    - i32::from(b[c]) * i32::from(b[3]))
                                .abs()
                                    <= 255
                            }
                        })
                })
            } else {
                a == b
            };
        if same {
            matched += 1;
        } else {
            different.push(name);
        }
    }
    eprintln!(
        "Pixel comparison: {matched} matching, {} missing, {} different",
        missing.len(),
        different.len()
    );
    eprintln!(
        "First missing: {:?}; first different: {:?}",
        &missing[..missing.len().min(20)],
        &different[..different.len().min(20)]
    );
    assert!(missing.is_empty(), "missing reference images");
    assert!(different.is_empty(), "different reference pixels");
    Ok(())
}
