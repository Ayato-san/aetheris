//! Compiled bootstrap for the client already validated by #41–43. Players do
//! not supply maintainer profiles. Bootstrap keys are candidates, authenticated
//! against the selected archives by the reader; new builds can reuse verified table formats.
use super::*;
use crate::game_data::{
    reader::Control,
    schema_set::{Entry, InputStage, Prepared, SchemaSet},
    usmap::Mapping,
};
const BUILD: &str = "26581260";
const MATERIAL: &[u8; 64] = include_bytes!("../../resources/game-data/steam-26581260.reader");
const MAPPING: &[u8] = include_bytes!("../../resources/game-data/steam-26581260.usmap");
const SCHEMA: &[u8] =
    include_bytes!("../../resources/game-data/steam-26581260-global.schemas.json");
const MAPPING_27056241: &[u8] = include_bytes!("../../resources/game-data/steam-27056241.usmap");
const SCHEMA_27056241: &[u8] =
    include_bytes!("../../resources/game-data/steam-27056241-global.schemas.json");

const SCHEMA_27137957: &[u8] =
    include_bytes!("../../resources/game-data/steam-27137957-global.schemas.json");

pub(super) fn schema_revision() -> String {
    let mut hash = Sha256::new();
    hash.update(b"local-format-selection-v1");
    hash.update(SCHEMA);
    hash.update(SCHEMA_27056241);
    hash.update(SCHEMA_27137957);
    hex::encode(hash.finalize())
}

pub(super) fn keys(build: &str) -> Result<([u8; 32], [u8; 32])> {
    if build.is_empty() || !build.bytes().all(|b| b.is_ascii_digit()) {
        return Err("La version Steam du client n’est pas identifiée.".into());
    }
    Ok((
        MATERIAL[..32].try_into().unwrap(),
        MATERIAL[32..].try_into().unwrap(),
    ))
}
pub(super) fn schemas(
    store: &Path,
    client: &ClientIdentity,
) -> Result<Option<(PathBuf, PathBuf, SchemaSet)>> {
    let (schema_bytes, mapping_bytes) = match client.version.as_str() {
        BUILD => (SCHEMA, MAPPING),
        "27056241" => (SCHEMA_27056241, MAPPING_27056241),
        "27137957" => (SCHEMA_27137957, MAPPING_27056241),
        _ => return Ok(None),
    };
    let set = SchemaSet::parse(schema_bytes)?;
    if set.require_client(client).is_err() {
        return Ok(None);
    }
    if hex::encode(Sha256::digest(mapping_bytes)) != set.mapping_sha256 {
        return Err("Integrated mapping checksum mismatch".into());
    }
    // Builds can share a mapping while declaring different paths and identities.
    Ok(Some(materialize(store, set, schema_bytes, mapping_bytes)?))
}

/// Match a new Steam build to an existing reviewed format. This only selects
/// the contract; export still validates all the tables it consumes.
pub(super) fn schemas_from_format(
    store: &Path,
    client: &ClientIdentity,
    prepared: &Prepared,
    control: &Control<'_>,
) -> Result<(PathBuf, PathBuf, SchemaSet)> {
    let app_version = prepared
        .report
        .app_version
        .as_ref()
        .ok_or("AppVersion absente des données lues.")?;
    let contracts = [
        (SCHEMA_27137957, MAPPING_27056241),
        (SCHEMA_27056241, MAPPING_27056241),
        (SCHEMA, MAPPING),
    ];
    let mut matched = Vec::new();
    let mut rejected = Vec::new();
    for (schema_bytes, mapping_bytes) in contracts {
        control.check()?;
        let set = SchemaSet::parse(schema_bytes)?;
        if !set
            .compatible_clients
            .iter()
            .any(|c| c.region == client.region)
        {
            continue;
        }
        let result = check_anchors(&set, mapping_bytes, prepared, control);
        control.check()?;
        if let Err(error) = result {
            rejected.push(format!("{} : {error}", set.id));
            continue;
        }
        matched.push((set, mapping_bytes));
    }
    let Some((first, _)) = matched.first() else {
        return Err(if rejected.is_empty() {
            format!(
                "Aucun format pris en charge pour la distribution {}.",
                client.region
            )
        } else {
            format!(
                "Format des tables non pris en charge : {}",
                rejected.join(" ; ")
            )
        }
        .into());
    };
    if matched
        .iter()
        .any(|(set, _)| set.mapping_sha256 != first.mapping_sha256)
    {
        let mut distinguished = Vec::new();
        for (set, bytes) in matched {
            if matches_discriminator(&set, bytes, prepared, control)? {
                distinguished.push((set, bytes));
            }
        }
        match distinguished.first() {
            Some((first, _)) if distinguished.iter().all(|(set, _)| set.mapping_sha256 == first.mapping_sha256) => {
                matched = distinguished;
            }
            _ => return Err(
                "Les tables Item et Skill reconnaissent plusieurs mappings. BMShopGoods.dat et InputEvent.dat ne permettent pas de les départager.".into()
            ),
        }
    }
    // With equivalent mappings, prefer the observed AppVersion. A tied
    // candidate keeps the most recent reviewed contract (iteration order).
    let selected = matched
        .iter()
        .position(|(set, _)| set.app_version.as_ref() == Some(app_version))
        .unwrap_or(0);
    let (mut set, mapping_bytes) = matched.swap_remove(selected);
    set.compatible_clients.push(client.clone());
    set.app_version = Some(app_version.clone());
    let schema_bytes = serde_json::to_vec(&set)?;
    materialize(store, set, &schema_bytes, mapping_bytes)
}

fn check_anchors(
    set: &SchemaSet,
    mapping_bytes: &[u8],
    prepared: &Prepared,
    control: &Control<'_>,
) -> Result<()> {
    let item = set
        .entries
        .iter()
        .find_map(|(path, entry)| match entry {
            Entry::Table { row_struct, .. } if row_struct == "ItemTableItem" => {
                path.strip_suffix("/Item.dat")
            }
            _ => None,
        })
        .ok_or("Table de référence Item absente du contrat.")?;
    let mapping = Mapping::parse(mapping_bytes)?;
    for (name, structure) in [("Item", "ItemTableItem"), ("Skill", "SkillTableItem")] {
        control.check()?;
        let path = format!("{item}/{name}.dat");
        if !matches!(set.entries.get(&path), Some(Entry::Table { row_struct, .. }) if row_struct == structure)
        {
            return Err(format!("{path} : contrat de la table absent ou incompatible.").into());
        }
        check_table(set, &mapping, prepared, &path)?;
    }
    Ok(())
}

fn matches_discriminator(
    set: &SchemaSet,
    mapping_bytes: &[u8],
    prepared: &Prepared,
    control: &Control<'_>,
) -> Result<bool> {
    // These two tables changed layout between the embedded 2.0.11 and
    // 2.0.14 mappings while Item and Skill stayed compatible with both.
    let mapping = Mapping::parse(mapping_bytes)?;
    for path in set.entries.keys().filter(|path| {
        path.ends_with("/Table/BMShopGoods.dat") || path.ends_with("/Table/InputEvent.dat")
    }) {
        control.check()?;
        if check_table(set, &mapping, prepared, path).is_ok() {
            return Ok(true);
        }
    }
    Ok(false)
}

fn check_table(set: &SchemaSet, mapping: &Mapping, prepared: &Prepared, path: &str) -> Result<()> {
    prepared
        .read(path, true)
        .and_then(|bytes| set.decode(mapping, path, InputStage::Decrypted, &bytes, None))
        .map_err(|error| format!("{path} : {error}"))?;
    Ok(())
}

fn materialize(
    store: &Path,
    set: SchemaSet,
    schema_bytes: &[u8],
    mapping_bytes: &[u8],
) -> Result<(PathBuf, PathBuf, SchemaSet)> {
    let path = store
        .join("reader")
        .join(&set.mapping_sha256)
        .join(hex::encode(Sha256::digest(schema_bytes)));
    std::fs::create_dir_all(&path)?;
    fn ensure(path: &Path, bytes: &[u8]) -> Result<()> {
        if std::fs::metadata(path)
            .ok()
            .is_none_or(|m| m.len() != bytes.len() as u64)
            || std::fs::read(path).ok().as_deref() != Some(bytes)
        {
            crate::engine_ini::storage::atomic_replace(path, bytes, None)?;
        }
        Ok(())
    }
    let schema = path.join("schemas.json");
    let mapping = path.join("mapping.usmap");
    ensure(&schema, schema_bytes)?;
    ensure(&mapping, mapping_bytes)?;
    Ok((schema, mapping, set))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn automatic_resources_are_complete_and_version_scoped() {
        assert!(keys(BUILD).is_ok());
        assert!(keys("other").is_err());
        let root =
            std::env::temp_dir().join(format!("aetheris-bootstrap-{}", disk::random().unwrap()));
        let client = ClientIdentity {
            version: BUILD.into(),
            region: "global".into(),
        };
        let (schema, mapping, set) = schemas(&root, &client).unwrap().unwrap();
        assert_eq!(
            hex::encode(Sha256::digest(std::fs::read(mapping).unwrap())),
            set.mapping_sha256
        );
        assert!(schema.is_file());
        assert!(
            schemas(
                &root,
                &ClientIdentity {
                    version: "other".into(),
                    region: "global".into()
                }
            )
            .unwrap()
            .is_none()
        );
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn new_build_selects_its_own_mapping_without_expanding_the_old_contract() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-current-bootstrap-{}",
            disk::random().unwrap()
        ));
        let client = ClientIdentity {
            version: "27056241".into(),
            region: "global".into(),
        };
        let (_, mapping, set) = schemas(&root, &client).unwrap().unwrap();
        assert_eq!(std::fs::read(mapping).unwrap(), MAPPING_27056241);
        assert_eq!(set.app_version.as_deref(), Some("2.0.14"));
        assert!(
            set.require_client(&ClientIdentity {
                version: BUILD.into(),
                ..client.clone()
            })
            .is_err()
        );
        assert!(
            schemas(
                &root,
                &ClientIdentity {
                    region: "other".into(),
                    ..client
                }
            )
            .unwrap()
            .is_none()
        );
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    fn livecopy_build_uses_the_verified_global_contract() {
        let root =
            std::env::temp_dir().join(format!("aetheris-livecopy-{}", disk::random().unwrap()));
        let client = ClientIdentity {
            version: "27137957".into(),
            region: "global".into(),
        };
        let (schema, mapping, set) = schemas(&root, &client).unwrap().unwrap();
        assert_eq!(std::fs::read(mapping).unwrap(), MAPPING_27056241);
        assert!(set.require_client(&client).is_ok());
        let before = std::fs::read(&schema).unwrap();
        let (previous_schema, _, _) = schemas(
            &root,
            &ClientIdentity {
                version: "27056241".into(),
                ..client.clone()
            },
        )
        .unwrap()
        .unwrap();
        assert_ne!(schema, previous_schema);
        assert_eq!(std::fs::read(&schema).unwrap(), before);
        assert!(
            schemas(
                &root,
                &ClientIdentity {
                    version: "27137958".into(),
                    ..client.clone()
                }
            )
            .unwrap()
            .is_none()
        );
        assert!(
            schemas(
                &root,
                &ClientIdentity {
                    region: "other".into(),
                    ..client
                }
            )
            .unwrap()
            .is_none()
        );
        let _ = std::fs::remove_dir_all(root);
    }
    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT with the locally supplied client archives"]
    fn bundled_inputs_mount_client_without_profile() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let paks = disk::paks(&root).unwrap();
        let (key, _) = keys(BUILD).unwrap();
        let mut files = std::fs::read_dir(paks)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pak")))
            .collect::<Vec<_>>();
        use std::io::{Read, Seek, SeekFrom};
        let mut hashes = std::collections::BTreeSet::new();
        files.retain(|p| {
            let mut f = std::fs::File::open(p).unwrap();
            if f.metadata().unwrap().len() < 221 {
                return false;
            }
            f.seek(SeekFrom::End(-221)).unwrap();
            let mut tail = [0; 221];
            f.read_exact(&mut tail).unwrap();
            tail[16] == 1 && hashes.insert(tail[41..61].to_vec())
        });
        files.sort_by_key(|p| std::fs::metadata(p).unwrap().len());
        assert!(
            files.len() >= 2,
            "Need independently hashed encrypted indices"
        );
        for path in files.iter().take(3) {
            crate::game_data::archives::Pak::open(path, Some(key)).unwrap();
        }
    }
    #[test]
    #[ignore = "full local extraction; requires AETHERIS_TEST_CLIENT, AETHERIS_TEST_MANIFEST and AETHERIS_TEST_STORE"]
    fn copied_client_builds_without_a_json_profile() {
        use crate::game_data::reader::Control;
        use std::sync::atomic::AtomicBool;
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap())
            .canonicalize()
            .unwrap();
        let manifest = PathBuf::from(std::env::var_os("AETHERIS_TEST_MANIFEST").unwrap());
        let store = PathBuf::from(std::env::var_os("AETHERIS_TEST_STORE").unwrap());
        std::fs::create_dir_all(&store).unwrap();
        let mut i = Installation {
            id: key(&root),
            root,
            stamp: String::new(),
            profile: None,
            manifest: Some(manifest),
            client: None,
            consent: Consent::Accepted,
            consent_stamp: None,
            catalogue: None,
            failure: None,
            report: None,
            waiting_schema: false,
            attempted_schema: None,
        };
        i.stamp = disk::stamp_installation(&i).unwrap();
        let cancel = AtomicBool::new(false);
        let mut last = std::time::Instant::now();
        let mut progress = |p: crate::game_data::reader::Progress| {
            if last.elapsed() > std::time::Duration::from_secs(15) {
                eprintln!("{:?} {}/{}", p.phase, p.completed, p.total);
                last = std::time::Instant::now();
            }
        };
        let built = disk::build(
            &store,
            &i,
            &disk::random().unwrap(),
            &mut Control::new(&cancel, &mut progress),
        )
        .unwrap_or_else(|e| {
            panic!(
                "{} {} (report {})",
                e.failure.kind.label(),
                e.failure.detail,
                e.report.display()
            )
        });
        assert_eq!(built.client.version, BUILD);
        assert!(!built.catalogue.stale);
        assert!(built.catalogue.path.is_file());
        let db = rusqlite::Connection::open(&built.catalogue.path).unwrap();
        let count: i64 = db
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
            .unwrap();
        assert!(count > 0);
        eprintln!(
            "Catalogue built without a profile: {} items, {}",
            count,
            built.catalogue.path.display()
        );
    }
}
