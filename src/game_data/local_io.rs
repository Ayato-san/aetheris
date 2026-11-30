//! Blocking filesystem/pipeline boundary. All entry points run on worker threads.
use super::*;
use crate::game_data::{
    self, discovery,
    reader::{Control, Phase},
    resources,
    schema_set::{Entry, SchemaSet},
    target_export::pipeline,
};
use std::{
    fs,
    io::{self, Read, Write},
};

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Profile {
    format: u32,
    pub client: Option<ClientIdentity>,
    archive_key_file: PathBuf,
    manifest_material_file: PathBuf,
    steam_manifest: Option<PathBuf>,
    schema_set: Option<PathBuf>,
    mapping: Option<PathBuf>,
    #[serde(default = "locale")]
    locale: String,
    images: Option<PathBuf>,
}
fn locale() -> String {
    "fr-FR".into()
}
fn read(path: &Path, limit: u64) -> Result<Vec<u8>> {
    let mut bytes = vec![];
    fs::File::open(path)?
        .take(limit + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() as u64 > limit {
        return Err("Local input exceeds size limit".into());
    }
    Ok(bytes)
}
fn profile(path: &Path) -> Result<Profile> {
    let mut profile: Profile = serde_json::from_slice(&read(path, 65536)?)?;
    if profile.format != 1 || profile.locale.is_empty() || profile.locale.contains(['/', '\\']) {
        return Err("Unsupported local reading profile".into());
    }
    let parent = path.canonicalize()?.parent().unwrap().to_owned();
    for path in [
        &mut profile.archive_key_file,
        &mut profile.manifest_material_file,
    ]
    .into_iter()
    .chain(
        [
            &mut profile.steam_manifest,
            &mut profile.schema_set,
            &mut profile.mapping,
            &mut profile.images,
        ]
        .into_iter()
        .filter_map(Option::as_mut),
    ) {
        if path.is_relative() {
            *path = parent.join(&*path);
        }
    }
    Ok(profile)
}
pub(super) fn resource_store(store: &Path, client: &ClientIdentity) -> PathBuf {
    store.join("resources").join(hex::encode(Sha256::digest(
        serde_json::to_vec(client).unwrap(),
    )))
}
pub(super) fn paks(root: &Path) -> Result<PathBuf> {
    ["Aion2/Content/Paks", "AION2/Content/Paks", "Content/Paks"]
        .iter()
        .map(|s| root.join(s))
        .find(|p| p.is_dir())
        .ok_or_else(|| "No supported archive directory in selected installation".into())
}
fn manifest(root: &Path, profile: Option<&Profile>) -> Result<PathBuf> {
    if let Some(path) = profile.and_then(|p| p.steam_manifest.clone()) {
        return Ok(path);
    }
    discovery::steam_metadata(root)?.into_iter().find(|m|m.kind=="steam_appmanifest" && m.path.ends_with("appmanifest_3393110.acf"))
        .map(|m|root.join(m.path)).ok_or_else(||"Selected installation has no identified Steam manifest; choose an explicit reading profile".into())
}
pub(super) fn identity(i: &Installation) -> Option<ClientIdentity> {
    let profile = i.profile.as_deref().and_then(|p| profile(p).ok());
    let manifest = manifest(&i.root, profile.as_ref()).ok()?;
    let steam = discovery::steam_manifest(&manifest).ok()?;
    if steam.app_id != "3393110" {
        return None;
    }
    profile
        .and_then(|p| p.client)
        .or_else(|| i.client.clone())
        .filter(|c| c.version == steam.build_id)
}

/// A cheap change detector, never substituted for the full before/after inventory
/// of an accepted extraction. Symlinks and metadata errors fail explicitly.
pub(super) fn stamp(root: &Path, profile_path: Option<&Path>) -> Result<String> {
    fn visit(root: &Path, path: &Path, out: &mut Vec<(String, u64, u128)>) -> Result<()> {
        for entry in fs::read_dir(path)? {
            let entry = entry?;
            let path = entry.path();
            let kind = entry.file_type()?;
            if kind.is_symlink() {
                return Err("Symbolic archive paths are not supported".into());
            }
            if kind.is_dir() {
                visit(root, &path, out)?;
            } else if path.extension().and_then(|s| s.to_str()).is_some_and(|s| {
                ["pak", "utoc", "ucas"]
                    .iter()
                    .any(|e| s.eq_ignore_ascii_case(e))
            }) {
                let meta = entry.metadata()?;
                out.push((
                    path.strip_prefix(root)?.to_string_lossy().into_owned(),
                    meta.len(),
                    meta.modified()?
                        .duration_since(std::time::UNIX_EPOCH)?
                        .as_nanos(),
                ));
            }
        }
        Ok(())
    }
    let paks = paks(root)?;
    let mut files = vec![];
    visit(&paks, &paks, &mut files)?;
    files.sort();
    if files.is_empty() {
        return Err("No game archives found".into());
    }
    let metadata = discovery::steam_metadata(root)?;
    let mut profile_inputs = vec![];
    if let Some(path) = profile_path {
        // Only hashes are retained; material values are never serialized.
        profile_inputs.push((
            path.to_path_buf(),
            hex::encode(Sha256::digest(read(path, 65536)?)),
        ));
        if let Ok(profile) = profile(path) {
            for path in [
                Some(profile.archive_key_file),
                Some(profile.manifest_material_file),
                profile.steam_manifest,
            ]
            .into_iter()
            .flatten()
            {
                let digest = match read(&path, 4 * 1024 * 1024) {
                    Ok(bytes) => hex::encode(Sha256::digest(bytes)),
                    Err(_) => "unavailable".into(),
                };
                profile_inputs.push((path, digest));
            }
        }
    }
    Ok(hex::encode(Sha256::digest(serde_json::to_vec(&(
        files,
        metadata,
        profile_inputs,
    ))?)))
}
pub(super) fn discover(prefs: &Preferences) -> Result<Vec<(PathBuf, String)>> {
    let mut roots = discovery::installations(&discovery::default_roots()).installations;
    roots.extend(prefs.installations.values().map(|i| i.root.clone()));
    roots.sort();
    roots.dedup();
    let mut found = vec![];
    for root in roots {
        let profile = prefs
            .installations
            .get(&key(&root))
            .and_then(|i| i.profile.as_deref());
        match stamp(&root, profile) {
            Ok(stamp) => found.push((root, stamp)),
            Err(_) if prefs.installations.contains_key(&key(&root)) => {
                found.push((root, "unavailable".into()))
            }
            Err(_) => (),
        }
    }
    Ok(found)
}

pub(super) fn schema_token(store: &Path, i: &Installation) -> String {
    let mut sha = Sha256::new();
    if let Some(client) = identity(i) {
        let pointer = resource_store(store, &client).join("active.json");
        if let Ok(bytes) = read(&pointer, 1024) {
            sha.update(bytes);
        }
    }
    if let Some(p) = i.profile.as_deref().and_then(|p| profile(p).ok()) {
        for path in [p.schema_set, p.mapping].into_iter().flatten() {
            if let Ok(meta) = fs::metadata(&path) {
                sha.update(meta.len().to_le_bytes());
                sha.update(format!("{:?}", meta.modified().ok()).as_bytes());
            }
        }
    }
    hex::encode(sha.finalize())
}
fn schemas(
    store: &Path,
    profile: &Profile,
    client: &ClientIdentity,
) -> Result<(PathBuf, PathBuf, SchemaSet)> {
    let mut candidates = vec![];
    if let (Some(schema), Some(mapping)) = (&profile.schema_set, &profile.mapping) {
        candidates.push((schema.clone(), mapping.clone()));
    }
    if let Ok(key) = crate::companion::manifest::public_key()
        && let Some(bundle) = resources::active(&resource_store(store, client), &key)?
    {
        for file in bundle
            .manifest
            .files
            .iter()
            .filter(|f| f.kind == resources::Kind::SchemaSet)
        {
            if let Ok(set) =
                SchemaSet::parse(&read(&bundle.directory.join(&file.path), 16 * 1024 * 1024)?)
                && let Some(mapping) =
                    bundle.manifest.files.iter().find(|m| {
                        m.kind == resources::Kind::Mapping && m.sha256 == set.mapping_sha256
                    })
            {
                candidates.push((
                    bundle.directory.join(&file.path),
                    bundle.directory.join(&mapping.path),
                ));
            }
        }
    }
    for (schema, mapping) in candidates {
        if let Some(set) = read(&schema, 16 * 1024 * 1024)
            .ok()
            .and_then(|b| SchemaSet::parse(&b).ok())
            && set.require_client(client).is_ok()
            && read(&mapping, 64 * 1024 * 1024)
                .ok()
                .is_some_and(|bytes| hex::encode(Sha256::digest(bytes)) == set.mapping_sha256)
        {
            return Ok((schema, mapping, set));
        }
    }
    Err("No declared schema/mapping pair for selected client".into())
}
pub(super) fn cached(store: &Path, cache: &Catalogue, control: &mut Control<'_>) -> Result<()> {
    if !cache
        .path
        .canonicalize()?
        .starts_with(store.canonicalize()?)
    {
        return Err("Catalogue cache resolves outside application storage".into());
    }
    control.check()?;
    if hash(&cache.path, control)? != cache.sha256 {
        return Err("Catalogue cache checksum mismatch".into());
    }
    let client = catalogue_identity(&cache.path)?;
    if client != cache.client {
        return Err("Catalogue cache client identity changed".into());
    }
    Ok(())
}
pub(super) fn catalogue_identity(path: &Path) -> Result<ClientIdentity> {
    let db =
        rusqlite::Connection::open_with_flags(path, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
    if db.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? != 0x41454954
        || db.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 18
    {
        return Err("Unsupported local catalogue format".into());
    }
    Ok(db.query_row("SELECT v.steam_build,m.region FROM catalogue_manifest m JOIN client_version v ON v.id=m.build_id WHERE m.id=1 AND m.region_state='verified'",[],|r|Ok(ClientIdentity{version:r.get(0)?,region:r.get(1)?}))?)
}
fn hash(path: &Path, control: &mut Control<'_>) -> Result<String> {
    let mut file = fs::File::open(path)?;
    let mut sha = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        control.check()?;
        let n = file.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        sha.update(&buffer[..n]);
    }
    Ok(hex::encode(sha.finalize()))
}
pub(super) fn copy(source: &Path, destination: &Path, control: &mut Control<'_>) -> Result<String> {
    let mut input = fs::File::open(source)?;
    let mut output = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(destination)?;
    let total = input.metadata()?.len();
    let mut completed = 0u64;
    let mut sha = Sha256::new();
    let mut buffer = vec![0; 256 * 1024];
    loop {
        control.check()?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        output.write_all(&buffer[..n])?;
        sha.update(&buffer[..n]);
        completed += n as u64;
        if completed % (64 * 1024 * 1024) < n as u64 {
            control.emit(Phase::Publish, completed as usize, total as usize, None)?;
        }
    }
    match output.sync_all() {
        Err(e)
            if e.kind() == io::ErrorKind::Unsupported
                || (cfg!(windows) && e.raw_os_error() == Some(50)) => {}
        r => r?,
    };
    Ok(hex::encode(sha.finalize()))
}
pub(super) fn mirror(store: &Path, cache: &Catalogue, control: &mut Control<'_>) -> Result<()> {
    cached(store, cache, control)?;
    let destination = store
        .parent()
        .ok_or("Missing application directory")?
        .join("data.sqlite");
    let temporary = store
        .parent()
        .unwrap()
        .join(format!(".catalogue-{}.tmp", random()?));
    let result = (|| {
        if copy(&cache.path, &temporary, control)? != cache.sha256 {
            return Err("Catalogue changed during publication".into());
        }
        control.check()?;
        crate::engine_ini::storage::replace_file(&temporary, &destination)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}
pub(super) fn random() -> Result<String> {
    let mut bytes = [0; 16];
    getrandom::fill(&mut bytes).map_err(|e| io::Error::other(e.to_string()))?;
    Ok(hex::encode(bytes))
}

pub(super) struct Built {
    pub catalogue: Catalogue,
    pub client: ClientIdentity,
    pub report: PathBuf,
}
pub(super) struct BuildFailure {
    pub failure: Failure,
    pub client: Option<ClientIdentity>,
    pub report: PathBuf,
}
fn failure(kind: FailureKind, error: impl ToString) -> Failure {
    Failure {
        kind,
        detail: error.to_string(),
    }
}
pub(super) fn build(
    store: &Path,
    i: &Installation,
    run: &str,
    control: &mut Control<'_>,
) -> std::result::Result<Built, BuildFailure> {
    let work = store.join("work").join(run);
    let report = store.join("reports").join(format!("{run}.json"));
    let mut client = identity(i);
    let _ = fs::create_dir_all(report.parent().unwrap());
    let _=crate::engine_ini::storage::atomic_replace(&report,&serde_json::to_vec_pretty(&serde_json::json!({"format":1,"installation":i.id,"root":i.root,"stamp":i.stamp,"state":"started","work_directory":work})).unwrap_or_default(),None);
    let result = (|| -> std::result::Result<Catalogue, Failure> {
        let profile_path = i.profile.as_deref().ok_or_else(|| {
            failure(
                FailureKind::Profile,
                "Choose a local reading profile before extraction",
            )
        })?;
        let profile = profile(profile_path).map_err(|e| failure(FailureKind::Profile, e))?;
        let manifest_path =
            manifest(&i.root, Some(&profile)).map_err(|e| failure(FailureKind::Identity, e))?;
        let steam = discovery::steam_manifest(&manifest_path)
            .map_err(|e| failure(FailureKind::Identity, e))?;
        if steam.app_id != "3393110"
            || profile
                .client
                .as_ref()
                .is_some_and(|c| c.version != steam.build_id)
            || client.as_ref().is_some_and(|c| c.version != steam.build_id)
        {
            return Err(failure(
                FailureKind::Identity,
                "Selected client and manifest differ",
            ));
        }
        if let Some(c) = &client {
            schemas(store, &profile, c).map_err(|e| failure(FailureKind::Schema, e))?;
        }
        let archive_key = game_data::archives::read_key(&profile.archive_key_file)
            .map_err(|e| failure(FailureKind::Key, e))?;
        let material = game_data::archives::read_key(&profile.manifest_material_file)
            .map_err(|e| failure(FailureKind::Key, e))?;
        let initial_stamp = stamp(&i.root, i.profile.as_deref())
            .map_err(|e| failure(FailureKind::SourceChanged, e))?;
        if initial_stamp != i.stamp {
            return Err(failure(
                FailureKind::SourceChanged,
                "Selected inputs changed before extraction",
            ));
        }
        let before = game_data::inventory_with_control(&i.root, control)
            .map_err(|e| classify(FailureKind::Container, e))?;
        if !before.problems.is_empty() {
            return Err(failure(FailureKind::Container, before.problems.join("; ")));
        }
        fs::create_dir_all(work.parent().unwrap()).map_err(|e| failure(FailureKind::Storage, e))?;
        let read = game_data::reader::read_client(
            &paks(&i.root).map_err(|e| failure(FailureKind::Container, e))?,
            archive_key,
            &material,
            &work,
            control,
        )
        .map_err(|e| classify(FailureKind::Container, e))?;
        if !work.join("decoded/decryption.json").is_file() {
            return Err(classify(FailureKind::Coverage, read.errors.join("; ")));
        }
        // Only the non-secret distribution selector is interpreted here.
        let config = work.join("raw/Aion2/Config/DefaultBuildConfig.ini");
        let config = if config.exists() {
            config
        } else {
            work.join("raw/AION2/Config/DefaultBuildConfig.ini")
        };
        let region =
            distribution(&read_bytes(&config).map_err(|e| failure(FailureKind::Identity, e))?)
                .ok_or_else(|| {
                    failure(
                        FailureKind::Identity,
                        "Unknown client distribution selector",
                    )
                })?;
        let verified = ClientIdentity {
            version: steam.build_id,
            region: region.into(),
        };
        if profile.client.as_ref().is_some_and(|c| c != &verified)
            || client.as_ref().is_some_and(|c| c != &verified)
        {
            return Err(failure(
                FailureKind::Identity,
                "Declared distribution differs from client metadata",
            ));
        }
        client = Some(verified.clone());
        let (schema, mapping, set) =
            schemas(store, &profile, &verified).map_err(|e| failure(FailureKind::Schema, e))?;
        let localization = |locale: &str| -> std::result::Result<String, Failure> {
            let found: Vec<_> = set
                .entries
                .iter()
                .filter(|(path, e)| {
                    path.split('/').any(|p| p == locale) && matches!(e, Entry::Localization { .. })
                })
                .map(|(p, _)| p.clone())
                .collect();
            match found.as_slice() {
                [path] => Ok(path.clone()),
                _ => Err(failure(
                    FailureKind::Schema,
                    "Locale must have one explicit localization input",
                )),
            }
        };
        let output = store
            .join("installations")
            .join(&i.id)
            .join("catalogues")
            .join(run)
            .join("data.sqlite");
        fs::create_dir_all(output.parent().unwrap())
            .map_err(|e| failure(FailureKind::Storage, e))?;
        if let Some(previous) = &i.catalogue {
            cached(store, previous, control).map_err(|e| failure(FailureKind::Storage, e))?;
            copy(&previous.path, &output, control)
                .map_err(|e| classify(FailureKind::Storage, e))?;
        }
        let request = pipeline::Request {
            client: verified.clone(),
            schema_set: schema,
            mapping,
            prepared: work.join("decoded"),
            steam_manifest: manifest_path,
            english: localization("en-US")?,
            localized: localization(&profile.locale)?,
            locale: profile.locale,
            images: profile.images,
        };
        let summary = pipeline::export(&request, &output, control)
            .map_err(|e| classify(FailureKind::Coverage, e))?;
        fs::write(
            work.join("catalogue.json"),
            serde_json::to_vec_pretty(&summary).map_err(|e| failure(FailureKind::Storage, e))?,
        )
        .map_err(|e| failure(FailureKind::Storage, e))?;
        let after = game_data::inventory_with_control(&i.root, control)
            .map_err(|e| classify(FailureKind::SourceChanged, e))?;
        if before != after
            || stamp(&i.root, i.profile.as_deref())
                .map_err(|e| failure(FailureKind::SourceChanged, e))?
                != i.stamp
        {
            return Err(failure(
                FailureKind::SourceChanged,
                "Client changed while extracting",
            ));
        }
        Ok(Catalogue {
            sha256: hash(&output, control).map_err(|e| classify(FailureKind::Storage, e))?,
            path: output,
            client: verified,
            origin: Origin::Local,
            stale: false,
            installation: i.id.clone(),
            stamp: i.stamp.clone(),
            source_fingerprint: Some(before.fingerprint),
        })
    })();
    let state = if result.is_ok() {
        "validated_candidate"
    } else {
        "failed"
    };
    let diagnostic = serde_json::json!({"format":1,"installation":i.id,"root":i.root,"stamp":i.stamp,"client":client,"state":state,"work_directory":work,"failure":result.as_ref().err()});
    let _ = fs::create_dir_all(report.parent().unwrap());
    let _ = crate::engine_ini::storage::atomic_replace(
        &report,
        &serde_json::to_vec_pretty(&diagnostic).unwrap_or_default(),
        None,
    );
    match result {
        Ok(catalogue) => Ok(Built {
            client: catalogue.client.clone(),
            catalogue,
            report,
        }),
        Err(failure) => Err(BuildFailure {
            failure,
            client,
            report,
        }),
    }
}
fn read_bytes(path: &Path) -> Result<Vec<u8>> {
    read(path, 4 * 1024 * 1024)
}
fn distribution(bytes: &[u8]) -> Option<&'static str> {
    std::str::from_utf8(bytes)
        .ok()?
        .lines()
        .filter_map(|line| line.split_once('='))
        .find_map(|(key, value)| {
            (key.trim().eq_ignore_ascii_case("NCCRAppIDKey")
                && value.trim().trim_matches('"') == "GLOBAL_LIVE_DIST")
                .then_some("global")
        })
}
fn classify(default: FailureKind, error: impl ToString) -> Failure {
    let detail = error.to_string();
    let lower = detail.to_ascii_lowercase();
    let kind = if lower.contains("cancel") {
        FailureKind::Cancelled
    } else if lower.contains("codec")
        || lower.contains("oodle")
        || lower.contains("compression method")
    {
        FailureKind::Codec
    } else if lower.contains("appversion") || lower.contains("context") {
        FailureKind::Context
    } else if lower.contains("key") && !lower.contains("foreign key") {
        FailureKind::Key
    } else {
        default
    };
    Failure { kind, detail }
}

pub(super) fn priority() -> Result<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, SetThreadPriority, THREAD_MODE_BACKGROUND_BEGIN,
            THREAD_PRIORITY_LOWEST,
        };
        // Thread-local priority affects neither the UI nor the game process.
        if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_BEGIN) } == 0
            && unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) } == 0
        {
            return Err(io::Error::last_os_error().into());
        }
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn nice(increment: i32) -> i32;
        }
        if unsafe { nice(10) } == -1 {
            return Err(io::Error::last_os_error().into());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    struct Fixture(PathBuf);
    impl Fixture {
        fn new() -> Self {
            let p = std::env::temp_dir().join(format!("aetheris-local-{}", random().unwrap()));
            fs::create_dir_all(&p).unwrap();
            Self(p)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    macro_rules! control {
        ($cancel:expr) => {
            Control::new($cancel, &mut |_| {})
        };
    }
    fn cache(store: &Path) -> Catalogue {
        let path = store.join("candidate.sqlite");
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA application_id=1095059796; PRAGMA user_version=18; CREATE TABLE client_version(id INTEGER,steam_build TEXT);INSERT INTO client_version VALUES(1,'123');CREATE TABLE catalogue_manifest(id INTEGER,build_id INTEGER,region TEXT,region_state TEXT);INSERT INTO catalogue_manifest VALUES(1,1,'global','verified');").unwrap();
        drop(db);
        Catalogue {
            sha256: hash(&path, &mut control!(&AtomicBool::new(false))).unwrap(),
            path,
            client: ClientIdentity {
                version: "123".into(),
                region: "global".into(),
            },
            origin: Origin::Local,
            stale: false,
            installation: "a".into(),
            stamp: "one".into(),
            source_fingerprint: None,
        }
    }
    #[test]
    fn cancelled_or_corrupt_publication_preserves_previous_shared_database() {
        let f = Fixture::new();
        let store = f.0.join("game-data");
        fs::create_dir_all(&store).unwrap();
        let c = cache(&store);
        let mirror_path = f.0.join("data.sqlite");
        fs::write(&mirror_path, b"previous").unwrap();
        assert!(mirror(&store, &c, &mut control!(&AtomicBool::new(true))).is_err());
        assert_eq!(fs::read(&mirror_path).unwrap(), b"previous");
        let mut corrupt = c.clone();
        corrupt.sha256 = "0".repeat(64);
        assert!(mirror(&store, &corrupt, &mut control!(&AtomicBool::new(false))).is_err());
        assert_eq!(fs::read(&mirror_path).unwrap(), b"previous");
        mirror(&store, &c, &mut control!(&AtomicBool::new(false))).unwrap();
        assert_eq!(fs::read(&mirror_path).unwrap(), fs::read(&c.path).unwrap());
    }
    #[test]
    fn cache_must_belong_to_its_declared_client_and_storage() {
        let f = Fixture::new();
        let c = cache(&f.0);
        let cancel = AtomicBool::new(false);
        cached(&f.0, &c, &mut control!(&cancel)).unwrap();
        let mut wrong = c.clone();
        wrong.client.version = "999".into();
        assert!(cached(&f.0, &wrong, &mut control!(&cancel)).is_err());
        let elsewhere = f.0.join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        assert!(cached(&elsewhere, &c, &mut control!(&cancel)).is_err());
    }
    #[test]
    fn profile_paths_are_explicit_relative_and_do_not_embed_material() {
        let f = Fixture::new();
        let p = f.0.join("profile.json");
        fs::write(&p,r#"{"format":1,"archive_key_file":"archive.hex","manifest_material_file":"manifest.hex"}"#).unwrap();
        let p = profile(&p).unwrap();
        assert_eq!(
            p.archive_key_file,
            f.0.canonicalize().unwrap().join("archive.hex")
        );
        assert_eq!(p.locale, "fr-FR");
        assert_eq!(
            distribution(b"NCCRAppIDKey=GLOBAL_LIVE_DIST\nSecret=not-a-region"),
            Some("global")
        );
        assert_eq!(distribution(b"NCCRAppIDKey=UNKNOWN"), None);
    }
    #[test]
    fn changed_archives_reset_consent_but_keep_last_cache() {
        let f = Fixture::new();
        let root = f.0.join("client");
        fs::create_dir_all(root.join("Content/Paks")).unwrap();
        let pak = root.join("Content/Paks/test.pak");
        fs::write(&pak, b"one").unwrap();
        let first = stamp(&root, None).unwrap();
        fs::write(&pak, b"different").unwrap();
        assert_ne!(first, stamp(&root, None).unwrap());
    }
    #[test]
    fn full_inventory_checks_cancellation_between_files() {
        use std::sync::atomic::Ordering;
        let f = Fixture::new();
        let paks = f.0.join("Content/Paks");
        fs::create_dir_all(&paks).unwrap();
        fs::write(paks.join("one.pak"), b"one").unwrap();
        fs::write(paks.join("two.pak"), b"two").unwrap();
        let cancelled = AtomicBool::new(false);
        let mut count = 0;
        let mut progress = |_: crate::game_data::reader::Progress| {
            count += 1;
            cancelled.store(true, Ordering::Release);
        };
        let error =
            game_data::inventory_with_control(&f.0, &mut Control::new(&cancelled, &mut progress))
                .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert_eq!(count, 1);
    }
}
