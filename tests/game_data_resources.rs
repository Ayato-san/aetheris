use aetheris::game_data::{
    ClientIdentity,
    resources::{self, Kind, Manifest, Resource},
    schema::{Field, Kind as FieldKind, Schema},
};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!("aetheris-resources-{}", hex::encode(random)));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn client() -> ClientIdentity {
    ClientIdentity {
        version: "synthetic-1".into(),
        region: "test".into(),
    }
}
fn key() -> SigningKey {
    SigningKey::from_bytes(&[7; 32])
}
fn fixture(root: &Fixture, revision: u64) -> Manifest {
    let schema = Schema {
        id: "synthetic".into(),
        compatible_clients: vec![client()],
        table_version: 0,
        column_hashes: vec!["h1".into()],
        fields: vec![Field {
            name: "Unknown1".into(),
            kind: FieldKind::U32,
        }],
    };
    let bytes = serde_json::to_vec(&schema).unwrap();
    fs::create_dir_all(root.0.join("schemas")).unwrap();
    fs::write(root.0.join("schemas/test.json"), &bytes).unwrap();
    let manifest = Manifest {
        format: 1,
        revision,
        compatible_clients: vec![client()],
        files: vec![Resource {
            path: "schemas/test.json".into(),
            sha256: hex::encode(Sha256::digest(&bytes)),
            size: bytes.len() as u64,
            kind: Kind::Schema,
        }],
    };
    sign(root, &manifest);
    manifest
}
fn sign(root: &Fixture, manifest: &Manifest) {
    let bytes = serde_json::to_vec(manifest).unwrap();
    let signature = key().sign(&bytes);
    fs::write(root.0.join("resources.json"), bytes).unwrap();
    fs::write(root.0.join("resources.sig"), signature.to_bytes()).unwrap();
}

#[test]
fn signed_resource_installation_and_offline_reuse_need_no_game_files() {
    let source = Fixture::new();
    let store = Fixture::new();
    fixture(&source, 1);
    let bundle =
        resources::install(&source.0, &store.0, &client(), &key().verifying_key()).unwrap();
    assert_eq!(bundle.manifest.revision, 1);
    drop(source); // unavailable remote/source directory has no bearing on offline use
    let active = resources::active(&store.0, &key().verifying_key())
        .unwrap()
        .unwrap();
    assert_eq!(active.directory, bundle.directory);
    assert!(active.directory.join("schemas/test.json").exists());
}

#[test]
fn corrupt_incompatible_unavailable_and_replayed_updates_preserve_the_previous_bundle() {
    let source = Fixture::new();
    let update = Fixture::new();
    let store = Fixture::new();
    fixture(&source, 2);
    resources::install(&source.0, &store.0, &client(), &key().verifying_key()).unwrap();
    let previous = fs::read(store.0.join("active.json")).unwrap();
    let manifest = fixture(&update, 3);
    fs::write(update.0.join("resources.sig"), [0; 64]).unwrap();
    assert!(resources::install(&update.0, &store.0, &client(), &key().verifying_key()).is_err());
    sign(&update, &manifest);
    fs::write(update.0.join("schemas/test.json"), b"corrupt").unwrap();
    assert!(resources::install(&update.0, &store.0, &client(), &key().verifying_key()).is_err());
    fixture(&update, 3);
    let incompatible = ClientIdentity {
        version: "synthetic-2".into(),
        region: "test".into(),
    };
    assert!(
        resources::install(&update.0, &store.0, &incompatible, &key().verifying_key()).is_err()
    );
    fixture(&update, 1);
    assert!(resources::install(&update.0, &store.0, &client(), &key().verifying_key()).is_err());
    assert!(
        resources::install(
            &update.0.join("missing"),
            &store.0,
            &client(),
            &key().verifying_key()
        )
        .is_err()
    );
    assert_eq!(fs::read(store.0.join("active.json")).unwrap(), previous);
    assert_eq!(
        resources::active(&store.0, &key().verifying_key())
            .unwrap()
            .unwrap()
            .manifest
            .revision,
        2
    );
}

#[test]
fn signed_paths_and_schema_compatibility_are_checked_before_activation() {
    let source = Fixture::new();
    let store = Fixture::new();
    let mut manifest = fixture(&source, 1);
    manifest.files[0].path = "../outside.json".into();
    sign(&source, &manifest);
    assert!(resources::install(&source.0, &store.0, &client(), &key().verifying_key()).is_err());
    let mut manifest = fixture(&source, 1);
    manifest.compatible_clients[0].version = "other".into();
    sign(&source, &manifest);
    assert!(
        resources::install(
            &source.0,
            &store.0,
            &manifest.compatible_clients[0],
            &key().verifying_key()
        )
        .is_err()
    );
    assert!(!store.0.join("active.json").exists());
}

#[test]
fn active_resource_tampering_is_detected_and_signatures_bind_the_revision() {
    let source = Fixture::new();
    let store = Fixture::new();
    fixture(&source, 1);
    let bundle =
        resources::install(&source.0, &store.0, &client(), &key().verifying_key()).unwrap();
    fs::write(bundle.directory.join("schemas/test.json"), b"modified").unwrap();
    assert!(resources::active(&store.0, &key().verifying_key()).is_err());
    fixture(&source, 2);
    resources::install(&source.0, &store.0, &client(), &key().verifying_key()).unwrap();
    assert_eq!(
        resources::active(&store.0, &key().verifying_key())
            .unwrap()
            .unwrap()
            .manifest
            .revision,
        2
    );
    let mut manifest = fixture(&source, 1);
    manifest.revision = 100;
    fs::write(
        source.0.join("resources.json"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    let fresh = Fixture::new();
    assert!(resources::install(&source.0, &fresh.0, &client(), &key().verifying_key()).is_err());
}

use aetheris::game_data::{
    reader::{Control, Phase},
    resources::{
        package,
        updates::{self, Fetch, State},
    },
};
use std::{
    collections::BTreeMap,
    io::{self, Read},
    sync::atomic::{AtomicBool, Ordering},
};

struct Remote {
    files: BTreeMap<String, Vec<u8>>,
    requests: Vec<String>,
}
impl Remote {
    fn from(source: &Fixture) -> Self {
        let manifest: Manifest =
            serde_json::from_slice(&fs::read(source.0.join("resources.json")).unwrap()).unwrap();
        let files = manifest
            .files
            .iter()
            .map(|f| f.path.clone())
            .chain(["resources.json".into(), "resources.sig".into()])
            .map(|name| {
                let bytes = fs::read(source.0.join(&name)).unwrap();
                (name, bytes)
            })
            .collect();
        Self {
            files,
            requests: vec![],
        }
    }
}
impl Fetch for Remote {
    fn open(&mut self, path: &str) -> aetheris::game_data::catalog::Result<Box<dyn Read>> {
        self.requests.push(path.into());
        self.files
            .get(path)
            .cloned()
            .map(|b| Box::new(io::Cursor::new(b)) as Box<dyn Read>)
            .ok_or_else(|| {
                io::Error::new(io::ErrorKind::NotConnected, "offline test transport").into()
            })
    }
}
fn refresh(store: &Fixture, remote: Option<&mut Remote>, now: u64, force: bool) -> updates::Report {
    let cancel = AtomicBool::new(false);
    let mut progress = |_| {};
    updates::refresh_with(
        &store.0,
        &client(),
        &key().verifying_key(),
        "https://resources.example/test/",
        remote.map(|r| r as &mut dyn Fetch),
        force,
        now,
        &mut Control::new(&cancel, &mut progress),
    )
    .unwrap()
}
#[test]
fn signed_downloads_bootstrap_offline_and_retry_without_requesting_unchanged_payloads() {
    let source = Fixture::new();
    let store = Fixture::new();
    fixture(&source, 1);
    let mut remote = Remote::from(&source);
    let report = refresh(&store, Some(&mut remote), 1000, false);
    assert_eq!(report.state, State::Updated);
    assert_eq!(report.revision, Some(1));
    assert_eq!(
        remote.requests,
        vec!["resources.json", "resources.sig", "schemas/test.json"]
    );
    drop(source);
    remote.files.clear();
    remote.requests.clear();
    let offline = refresh(&store, None, 1010, false);
    assert_eq!(offline.state, State::Offline);
    assert_eq!(offline.revision, Some(1));
    let deferred = refresh(&store, Some(&mut remote), 1010, false);
    assert_eq!(deferred.state, State::Deferred);
    assert!(remote.requests.is_empty());
    let failed = refresh(&store, Some(&mut remote), 5000, false);
    assert_eq!(failed.state, State::Unavailable);
    assert!(failed.error.is_some());
    assert_eq!(failed.revision, Some(1));
    remote.requests.clear();
    assert_eq!(
        refresh(&store, Some(&mut remote), 5010, false).state,
        State::Deferred
    );
    assert!(remote.requests.is_empty());
    let restored = Fixture::new();
    fixture(&restored, 1);
    remote = Remote::from(&restored);
    assert_eq!(
        refresh(&store, Some(&mut remote), 6000, false).state,
        State::Current
    );
    assert_eq!(remote.requests, vec!["resources.json", "resources.sig"]);
}
#[test]
fn unauthentic_incompatible_and_older_remote_manifests_are_rejected_before_payload_download() {
    let initial = Fixture::new();
    let update = Fixture::new();
    let store = Fixture::new();
    fixture(&initial, 2);
    resources::install(&initial.0, &store.0, &client(), &key().verifying_key()).unwrap();
    for case in ["signature", "client", "rollback", "revision_reuse"] {
        let mut m = fixture(
            &update,
            if case == "rollback" {
                1
            } else if case == "revision_reuse" {
                2
            } else {
                3
            },
        );
        if case == "client" {
            m.compatible_clients[0].region = "other".into();
            sign(&update, &m);
        }
        if case == "signature" {
            fs::write(update.0.join("resources.sig"), [0; 64]).unwrap();
        }
        if case == "revision_reuse" {
            m.files[0].sha256 = "0".repeat(64);
            sign(&update, &m);
        }
        let mut remote = Remote::from(&update);
        let r = refresh(&store, Some(&mut remote), 1000, true);
        assert_eq!(r.state, State::Unavailable, "{case}");
        assert_eq!(r.revision, Some(2));
        assert_eq!(
            remote.requests,
            vec!["resources.json", "resources.sig"],
            "{case}"
        );
    }
}
#[test]
fn truncated_oversized_corrupt_and_cancelled_downloads_keep_the_previous_bundle() {
    let initial = Fixture::new();
    let update = Fixture::new();
    let store = Fixture::new();
    fixture(&initial, 1);
    fixture(&update, 2);
    resources::install(&initial.0, &store.0, &client(), &key().verifying_key()).unwrap();
    let pointer = fs::read(store.0.join("active.json")).unwrap();
    for case in ["truncated", "oversized", "checksum"] {
        let mut remote = Remote::from(&update);
        let payload = remote.files.get_mut("schemas/test.json").unwrap();
        match case {
            "truncated" => {
                payload.pop();
            }
            "oversized" => payload.push(0),
            _ => payload[0] ^= 1,
        }
        assert_eq!(
            refresh(&store, Some(&mut remote), 1000, true).state,
            State::Unavailable
        );
        assert_eq!(fs::read(store.0.join("active.json")).unwrap(), pointer);
    }
    let cancel = AtomicBool::new(false);
    let mut progress = |p: aetheris::game_data::reader::Progress| {
        if p.phase == Phase::Download {
            cancel.store(true, Ordering::Release);
        }
    };
    assert!(
        updates::refresh_with(
            &store.0,
            &client(),
            &key().verifying_key(),
            "test",
            Some(&mut Remote::from(&update)),
            true,
            1000,
            &mut Control::new(&cancel, &mut progress)
        )
        .is_err()
    );
    assert_eq!(fs::read(store.0.join("active.json")).unwrap(), pointer);
    assert!(!fs::read_dir(&store.0).unwrap().any(|e| {
        e.unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".download-")
    }));
}
#[test]
fn channel_configuration_never_allows_http_credentials_or_query_redirection() {
    for url in [
        "http://example.org/",
        "https://user:pass@example.org/",
        "https://example.org/?redirect=x",
        "https://example.org/#x",
        "https://example.org/file",
    ] {
        assert!(updates::Https::new(url).is_err(), "{url}");
    }
    assert!(
        updates::Https::new(
            "https://github.com/Ayato-san/Aetheris/releases/download/game-data-global/"
        )
        .is_ok()
    );
}
#[test]
fn preparation_and_signing_recheck_reader_capabilities_and_payload_bytes() {
    let source = Fixture::new();
    let target = Fixture::new();
    fixture(&source, 1);
    let profile = source.0.join("reader.json");
    let mut declared = package::reader_profile();
    declared["cargo_lock_sha256"] = "0".repeat(64).into();
    fs::write(&profile, serde_json::to_vec(&declared).unwrap()).unwrap();
    let plan = package::Plan {
        revision: 1,
        compatible_clients: vec![client()],
        files: vec![
            package::Input {
                source: source.0.join("schemas/test.json"),
                path: "schema.json".into(),
                kind: Kind::Schema,
            },
            package::Input {
                source: profile,
                path: "reader.json".into(),
                kind: Kind::ReaderProfile,
            },
        ],
    };
    let bundle = target.0.join("bundle");
    package::prepare(&plan, &bundle).unwrap();
    assert!(!bundle.join("resources.sig").exists());
    package::sign(&bundle, &key()).unwrap();
    package::verify(&bundle, &key().verifying_key()).unwrap();
    let mut profile = package::reader_profile();
    profile["acl"] = true.into();
    fs::write(
        bundle.join("reader.json"),
        serde_json::to_vec(&profile).unwrap(),
    )
    .unwrap();
    assert!(package::sign(&bundle, &key()).is_err());
    // Even a correctly signed claim of a neighboring native capability is rejected.
    let mut manifest: Manifest =
        serde_json::from_slice(&fs::read(bundle.join("resources.json")).unwrap()).unwrap();
    let bytes = fs::read(bundle.join("reader.json")).unwrap();
    manifest.files[1].size = bytes.len() as u64;
    manifest.files[1].sha256 = hex::encode(Sha256::digest(bytes));
    let bytes = serde_json::to_vec(&manifest).unwrap();
    fs::write(bundle.join("resources.json"), &bytes).unwrap();
    fs::write(bundle.join("resources.sig"), key().sign(&bytes).to_bytes()).unwrap();
    assert!(package::verify(&bundle, &key().verifying_key()).is_err());
}
#[test]
fn reserved_manifest_names_and_file_directory_conflicts_are_refused() {
    let source = Fixture::new();
    let target = Fixture::new();
    for name in [
        "RESOURCES.JSON",
        "resources.SIG",
        "schema.json?redirect=x",
        "schema.json#x",
        "schema%2f.json",
        "CON.txt",
        "LPT1",
        "resources.json/file",
        "bad\nname",
    ] {
        let mut m = fixture(&source, 1);
        m.files[0].path = name.into();
        sign(&source, &m);
        assert!(
            resources::install(&source.0, &target.0, &client(), &key().verifying_key()).is_err(),
            "{name}"
        );
    }
    let mut m = fixture(&source, 1);
    let mut child = m.files[0].clone();
    child.path.push_str("/child");
    m.files.push(child);
    sign(&source, &m);
    assert!(resources::install(&source.0, &target.0, &client(), &key().verifying_key()).is_err());
}

fn product(source: &Fixture, version: &str) -> PathBuf {
    let path = source.0.join(format!("{version}.sqlite"));
    let db = rusqlite::Connection::open(&path).unwrap();
    for schema in [
        include_str!("../src/game_data/items.sql"),
        include_str!("../src/game_data/skills.sql"),
        include_str!("../src/game_data/catalogue.sql"),
        include_str!("../src/game_data/catalogue_projection.sql"),
        include_str!("../src/game_data/crafting_quests.sql"),
        include_str!("../src/game_data/achievements.sql"),
        include_str!("../src/game_data/companions.sql"),
        include_str!("../src/game_data/daevanion.sql"),
        include_str!("../src/game_data/world.sql"),
    ] {
        db.execute_batch(schema).unwrap();
    }
    db.execute("INSERT INTO client_version VALUES(1,?1)", [version])
        .unwrap();
    let mapping = "1".repeat(64);
    db.execute("INSERT INTO catalogue_manifest VALUES(1,1,'fr-FR','steam',?1,'test','reader','test','verified')",[&mapping]).unwrap();
    let proof =
        serde_json::json!({"client":{"version":version,"region":"test"},"mapping_sha256":mapping});
    db.execute(
        "INSERT INTO catalogue_coverage VALUES('pipeline.schema_set','verified',?1)",
        [proof.to_string()],
    )
    .unwrap();
    db.execute_batch("INSERT INTO item_families VALUES(1,'test');INSERT INTO item_categories VALUES(1,1,'test');INSERT INTO rarities VALUES(1,'Rare','Rare');INSERT INTO sell_currencies VALUES(1,'Gold','Gold');INSERT INTO items VALUES(42,1,1,NULL,1,1,NULL,'Test item','Objet test','Source {marker}','Source {marker}',1,25,NULL,NULL)").unwrap();
    path
}
#[test]
fn product_catalogue_bootstraps_without_client_files_and_selects_only_its_own_client() {
    let source = Fixture::new();
    let target = Fixture::new();
    let store = Fixture::new();
    let path = product(&source, "synthetic-1");
    let other = product(&source, "synthetic-2");
    let mut clients = vec![client()];
    let mut second = client();
    second.version = "synthetic-2".into();
    clients.push(second.clone());
    let plan = package::Plan {
        revision: 1,
        compatible_clients: clients,
        files: vec![
            package::Input {
                source: path,
                path: "data.sqlite".into(),
                kind: Kind::Catalogue,
            },
            package::Input {
                source: other,
                path: "other.sqlite".into(),
                kind: Kind::Catalogue,
            },
        ],
    };
    let directory = target.0.join("bundle");
    package::prepare(&plan, &directory).unwrap();
    package::sign(&directory, &key()).unwrap();
    let installed =
        resources::install(&directory, &store.0, &client(), &key().verifying_key()).unwrap();
    assert!(
        installed
            .catalogue(&client())
            .unwrap()
            .ends_with("data.sqlite")
    );
    assert!(
        installed
            .catalogue(&second)
            .unwrap()
            .ends_with("other.sqlite")
    );
    drop(source);
    drop(target);
    let offline = refresh(&store, None, 0, false);
    assert!(offline.catalogue.is_some());
    let db = rusqlite::Connection::open_with_flags(
        offline.catalogue.unwrap(),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )
    .unwrap();
    assert_eq!(
        db.query_row("select name_localized from items where id=42", [], |r| {
            r.get::<_, String>(0)
        })
        .unwrap(),
        "Objet test"
    );
}
#[test]
fn product_integrity_identity_schema_and_pipeline_evidence_are_required() {
    for failure in [
        "unknown_region",
        "wrong_identity",
        "wrong_format",
        "missing_table",
        "schema_columns",
        "foreign_keys",
        "pipeline",
    ] {
        let source = Fixture::new();
        let target = Fixture::new();
        let path = product(&source, "synthetic-1");
        let db = rusqlite::Connection::open(&path).unwrap();
        let sql = match failure {
            "unknown_region" => "UPDATE catalogue_manifest SET region_state='unknown'",
            "wrong_identity" => "UPDATE catalogue_manifest SET region='other'",
            "wrong_format" => "PRAGMA user_version=999",
            "missing_table" => "DROP TABLE items",
            "schema_columns" => "ALTER TABLE skills ADD COLUMN unexpected TEXT",
            "foreign_keys" => "PRAGMA foreign_keys=OFF;UPDATE items SET category_id=999",
            _ => "UPDATE catalogue_coverage SET state='not_researched'",
        };
        db.execute_batch(sql).unwrap();
        drop(db);
        let plan = package::Plan {
            revision: 1,
            compatible_clients: vec![client()],
            files: vec![package::Input {
                source: path,
                path: "data.sqlite".into(),
                kind: Kind::Catalogue,
            }],
        };
        assert!(
            package::prepare(&plan, &target.0.join("bundle")).is_err(),
            "{failure}"
        );
        assert!(!target.0.join("bundle").exists());
    }
}

#[test]
fn reviewed_archive_roundtrip_is_bounded_and_rejects_extra_entries_or_wrong_hash() {
    let source = Fixture::new();
    let target = Fixture::new();
    fixture(&source, 1);
    let archive = target.0.join("reviewed.zip");
    package::archive(&source.0, &archive).unwrap();
    let hash = aetheris::companion::manifest::hash(&archive).unwrap();
    assert!(package::stage(&archive, &"0".repeat(64), &target.0.join("wrong")).is_err());
    let stage = target.0.join("staged");
    package::stage(&archive, &hash, &stage).unwrap();
    package::sign(&stage, &key()).unwrap();
    package::verify(&stage, &key().verifying_key()).unwrap();
    let bad = target.0.join("bad.zip");
    let mut zip = zip::ZipWriter::new(fs::File::create(&bad).unwrap());
    zip.start_file("resources.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    use std::io::Write;
    zip.write_all(&fs::read(source.0.join("resources.json")).unwrap())
        .unwrap();
    zip.start_file("../../outside", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"unlisted").unwrap();
    zip.finish().unwrap();
    let hash = aetheris::companion::manifest::hash(&bad).unwrap();
    assert!(package::stage(&bad, &hash, &target.0.join("bad-stage")).is_err());
    assert!(!target.0.join("bad-stage").exists());
}

#[test]
fn rollback_guard_binds_previous_signed_metadata_to_the_active_pointer() {
    let old = Fixture::new();
    let current = Fixture::new();
    let next = Fixture::new();
    let store = Fixture::new();
    fixture(&old, 1);
    fixture(&current, 3);
    fixture(&next, 2);
    let bundle =
        resources::install(&current.0, &store.0, &client(), &key().verifying_key()).unwrap();
    for name in ["resources.json", "resources.sig"] {
        fs::copy(old.0.join(name), bundle.directory.join(name)).unwrap();
    }
    assert!(resources::install(&next.0, &store.0, &client(), &key().verifying_key()).is_err());
}
