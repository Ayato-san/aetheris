//! Complete catalogue export. Legacy projections remain usable as independent
//! diagnostics; this coordinator owns evidence, coverage and build comparisons.
use super::{
    assets::Localization,
    binary::invalid,
    catalog::Result,
    discovery, items, skills,
    usmap::{Mapping, TableProbe},
};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::{Path, PathBuf},
};
#[path = "achievements.rs"]
mod achievements;
#[cfg(test)]
#[path = "achievements_tests.rs"]
mod achievements_tests;
#[path = "catalogue_projection.rs"]
mod catalogue_projection;
#[path = "target_changes.rs"]
mod changes;
#[path = "companions.rs"]
mod companions;
#[cfg(test)]
#[path = "companions_tests.rs"]
mod companions_tests;
#[path = "crafting_quests.rs"]
mod crafting_quests;
#[path = "daevanion.rs"]
mod daevanion;
#[cfg(test)]
#[path = "daevanion_tests.rs"]
mod daevanion_tests;
#[path = "dungeon_rewards.rs"]
mod dungeon_rewards;
#[path = "catalogue_evidence.rs"]
pub mod evidence;
#[path = "target_loot_changes.rs"]
pub(super) mod loot_changes;
#[path = "item_obtaining.rs"]
mod obtaining;
#[path = "catalogue_pipeline.rs"]
pub mod pipeline;
#[path = "target_projection.rs"]
mod projection;
#[path = "item_relations.rs"]
mod relations;
#[cfg(test)]
#[path = "target_export_tests.rs"]
mod tests;
#[path = "world.rs"]
mod world;
#[path = "world_images.rs"]
mod world_images;
#[cfg(test)]
#[path = "world_tests.rs"]
mod world_tests;

pub(super) fn read(path: &Path) -> Result<Vec<u8>> {
    read_bounded(path, 512 * 1024 * 1024)
}
const STATEMENT_CACHE_CAPACITY: usize = 128;
const CATALOGUE_LIMIT: usize = 2 * 1024 * 1024 * 1024;
fn read_database(path: &Path) -> Result<Vec<u8>> {
    // The combined SQLite includes all source families, icons and projections.
    // Its bound is separate from the individual untrusted input table bound.
    read_bounded(path, CATALOGUE_LIMIT)
}
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid(format!("catalogue file exceeds {limit} byte limit")).into());
    }
    Ok(bytes)
}

fn hash(bytes: &[u8]) -> String {
    hex::encode(Sha256::digest(bytes))
}
// Reader/model revisions are independent of the game build and Git metadata.
pub(super) fn reader_revision() -> String {
    let mut sha = Sha256::new();
    for source in [
        include_str!("target_export.rs"),
        include_str!("catalogue_pipeline.rs"),
        include_str!("catalogue_evidence.rs"),
        include_str!("target_projection.rs"),
        include_str!("item_obtaining.rs"),
        include_str!("item_relations.rs"),
        include_str!("dungeon_rewards.rs"),
        include_str!("target_changes.rs"),
        include_str!("target_loot_changes.rs"),
        include_str!("crafting_quests.rs"),
        include_str!("crafting_quests.sql"),
        include_str!("catalogue_projection.rs"),
        include_str!("catalogue_projection.sql"),
        include_str!("achievements.rs"),
        include_str!("achievements.sql"),
        include_str!("companions.rs"),
        include_str!("companions.sql"),
        include_str!("daevanion.rs"),
        include_str!("daevanion.sql"),
        include_str!("world.rs"),
        include_str!("world.sql"),
        include_str!("world_images.rs"),
        include_str!("map_textures.rs"),
        include_str!("map_textures/package.rs"),
        include_str!("map_textures/properties.rs"),
        include_str!("map_textures/pixels.rs"),
        include_str!("map_textures/png.rs"),
        include_str!("map_resources.rs"),
        include_str!("daevanion_graph.rs"),
        include_str!("catalogue.sql"),
        include_str!("items.rs"),
        include_str!("items.sql"),
        include_str!("skill_projection.rs"),
        include_str!("skill_versions.rs"),
        include_str!("skills.sql"),
        include_str!("usmap.rs"),
        include_str!("schema.rs"),
    ] {
        sha.update((source.len() as u64).to_le_bytes());
        sha.update(source.as_bytes());
    }
    hex::encode(sha.finalize())
}
pub(super) fn number(row: &Value, field: &str) -> Option<i64> {
    row[field].as_i64().or_else(|| row[field]["Value"].as_i64())
}
pub(super) fn string(v: &Value) -> Option<&str> {
    v.as_str().filter(|s| !s.is_empty() && *s != "None")
}
pub(super) fn text(l: &Localization, key: Option<&str>) -> Option<String> {
    key.and_then(|k| {
        l.entries
            .get(k)
            .or_else(|| l.entries.get(&format!("String_{k}_body")))
    })
    .cloned()
}
pub(super) fn coverage(
    db: &Connection,
    subject: &str,
    state: &str,
    diagnostic: &str,
) -> Result<()> {
    db.prepare_cached("INSERT OR REPLACE INTO catalogue_coverage VALUES(?1,?2,?3)")?
        .execute(params![subject, state, diagnostic])?;
    Ok(())
}
pub(super) fn dictionary(db: &Connection, table: &str, code: &str) -> Result<i64> {
    if let Some(id) = db
        .prepare_cached(&format!("SELECT id FROM {table} WHERE code=?1"))?
        .query_row([code], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    let id: i64 = db
        .prepare_cached(&format!("SELECT COALESCE(MAX(id),0)+1 FROM {table}"))?
        .query_row([], |r| r.get(0))?;
    db.prepare_cached(&format!("INSERT INTO {table}(id,code) VALUES(?1,?2)"))?
        .execute(params![id, code])?;
    Ok(id)
}
pub(super) fn version(db: &Connection, build: &str) -> Result<i64> {
    if let Some(id) = db
        .prepare_cached("SELECT id FROM client_version WHERE steam_build=?1")?
        .query_row([build], |r| r.get(0))
        .optional()?
    {
        return Ok(id);
    }
    let id: i64 = db
        .prepare_cached("SELECT COALESCE(MAX(id),0)+1 FROM client_version")?
        .query_row([], |r| r.get(0))?;
    db.prepare_cached("INSERT INTO client_version VALUES(?1,?2)")?
        .execute(params![id, build])?;
    Ok(id)
}

pub(super) fn check_build_order(previous: &str, current: &str) -> Result<()> {
    if previous.parse::<u64>()? > current.parse::<u64>()? {
        return Err(invalid(format!(
            "Le manifeste Steam sélectionné indique le build {current}, antérieur au build {previous} déjà présent dans le catalogue. Sélectionnez le manifeste de la bibliothèque Steam source."
        )).into());
    }
    Ok(())
}

#[derive(Debug, Serialize, Default)]
pub struct Summary {
    pub output: PathBuf,
    pub steam_build: String,
    pub locale: String,
    pub items: usize,
    pub skills: usize,
    pub abnormals: usize,
    pub recipes: usize,
    pub quests: usize,
    pub achievements: usize,
    pub titles: usize,
    pub passes: usize,
    pub supply_requests: usize,
    pub seasons: usize,
    pub journals: usize,
    pub pets: usize,
    pub wings: usize,
    pub skins: usize,
    pub skin_sets: usize,
    pub daevanion_boards: usize,
    pub daevanion_nodes: usize,
    pub world_maps: usize,
    pub world_npcs: usize,
    pub world_map_assets: usize,
    pub world_spawners: usize,
    pub world_map_levels: usize,
    pub world_map_textures: usize,
    pub sources: usize,
    pub initial: usize,
    pub added: usize,
    pub modified: usize,
    pub deleted: usize,
    pub unchanged: usize,
    pub comparison_impossible: usize,
    pub coverage: BTreeMap<String, (String, String)>,
}
struct Temporary(PathBuf);
impl Drop for Temporary {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn should_compact(pages: u64, free: u64, page_size: u64) -> bool {
    // Export builds a fresh database. Rewriting gigabytes of live image BLOBs
    // is only worthwhile if entire unused pages occupy a substantial fraction.
    pages.saturating_mul(page_size) > CATALOGUE_LIMIT as u64
        || free.saturating_mul(page_size) >= 32 * 1024 * 1024 && free >= pages.div_ceil(10)
}

fn compact(db: &Connection, control: &mut super::reader::Control<'_>) -> Result<()> {
    control.measure("catalogue.compaction", None, 1, |control| -> Result<()> {
        control.check()?;
        let pages: u64 = db.pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))? as u64;
        let free: u64 =
            db.pragma_query_value(None, "freelist_count", |r| r.get::<_, i64>(0))? as u64;
        let page_size: u64 =
            db.pragma_query_value(None, "page_size", |r| r.get::<_, i64>(0))? as u64;
        let before = pages.saturating_mul(page_size);
        let performed = should_compact(pages, free, page_size);
        let mut metrics = serde_json::json!({
            "state": "decided", "performed": performed,
            "before_bytes": before, "page_count": pages, "page_size": page_size,
            "free_pages": free, "free_bytes": free.saturating_mul(page_size),
            "minimum_free_bytes": 32 * 1024 * 1024, "minimum_free_percent": 10,
            "catalogue_limit_bytes": CATALOGUE_LIMIT,
            "reason": if before > CATALOGUE_LIMIT as u64 { "catalogue_size_limit" }
                else if performed { "substantial_free_pages" } else { "insufficient_free_pages" }
        });
        control.metrics("catalogue.compaction", metrics.clone());
        if performed {
            control.measure("catalogue.vacuum", None, 1, |_| db.execute_batch("VACUUM"))?;
        }
        let after_pages: u64 =
            db.pragma_query_value(None, "page_count", |r| r.get::<_, i64>(0))? as u64;
        let after = after_pages.saturating_mul(page_size);
        metrics["state"] = "complete".into();
        metrics["after_bytes"] = after.into();
        metrics["reclaimed_bytes"] = before.saturating_sub(after).into();
        control.metrics("catalogue.compaction", metrics);
        control.check()?;
        Ok(())
    })
}

/// The directory must contain decrypted table payloads, not encrypted DATs.
/// Optional image_directory supplies already extracted PNG/WebP/JPEG files;
/// absence of such images is reported rather than synthesized.
#[allow(clippy::too_many_arguments)]
pub fn export(
    mapping_path: &Path,
    directory: &Path,
    english_path: &Path,
    localized_path: &Path,
    manifest: &Path,
    output: &Path,
    locale: &str,
    image_directory: Option<&Path>,
) -> Result<Summary> {
    let cancel = std::sync::atomic::AtomicBool::new(false);
    let mut progress = |_| {};
    export_inner(
        mapping_path,
        directory,
        english_path,
        localized_path,
        manifest,
        output,
        locale,
        image_directory,
        None,
        &mut super::reader::Control::new(&cancel, &mut progress),
    )
}

#[allow(clippy::too_many_arguments)]
fn export_inner(
    mapping_path: &Path,
    directory: &Path,
    english_path: &Path,
    localized_path: &Path,
    manifest: &Path,
    output: &Path,
    locale: &str,
    image_directory: Option<&Path>,
    validated: Option<&pipeline::Context>,
    control: &mut super::reader::Control<'_>,
) -> Result<Summary> {
    control.check()?;
    let original = output.exists().then(|| read_database(output)).transpose()?;
    let previous = if output.exists() {
        Some(Connection::open_with_flags(
            output,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
        )?)
    } else {
        None
    };
    if let Some(db) = &previous {
        if db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? != 0x41454954
            || !matches!(
                db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))?,
                18
            )
        {
            return Err(invalid("unsupported catalogue database").into());
        }
        control.measure("catalogue.previous_validation", None, 1, |control| {
            previous_integrity(db, original.as_deref().unwrap(), control)
        })?;
    }
    let steam = discovery::steam_manifest(manifest)?;
    let build = steam.build_id.parse::<u64>()?;
    if let Some(context) = validated
        && context.steam_installation != steam.installed_fingerprint()?
    {
        return Err(invalid("Steam installation changed after contract selection").into());
    }
    if steam.app_id != "3393110" || build == 0 {
        return Err(invalid("expected identified AION 2 client").into());
    }
    if let Some(db) = &previous {
        for b in db
            .prepare("SELECT steam_build FROM client_version")?
            .query_map([], |r| r.get::<_, String>(0))?
        {
            check_build_order(&b?, &steam.build_id)?;
        }
    }
    let mut inputs = BTreeMap::new();
    for p in [mapping_path, english_path, localized_path, manifest] {
        inputs.insert(p.to_owned(), hash(&read(p)?));
    }
    if let Some(destination) = output.exists().then(|| output.canonicalize()).transpose()?
        && inputs
            .keys()
            .any(|p| p.canonicalize().is_ok_and(|p| p == destination))
    {
        return Err(invalid("catalogue cannot replace an input").into());
    }
    let mapping = Mapping::parse(&read(mapping_path)?)?;
    let mut batch = if let Some(context) = validated {
        let mut batch = BTreeMap::new();
        for (index, (name, structure)) in skills::TABLES.iter().enumerate() {
            control.emit(
                super::reader::Phase::Decode,
                index,
                skills::TABLES.len(),
                Some(name),
            )?;
            let bytes = read(&directory.join(format!("{name}.bin")))?;
            batch.insert(
                (*name).into(),
                control.measure("catalogue.decode_table", Some(name), 1, |_| {
                    context.table(&mapping, name, structure, &bytes)
                })?,
            );
        }
        skills::check_relations(&batch)?;
        batch
    } else {
        skills::probe(&mapping, directory)?.tables
    };
    let item_path = directory.join("Item.bin");
    let bytes = read(&item_path)?;
    batch.insert(
        "Item".into(),
        control.measure(
            "catalogue.decode_table",
            Some("Item"),
            1,
            |_| -> Result<TableProbe> {
                if let Some(context) = validated {
                    context.table(&mapping, "Item", "ItemTableItem", &bytes)
                } else {
                    mapping
                        .probe_table("ItemTableItem", &bytes)
                        .map_err(Into::into)
                }
            },
        )?,
    );
    let mut errors: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut candidates: BTreeSet<String> = [
        "BoxReward",
        "RewardItem",
        "RewardPackageItem",
        "EnumString",
        "StatCorrectionNumber",
        "UIIcon",
        "CurrencyInfo",
        "Enchant",
        "EnchantEffect",
        "ExceedEnchant",
        "AdditionalStat",
        "ArcanaEnchant",
        "ArcanaEnchantEffectMainStat",
        "ArcanaEnchantEffectSubstat",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    candidates.extend(crafting_quests::SOURCES.iter().map(|s| (*s).to_owned()));
    candidates.extend(achievements::SOURCES.iter().map(|s| (*s).to_owned()));
    candidates.extend(companions::SOURCES.iter().map(|s| (*s).to_owned()));
    candidates.extend(daevanion::SOURCES.iter().map(|s| (*s).to_owned()));
    candidates.extend(world::SOURCES.iter().map(|s| (*s).to_owned()));
    for entry in fs::read_dir(directory)? {
        let path = entry?.path();
        if path.extension().and_then(|s| s.to_str()) == Some("bin")
            && let Some(stem) = path.file_stem().and_then(|s| s.to_str())
            && (stem.starts_with("Item") || obtaining::is_source(stem))
        {
            candidates.insert(stem.into());
        }
    }
    for name in candidates {
        control.check()?;
        if batch.contains_key(&name) {
            continue;
        }
        let path = directory.join(format!("{name}.bin"));
        match read(&path) {
            Ok(bytes) => {
                inputs.insert(path, hash(&bytes));
                let decoded = control.measure("catalogue.decode_table", Some(&name), 1, |_| {
                    if let Some(context) = validated {
                        context.table(&mapping, &name, &obtaining::structure(&name), &bytes)
                    } else {
                        mapping
                            .probe_table(&obtaining::structure(&name), &bytes)
                            .map_err(Into::into)
                    }
                });
                match decoded {
                    Ok(table) => {
                        batch.insert(name, table);
                    }
                    Err(e) => {
                        errors.insert(name, ("failed".into(), e.to_string()));
                    }
                }
            }
            Err(e) => {
                let expected = validated.is_some_and(|c| c.expected_or_failed(&name));
                errors.insert(
                    name,
                    (
                        if path.exists() || expected {
                            "failed"
                        } else {
                            "not_found"
                        }
                        .into(),
                        e.to_string(),
                    ),
                );
            }
        }
    }
    let data_directory = directory
        .parent()
        .ok_or_else(|| invalid("table directory requires Data parent"))?;
    let map_resources = control.measure(
        "catalogue.map_resources",
        data_directory.to_str(),
        1,
        |_| super::map_resources::read(data_directory, &mapping, &hash(&read(mapping_path)?)),
    )?;
    let map_files = map_resources.files;
    inputs.extend(map_resources.inputs);
    batch.extend(map_resources.tables);
    errors.extend(map_resources.errors);
    if let Some(table) = control.measure("catalogue.map_images", None, 1, |_| {
        world_images::read_manifest(image_directory, &hash(&read(mapping_path)?), &mut inputs)
    })? {
        batch.insert(world_images::SOURCE.into(), table);
    }
    if let Some(context) = validated {
        context.verify_resources(&batch)?;
    }
    if batch.values().map(|t| t.payload_bytes).sum::<usize>() > 512 * 1024 * 1024
        || batch.values().map(|t| t.layout.rows.len()).sum::<usize>() > 1_000_000
    {
        return Err(invalid("catalogue batch exceeds its byte/row bounds").into());
    }
    for (name, table) in &batch {
        if name == world_images::SOURCE {
            continue;
        }
        inputs.insert(
            if super::map_resources::is_source(name) {
                data_directory.join(format!("{name}.bin"))
            } else {
                directory.join(format!("{name}.bin"))
            },
            table.payload_sha256.clone(),
        );
    }
    if let Some(destination) = output.exists().then(|| output.canonicalize()).transpose()?
        && inputs
            .keys()
            .any(|p| p.canonicalize().is_ok_and(|p| p == destination))
    {
        return Err(invalid("catalogue cannot replace a source table").into());
    }
    if let Some(context) = validated {
        inputs.extend(context.inputs.clone());
    }
    control.check()?;
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    let temporary = Temporary(parent.join(format!(".catalogue-{}", hex::encode(random))));
    fs::create_dir(&temporary.0)?;
    let item_probe = temporary.0.join("Item.json");
    fs::write(&item_probe, serde_json::to_vec(&batch["Item"])?)?;
    let staged = temporary.0.join("data.sqlite");
    control.emit(super::reader::Phase::Normalize, 0, 17, Some("items"))?;
    control.measure(
        "catalogue.items",
        None,
        batch["Item"].layout.rows.len() as u64,
        |_| {
            items::export_with_versions(
                &item_probe,
                english_path,
                localized_path,
                locale,
                manifest,
                &staged,
                previous.as_ref(),
            )
        },
    )?;
    let en: Localization = serde_json::from_slice(&read(english_path)?)?;
    let localized: Localization = serde_json::from_slice(&read(localized_path)?)?;
    let mut db = Connection::open(&staged)?;
    db.set_prepared_statement_cache_capacity(STATEMENT_CACHE_CAPACITY);
    control.metrics(
        "catalogue.statements",
        serde_json::json!({
            "cache_capacity": STATEMENT_CACHE_CAPACITY,
            "policy": "connection_local_lru"
        }),
    );
    db.execute_batch("PRAGMA foreign_keys=OFF")?;
    let tx = db.transaction()?;
    tx.execute_batch(include_str!("catalogue.sql"))?;
    tx.execute_batch(include_str!("catalogue_projection.sql"))?;
    tx.execute_batch(include_str!("crafting_quests.sql"))?;
    tx.execute_batch(include_str!("achievements.sql"))?;
    tx.execute_batch(include_str!("companions.sql"))?;
    tx.execute_batch(include_str!("daevanion.sql"))?;
    tx.execute_batch(include_str!("world.sql"))?;
    let current = version(&tx, &steam.build_id)?;
    tx.execute(
        "INSERT INTO catalogue_manifest VALUES(1,?1,?2,?3,?4,?5,?6,NULL,'unknown')",
        params![
            current,
            locale,
            steam.sha256,
            hash(&read(mapping_path)?),
            env!("CARGO_PKG_VERSION"),
            reader_revision()
        ],
    )?;
    if let Some(context) = validated {
        tx.execute(
            "UPDATE catalogue_manifest SET region=?1,region_state='verified' WHERE id=1",
            [&context.client.region],
        )?;
    }
    control.check()?;
    control.emit(super::reader::Phase::Normalize, 1, 17, Some("skills"))?;
    control.measure("catalogue.skills", None, 1, |_| {
        super::skill_database::write(&tx, &batch, &en, &localized, current)
    })?;
    let mut summary = Summary {
        output: output.to_owned(),
        steam_build: steam.build_id,
        locale: locale.into(),
        ..Summary::default()
    };
    // Preserve the evidence of optional sources which failed this time. Their old
    // build remains explicit. Product rows from failed auxiliary families are not
    // silently treated as an empty current source.
    let mut retained = BTreeSet::new();
    for (name, (state, error)) in errors {
        if let Some(old) = &previous
            && old
                .prepare("SELECT 1 FROM sqlite_schema WHERE name='catalogue_sources'")?
                .exists([])?
        {
            let record=old.query_row("SELECT v.steam_build,s.mapping_sha256,s.payload_sha256,s.row_struct,s.compatibility_verified,s.row_count,s.decoded_lz4 FROM catalogue_sources s JOIN client_version v ON v.id=s.build_id WHERE s.name=?1",[&name],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,String>(3)?,r.get::<_,bool>(4)?,r.get::<_,i64>(5)?,r.get::<_,Vec<u8>>(6)?))).optional()?;
            if let Some((build, mapping, payload, structure, compatible, count, data)) = record {
                if let Some(context) = validated {
                    context.check_retained(old, &build, &mapping, compatible)?;
                }
                let old_version = version(&tx, &build)?;
                let rows = decode_rows(&data)?;
                batch.insert(
                    name.clone(),
                    TableProbe {
                        mapping_sha256: mapping.clone(),
                        mapping_version: 0,
                        mapping_ambiguous_structures: BTreeSet::new(),
                        row_struct: structure.clone(),
                        payload_sha256: payload.clone(),
                        payload_bytes: 0,
                        layout: super::schema::LayoutProbe {
                            compatibility_verified: compatible,
                            table_version: 13,
                            column_hashes: vec![],
                            rows,
                        },
                    },
                );
                tx.execute(
                    "INSERT INTO catalogue_sources VALUES(?1,?2,?3,?4,?5,?6,'retained',?7,?8)",
                    params![
                        name,
                        old_version,
                        mapping,
                        payload,
                        structure,
                        compatible,
                        count,
                        data
                    ],
                )?;
                retained.insert(name.clone());
                coverage(
                    &tx,
                    &name,
                    "partial",
                    &format!("retained build {build}; current source: {error}"),
                )?;
                continue;
            }
        }
        coverage(&tx, &name, &state, &error)?;
    }
    for (name, table) in &batch {
        if retained.contains(name) {
            continue;
        }
        control.measure("catalogue.persist_source_rows", Some(name), table.layout.rows.len() as u64, |_| -> Result<()> {
        let compressed = lz4_flex::compress_prepend_size(&serde_json::to_vec(&table.layout.rows)?);
        tx.execute(
            "INSERT INTO catalogue_sources VALUES(?1,?2,?3,?4,?5,?6,'decoded',?7,?8)",
            params![
                name,
                current,
                table.mapping_sha256,
                table.payload_sha256,
                table.row_struct,
                table.layout.compatibility_verified,
                table.layout.rows.len() as i64,
                compressed
            ],
        )?;
        coverage(
            &tx,
            name,
            "uninterpreted",
            "structurally decoded; complete source retained; semantic interpretation is field-specific",
        )?;
        Ok(())
        })?;
    }
    if !retained.is_empty()
        && let Some(old) = &previous
    {
        for (name, table) in &batch {
            if retained.contains(name) {
                continue;
            }
            let prior: Option<String> = old
                .query_row(
                    "SELECT payload_sha256 FROM catalogue_sources WHERE name=?1",
                    [name],
                    |r| r.get(0),
                )
                .optional()?;
            if prior
                .as_deref()
                .is_some_and(|sha| sha != table.payload_sha256)
            {
                return Err(invalid(format!("cannot combine changed {name} with retained sources; previous catalogue preserved")).into());
            }
        }
    }
    loot_changes::prepare(&tx, previous.as_ref(), &batch, current)?;
    control.check()?;
    control.emit(
        super::reader::Phase::Normalize,
        2,
        17,
        Some("item and effect relations"),
    )?;
    control.measure("catalogue.item_effect_relations", None, 1, |control| {
        projection::write(&tx, &batch, &en, &localized, image_directory, control)
    })?;
    control.measure("catalogue.evidence", None, 1, |_| {
        evidence::write(&tx, &batch)
    })?;
    control.check()?;
    control.check()?;
    control.emit(
        super::reader::Phase::Normalize,
        3,
        17,
        Some("crafting_quests"),
    )?;
    control.measure("catalogue.crafting_quests", None, 1, |_| {
        crafting_quests::write(&tx, &batch, &en, &localized, current)
    })?;
    control.check()?;
    control.emit(super::reader::Phase::Normalize, 4, 17, Some("achievements"))?;
    control.measure("catalogue.achievements", None, 1, |_| {
        achievements::write(&tx, &batch, &en, &localized, current, image_directory)
    })?;
    control.check()?;
    control.emit(super::reader::Phase::Normalize, 5, 17, Some("companions"))?;
    control.measure("catalogue.companions", None, 1, |_| {
        companions::write(&tx, &batch, &en, &localized, current, image_directory)
    })?;
    control.check()?;
    control.emit(super::reader::Phase::Normalize, 6, 17, Some("daevanion"))?;
    control.measure("catalogue.daevanion", None, 1, |_| {
        daevanion::write(&tx, &batch, &en, &localized, current, image_directory)
    })?;
    control.check()?;
    control.emit(super::reader::Phase::Normalize, 7, 17, Some("world"))?;
    control.measure("catalogue.world", None, 1, |control| {
        world::write(
            &tx,
            &batch,
            &en,
            &localized,
            current,
            image_directory,
            control,
        )
    })?;
    pipeline::retain_stat_labels(&tx, previous.as_ref(), locale)?;
    control.emit(super::reader::Phase::Normalize, 8, 17, Some("changes"))?;
    control.measure("catalogue.changes", None, 1, |control| {
        changes::record(
            &tx,
            previous.as_ref(),
            &batch,
            &retained,
            current,
            locale,
            &mut summary,
            &en,
            &localized,
            control,
        )
    })?;
    control.emit(super::reader::Phase::Normalize, 9, 17, Some("coverage"))?;
    control.measure("catalogue.coverage", None, batch.len() as u64, |_| {
        pipeline::coverage_report(&tx, validated, &batch)
    })?;
    control.emit(super::reader::Phase::Normalize, 10, 17, Some("commit"))?;
    tx.pragma_update(None, "user_version", 18)?;
    control.measure("catalogue.commit", None, 1, |_| tx.commit())?;
    db.execute_batch("PRAGMA foreign_keys=ON")?;
    control.emit(super::reader::Phase::Normalize, 11, 17, Some("compact"))?;
    compact(&db, control)?;
    integrity(&db, control, false)?;
    control.emit(super::reader::Phase::Normalize, 14, 17, Some("summary"))?;
    summary.items =
        db.query_row("SELECT count(*) FROM items", [], |r| r.get::<_, i64>(0))? as usize;
    summary.skills =
        db.query_row("SELECT count(*) FROM skills", [], |r| r.get::<_, i64>(0))? as usize;
    summary.abnormals = db.query_row("SELECT count(*) FROM skill_abnormals", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.sources = batch.len();
    summary.recipes =
        db.query_row("SELECT count(*) FROM recipes", [], |r| r.get::<_, i64>(0))? as usize;
    summary.quests =
        db.query_row("SELECT count(*) FROM quests", [], |r| r.get::<_, i64>(0))? as usize;
    summary.achievements = db.query_row("SELECT count(*) FROM achievements", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.titles =
        db.query_row("SELECT count(*) FROM titles", [], |r| r.get::<_, i64>(0))? as usize;
    summary.passes = db.query_row("SELECT count(*) FROM battle_passes", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.supply_requests = db.query_row("SELECT count(*) FROM supply_requests", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.seasons =
        db.query_row("SELECT count(*) FROM seasons", [], |r| r.get::<_, i64>(0))? as usize;
    summary.journals =
        db.query_row("SELECT count(*) FROM journals", [], |r| r.get::<_, i64>(0))? as usize;
    summary.pets = db.query_row("SELECT count(*) FROM pets", [], |r| r.get::<_, i64>(0))? as usize;
    summary.wings =
        db.query_row("SELECT count(*) FROM wings", [], |r| r.get::<_, i64>(0))? as usize;
    summary.skins =
        db.query_row("SELECT count(*) FROM skins", [], |r| r.get::<_, i64>(0))? as usize;
    summary.skin_sets =
        db.query_row("SELECT count(*) FROM skin_sets", [], |r| r.get::<_, i64>(0))? as usize;
    summary.coverage = db
        .prepare("SELECT subject,state,diagnostic FROM catalogue_coverage ORDER BY subject")?
        .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))?
        .collect::<rusqlite::Result<_>>()?;
    summary.daevanion_boards = db.query_row("SELECT count(*) FROM daevanion_boards", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.daevanion_nodes = db.query_row("SELECT count(*) FROM daevanion_nodes", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_maps = db.query_row("SELECT count(*) FROM world_maps", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_npcs = db.query_row("SELECT count(*) FROM world_npcs", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_map_assets = db.query_row("SELECT count(*) FROM world_map_assets", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_spawners = db.query_row("SELECT count(*) FROM world_spawners", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_map_levels = db.query_row("SELECT count(*) FROM world_map_levels", [], |r| {
        r.get::<_, i64>(0)
    })? as usize;
    summary.world_map_textures =
        db.query_row("SELECT count(*) FROM world_map_textures", [], |r| {
            r.get::<_, i64>(0)
        })? as usize;
    drop(db);
    drop(previous);
    if super::map_resources::paths(data_directory)? != map_files {
        return Err(invalid("map resource inventory changed during export").into());
    }
    let input_count = inputs.len();
    for (index, (path, expected)) in inputs.into_iter().enumerate() {
        control.emit(
            super::reader::Phase::Normalize,
            15,
            17,
            Some(&format!(
                "Vérification des sources : {}/{} · {}",
                index + 1,
                input_count,
                path.display()
            )),
        )?;
        if control.measure(
            "catalogue.verify_source_bytes",
            path.to_str(),
            fs::metadata(&path)?.len(),
            |_| -> Result<bool> {
                if let Some(context) = validated
                    && path == manifest
                {
                    return Ok(discovery::steam_manifest(&path)?.installed_fingerprint()?
                        != context.steam_installation);
                }
                Ok(hash(&read(&path)?) != expected)
            },
        )? {
            return Err(invalid(format!("catalogue source changed: {}", path.display())).into());
        }
    }
    if original.is_none() && output.exists() {
        return Err(invalid("catalogue appeared during export").into());
    }
    control.emit(
        super::reader::Phase::Normalize,
        16,
        17,
        Some("catalogue publication"),
    )?;
    control.measure("catalogue.publish", output.to_str(), 1, |_| -> Result<()> {
        crate::engine_ini::storage::atomic_replace(
            output,
            &read_database(&staged)?,
            original.as_deref(),
        )?;
        Ok(())
    })?;
    control.emit(
        super::reader::Phase::Normalize,
        17,
        17,
        Some("catalogue ready"),
    )?;
    Ok(summary)
}
fn previous_integrity(
    db: &Connection,
    original: &[u8],
    control: &mut super::reader::Control<'_>,
) -> Result<()> {
    let parents = [("catalogue_sources", "name"), ("catalogue_icons", "id")];
    let mut large_keys = Vec::new();
    for (table, key) in parents {
        let without_rowid = db
            .query_row(
                "SELECT wr FROM pragma_table_list WHERE schema='main' AND name=?1",
                [table],
                |r| r.get::<_, bool>(0),
            )
            .optional()?
            .unwrap_or(false);
        if without_rowid {
            large_keys.push((table, key));
        }
    }
    if large_keys.is_empty() {
        return integrity(db, control, true);
    }
    // Already-published catalogues are read-only. Validate an indexed disposable
    // snapshot when their old layout stores large BLOBs in the primary tree.
    // No schema or data in the published file is changed.
    control.emit(
        super::reader::Phase::Normalize,
        0,
        17,
        Some("Préparation du contrôle du précédent catalogue"),
    )?;
    let parent = Path::new(
        db.path()
            .ok_or_else(|| invalid("previous catalogue has no file"))?,
    )
    .parent()
    .unwrap();
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    let temporary = Temporary(parent.join(format!(".fk-{}", hex::encode(random))));
    fs::create_dir(&temporary.0)?;
    let path = temporary.0.join("check.sqlite");
    control.measure(
        "catalogue.previous_snapshot_bytes",
        path.to_str(),
        original.len() as u64,
        |_| fs::write(&path, original),
    )?;
    control.check()?;
    let snapshot = Connection::open(&path)?;
    for (table, key) in large_keys {
        control.measure("catalogue.previous_key_index", Some(table), 1, |_| {
            snapshot.execute_batch(&format!(
                "CREATE UNIQUE INDEX IF NOT EXISTS fk_check_{table} ON {table}({key})"
            ))
        })?;
        control.check()?;
    }
    integrity(&snapshot, control, true)
}

fn integrity(
    db: &Connection,
    control: &mut super::reader::Control<'_>,
    previous: bool,
) -> Result<()> {
    control.emit(
        super::reader::Phase::Normalize,
        if previous { 0 } else { 12 },
        17,
        Some(if previous {
            "previous catalogue integrity"
        } else {
            "catalogue integrity"
        }),
    )?;
    if control.measure("catalogue.integrity_check", None, 1, |_| {
        db.query_row("PRAGMA integrity_check", [], |r| r.get::<_, String>(0))
    })? != "ok"
    {
        return Err(invalid("invalid target catalogue integrity").into());
    }
    control.emit(
        super::reader::Phase::Normalize,
        if previous { 0 } else { 13 },
        17,
        Some(if previous {
            "previous catalogue foreign keys"
        } else {
            "catalogue foreign keys"
        }),
    )?;
    let tables = db.prepare("SELECT name FROM sqlite_schema WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut checked = Vec::new();
    for table in tables {
        control.check()?;
        let quoted = format!("\"{}\"", table.replace('"', "\"\""));
        if db
            .prepare(&format!("PRAGMA foreign_key_list({quoted})"))?
            .exists([])?
        {
            checked.push((table, quoted));
        }
    }
    for (index, (table, quoted)) in checked.iter().enumerate() {
        control.emit(
            super::reader::Phase::Normalize,
            if previous { 0 } else { 13 },
            17,
            Some(&format!(
                "{} · {table} ({}/{})",
                if previous {
                    "Clés étrangères du précédent catalogue"
                } else {
                    "Clés étrangères"
                },
                index + 1,
                checked.len()
            )),
        )?;
        if control.measure(
            "catalogue.foreign_keys_table",
            Some(table),
            1,
            |_| -> rusqlite::Result<bool> {
                db.prepare(&format!("PRAGMA foreign_key_check({quoted})"))?
                    .exists([])
            },
        )? {
            return Err(invalid(format!("invalid target catalogue foreign keys: {table}")).into());
        }
    }
    Ok(())
}
fn decode_rows(data: &[u8]) -> Result<Vec<Value>> {
    if data.len() < 4 || u32::from_le_bytes(data[..4].try_into()?) > 512 * 1024 * 1024 {
        return Err(invalid("oversized compressed source").into());
    }
    Ok(serde_json::from_slice(
        &lz4_flex::decompress_size_prepended(data)?,
    )?)
}
/// Read complete decoded source rows, including fields without an interpretation.
pub fn source_rows(db: &Connection, name: &str) -> Result<Vec<Value>> {
    let data: Vec<u8> = db.query_row(
        "SELECT decoded_lz4 FROM catalogue_sources WHERE name=?1",
        [name],
        |r| r.get(0),
    )?;
    decode_rows(&data)
}
/// Missing translation fallback is computed; originals remain unchanged.
pub fn localized_text(localized: Option<&str>, english: Option<&str>) -> (Option<String>, bool) {
    match localized {
        Some(s) => (Some(s.into()), false),
        None => (english.map(str::to_owned), english.is_some()),
    }
}
/// Three states, without expanding true and false into duplicate memberships.
pub fn item_permission(db: &Connection, item_id: i64, code: &str) -> Result<Option<bool>> {
    if db.prepare("SELECT 1 FROM item_flags p JOIN flags f ON f.id=p.flag_id WHERE p.item_id=?1 AND f.code=?2")?.exists(params![item_id,code])?{return Ok(Some(true));}
    if db.prepare("SELECT 1 FROM item_false_flags p JOIN flags f ON f.id=p.flag_id WHERE p.item_id=?1 AND f.code=?2")?.exists(params![item_id,code])?{return Ok(Some(false));}
    Ok(None)
}
