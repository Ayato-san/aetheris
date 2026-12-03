//! Native catalogue images, using the same cooked-package reader as maps.
use super::*;
use crate::game_data::reader::{Control, Phase};
use std::collections::BTreeSet;

const TABLES: [&str; 3] = [
    "UI_ItemIconTable_Composite",
    "UI_SkillIconTable",
    "UI_ImageTable_Composite",
];

struct Binding {
    table: String,
    key: String,
    object: String,
}

fn load(provider: &Provider, path: &str) -> io::Result<(u64, Package)> {
    let &(store, chunk) = provider
        .files
        .get(&path.to_lowercase())
        .ok_or_else(|| invalid(format!("missing image package {path}")))?;
    let id = provider.stores[store]
        .chunk_id(chunk)
        .ok_or_else(|| invalid("missing image package identity"))?;
    let owner = u64::from_le_bytes(id[..8].try_into().unwrap());
    Ok((owner, provider.package(owner)?))
}

fn bindings(provider: &Provider, mapping: &Mapping) -> io::Result<Vec<Binding>> {
    let blueprints = BTreeMap::new();
    let mut result = Vec::new();
    for table in TABLES {
        let (owner, p) = load(
            provider,
            &format!("AION2/Content/UnrealData/{table}.uasset"),
        )?;
        let mut found = false;
        for export in &p.exports {
            let class = provider.object_name(owner, &p, export.class)?;
            if !matches!(class.as_str(), "DataTable" | "CompositeDataTable") {
                continue;
            }
            if found {
                return Err(invalid("multiple image data tables in package"));
            }
            found = true;
            let context = Context {
                mapping,
                blueprints: &blueprints,
                package: &p,
            };
            let mut r = p.body(export);
            let fields = context.object(&mut r, &class, export.flags)?;
            let row = fields
                .get("RowStruct")
                .and_then(Value::as_i64)
                .and_then(|v| i32::try_from(v).ok())
                .ok_or_else(|| invalid("missing image table row structure"))?;
            let row_class = provider.object_name(owner, &p, p.reference(row)?)?;
            for _ in 0..r.count(65536)? {
                let key = package::mapped(&p.names, &mut r)?;
                let row = context.fields(&mut r, &row_class, 0)?;
                if let Some(object) = row.get("ResourceObject").and_then(Value::as_str) {
                    result.push(Binding {
                        table: table.into(),
                        key,
                        object: object.into(),
                    });
                }
            }
            if r.pos != r.bytes.len() {
                return Err(invalid("unconsumed image table data"));
            }
        }
        if !found {
            return Err(invalid("missing image data table export"));
        }
    }
    Ok(result)
}

fn safe_reference(reference: &str) -> io::Result<()> {
    if reference.is_empty()
        || reference.contains(['\\', ':', '\0', '<', '>', '"', '|', '?', '*'])
        || reference
            .split('/')
            .any(|p| matches!(p, "" | "." | "..") || p.ends_with([' ', '.']))
        || reference.len() > 1024
    {
        return Err(invalid("invalid extracted image reference"));
    }
    Ok(())
}

fn object_package(object: &str) -> io::Result<(String, &str)> {
    let (path, name) = object
        .strip_prefix("/Game/")
        .and_then(|s| s.rsplit_once('.'))
        .ok_or_else(|| invalid("unsupported image object path"))?;
    safe_reference(path)?;
    if name.contains(['/', ':', '\\', '\0']) || name.is_empty() {
        return Err(invalid("invalid image export name"));
    }
    Ok((format!("AION2/Content/{path}.uasset"), name))
}

struct Images<'a> {
    extractor: Extractor<'a>,
    objects: BTreeMap<String, Value>,
    results: BTreeMap<String, Value>,
    sprites: BTreeMap<String, Value>,
    atlases: BTreeMap<String, (image::RgbaImage, u32, u32)>,
    atlas_imports: Option<BTreeMap<(u64, ExportKey), String>>,
    atlas_import_hits: u64,
    atlas_bytes: usize,
    written_bytes: usize,
}
impl Images<'_> {
    fn direct_skills(
        &mut self,
        declared: &BTreeSet<String>,
        control: &mut Control<'_>,
    ) -> io::Result<()> {
        // Some real skill IconRes values refer directly to textures and have no
        // UI_SkillIconTable row. Explicit table bindings always retain priority,
        // including bindings whose declared asset is missing.
        let paths = self
            .extractor
            .provider
            .files
            .keys()
            .filter(|p| {
                p.starts_with("aion2/content/ui/resource/texture/skill/") && p.ends_with(".uasset")
            })
            .cloned()
            .collect::<Vec<_>>();
        for (i, path) in paths.iter().enumerate() {
            control.emit(
                Phase::Images,
                i,
                paths.len(),
                Some(&format!("Textures de compétences · {path}")),
            )?;
            let name = path.rsplit('/').next().unwrap().trim_end_matches(".uasset");
            if declared.contains(&format!("skill/{name}")) {
                continue;
            }
            let (_, package) = load(self.extractor.provider, path)?;
            for export in &package.exports {
                let reference = format!("Skill/{}", export.name);
                if declared.contains(&reference.to_lowercase()) {
                    continue;
                }
                let object = format!("{}.{}", package.name, export.name);
                if let Ok(metadata) =
                    control.measure("images.direct_skill", Some(&reference), 1, |control| {
                        self.image(&object, control)
                    })
                {
                    let png = fs::read(
                        self.extractor
                            .output
                            .join(metadata["file"].as_str().unwrap()),
                    )?;
                    self.write(&reference, &png, metadata)?;
                }
            }
        }
        Ok(())
    }
    fn write(&mut self, reference: &str, png: &[u8], mut metadata: Value) -> io::Result<Value> {
        safe_reference(reference)?;
        if self.results.len() >= 100_000
            || png.len() > 16 * 1024 * 1024
            || self.written_bytes.saturating_add(png.len()) > 1024 * 1024 * 1024
        {
            return Err(invalid("image output exceeds limits"));
        }
        let destination = self.extractor.output.join(format!("{reference}.png"));
        fs::create_dir_all(destination.parent().unwrap())?;
        fs::write(destination, png)?;
        self.written_bytes += png.len();
        metadata["reference"] = json!(reference);
        metadata["state"] = json!("available");
        metadata["file"] = json!(format!("{reference}.png"));
        metadata["sha256"] = json!(hash(png));
        self.results.insert(reference.into(), metadata.clone());
        Ok(metadata)
    }

    fn image(&mut self, object: &str, control: &mut Control<'_>) -> io::Result<Value> {
        let key = object.to_lowercase();
        if let Some(image) = self.objects.get(&key) {
            return Ok(image.clone());
        }
        let (path, name) = object_package(object)?;
        let (owner, p) = control.measure("texture.read_package", Some(object), 1, |_| {
            load(self.extractor.provider, &path)
        })?;
        let export = p
            .exports
            .iter()
            .find(|e| e.name.eq_ignore_ascii_case(name))
            .ok_or_else(|| invalid("declared image export not found"))?;
        let class = self
            .extractor
            .provider
            .object_name(owner, &p, export.class)?;
        let image = match class.as_str() {
            "Texture2D" => {
                let internal = self.extractor.texture(owner, &p, export, control)?;
                let data = self.extractor.images[&internal].clone();
                let package_reference = p
                    .name
                    .strip_prefix("/Game/")
                    .ok_or_else(|| invalid("non-game image package"))?;
                let reference = if package_reference
                    .rsplit('/')
                    .next()
                    .is_some_and(|n| n.eq_ignore_ascii_case(&export.name))
                {
                    package_reference.to_owned()
                } else {
                    format!("{package_reference}/{}", export.name)
                };
                let png = fs::read(self.extractor.output.join(data["file"].as_str().unwrap()))?;
                let mut metadata = data;
                metadata["sources"] = json!([path]);
                let result = self.write(&reference, &png, metadata)?;
                // The shared decoder's temporary PNG is no longer needed.
                let temporary = self.extractor.output.join(format!("{internal}.png"));
                fs::remove_file(temporary)?;
                self.extractor.images.get_mut(&internal).unwrap()["file"] = result["file"].clone();
                result
            }
            "PaperSprite" => self.sprite(owner, &p, export, control)?,
            _ => return Err(invalid(format!("unsupported image export {class}"))),
        };
        self.objects.insert(key, image.clone());
        Ok(image)
    }

    fn sprite(
        &mut self,
        owner: u64,
        p: &Package,
        export: &Export,
        control: &mut Control<'_>,
    ) -> io::Result<Value> {
        let fields =
            self.extractor
                .context(p)
                .object(&mut p.body(export), "PaperSprite", export.flags)?;
        let texture = fields
            .get("BakedSourceTexture")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .filter(|n| *n != 0)
            .ok_or_else(|| invalid("missing baked sprite texture"))?;
        let identity = self
            .extractor
            .provider
            .import_identity(owner, p, p.reference(texture)?)?;
        let cached = self
            .atlas_imports
            .as_ref()
            .and_then(|imports| imports.get(&identity))
            .cloned();
        let atlas_object = if let Some(object) = cached {
            self.atlas_import_hits += 1;
            object
        } else {
            let (atlas_owner, atlas, index) =
                self.extractor
                    .provider
                    .imported(owner, p, p.reference(texture)?)?;
            let atlas_export = &atlas.exports[index];
            if self
                .extractor
                .provider
                .object_name(atlas_owner, &atlas, atlas_export.class)?
                != "Texture2D"
            {
                return Err(invalid("sprite atlas is not a Texture2D"));
            }
            let atlas_object = format!("{}.{}", atlas.name, atlas_export.name);
            if !self.atlases.contains_key(&atlas_object) {
                let metadata = self.image(&atlas_object, control)?;
                let png = fs::read(
                    self.extractor
                        .output
                        .join(metadata["file"].as_str().unwrap()),
                )?;
                let image = control.measure(
                    "sprite.decode_atlas_png",
                    Some(&atlas_object),
                    png.len() as u64,
                    |_| {
                        image::load_from_memory(&png)
                            .map_err(io::Error::other)
                            .map(|image| image.into_rgba8())
                    },
                )?;
                let size = image.as_raw().len();
                if self.atlases.len() >= 16
                    || self.atlas_bytes.saturating_add(size) > 64 * 1024 * 1024
                {
                    self.atlases.clear();
                    if let Some(imports) = &mut self.atlas_imports {
                        imports.clear();
                    }
                    self.atlas_bytes = 0;
                }
                let properties = self.extractor.context(&atlas).object(
                    &mut atlas.body(atlas_export),
                    "Texture2D",
                    atlas_export.flags,
                )?;
                let imported = properties.get("ImportedSize").and_then(Value::as_array);
                let w = imported
                    .and_then(|a| a.first())
                    .and_then(Value::as_u64)
                    .filter(|n| *n > 0 && *n <= 4096)
                    .map_or(image.width(), |n| n as u32);
                let h = imported
                    .and_then(|a| a.get(1))
                    .and_then(Value::as_u64)
                    .filter(|n| *n > 0 && *n <= 4096)
                    .map_or(image.height(), |n| n as u32);
                self.atlas_bytes += size;
                self.atlases.insert(atlas_object.clone(), (image, w, h));
            }
            // A cooked export identity is shared across the sprites importing it.
            // Keep it only as long as its decoded atlas remains in the bounded cache.
            if let Some(imports) = &mut self.atlas_imports {
                if imports.len() >= 32 {
                    imports.clear();
                }
                imports.insert(identity, atlas_object.clone());
            }
            atlas_object
        };
        let (atlas, imported_w, imported_h) = &self.atlases[&atlas_object];
        let pair = |name: &str, i: usize| {
            fields
                .get(name)
                .and_then(|v| v.get(i))
                .and_then(Value::as_f64)
                .unwrap_or(0.0)
        };
        let x = pair("BakedSourceUV", 0) * f64::from(atlas.width()) / f64::from(*imported_w);
        let y = pair("BakedSourceUV", 1) * f64::from(atlas.height()) / f64::from(*imported_h);
        let w = pair("BakedSourceDimension", 0) * f64::from(atlas.width()) / f64::from(*imported_w);
        let h =
            pair("BakedSourceDimension", 1) * f64::from(atlas.height()) / f64::from(*imported_h);
        if ![x, y, w, h]
            .iter()
            .all(|v| v.is_finite() && *v >= 0.0 && *v <= 4096.0)
        {
            return Err(invalid("invalid sprite dimensions"));
        }
        let [x, y, w, h] = [x, y, w, h].map(|v| v.round_ties_even() as u32);
        if w == 0 || h == 0 || x + w > atlas.width() || y + h > atlas.height() {
            return Err(invalid("sprite rectangle exceeds atlas"));
        }
        let ppu = fields
            .get("PixelsPerUnrealUnit")
            .and_then(Value::as_f64)
            .unwrap_or(2.56);
        let vertices = fields.get("BakedRenderData").and_then(Value::as_array);
        let spread = |f: &dyn Fn(&Value) -> f64| {
            vertices.map_or(0.0, |v| {
                let mut min = f64::INFINITY;
                let mut max = f64::NEG_INFINITY;
                for value in v {
                    let n = f(value);
                    min = min.min(n);
                    max = max.max(n);
                }
                if v.is_empty() { 0.0 } else { max - min }
            })
        };
        let n = |v: &Value, i: usize| v.get(i).and_then(Value::as_f64).unwrap_or(0.0);
        let rotated = spread(&|v| n(v, 0) * ppu - n(v, 3) * f64::from(*imported_h))
            + spread(&|v| n(v, 1) * ppu - n(v, 2) * f64::from(*imported_w))
            < spread(&|v| n(v, 0) * ppu - n(v, 2) * f64::from(*imported_w))
                + spread(&|v| n(v, 1) * ppu + n(v, 3) * f64::from(*imported_h));
        let cropped = image::imageops::crop_imm(atlas, x, y, w, h).to_image();
        let cropped = if rotated {
            image::imageops::rotate270(&cropped)
        } else {
            cropped
        };
        let mut png = std::io::Cursor::new(Vec::new());
        control.measure(
            "sprite.encode_png",
            Some(&atlas_object),
            u64::from(w) * u64::from(h),
            |_| {
                cropped
                    .write_to(&mut png, image::ImageFormat::Png)
                    .map_err(io::Error::other)
            },
        )?;
        let package = p
            .name
            .strip_prefix("/Game/UI/Resource/Sprite/")
            .ok_or_else(|| invalid("sprite outside the UI sprite directory"))?;
        let mut reference = format!("UI/Sprite/{package}");
        let count = p
            .exports
            .iter()
            .filter(|e| {
                self.extractor
                    .provider
                    .object_name(owner, p, e.class)
                    .is_ok_and(|c| c == "PaperSprite")
            })
            .count();
        if count > 1 {
            reference.push('/');
            reference.push_str(&export.name);
        }
        let object = format!("{}.{}", p.name, export.name);
        let metadata = self.write(
            &reference,
            png.get_ref(),
            json!({
                "sources": [format!("AION2/Content/UI/Resource/Sprite/{package}.uasset")],
                "object_path": object, "texture_source": atlas_object,
                "width": cropped.width(), "height": cropped.height()
            }),
        )?;
        self.sprites.insert(reference.clone(), json!({"reference":reference,"asset_path":object,"width":cropped.width(),"height":cropped.height()}));
        Ok(metadata)
    }
}

/// Extract declared icons, UI sprites and item backgrounds into a fresh local
/// directory. Individual missing/unsupported assets remain explicit in reports.
pub fn extract(
    paks: &Path,
    mapping: &Path,
    key: [u8; 32],
    output: &Path,
    control: &mut Control<'_>,
) -> io::Result<Value> {
    extract_with_atlas_cache(paks, mapping, key, output, control, true)
}
fn extract_with_atlas_cache(
    paks: &Path,
    mapping: &Path,
    key: [u8; 32],
    output: &Path,
    control: &mut Control<'_>,
    cache_atlas_imports: bool,
) -> io::Result<Value> {
    let root = paks.canonicalize()?;
    let parent = output
        .parent()
        .ok_or_else(|| invalid("missing image output parent"))?
        .canonicalize()?;
    if parent.starts_with(&root) || output.exists() {
        return Err(invalid(
            "image output must be fresh and outside the archives",
        ));
    }
    let bytes = input(mapping)?;
    let mapping = Mapping::parse(&bytes)?;
    control.emit(Phase::Images, 0, 0, Some("Ouverture des archives d’images"))?;
    super::png::record_policy(control);
    let provider = control.measure("images.mount_archives", None, 1, |_| {
        Provider::open(&root, key)
    })?;
    let bindings = control.measure("images.read_bindings", None, 1, |_| {
        bindings(&provider, &mapping)
    })?;
    fs::create_dir(output)?;
    let mut images = Images {
        extractor: Extractor {
            provider: &provider,
            mapping: &mapping,
            blueprints: BTreeMap::new(),
            images: BTreeMap::new(),
            output,
            total: 0,
        },
        objects: BTreeMap::new(),
        results: BTreeMap::new(),
        sprites: BTreeMap::new(),
        atlases: BTreeMap::new(),
        atlas_imports: cache_atlas_imports.then(BTreeMap::new),
        atlas_import_hits: 0,
        atlas_bytes: 0,
        written_bytes: 0,
    };
    let mut aliases = Vec::new();
    let mut errors = Vec::new();
    let mut keys = BTreeMap::new();
    let declared = bindings
        .iter()
        .filter(|b| b.table != "UI_ImageTable_Composite" || b.key.starts_with("Currency_"))
        .map(|b| b.key.to_lowercase())
        .collect::<BTreeSet<_>>();
    for (i, binding) in bindings.iter().enumerate() {
        control.emit(
            Phase::Images,
            i,
            bindings.len(),
            Some(&format!("Icônes · {} / {}", binding.table, binding.key)),
        )?;
        let result = control.measure("images.binding", Some(&binding.key), 1, |control| {
            images.image(&binding.object, control)
        });
        let wanted =
            binding.table != "UI_ImageTable_Composite" || binding.key.starts_with("Currency_");
        match result {
            Ok(metadata) => {
                if metadata["reference"]
                    .as_str()
                    .is_some_and(|s| s.starts_with("UI/Sprite/"))
                {
                    aliases.push(json!({"table":binding.table,"key":binding.key,"reference":metadata["reference"]}));
                }
                if wanted {
                    let canonical = binding.key.to_lowercase();
                    if let Some(previous) = keys.get(&canonical) {
                        if previous != &binding.object.to_lowercase() {
                            return Err(invalid("conflicting image table bindings"));
                        }
                        continue;
                    }
                    keys.insert(canonical, binding.object.to_lowercase());
                    let png = fs::read(output.join(metadata["file"].as_str().unwrap()))?;
                    let mut data = metadata;
                    data["binding"] = json!({"table":binding.table,"object_path":binding.object});
                    images.write(&binding.key, &png, data)?;
                }
            }
            Err(error) => {
                errors.push(json!({"path":binding.object,"table":binding.table,"key":binding.key,"error":error.to_string()}));
                if wanted {
                    images.results.insert(
                        binding.key.clone(),
                        json!({"reference":binding.key,"state":"error","error":error.to_string()}),
                    );
                }
            }
        }
    }
    images.direct_skills(&declared, control)?;
    let paths = provider
        .files
        .keys()
        .filter(|p| p.starts_with("aion2/content/ui/resource/sprite/") && p.ends_with(".uasset"))
        .collect::<Vec<_>>();
    for (i, path) in paths.iter().enumerate() {
        control.emit(
            Phase::Images,
            i,
            paths.len(),
            Some(&format!("Sprites · {path}")),
        )?;
        let result = control.measure(
            "images.sprite_package",
            Some(path),
            1,
            |control| -> io::Result<()> {
                let (owner, p) = load(&provider, path)?;
                for export in &p.exports {
                    if provider.object_name(owner, &p, export.class)? == "PaperSprite" {
                        images.image(&format!("{}.{}", p.name, export.name), control)?;
                    }
                }
                Ok(())
            },
        );
        if let Err(error) = result {
            errors.push(json!({"path":path,"error":error.to_string()}));
        }
    }
    for (grade_index, grade) in [
        "Common", "Rare", "Legend", "Unique", "Epic", "Mythic", "Special",
    ]
    .into_iter()
    .enumerate()
    {
        for (prefix_index, prefix) in ["UT_ItemTooltipGrade_", "UT_SlotGrade_"]
            .into_iter()
            .enumerate()
        {
            let reference = format!("UI/Resource/Texture/ETC/{prefix}{grade}");
            control.emit(
                Phase::Images,
                grade_index * 2 + prefix_index,
                14,
                Some(&format!("Fonds d’items · {prefix}{grade}")),
            )?;
            if let Err(error) =
                control.measure("images.item_background", Some(&reference), 1, |control| {
                    images.image(&format!("/Game/{reference}.{prefix}{grade}"), control)
                })
            {
                images.results.insert(
                    reference.clone(),
                    json!({"reference":reference,"state":"error","error":error.to_string()}),
                );
                errors.push(json!({"path":reference,"error":error.to_string()}));
            }
        }
    }
    // Only canonical images and their aliases are inputs to the catalogue.
    // The shared map decoder's internal image cache must not collide with the
    // real map extraction that follows into the same combined image directory.
    let temporary = output.join("WorldMaps");
    if temporary.exists() {
        fs::remove_dir_all(temporary)?;
    }
    let mapping_hash = hash(&bytes);
    control.metrics("images.atlas_imports", json!({"enabled":cache_atlas_imports,"hits":images.atlas_import_hits,"maximum_entries":32,"decoded_cache_entries":16,"decoded_cache_bytes":64*1024*1024}));
    let results = images.results.values().collect::<Vec<_>>();
    let available = results.iter().filter(|r| r["state"] == "available").count();
    fs::write(output.join("extraction.json"),serde_json::to_vec_pretty(&json!({"mapping_sha256":mapping_hash,"requested":results.len(),"exported":available,"results":results,"errors":errors})).map_err(io::Error::other)?)?;
    let sprite_errors = errors
        .iter()
        .filter(|e| {
            e["path"]
                .as_str()
                .is_some_and(|p| p.to_lowercase().contains("/ui/resource/sprite/"))
        })
        .collect::<Vec<_>>();
    fs::write(output.join("ui-sprites.json"),serde_json::to_vec_pretty(&json!({"format":1,"mapping_sha256":mapping_hash,"packages":paths.len(),"sprites":images.sprites.values().collect::<Vec<_>>(),"aliases":aliases,"errors":sprite_errors})).map_err(io::Error::other)?)?;
    Ok(
        json!({"images":available,"sprites":images.sprites.len(),"aliases":aliases.len(),"errors":errors.len(),"png_bytes":images.written_bytes}),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT; extracts icons and sprites twice into disposable directories and compares every file with and without atlas import reuse"]
    fn real_atlas_import_cache_preserves_images() {
        fn snapshot(root: &Path) -> BTreeMap<PathBuf, (u64, String)> {
            fn visit(root: &Path, path: &Path, result: &mut BTreeMap<PathBuf, (u64, String)>) {
                for entry in fs::read_dir(path).unwrap() {
                    let entry = entry.unwrap();
                    if entry.file_type().unwrap().is_dir() {
                        visit(root, &entry.path(), result);
                    } else {
                        let mut file = fs::File::open(entry.path()).unwrap();
                        let mut hash = Sha256::new();
                        let mut buffer = [0; 65536];
                        loop {
                            let size = file.read(&mut buffer).unwrap();
                            if size == 0 {
                                break;
                            }
                            hash.update(&buffer[..size]);
                        }
                        result.insert(
                            entry.path().strip_prefix(root).unwrap().to_owned(),
                            (
                                entry.metadata().unwrap().len(),
                                hex::encode(hash.finalize()),
                            ),
                        );
                    }
                }
            }
            let mut result = BTreeMap::new();
            visit(root, root, &mut result);
            result
        }
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::System::Threading::{
                GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST,
            };
            assert_ne!(
                SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST),
                0
            );
        }
        let client = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let temporary = WorkDirectory(
            std::env::temp_dir().join(format!("aetheris-sprite-bench-{}", hex::encode(random))),
        );
        fs::create_dir(&temporary.0).unwrap();
        let output = temporary.0.join("images");
        let material = include_bytes!("../../../resources/game-data/steam-26581260.reader");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut baseline = None;
        for cache in [false, true] {
            let mut last = std::time::Instant::now();
            let mut progress = |p: crate::game_data::reader::Progress| {
                if last.elapsed().as_secs() >= 10 {
                    eprintln!(
                        "Sprite atlas_cache={cache}: {}/{} · {}",
                        p.completed,
                        p.total,
                        p.path.as_deref().unwrap_or("")
                    );
                    last = std::time::Instant::now();
                }
            };
            let mut sprites_us = 0;
            let mut hits = 0;
            let mut timing = |e: crate::game_data::timing::Event| {
                if e.block == "images.atlas_imports"
                    && let Some(details) = &e.details
                {
                    hits = details["hits"].as_u64().unwrap();
                }
                if e.block == "images.sprite_package" && e.event == "block_finished" {
                    sprites_us += e.duration_us.unwrap();
                }
            };
            let started = std::time::Instant::now();
            let summary = extract_with_atlas_cache(
                &client.join("Aion2/Content/Paks"),
                Path::new("resources/game-data/steam-26581260.usmap"),
                material[..32].try_into().unwrap(),
                &output,
                &mut Control::new(&cancel, &mut progress).with_timing(&mut timing),
                cache,
            )
            .unwrap();
            eprintln!(
                "Sprite atlas_cache={cache}: total {:.6}s, sprite stage {:.6}s, summary {summary}",
                started.elapsed().as_secs_f64(),
                sprites_us as f64 / 1e6
            );
            assert!(summary["sprites"].as_u64().unwrap() > 1000);
            eprintln!("Atlas reuse hits: {hits}");
            if cache {
                assert!(hits > 1000);
            } else {
                assert_eq!(hits, 0);
            }
            let files = snapshot(&output);
            if let Some((expected_summary, expected_files)) = &baseline {
                assert_eq!(&summary, expected_summary);
                assert_eq!(
                    &files, expected_files,
                    "PNG bytes, metadata, aliases or error order changed"
                );
                eprintln!(
                    "Verified {} identical files with and without atlas import reuse",
                    files.len()
                );
            } else {
                baseline = Some((summary, files));
            }
            fs::remove_dir_all(&output).unwrap();
        }
    }

    #[test]
    fn image_references_reject_windows_and_unix_traversal() {
        for path in [
            "../escape",
            "/absolute",
            "a/../escape",
            "a\\escape",
            "C:/escape",
            "a//b",
            "a/./b",
        ] {
            assert!(safe_reference(path).is_err(), "{path}");
        }
        assert!(safe_reference("Skill/ICON_ACTIVE_SKILL_001").is_ok());
        assert!(object_package("/Game/UI/Icon.Icon").is_ok());
        assert!(object_package("/Game/../Icon.Icon").is_err());
        assert!(object_package("/Engine/Icon.Icon").is_err());
    }

    #[test]
    #[ignore = "requires the supplied client, completed images and fresh AETHERIS_TEST_IMAGES output"]
    fn real_direct_skill_textures_without_table_bindings() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let output = PathBuf::from(std::env::var_os("AETHERIS_TEST_IMAGES").unwrap());
        fs::create_dir(&output).unwrap();
        let material = include_bytes!("../../../resources/game-data/steam-26581260.reader");
        let provider = Provider::open(
            &root.join("Aion2/Content/Paks"),
            material[..32].try_into().unwrap(),
        )
        .unwrap();
        let mapping = Mapping::parse(include_bytes!(
            "../../../resources/game-data/steam-26581260.usmap"
        ))
        .unwrap();
        let declared = bindings(&provider, &mapping)
            .unwrap()
            .iter()
            .map(|b| b.key.to_lowercase())
            .collect();
        let mut images = Images {
            extractor: Extractor {
                provider: &provider,
                mapping: &mapping,
                blueprints: BTreeMap::new(),
                images: BTreeMap::new(),
                output: &output,
                total: 0,
            },
            objects: BTreeMap::new(),
            results: BTreeMap::new(),
            sprites: BTreeMap::new(),
            atlases: BTreeMap::new(),
            atlas_imports: Some(BTreeMap::new()),
            atlas_import_hits: 0,
            atlas_bytes: 0,
            written_bytes: 0,
        };
        let cancel = std::sync::atomic::AtomicBool::new(false);
        images
            .direct_skills(&declared, &mut Control::new(&cancel, &mut |_| {}))
            .unwrap();
        assert!(output.join("Skill/ICON_CO_SKILL_004.png").is_file());
        assert!(output.join("Skill/ICON_Abnormal_Slow.png").is_file());
        eprintln!(
            "Direct skill textures: {} images, {} bytes",
            images.results.len(),
            images.written_bytes
        );
        fs::write(
            output.join("extraction.json"),
            serde_json::to_vec(&json!({"results": images.results.values().collect::<Vec<_>>()}))
                .unwrap(),
        )
        .unwrap();
    }

    #[test]
    #[ignore = "requires the supplied client and a fresh AETHERIS_TEST_IMAGES output"]
    fn real_sprite_and_background_smoke() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let output = PathBuf::from(std::env::var_os("AETHERIS_TEST_IMAGES").unwrap());
        fs::create_dir(&output).unwrap();
        let material = include_bytes!("../../../resources/game-data/steam-26581260.reader");
        let provider = Provider::open(
            &root.join("Aion2/Content/Paks"),
            material[..32].try_into().unwrap(),
        )
        .unwrap();
        let mapping = Mapping::parse(include_bytes!(
            "../../../resources/game-data/steam-26581260.usmap"
        ))
        .unwrap();
        let mut images = Images {
            extractor: Extractor {
                provider: &provider,
                mapping: &mapping,
                blueprints: BTreeMap::new(),
                images: BTreeMap::new(),
                output: &output,
                total: 0,
            },
            objects: BTreeMap::new(),
            results: BTreeMap::new(),
            sprites: BTreeMap::new(),
            atlases: BTreeMap::new(),
            atlas_imports: Some(BTreeMap::new()),
            atlas_import_hits: 0,
            atlas_bytes: 0,
            written_bytes: 0,
        };
        for object in [
            "/Game/UI/Resource/Sprite/Common/Common_Empty_Sprite.Common_Empty_Sprite",
            "/Game/UI/Resource/Sprite/Common/UT_Common_Icon_Conqueror_Illusion_Sprite.UT_Common_Icon_Conqueror_Illusion_Sprite",
            "/Game/UI/Resource/Texture/ETC/UT_ItemTooltipGrade_Rare.UT_ItemTooltipGrade_Rare",
            "/Game/UI/Resource/Texture/ETC/UT_SlotGrade_Rare.UT_SlotGrade_Rare",
        ] {
            let image = images
                .image(
                    object,
                    &mut Control::new(&std::sync::atomic::AtomicBool::new(false), &mut |_| {}),
                )
                .unwrap();
            eprintln!("{object}: {}x{}", image["width"], image["height"]);
            if let Some(reference) = std::env::var_os("AETHERIS_IMAGE_REFERENCE") {
                let file = format!("{}.png", image["reference"].as_str().unwrap());
                let expected = image::load_from_memory(
                    &fs::read(PathBuf::from(reference).join(&file)).unwrap(),
                )
                .unwrap()
                .into_rgba8();
                let actual = image::load_from_memory(&fs::read(output.join(&file)).unwrap())
                    .unwrap()
                    .into_rgba8();
                assert_eq!(expected.dimensions(), actual.dimensions(), "{file}");
                if file.starts_with("UI/Sprite/") {
                    assert!(
                        expected
                            .pixels()
                            .zip(actual.pixels())
                            .all(|(a, b)| a[3] == b[3]
                                && (0..3).all(|c| if a[3] == 255 {
                                    a[c] == b[c]
                                } else {
                                    (i32::from(a[c]) * i32::from(a[3])
                                        - i32::from(b[c]) * i32::from(b[3]))
                                    .abs()
                                        <= 255
                                })),
                        "different rendered sprite pixels in {file}"
                    );
                } else {
                    assert!(expected == actual, "different pixels in {file}");
                }
            }
        }
    }

    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT and fresh AETHERIS_TEST_IMAGES output"]
    fn real_client_images_extract_without_external_runtime() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let output = PathBuf::from(std::env::var_os("AETHERIS_TEST_IMAGES").unwrap());
        let material = include_bytes!("../../../resources/game-data/steam-26581260.reader");
        let cancel = std::sync::atomic::AtomicBool::new(false);
        let mut last = std::time::Instant::now();
        let mut progress = |p: crate::game_data::reader::Progress| {
            if last.elapsed().as_secs() >= 10 {
                eprintln!(
                    "{}/{} · {}",
                    p.completed,
                    p.total,
                    p.path.as_deref().unwrap_or("")
                );
                last = std::time::Instant::now();
            }
        };
        let summary = extract(
            &root.join("Aion2/Content/Paks"),
            Path::new("resources/game-data/steam-26581260.usmap"),
            material[..32].try_into().unwrap(),
            &output,
            &mut Control::new(&cancel, &mut progress),
        )
        .unwrap();
        eprintln!("Image summary: {summary}");
        assert!(summary["images"].as_u64().unwrap() > 1000);
        assert!(summary["sprites"].as_u64().unwrap() > 1000);
    }

    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT pointing to the supplied Steam client"]
    fn real_image_tables_resolve_declared_objects() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let material = include_bytes!("../../../resources/game-data/steam-26581260.reader");
        let provider = Provider::open(
            &root.join("Aion2/Content/Paks"),
            material[..32].try_into().unwrap(),
        )
        .unwrap();
        let mapping = Mapping::parse(include_bytes!(
            "../../../resources/game-data/steam-26581260.usmap"
        ))
        .unwrap();
        let bindings = bindings(&provider, &mapping).unwrap();
        assert!(bindings.len() > 1000);
        for table in TABLES {
            let rows = bindings
                .iter()
                .filter(|b| b.table == table)
                .collect::<Vec<_>>();
            eprintln!(
                "{table}: {} bindings; {} -> {}",
                rows.len(),
                rows[0].key,
                rows[0].object
            );
        }
    }
}
