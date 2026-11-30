use super::*;
use crate::game_data::{
    assets::{DecodedAsset, Decryption},
    schema_set,
};
use std::sync::atomic::{AtomicBool, Ordering};

struct Fixture(PathBuf);
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn string(bytes: &mut Vec<u8>, value: &str) {
    bytes.extend((value.len() as i32 + 1).to_le_bytes());
    bytes.extend(value.as_bytes());
    bytes.push(0);
}
fn fixture() -> (Fixture, Request, Vec<u8>) {
    let mut random = [0; 16];
    getrandom::fill(&mut random).unwrap();
    let fixture = Fixture(std::env::temp_dir().join(format!(
        "aetheris-catalogue-pipeline-{}",
        hex::encode(random)
    )));
    fs::create_dir(&fixture.0).unwrap();
    let names = [
        "ItemTableItem",
        "ItemType",
        "EItemType",
        "ItemTableCurrencyInfo",
        "ItemTableEquipmentInfo",
        "ItemTableUsableInfo",
        "ItemTableMiscInfo",
    ];
    let mut raw = (names.len() as u32).to_le_bytes().to_vec();
    for name in names {
        raw.extend((name.len() as u16).to_le_bytes());
        raw.extend(name.as_bytes());
    }
    raw.extend(0u32.to_le_bytes());
    raw.extend(5u32.to_le_bytes());
    for name in [0u32, 3, 4, 5, 6] {
        raw.extend(name.to_le_bytes());
        raw.extend(u32::MAX.to_le_bytes());
        let count = u16::from(name == 0);
        raw.extend(count.to_le_bytes());
        raw.extend(count.to_le_bytes());
        if name == 0 {
            raw.extend(0u16.to_le_bytes());
            raw.push(1);
            raw.extend(1u32.to_le_bytes());
            raw.extend([26, 0]);
            raw.extend(2u32.to_le_bytes());
        }
    }
    let mut mapping_bytes = vec![0xc4, 0x30, 4, 0, 0, 0, 0, 0];
    mapping_bytes.extend((raw.len() as u32).to_le_bytes());
    mapping_bytes.extend((raw.len() as u32).to_le_bytes());
    mapping_bytes.extend(raw);
    let mapping = fixture.0.join("mapping.usmap");
    fs::write(&mapping, &mapping_bytes).unwrap();
    let mut payload = 13i32.to_le_bytes().to_vec();
    string(&mut payload, "type-column");
    payload.extend(1i32.to_le_bytes());
    string(&mut payload, "EItemType::Equip");
    let prefix = "AION2/Content/Data/Table";
    let prepared = fixture.0.join("prepared");
    fs::create_dir(&prepared).unwrap();
    let mut entries = BTreeMap::new();
    entries.insert(
        format!("{prefix}/Item.dat"),
        Entry::Table {
            row_struct: "ItemTableItem".into(),
            table_version: 13,
            column_hashes: vec!["type-column".into()],
        },
    );
    let mut files = vec![];
    let mut save = |path: String, family: &str, bytes: &[u8]| {
        let target = prepared.join(Path::new(&path).with_extension("bin"));
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
        files.push(DecodedAsset {
            path,
            source_sha256: hash(b"synthetic container"),
            output_sha256: hash(bytes),
            family: family.into(),
            bytes: bytes.len(),
        });
    };
    save(format!("{prefix}/Item.dat"), "table", &payload);
    for locale in ["en-US", "fr-FR"] {
        let path = format!("{prefix}/L10N/{locale}/L10NString.dat");
        let mut bytes = 1u32.to_le_bytes().to_vec();
        string(&mut bytes, "AION2");
        bytes.extend(0u32.to_le_bytes());
        save(path.clone(), "localization", &bytes);
        entries.insert(
            path,
            Entry::Localization {
                namespace: "AION2".into(),
                version: 1,
            },
        );
    }
    let report = Decryption {
        payload_stage: Some("decrypted".into()),
        protection: Some(schema_set::PROTECTION.into()),
        reader_revision: Some(schema_set::reader_revision()),
        app_version: Some("2.0.11".into()),
        files,
        errors: vec![],
    };
    fs::write(
        prepared.join("decryption.json"),
        serde_json::to_vec(&report).unwrap(),
    )
    .unwrap();
    let client = ClientIdentity {
        version: "1".into(),
        region: "synthetic".into(),
    };
    let set = SchemaSet {
        format: 1,
        id: "synthetic".into(),
        mapping_sha256: hash(&mapping_bytes),
        reader_revision: schema_set::reader_revision(),
        protection: schema_set::PROTECTION.into(),
        app_version: Some("2.0.11".into()),
        compatible_clients: vec![client.clone()],
        entries,
    };
    let schema_set = fixture.0.join("schema-set.json");
    fs::write(&schema_set, serde_json::to_vec(&set).unwrap()).unwrap();
    let steam_manifest = fixture.0.join("appmanifest.acf");
    fs::write(
        &steam_manifest,
        r#""AppState" {"appid" "3393110" "buildid" "1" "installdir" "AION2" "StateFlags" "4"}"#,
    )
    .unwrap();
    let request = Request {
        client,
        schema_set,
        mapping,
        prepared,
        steam_manifest,
        english: format!("{prefix}/L10N/en-US/L10NString.dat"),
        localized: format!("{prefix}/L10N/fr-FR/L10NString.dat"),
        locale: "fr-FR".into(),
        images: None,
    };
    (fixture, request, payload)
}

#[test]
fn client_bound_tables_preserve_values_and_check_prepared_provenance() {
    let (_fixture, request, payload) = fixture();
    let context = Context::open(&request).unwrap();
    let mapping = Mapping::parse(&fs::read(&request.mapping).unwrap()).unwrap();
    let table = context
        .table(&mapping, "Item", "ItemTableItem", &payload)
        .unwrap();
    assert!(table.layout.compatibility_verified);
    assert_eq!(table.layout.rows[0]["ItemType"], "EItemType::Equip");
    assert!(
        context
            .table(&mapping, "New", "ItemTableItem", &payload)
            .is_err()
    );
    assert!(
        context
            .table(&mapping, "Item", "WrongStructure", &payload)
            .is_err()
    );
    fs::write(context.directory.join("Item.bin"), b"changed").unwrap();
    assert!(
        context
            .table(&mapping, "Item", "ItemTableItem", &payload)
            .is_err()
    );
}

#[test]
fn request_paths_are_relative_to_the_request_and_missing_exports_are_errors() {
    let (fixture, request, _) = fixture();
    let mut relative = request.clone();
    relative.mapping = "mapping.usmap".into();
    relative.schema_set = "schema-set.json".into();
    relative.prepared = "prepared".into();
    relative.steam_manifest = "appmanifest.acf".into();
    let path = fixture.0.join("request.json");
    fs::write(&path, serde_json::to_vec(&relative).unwrap()).unwrap();
    let resolved = Request::load(&path).unwrap();
    assert_eq!(
        resolved.mapping.canonicalize().unwrap(),
        request.mapping.canonicalize().unwrap()
    );
    Context::open(&resolved).unwrap();
    fs::remove_file(
        request
            .prepared
            .join(Path::new(&request.localized).with_extension("bin")),
    )
    .unwrap();
    assert!(Context::open(&request).is_err());
}

#[test]
fn incompatible_identity_manifest_locale_and_unsafe_output_are_rejected() {
    let (fixture, request, _) = fixture();
    let mut wrong = request.clone();
    wrong.client.region = "other".into();
    assert!(Context::open(&wrong).is_err());
    let mut wrong = request.clone();
    wrong.locale = "de-DE".into();
    assert!(Context::open(&wrong).is_err());
    let cancel = AtomicBool::new(false);
    let mut progress = |_| {};
    let output = request.prepared.join("nested/data.sqlite");
    assert!(export(&request, &output, &mut Control::new(&cancel, &mut progress)).is_err());
    assert!(!output.parent().unwrap().exists());
    fs::write(
        &request.steam_manifest,
        r#""AppState" {"appid" "3393110" "buildid" "2" "installdir" "AION2" "StateFlags" "4"}"#,
    )
    .unwrap();
    assert!(Context::open(&request).is_err());
    assert!(fs::read_dir(&fixture.0).unwrap().all(|p| {
        !p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".catalogue-")
    }));
}

#[test]
fn cancellation_preserves_the_previous_database_and_cleans_preparation() {
    let (fixture, request, _) = fixture();
    let output = fixture.0.join("data.sqlite");
    let db = Connection::open(&output).unwrap();
    db.execute_batch("PRAGMA application_id=0x41454954; PRAGMA user_version=18; CREATE TABLE client_version(steam_build TEXT); INSERT INTO client_version VALUES('1');").unwrap();
    drop(db);
    let previous = fs::read(&output).unwrap();
    let cancel = AtomicBool::new(false);
    let mut progress = |p: crate::game_data::reader::Progress| {
        if p.phase == crate::game_data::reader::Phase::Decode {
            cancel.store(true, Ordering::Release);
        }
    };
    let error = export(&request, &output, &mut Control::new(&cancel, &mut progress)).unwrap_err();
    assert!(error.to_string().contains("cancelled"));
    assert_eq!(fs::read(&output).unwrap(), previous);
    assert!(fs::read_dir(&fixture.0).unwrap().all(|p| {
        !p.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".catalogue-")
    }));
}

#[test]
fn source_retention_requires_a_matching_verified_client_and_mapping() {
    let (_fixture, request, _) = fixture();
    let context = Context::open(&request).unwrap();
    let db = Connection::open_in_memory().unwrap();
    db.execute_batch("CREATE TABLE catalogue_manifest(id INTEGER,region TEXT,region_state TEXT); INSERT INTO catalogue_manifest VALUES(1,'synthetic','verified');").unwrap();
    context
        .check_retained(&db, "1", &context.set.mapping_sha256, true)
        .unwrap();
    assert!(
        context
            .check_retained(&db, "2", &context.set.mapping_sha256, true)
            .is_err()
    );
    assert!(context.check_retained(&db, "1", "wrong", true).is_err());
    assert!(
        context
            .check_retained(&db, "1", &context.set.mapping_sha256, false)
            .is_err()
    );
    db.execute("UPDATE catalogue_manifest SET region_state='unknown'", [])
        .unwrap();
    assert!(
        context
            .check_retained(&db, "1", &context.set.mapping_sha256, true)
            .is_err()
    );
}

#[test]
fn current_stat_translations_win_and_older_fallbacks_are_marked_as_uncertain() {
    let db = Connection::open_in_memory().unwrap();
    let old = Connection::open_in_memory().unwrap();
    for connection in [&db, &old] {
        connection.execute_batch("CREATE TABLE stats(code TEXT,name_en TEXT,name_localized TEXT); CREATE TABLE localization_language(id INTEGER,locale TEXT); INSERT INTO localization_language VALUES(1,'fr-FR'); CREATE TABLE catalogue_coverage(subject TEXT PRIMARY KEY,state TEXT,diagnostic TEXT);").unwrap();
    }
    db.execute_batch("INSERT INTO stats VALUES('A','Client name','Texte client'),('B',NULL,NULL);")
        .unwrap();
    old.execute_batch(
        "INSERT INTO stats VALUES('A','Old name','Ancien texte'),('B','Fallback','Repli');",
    )
    .unwrap();
    retain_stat_labels(&db, Some(&old), "fr-FR").unwrap();
    let current: (String, String) = db
        .query_row(
            "SELECT name_en,name_localized FROM stats WHERE code='A'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(current, ("Client name".into(), "Texte client".into()));
    let (state, diagnostic): (String, String) = db
        .query_row(
            "SELECT state,diagnostic FROM catalogue_coverage WHERE subject='stats.retained_labels'",
            [],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(state, "partial");
    assert_eq!(
        serde_json::from_str::<Value>(&diagnostic).unwrap()["codes"],
        serde_json::json!(["B"])
    );
    db.execute(
        "UPDATE stats SET name_en=NULL,name_localized=NULL WHERE code='B'",
        [],
    )
    .unwrap();
    retain_stat_labels(&db, Some(&old), "de-DE").unwrap();
    assert!(
        db.query_row(
            "SELECT name_localized IS NULL FROM stats WHERE code='B'",
            [],
            |r| r.get::<_, bool>(0)
        )
        .unwrap()
    );
}
