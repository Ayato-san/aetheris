//! Blocking filesystem/pipeline boundary. All entry points run on worker threads.
use super::*;
use crate::game_data::{
    self, discovery,
    reader::{Control, Phase},
    schema_set::{Entry, Prepared, SchemaSet},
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
    archive_key_file: Option<PathBuf>,
    manifest_material_file: Option<PathBuf>,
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
    let bytes = read(path, 65536)?;
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("acf"))
        || bytes.starts_with(b"\"AppState\"")
    {
        return Err("Ce fichier est un manifeste Steam (.acf), pas un profil de lecture Aetheris. Le manifeste sert à identifier le build ; importez ici un profil JSON avec archive_key_file et manifest_material_file.".into());
    }
    let mut profile: Profile = serde_json::from_slice(&bytes).map_err(|_| "Profil de lecture invalide : sélectionnez un fichier JSON Aetheris contenant format: 1, archive_key_file et manifest_material_file. Le manifeste Steam ne convient pas à ce sélecteur.")?;
    if profile.archive_key_file.is_none()
        || profile.manifest_material_file.is_none()
        || profile.format != 1
        || profile.locale.is_empty()
        || profile.locale.contains(['/', '\\'])
    {
        return Err("Unsupported local reading profile".into());
    }
    let parent = path.canonicalize()?.parent().unwrap().to_owned();
    for path in [
        &mut profile.archive_key_file,
        &mut profile.manifest_material_file,
        &mut profile.steam_manifest,
        &mut profile.schema_set,
        &mut profile.mapping,
        &mut profile.images,
    ]
    .into_iter()
    .filter_map(Option::as_mut)
    {
        if path.is_relative() {
            *path = parent.join(&*path);
        }
    }
    Ok(profile)
}
fn inputs(i: &Installation) -> Result<Profile> {
    if let Some(path) = &i.profile
        && let Ok(mut profile) = profile(path)
    {
        if i.manifest.is_some() {
            profile.steam_manifest = i.manifest.clone();
        }
        return Ok(profile);
    }
    Ok(Profile {
        format: 1,
        client: None,
        archive_key_file: None,
        manifest_material_file: None,
        steam_manifest: i.manifest.clone(),
        schema_set: None,
        mapping: None,
        locale: locale(),
        images: None,
    })
}

/// Validate a selection on the worker before replacing a working profile.
pub(super) fn validate_profile(path: &Path) -> Result<PathBuf> {
    profile(path)?;
    Ok(path.canonicalize()?)
}

pub(super) fn paks(root: &Path) -> Result<PathBuf> {
    ["Aion2/Content/Paks", "AION2/Content/Paks", "Content/Paks"]
        .iter()
        .map(|s| root.join(s))
        .find(|p| p.is_dir())
        .ok_or_else(|| "Le dossier sélectionné ne contient pas les archives du jeu. Choisissez le dossier contenant Aion2\\Content\\Paks ou Content\\Paks.".into())
}
pub(super) fn installation_root(path: &Path) -> Result<PathBuf> {
    let path = path.canonicalize()?;
    let candidates = path
        .ancestors()
        .take(4)
        .filter(|p| p.is_dir())
        .collect::<Vec<_>>();
    candidates.iter().find(|p|p.join("Aion2/Content/Paks").is_dir() || p.join("AION2/Content/Paks").is_dir())
        .or_else(||candidates.iter().find(|p|p.join("Content/Paks").is_dir()))
        .map(|p|p.to_path_buf()).ok_or_else(||"Le dossier choisi ne contient pas les archives AION2. Dans Steam, utilisez Propriétés → Fichiers installés → Parcourir, puis choisissez le dossier du jeu.".into())
}

fn installed_manifest(root: &Path, metadata: &[game_data::SourceMetadata]) -> Option<PathBuf> {
    metadata
        .iter()
        .find(|m| m.kind == "steam_appmanifest" && m.path.ends_with("appmanifest_3393110.acf"))
        .map(|m| root.join(&m.path))
}

fn manifest(i: &Installation, profile: &Profile) -> Result<PathBuf> {
    if i.profile.is_some()
        && let Some(path) = &profile.steam_manifest
    {
        return Ok(path.clone());
    }
    let metadata = discovery::steam_metadata(&i.root)?;
    installed_manifest(&i.root, &metadata)
        .or_else(|| profile.steam_manifest.clone())
        .ok_or_else(||"Manifeste Steam introuvable pour ce dossier. Cliquez sur « Choisir le manifeste Steam (.acf)… » et sélectionnez appmanifest_3393110.acf dans le dossier steamapps de la bibliothèque d’origine.".into())
}
pub(super) fn identity(i: &Installation) -> Option<ClientIdentity> {
    let profile = inputs(i).ok()?;
    let manifest = manifest(i, &profile).ok()?;
    let steam = discovery::steam_manifest(&manifest).ok()?;
    if steam.app_id != "3393110" {
        return None;
    }
    [
        profile.client.as_ref(),
        i.client.as_ref(),
        i.catalogue
            .as_ref()
            .filter(|c| c.installation == i.id)
            .map(|c| &c.client),
    ]
    .into_iter()
    .flatten()
    .find(|client| client.version == steam.build_id)
    .cloned()
}

// Steam rewrites launch/download bookkeeping without changing installed data.
fn manifest_content(path: &Path) -> Result<String> {
    Ok(discovery::steam_manifest(path)?.installed_fingerprint()?)
}

/// Stable content proof; raw manifest hashes remain available in provenance.
pub(super) fn content_fingerprint(full: &game_data::Inventory) -> Result<String> {
    let mut metadata = full.metadata.clone();
    for m in &mut metadata {
        if m.kind == "steam_appmanifest" {
            m.sha256.clear();
        }
    }
    Ok(format!(
        "content-v1:{}",
        hex::encode(Sha256::digest(serde_json::to_vec(&(
            &full.client,
            &full.archives,
            &metadata
        ))?))
    ))
}

/// Upgrade old proofs only after matching every archive hash and client identity.
pub(super) fn same_content(cache: &Catalogue, full: &game_data::Inventory) -> Result<bool> {
    let Some(previous) = &cache.source_fingerprint else {
        return Ok(false);
    };
    if previous == &content_fingerprint(full)? || previous == &full.fingerprint {
        return Ok(true);
    }
    let db = rusqlite::Connection::open_with_flags(
        &cache.path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    )?;
    let old_manifest: String = db.query_row(
        "SELECT steam_manifest_sha256 FROM catalogue_manifest WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    let mut metadata = full.metadata.clone();
    for m in &mut metadata {
        if m.kind == "steam_appmanifest" {
            m.sha256.clone_from(&old_manifest);
        }
    }
    let legacy = hex::encode(Sha256::digest(serde_json::to_vec(&(
        &full.client,
        &full.archives,
        &metadata,
    ))?));
    Ok(previous == &legacy)
}

/// A cheap change detector used before extraction and around the final inventory.
/// Symlinks and metadata errors fail explicitly.
pub(super) fn stamp(root: &Path, profile_path: Option<&Path>) -> Result<String> {
    stamp_with_manifest(root, profile_path, None)
}
pub(super) fn stamp_installation(i: &Installation) -> Result<String> {
    stamp_with_manifest(&i.root, i.profile.as_deref(), i.manifest.as_deref())
}
fn stamp_with_manifest(
    root: &Path,
    profile_path: Option<&Path>,
    manifest: Option<&Path>,
) -> Result<String> {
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
    let mut metadata = discovery::steam_metadata(root)?;
    for m in &mut metadata {
        if m.kind == "steam_appmanifest" {
            m.sha256 = manifest_content(&root.join(&m.path))?;
        }
    }
    let mut profile_inputs = vec![];
    if let Some(path) = manifest
        && (profile_path.is_some() || installed_manifest(root, &metadata).is_none())
    {
        profile_inputs.push((path.to_path_buf(), manifest_content(path)?));
    }
    if let Some(path) = profile_path {
        // Only hashes are retained; material values are never serialized.
        profile_inputs.push((
            path.to_path_buf(),
            read(path, 65536)
                .map(|b| hex::encode(Sha256::digest(b)))
                .unwrap_or_else(|_| "unavailable".into()),
        ));
        if let Ok(profile) = profile(path) {
            if let Some(path) = &profile.steam_manifest {
                profile_inputs.push((path.clone(), manifest_content(path)?));
            }
            for path in [profile.archive_key_file, profile.manifest_material_file]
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
        let manifest = prefs
            .installations
            .get(&key(&root))
            .and_then(|i| i.manifest.as_deref());
        match stamp_with_manifest(&root, profile, manifest) {
            Ok(stamp) => found.push((root, stamp)),
            Err(_) if prefs.installations.contains_key(&key(&root)) => {
                found.push((root, "unavailable".into()))
            }
            Err(_) => (),
        }
    }
    Ok(found)
}

pub(super) fn schema_token(i: &Installation) -> String {
    let mut sha = Sha256::new();
    sha.update(game_data::schema_set::reader_revision().as_bytes());
    sha.update(builtin::schema_revision().as_bytes());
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
) -> Result<Option<(PathBuf, PathBuf, SchemaSet)>> {
    if let (Some(schema), Some(mapping)) = (&profile.schema_set, &profile.mapping)
        && let Some(set) = read(schema, 16 * 1024 * 1024)
            .ok()
            .and_then(|b| SchemaSet::parse(&b).ok())
        && set.require_client(client).is_ok()
        && read(mapping, 64 * 1024 * 1024)
            .ok()
            .is_some_and(|bytes| hex::encode(Sha256::digest(bytes)) == set.mapping_sha256)
    {
        return Ok(Some((schema.clone(), mapping.clone(), set)));
    }
    let builtin = builtin::schemas(store, client)?;
    if builtin.is_none() && (profile.schema_set.is_some() || profile.mapping.is_some()) {
        return Err(
            "Le profil de lecture ne fournit pas de schéma et de mapping compatibles.".into(),
        );
    }
    Ok(builtin)
}
fn catalogue_cache_path(store: &Path, cache: &Catalogue) -> Result<PathBuf> {
    let path = cache.path.canonicalize().map_err(|error| {
        io::Error::new(
            error.kind(),
            format!("Catalogue {} : {error}", cache.path.display()),
        )
    })?;
    let shared = super::shared_path(store);
    if !path.starts_with(store.canonicalize()?)
        && shared.canonicalize().ok().as_ref() != Some(&path)
    {
        return Err("Catalogue cache resolves outside application storage".into());
    }
    Ok(path)
}

fn check_cache_identity(path: &Path, cache: &Catalogue) -> Result<()> {
    if catalogue_identity(path)? != cache.client {
        return Err("Catalogue cache client identity changed".into());
    }
    Ok(())
}

pub(super) fn cached(store: &Path, cache: &Catalogue, control: &mut Control<'_>) -> Result<()> {
    let path = catalogue_cache_path(store, cache)?;
    control.check()?;
    if hash(&path, control)? != cache.sha256 {
        return Err("Catalogue cache checksum mismatch".into());
    }
    check_cache_identity(&path, cache)
}

/// A previous catalogue supplies change tracking, but is not an extraction input.
/// It can disappear after inspection (for example when the user removes data.sqlite).
fn seed_previous(
    store: &Path,
    previous: &Catalogue,
    output: &Path,
    control: &mut Control<'_>,
) -> Result<bool> {
    control.measure(
        "catalogue.previous_copy",
        previous.path.to_str(),
        1,
        |control| {
            if let Err(error) = cached(store, previous, control) {
                if error
                    .downcast_ref::<io::Error>()
                    .is_some_and(|e| e.kind() == io::ErrorKind::NotFound)
                {
                    control.check()?;
                    return Ok(false);
                }
                return Err(error);
            }
            copy(&previous.path, output, control).map_err(|error| {
                io::Error::other(format!(
                    "Copie du catalogue {} vers {} : {error}",
                    previous.path.display(),
                    output.display()
                ))
            })?;
            Ok(true)
        },
    )
}
// Installation ownership lives in preferences, not in the directory tree. Keep
// this parent short: SQLite also creates staging databases and journal files
// below it, and its Windows VFS can encounter MAX_PATH before Rust's file APIs.
pub(super) fn catalogue_path(store: &Path, run: &str) -> PathBuf {
    store.join("catalogues").join(format!("{run}.sqlite"))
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
pub(super) fn hash(path: &Path, control: &mut Control<'_>) -> Result<String> {
    let bytes = fs::metadata(path)?.len();
    control.measure("filesystem.hash_bytes", path.to_str(), bytes, |control| {
        hash_inner(path, control)
    })
}
fn hash_inner(path: &Path, control: &mut Control<'_>) -> Result<String> {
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
    let bytes = fs::metadata(source)?.len();
    control.measure("filesystem.copy_bytes", source.to_str(), bytes, |control| {
        copy_inner(source, destination, control)
    })
}
fn copy_inner(source: &Path, destination: &Path, control: &mut Control<'_>) -> Result<String> {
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
pub(super) struct Publication {
    temporary: Option<PathBuf>,
    destination: PathBuf,
}

impl Publication {
    pub fn commit(self) -> Result<()> {
        if let Some(path) = &self.temporary {
            crate::engine_ini::storage::replace_file(path, &self.destination)?;
        }
        Ok(())
    }
}

impl Drop for Publication {
    fn drop(&mut self) {
        if let Some(path) = &self.temporary {
            let _ = fs::remove_file(path);
        }
    }
}

pub(super) fn prepare_publication(
    store: &Path,
    cache: &Catalogue,
    control: &mut Control<'_>,
) -> Result<Publication> {
    let source = catalogue_cache_path(store, cache)?;
    control.check()?;
    check_cache_identity(&source, cache)?;
    let destination = super::shared_path(store);
    let temporary = if destination.canonicalize().ok().as_ref() == Some(&source) {
        if hash(&source, control)? != cache.sha256 {
            return Err("Catalogue cache checksum mismatch".into());
        }
        None
    } else {
        Some(
            store
                .parent()
                .unwrap()
                .join(format!(".catalogue-{}.tmp", random()?)),
        )
    };
    let publication = Publication {
        temporary,
        destination,
    };
    if let Some(path) = &publication.temporary
        && copy(&source, path, control)? != cache.sha256
    {
        return Err("Catalogue changed during publication".into());
    }
    control.check()?;
    Ok(publication)
}
/// Only called after the canonical database and lifecycle metadata are published.
pub(super) fn clear_working_directory(store: &Path) -> Result<()> {
    // data.sqlite and manager state live beside this disposable workspace.
    fs::remove_dir_all(store)?;
    fs::create_dir_all(store)?;
    Ok(())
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
#[derive(Serialize, Deserialize)]
struct ExtractionCheckpoint {
    format: u32,
    stamp: String,
    source_fingerprint: Option<String>,
    client: ClientIdentity,
    decoded_run: String,
    decryption_sha256: String,
    candidate: Option<CheckpointCatalogue>,
}

#[derive(Serialize, Deserialize)]
struct CheckpointCatalogue {
    run: String,
    sha256: String,
    revision: String,
    previous_sha256: Option<String>,
}

fn checkpoint_path(store: &Path, i: &Installation) -> PathBuf {
    store
        .join("work")
        .join(format!("resume-{}.json", key(&i.root)))
}

fn save_checkpoint(
    store: &Path,
    i: &Installation,
    checkpoint: &ExtractionCheckpoint,
) -> Result<()> {
    crate::engine_ini::storage::atomic_replace(
        &checkpoint_path(store, i),
        &serde_json::to_vec(checkpoint)?,
        None,
    )?;
    Ok(())
}

fn read_checkpoint(store: &Path, i: &Installation, build: &str) -> Option<ExtractionCheckpoint> {
    if i.profile.is_some() {
        return None;
    }
    let bytes = read(&checkpoint_path(store, i), 16 * 1024).ok()?;
    let checkpoint: ExtractionCheckpoint = serde_json::from_slice(&bytes).ok()?;
    (checkpoint.format == 1
        && checkpoint.stamp == i.stamp
        && checkpoint.client.version == build
        && i.client
            .as_ref()
            .is_none_or(|client| *client == checkpoint.client)
        && valid_run(&checkpoint.decoded_run))
    .then_some(checkpoint)
}

fn valid_run(run: &str) -> bool {
    run.len() == 32 && run.bytes().all(|b| b.is_ascii_hexdigit())
}

fn resume_decoded(
    store: &Path,
    checkpoint: &ExtractionCheckpoint,
    control: &mut Control<'_>,
) -> Result<PathBuf> {
    let dir = store
        .join("work")
        .join(&checkpoint.decoded_run)
        .join("decoded");
    let prepared = Prepared::open(&dir)?;
    if !prepared.root.starts_with(store.canonicalize()?)
        || prepared.report_sha256 != checkpoint.decryption_sha256
    {
        return Err("Saved decryption report changed".into());
    }
    // Check once before reuse, so a damaged cache falls back to fresh reading
    // instead of repeatedly failing at the same normalization step.
    for file in prepared.report.files {
        control.check()?;
        let path = dir.join(Path::new(&file.path).with_extension("bin"));
        if !path.canonicalize()?.starts_with(&prepared.root)
            || fs::metadata(&path)?.len() != file.bytes as u64
            || hash_inner(&path, control)? != file.output_sha256
        {
            return Err("Saved decrypted file changed".into());
        }
    }
    Ok(dir)
}

fn resume_candidate(
    store: &Path,
    i: &Installation,
    run: &str,
    checkpoint: &ExtractionCheckpoint,
    revision: &str,
    control: &mut Control<'_>,
) -> Result<Option<Catalogue>> {
    let Some(candidate) = checkpoint.candidate.as_ref().filter(|c| {
        valid_run(&c.run)
            && c.revision == revision
            && c.previous_sha256.as_ref() == i.catalogue.as_ref().map(|old| &old.sha256)
    }) else {
        return Ok(None);
    };
    let source = catalogue_path(store, &candidate.run);
    let output = catalogue_path(store, run);
    if !source.canonicalize()?.starts_with(store.canonicalize()?)
        || catalogue_identity(&source)? != checkpoint.client
    {
        return Err("Saved catalogue identity changed".into());
    }
    let result = copy(&source, &output, control).and_then(|sha256| {
        if sha256 != candidate.sha256 {
            return Err("Saved catalogue checksum mismatch".into());
        }
        Ok(Some(Catalogue {
            path: output.clone(),
            sha256,
            client: checkpoint.client.clone(),
            origin: Origin::Local,
            stale: false,
            installation: i.id.clone(),
            stamp: i.stamp.clone(),
            source_fingerprint: checkpoint.source_fingerprint.clone(),
        }))
    });
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

fn check_extraction_stamp(i: &Installation) -> std::result::Result<(), Failure> {
    let stamp = stamp_installation(i).map_err(|e| failure(FailureKind::SourceChanged, e))?;
    if stamp != i.stamp {
        return Err(failure(
            FailureKind::SourceChanged,
            "Client changed while extracting",
        ));
    }
    Ok(())
}

fn verify_extraction_sources(
    i: &Installation,
    block: &'static str,
    control: &mut Control<'_>,
) -> std::result::Result<game_data::Inventory, Failure> {
    // Check Steam and archive metadata first, so an update aborts before
    // we spend time hashing the installation.
    check_extraction_stamp(i)?;
    let inventory = control
        .measure(block, i.root.to_str(), 1, |control| {
            game_data::inventory_with_control(&i.root, control)
        })
        .map_err(|e| classify(FailureKind::SourceChanged, e))?;
    if !inventory.problems.is_empty() {
        return Err(failure(
            FailureKind::Container,
            inventory.problems.join("; "),
        ));
    }
    check_extraction_stamp(i)?;
    Ok(inventory)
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
        let profile = inputs(i).map_err(|e| failure(FailureKind::Profile, e))?;
        let manifest_path = manifest(i, &profile).map_err(|e| failure(FailureKind::Identity, e))?;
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
        let (archive_key, material) =
            match (&profile.archive_key_file, &profile.manifest_material_file) {
                (Some(archive), Some(material)) => (
                    game_data::archives::read_key(archive)
                        .map_err(|e| failure(FailureKind::Key, e))?,
                    game_data::archives::read_key(material)
                        .map_err(|e| failure(FailureKind::Key, e))?,
                ),
                (None, None) => {
                    builtin::keys(&steam.build_id).map_err(|e| failure(FailureKind::Key, e))?
                }
                _ => {
                    return Err(failure(
                        FailureKind::Profile,
                        "Incomplete advanced reading profile",
                    ));
                }
            };
        check_extraction_stamp(i)?;
        // Previously published catalogues without a current proof can still be
        // verified without a new export. Fresh imports skip this early read.
        if i.profile.is_none()
            && let Some(previous) = &i.catalogue
            && previous.installation == i.id
            && previous.source_fingerprint.is_some()
            && (previous.stamp != i.stamp
                || !previous
                    .source_fingerprint
                    .as_deref()
                    .is_some_and(|p| p.starts_with("content-v1:")))
            && client.as_ref() == Some(&previous.client)
            && cached(store, previous, control).is_ok()
        {
            let inventory = verify_extraction_sources(i, "inventory.reuse", control)?;
            if same_content(previous, &inventory).map_err(|e| classify(FailureKind::Storage, e))? {
                let mut verified = previous.clone();
                verified.stamp = i.stamp.clone();
                verified.stale = false;
                verified.source_fingerprint = Some(
                    content_fingerprint(&inventory)
                        .map_err(|e| failure(FailureKind::Storage, e))?,
                );
                return Ok(verified);
            }
        }
        let revision = format!(
            "{}:{}",
            schema_token(i),
            game_data::target_export::reader_revision()
        );
        let mut checkpoint = read_checkpoint(store, i, &steam.build_id);
        let mut verified_fingerprint = None;
        if let Some(expected) = checkpoint
            .as_ref()
            .and_then(|saved| saved.source_fingerprint.as_ref())
        {
            let inventory = verify_extraction_sources(i, "inventory.resume", control)?;
            let fingerprint =
                content_fingerprint(&inventory).map_err(|e| failure(FailureKind::Storage, e))?;
            if *expected == fingerprint {
                verified_fingerprint = Some(fingerprint);
            } else {
                checkpoint = None;
            }
        }
        if let Some(saved) = &checkpoint {
            let resumed = control.measure("catalogue.resume_candidate", None, 1, |control| {
                resume_candidate(store, i, run, saved, &revision, control)
            });
            control
                .check()
                .map_err(|e| failure(FailureKind::Cancelled, e))?;
            if let Ok(Some(mut catalogue)) = resumed {
                let fingerprint = if let Some(fingerprint) = verified_fingerprint {
                    check_extraction_stamp(i)?;
                    fingerprint
                } else {
                    let inventory = verify_extraction_sources(i, "inventory.after", control)?;
                    content_fingerprint(&inventory).map_err(|e| failure(FailureKind::Storage, e))?
                };
                catalogue.source_fingerprint = Some(fingerprint);
                client = Some(catalogue.client.clone());
                return Ok(catalogue);
            }
        }

        fs::create_dir_all(work.parent().unwrap()).map_err(|e| failure(FailureKind::Storage, e))?;
        let prepared = checkpoint.as_ref().and_then(|saved| {
            control
                .measure("catalogue.resume_decoded", None, 1, |control| {
                    resume_decoded(store, saved, control)
                })
                .ok()
        });
        control
            .check()
            .map_err(|e| failure(FailureKind::Cancelled, e))?;
        let (prepared, verified) = if let Some(prepared) = prepared {
            fs::create_dir(&work).map_err(|e| failure(FailureKind::Storage, e))?;
            (prepared, checkpoint.as_ref().unwrap().client.clone())
        } else {
            checkpoint = None;
            let read = game_data::reader::read_client(
                &paks(&i.root).map_err(|e| failure(FailureKind::Container, e))?,
                archive_key,
                &material,
                &work,
                control,
            )
            .map_err(|e| classify(FailureKind::Container, e))?;
            let prepared = work.join("decoded");
            if !prepared.join("decryption.json").is_file() {
                return Err(classify(FailureKind::Coverage, read.errors.join("; ")));
            }
            let region =
                client_distribution(&work).map_err(|e| failure(FailureKind::Identity, e))?;
            let verified = ClientIdentity {
                version: steam.build_id,
                region: region.into(),
            };
            (prepared, verified)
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
        if let Some(previous) = &i.catalogue
            && previous.client.region == verified.region
        {
            game_data::target_export::check_build_order(
                &previous.client.version,
                &verified.version,
            )
            .map_err(|e| failure(FailureKind::Identity, e))?;
        }
        if stamp_installation(i).map_err(|e| failure(FailureKind::SourceChanged, e))? != i.stamp {
            return Err(failure(
                FailureKind::SourceChanged,
                "Client changed while reading tables",
            ));
        }
        if checkpoint.is_none()
            && i.profile.is_none()
            && let Ok(decoded) = Prepared::open(&prepared)
        {
            let saved = ExtractionCheckpoint {
                format: 1,
                stamp: i.stamp.clone(),
                source_fingerprint: None,
                client: verified.clone(),
                decoded_run: run.to_owned(),
                decryption_sha256: decoded.report_sha256,
                candidate: None,
            };
            let _ = save_checkpoint(store, i, &saved);
            checkpoint = Some(saved);
        }
        let mut request = catalogue_request(
            store,
            profile,
            &verified,
            &prepared,
            &manifest_path,
            control,
        )
        .map_err(|e| classify(FailureKind::Schema, e))?;
        if request.images.is_none() {
            request.images = Some(
                extract_images(
                    &paks(&i.root).map_err(|e| failure(FailureKind::Container, e))?,
                    &request.mapping,
                    archive_key,
                    &work,
                    control,
                )
                .map_err(|e| classify(FailureKind::Coverage, e))?,
            );
        }
        let output = catalogue_path(store, run);
        fs::create_dir_all(output.parent().unwrap())
            .map_err(|e| failure(FailureKind::Storage, e))?;
        if let Some(previous) = &i.catalogue
            && previous.client.region == verified.region
        {
            seed_previous(store, previous, &output, control)
                .map_err(|e| classify(FailureKind::Storage, e))?;
        }
        let summary = control
            .measure("catalogue.export", output.to_str(), 1, |control| {
                pipeline::export(&request, &output, control)
            })
            .map_err(|e| classify(FailureKind::Coverage, e))?;
        fs::write(
            work.join("catalogue.json"),
            serde_json::to_vec_pretty(&summary).map_err(|e| failure(FailureKind::Storage, e))?,
        )
        .map_err(|e| failure(FailureKind::Storage, e))?;
        let sha256 = hash(&output, control).map_err(|e| classify(FailureKind::Storage, e))?;
        check_extraction_stamp(i)?;
        if let Some(mut saved) = checkpoint {
            saved.candidate = Some(CheckpointCatalogue {
                run: run.to_owned(),
                sha256: sha256.clone(),
                revision,
                previous_sha256: i.catalogue.as_ref().map(|old| old.sha256.clone()),
            });
            let _ = save_checkpoint(store, i, &saved);
        }
        let inventory = verify_extraction_sources(i, "inventory.after", control)?;
        let source_fingerprint =
            content_fingerprint(&inventory).map_err(|e| failure(FailureKind::Storage, e))?;
        if verified_fingerprint.is_some_and(|previous| previous != source_fingerprint) {
            let _ = fs::remove_file(checkpoint_path(store, i));
            return Err(failure(
                FailureKind::SourceChanged,
                "Client changed while extracting",
            ));
        }
        Ok(Catalogue {
            sha256,
            path: output,
            client: verified,
            origin: Origin::Local,
            stale: false,
            installation: i.id.clone(),
            stamp: i.stamp.clone(),
            source_fingerprint: Some(source_fingerprint),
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
fn extract_images(
    paks: &Path,
    mapping: &Path,
    key: [u8; 32],
    work: &Path,
    control: &mut Control<'_>,
) -> Result<PathBuf> {
    let images = work.join("images");
    let icons = control.measure("images.icons_and_sprites", None, 1, |control| {
        game_data::map_textures::icons::extract(paks, mapping, key, &images, control)
    })?;
    if icons["images"].as_u64().unwrap_or(0) == 0 {
        return Err("No client images could be decoded; see the image extraction report".into());
    }
    let map_directory = work.join("map-images");
    let maps = control.measure("images.maps", None, 1, |control| {
        game_data::map_textures::extract_with_control(paks, mapping, key, &map_directory, control)
    })?;
    if map_directory.join("WorldMaps").is_dir() {
        fs::rename(map_directory.join("WorldMaps"), images.join("WorldMaps"))?;
    }
    fs::rename(
        map_directory.join("world-maps.json"),
        images.join("world-maps.json"),
    )?;
    fs::remove_dir(map_directory)?;
    fs::write(
        work.join("images.json"),
        serde_json::to_vec_pretty(&serde_json::json!({"icons":icons,"maps":maps}))?,
    )?;
    Ok(images)
}

fn catalogue_request(
    store: &Path,
    profile: Profile,
    client: &ClientIdentity,
    prepared: &Path,
    manifest: &Path,
    control: &Control<'_>,
) -> Result<pipeline::Request> {
    let (schema, mapping, set) = match schemas(store, &profile, client)? {
        Some(known) => known,
        None => builtin::schemas_from_format(store, client, &Prepared::open(prepared)?, control)?,
    };
    let anchors = set
        .entries
        .iter()
        .filter(|(path, e)| {
            path.ends_with("/Item.dat")
                && matches!(e,Entry::Table {row_struct,..} if row_struct=="ItemTableItem")
        })
        .collect::<Vec<_>>();
    let [(item, _)] = anchors.as_slice() else {
        return Err("Le schéma doit identifier une seule table d’objets.".into());
    };
    let prefix = item.strip_suffix("/Item.dat").unwrap();
    let localization = |locale: &str| -> Result<String> {
        let path = format!("{prefix}/L10N/{locale}/L10NString.dat");
        if !matches!(set.entries.get(&path), Some(Entry::Localization { .. })) {
            return Err(format!(
                "Les traductions des tables de jeu ne sont pas déclarées pour {locale}."
            )
            .into());
        }
        Ok(path)
    };
    Ok(pipeline::Request {
        client: client.clone(),
        schema_set: schema,
        mapping,
        prepared: prepared.to_path_buf(),
        steam_manifest: manifest.to_path_buf(),
        english: localization("en-US")?,
        localized: localization(&profile.locale)?,
        locale: profile.locale,
        images: profile.images,
    })
}

fn client_distribution(work: &Path) -> Result<&'static str> {
    // Only the non-secret distribution selector is interpreted.
    let config = [
        "raw/Aion2/Config/DefaultBuildConfig.ini",
        "raw/AION2/Config/DefaultBuildConfig.ini",
    ]
    .into_iter()
    .map(|p| work.join(p))
    .find(|p| p.is_file())
    .ok_or("Métadonnées de distribution absentes du client lu.")?;
    distribution(&read_bytes(&config)?).ok_or_else(|| "Distribution du client non reconnue.".into())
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
                && matches!(
                    value.trim().trim_matches('"'),
                    "GLOBAL_LIVE_DIST" | "GLOBAL_QA_LIVECOPY"
                ))
            .then_some("global")
        })
}
fn classify(default: FailureKind, error: impl ToString) -> Failure {
    let detail = error.to_string();
    let lower = detail.to_ascii_lowercase();
    let kind = if lower.contains("cancel") {
        FailureKind::Cancelled
    } else if lower.contains("unable to open database file") {
        FailureKind::Storage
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

pub(super) fn priority(control: &mut Control<'_>) -> Result<()> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            GetCurrentThread, GetThreadPriority, SetThreadPriority, THREAD_PRIORITY_LOWEST,
        };
        // Lower CPU priority only. Background mode also deprioritizes disk I/O
        // and memory, which can stall the SQLite writer and archive validation.
        // Each job starts on a fresh thread; there is no background mode to end.
        if unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) } == 0 {
            return Err(io::Error::last_os_error().into());
        }
        control.metrics(
            "worker.scheduling",
            serde_json::json!({
                "platform": "windows",
                "cpu_policy": "lowest",
                "thread_priority": unsafe { GetThreadPriority(GetCurrentThread()) },
                "io_policy": "inherited",
                "background_mode_requested": false
            }),
        );
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn nice(increment: i32) -> i32;
        }
        if unsafe { nice(10) } == -1 {
            return Err(io::Error::last_os_error().into());
        }
        control.metrics(
            "worker.scheduling",
            serde_json::json!({
                "platform": "linux", "cpu_policy": "nice_increment_10", "io_policy": "inherited"
            }),
        );
    }
    #[cfg(not(any(windows, target_os = "linux")))]
    let _ = control;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicBool;
    #[cfg(windows)]
    #[test]
    fn catalogue_worker_reduces_cpu_priority_without_background_io_mode() {
        std::thread::spawn(|| {
            use windows_sys::Win32::{
                Foundation::{ERROR_THREAD_MODE_NOT_BACKGROUND, GetLastError},
                System::Threading::{
                    GetCurrentThread, GetThreadPriority, SetThreadPriority,
                    THREAD_MODE_BACKGROUND_END, THREAD_PRIORITY_LOWEST,
                },
            };
            let cancel = AtomicBool::new(false);
            let mut events = Vec::new();
            priority(
                &mut Control::new(&cancel, &mut |_| {})
                    .with_timing(&mut |event| events.push(event)),
            )
            .unwrap();
            assert_eq!(
                unsafe { GetThreadPriority(GetCurrentThread()) },
                THREAD_PRIORITY_LOWEST
            );
            // This would succeed if background mode were still active. The
            // thread is disposable, so even a regression cannot affect siblings.
            let ended =
                unsafe { SetThreadPriority(GetCurrentThread(), THREAD_MODE_BACKGROUND_END) };
            let error = unsafe { GetLastError() };
            assert_eq!(ended, 0);
            assert_eq!(error, ERROR_THREAD_MODE_NOT_BACKGROUND);
            let details = events
                .iter()
                .find(|e| e.block == "worker.scheduling")
                .unwrap()
                .details
                .as_ref()
                .unwrap();
            assert_eq!(details["background_mode_requested"], false);
            assert_eq!(details["thread_priority"], THREAD_PRIORITY_LOWEST);
        })
        .join()
        .unwrap();
    }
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
    fn missing_previous_catalogue_does_not_block_a_fresh_import() {
        let f = Fixture::new();
        let store = f.0.join("game-data");
        fs::create_dir_all(&store).unwrap();
        let mut previous = cache(&store);
        // The build keeps its installation snapshot even if a later scan clears
        // the missing catalogue from preferences.
        fs::remove_file(&previous.path).unwrap();
        let output = catalogue_path(&store, "next");
        fs::create_dir_all(output.parent().unwrap()).unwrap();
        assert!(
            !seed_previous(
                &store,
                &previous,
                &output,
                &mut control!(&AtomicBool::new(false))
            )
            .unwrap()
        );
        assert!(!output.exists());
        assert!(
            seed_previous(
                &store,
                &previous,
                &output,
                &mut control!(&AtomicBool::new(true))
            )
            .is_err()
        );
        let error = cached(&store, &previous, &mut control!(&AtomicBool::new(false))).unwrap_err();
        assert!(
            error
                .to_string()
                .contains(&previous.path.display().to_string())
        );

        previous = cache(&store);
        fs::write(&previous.path, b"corrupt existing catalogue").unwrap();
        assert!(
            seed_previous(
                &store,
                &previous,
                &output,
                &mut control!(&AtomicBool::new(false))
            )
            .is_err()
        );
        assert!(!output.exists());
    }

    #[test]
    fn previous_catalogue_is_copied_for_change_tracking() {
        let f = Fixture::new();
        let previous = cache(&f.0);
        let output = f.0.join("next.sqlite");
        assert!(
            seed_previous(
                &f.0,
                &previous,
                &output,
                &mut control!(&AtomicBool::new(false))
            )
            .unwrap()
        );
        assert_eq!(fs::read(output).unwrap(), fs::read(previous.path).unwrap());
    }

    #[test]
    fn flat_catalogue_paths_allow_windows_sqlite_staging_and_publication() {
        let f = Fixture::new();
        let store = f.0.join("game-data");
        let run = random().unwrap();
        let output = catalogue_path(&store, &run);
        let staging = output
            .parent()
            .unwrap()
            .join(format!(".catalogue-{}", random().unwrap()));
        fs::create_dir_all(&staging).unwrap();
        // Exercise the SQLite file and rollback journal at the deepest point
        // used by target_export -> items, under a real Windows temp directory.
        let staged = staging.join(format!(".items-{}.sqlite3", random().unwrap()));
        let mut candidate = cache(&staging);
        fs::rename(&candidate.path, &staged).unwrap();
        let db = rusqlite::Connection::open(&staged).unwrap();
        db.execute_batch("BEGIN IMMEDIATE; CREATE TABLE staging_check(value INTEGER); INSERT INTO staging_check VALUES(1); COMMIT;").unwrap();
        assert_eq!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        drop(db);
        fs::rename(&staged, &output).unwrap();
        fs::remove_dir(&staging).unwrap();
        candidate.path = output;
        candidate.sha256 = hash(&candidate.path, &mut control!(&AtomicBool::new(false))).unwrap();
        prepare_publication(&store, &candidate, &mut control!(&AtomicBool::new(false)))
            .unwrap()
            .commit()
            .unwrap();
        assert_eq!(
            catalogue_identity(&f.0.join("data.sqlite")).unwrap(),
            candidate.client
        );
        assert_eq!(candidate.path.parent().unwrap(), store.join("catalogues"));
    }

    #[test]
    fn sqlite_open_failures_are_storage_errors() {
        let error = classify(
            FailureKind::Coverage,
            "unable to open database file: candidate.sqlite",
        );
        assert_eq!(error.kind, FailureKind::Storage);
    }

    #[test]
    fn cancelled_or_corrupt_publication_preserves_previous_shared_database() {
        let f = Fixture::new();
        let store = f.0.join("game-data");
        fs::create_dir_all(&store).unwrap();
        let c = cache(&store);
        let mirror_path = f.0.join("data.sqlite");
        fs::write(&mirror_path, b"previous").unwrap();
        assert!(prepare_publication(&store, &c, &mut control!(&AtomicBool::new(true))).is_err());
        assert_eq!(fs::read(&mirror_path).unwrap(), b"previous");
        let mut corrupt = c.clone();
        corrupt.sha256 = "0".repeat(64);
        assert!(
            prepare_publication(&store, &corrupt, &mut control!(&AtomicBool::new(false))).is_err()
        );
        assert_eq!(fs::read(&mirror_path).unwrap(), b"previous");
        let publication =
            prepare_publication(&store, &c, &mut control!(&AtomicBool::new(false))).unwrap();
        drop(publication);
        assert_eq!(fs::read(&mirror_path).unwrap(), b"previous");
        prepare_publication(&store, &c, &mut control!(&AtomicBool::new(false)))
            .unwrap()
            .commit()
            .unwrap();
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
            Some(f.0.canonicalize().unwrap().join("archive.hex"))
        );
        assert_eq!(p.locale, "fr-FR");
        assert_eq!(
            distribution(b"NCCRAppIDKey=GLOBAL_LIVE_DIST\nSecret=not-a-region"),
            Some("global")
        );
        assert_eq!(distribution(b"NCCRAppIDKey=UNKNOWN"), None);
        assert_eq!(
            distribution(b"NCCRAppIDKey=GLOBAL_QA_LIVECOPY"),
            Some("global")
        );
        assert_eq!(distribution(b"NCCRAppIDKey=GLOBAL_QA_UNKNOWN"), None);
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
    fn steam_fixture(f: &Fixture) -> (PathBuf, PathBuf) {
        let root = f.0.join("steamapps/common/AION2");
        fs::create_dir_all(root.join("Content/Paks")).unwrap();
        fs::write(root.join("Content/Paks/test.pak"), b"unchanged archives").unwrap();
        let manifest = f.0.join("steamapps/appmanifest_3393110.acf");
        write_manifest(&manifest, "123", "456", "english", "1");
        (root, manifest)
    }
    fn write_manifest(path: &Path, build: &str, depot: &str, language: &str, played: &str) {
        fs::write(
            path,
            format!(
                r#""AppState" {{ "appid" "3393110" "installdir" "AION2"
            "buildid" "{build}" "StateFlags" "4" "LastPlayed" "{played}"
            "MountedConfig" {{ "language" "{language}" }}
            "InstalledDepots" {{ "3393111" {{ "manifest" "{depot}" "size" "18" }} }} }}"#
            ),
        )
        .unwrap();
    }
    #[test]
    fn steam_bookkeeping_does_not_invalidate_automatic_or_selected_manifests() {
        let f = Fixture::new();
        let (root, manifest) = steam_fixture(&f);
        let auto = stamp(&root, None).unwrap();
        let selected = stamp_with_manifest(&root, None, Some(&manifest)).unwrap();
        write_manifest(&manifest, "123", "456", "english", "999");
        assert_eq!(auto, stamp(&root, None).unwrap());
        assert_eq!(
            selected,
            stamp_with_manifest(&root, None, Some(&manifest)).unwrap()
        );
        for (build, depot, language) in [
            ("124", "456", "english"),
            ("123", "789", "english"),
            ("123", "456", "french"),
        ] {
            write_manifest(&manifest, build, depot, language, "999");
            assert_ne!(auto, stamp(&root, None).unwrap());
            assert_ne!(
                selected,
                stamp_with_manifest(&root, None, Some(&manifest)).unwrap()
            );
        }
    }

    #[test]
    fn installed_steam_manifest_takes_priority_over_a_saved_copy() {
        let f = Fixture::new();
        let (root, installed) = steam_fixture(&f);
        let copy = f.0.join("old.acf");
        write_manifest(&copy, "122", "456", "english", "1");
        assert_eq!(
            stamp(&root, None).unwrap(),
            stamp_with_manifest(&root, None, Some(&copy)).unwrap()
        );
        let copied_root = f.0.join("copy");
        fs::create_dir_all(copied_root.join("Content/Paks")).unwrap();
        fs::copy(
            root.join("Content/Paks/test.pak"),
            copied_root.join("Content/Paks/test.pak"),
        )
        .unwrap();
        let mut i = super::super::tests::installation();
        i.root = root;
        i.manifest = Some(copy.clone());
        assert_eq!(
            manifest(&i, &inputs(&i).unwrap())
                .unwrap()
                .canonicalize()
                .unwrap(),
            installed.canonicalize().unwrap()
        );
        i.root = copied_root;
        assert_eq!(manifest(&i, &inputs(&i).unwrap()).unwrap(), copy);
    }
    #[test]
    fn completed_candidate_resumes_after_launch_without_reopening_the_archives() {
        let f = Fixture::new();
        let (root, manifest) = steam_fixture(&f);
        let store = f.0.join("game-data");
        fs::create_dir_all(store.join("work")).unwrap();
        fs::create_dir_all(store.join("catalogues")).unwrap();
        let candidate = cache(&store);
        let old_run = "a".repeat(32);
        let next_run = "b".repeat(32);
        fs::rename(&candidate.path, catalogue_path(&store, &old_run)).unwrap();
        let i = Installation {
            id: key(&root),
            stamp: stamp(&root, None).unwrap(),
            root,
            profile: None,
            manifest: None,
            client: Some(candidate.client.clone()),
            consent: Consent::Accepted,
            consent_stamp: None,
            catalogue: None,
            failure: None,
            report: None,
            waiting_schema: false,
            attempted_schema: None,
        };
        let source_fingerprint =
            content_fingerprint(&game_data::inventory(&i.root).unwrap()).unwrap();
        let revision = format!(
            "{}:{}",
            schema_token(&i),
            game_data::target_export::reader_revision()
        );
        let checkpoint = ExtractionCheckpoint {
            format: 1,
            stamp: i.stamp.clone(),
            source_fingerprint: None,
            client: candidate.client,
            decoded_run: old_run.clone(),
            decryption_sha256: String::new(),
            candidate: Some(CheckpointCatalogue {
                run: old_run.clone(),
                sha256: candidate.sha256.clone(),
                revision: revision.clone(),
                previous_sha256: None,
            }),
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_| {};
        let mut events = Vec::new();
        let mut timing = |e| events.push(e);
        let fresh = build(
            &store,
            &i,
            &"f".repeat(32),
            &mut Control::new(&cancel, &mut progress).with_timing(&mut timing),
        );
        assert!(fresh.is_err());
        assert!(events.iter().any(|e| e.block == "archives.read"));
        assert!(!events.iter().any(|e| e.block.starts_with("inventory.")));
        save_checkpoint(&store, &i, &checkpoint).unwrap();
        write_manifest(&manifest, "123", "456", "english", "999");
        let cancel = AtomicBool::new(false);
        let mut progress = |_| {};
        let mut control = Control::new(&cancel, &mut progress);
        // The fixture only contains an inventory file, not a readable archive.
        let result = build(&store, &i, &next_run, &mut control)
            .map_err(|e| e.failure.detail)
            .unwrap();
        assert_eq!(result.catalogue.path, catalogue_path(&store, &next_run));
        assert_eq!(result.catalogue.sha256, candidate.sha256);
        assert_eq!(
            result.catalogue.source_fingerprint,
            Some(source_fingerprint)
        );
        assert!(read_checkpoint(&store, &i, "124").is_none());
        assert!(
            resume_candidate(
                &store,
                &i,
                &"c".repeat(32),
                &checkpoint,
                "changed-reader",
                &mut control
            )
            .unwrap()
            .is_none()
        );

        // Preserve the SQLite identity but change its bytes.
        let db = rusqlite::Connection::open(catalogue_path(&store, &old_run)).unwrap();
        db.execute_batch("CREATE TABLE changed(value INTEGER);")
            .unwrap();
        drop(db);
        let corrupt_run = "d".repeat(32);
        assert!(
            resume_candidate(
                &store,
                &i,
                &corrupt_run,
                &checkpoint,
                &revision,
                &mut control
            )
            .is_err()
        );
        assert!(!catalogue_path(&store, &corrupt_run).exists());
    }
    #[test]
    fn decrypted_checkpoint_rejects_a_modified_payload_before_reuse() {
        let f = Fixture::new();
        let run = "e".repeat(32);
        let decoded = f.0.join("work").join(&run).join("decoded");
        fs::create_dir_all(&decoded).unwrap();
        let path = decoded.join("Skill.bin");
        let bytes = b"saved rows";
        fs::write(&path, bytes).unwrap();
        let hash = hex::encode(Sha256::digest(bytes));
        let report = game_data::assets::Decryption {
            payload_stage: Some("decrypted".into()),
            protection: Some(game_data::schema_set::PROTECTION.into()),
            reader_revision: Some(game_data::schema_set::reader_revision()),
            app_version: Some("2.0.15".into()),
            files: vec![game_data::assets::DecodedAsset {
                path: "Skill.dat".into(),
                source_sha256: hash.clone(),
                output_sha256: hash,
                family: "table".into(),
                bytes: bytes.len(),
            }],
            errors: vec![],
        };
        let report = serde_json::to_vec(&report).unwrap();
        fs::write(decoded.join("decryption.json"), &report).unwrap();
        let checkpoint = ExtractionCheckpoint {
            format: 1,
            stamp: "stamp".into(),
            source_fingerprint: None,
            client: ClientIdentity {
                version: "123".into(),
                region: "global".into(),
            },
            decoded_run: run,
            decryption_sha256: hex::encode(Sha256::digest(&report)),
            candidate: None,
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_| {};
        let mut control = Control::new(&cancel, &mut progress);
        assert_eq!(
            resume_decoded(&f.0, &checkpoint, &mut control).unwrap(),
            decoded
        );
        fs::write(path, b"other rows").unwrap();
        assert!(resume_decoded(&f.0, &checkpoint, &mut control).is_err());
    }
    #[test]
    fn final_extraction_check_ignores_launch_but_rejects_depot_and_archive_changes() {
        let f = Fixture::new();
        let (root, manifest) = steam_fixture(&f);
        let i = Installation {
            id: key(&root),
            stamp: stamp(&root, None).unwrap(),
            root,
            profile: None,
            manifest: None,
            client: None,
            catalogue: None,
            report: None,
            failure: None,
            consent: Consent::Accepted,
            consent_stamp: None,
            waiting_schema: false,
            attempted_schema: None,
        };
        let cancel = AtomicBool::new(false);
        let mut events = Vec::new();
        let mut progress = |_| {};
        let mut timing = |e| events.push(e);
        let mut control = Control::new(&cancel, &mut progress).with_timing(&mut timing);
        write_manifest(&manifest, "123", "456", "english", "999");
        assert!(verify_extraction_sources(&i, "inventory.after", &mut control).is_ok());
        write_manifest(&manifest, "124", "456", "english", "999");
        assert!(verify_extraction_sources(&i, "inventory.after", &mut control).is_err());
        write_manifest(&manifest, "123", "789", "english", "999");
        assert!(verify_extraction_sources(&i, "inventory.after", &mut control).is_err());
        write_manifest(&manifest, "123", "456", "english", "999");
        fs::write(i.root.join("Content/Paks/test.pak"), b"different archives").unwrap();
        assert!(verify_extraction_sources(&i, "inventory.after", &mut control).is_err());
        assert_eq!(
            events
                .iter()
                .filter(|e| e.block == "inventory.after" && e.duration_us.is_some())
                .count(),
            1
        );
    }
    #[test]
    fn legacy_catalogue_proof_survives_launch_but_rejects_changed_archive_bytes() {
        let f = Fixture::new();
        let (root, manifest) = steam_fixture(&f);
        let before = game_data::inventory(&root).unwrap();
        let mut old = cache(&f.0);
        old.source_fingerprint = Some(before.fingerprint.clone());
        let db = rusqlite::Connection::open(&old.path).unwrap();
        db.execute_batch("ALTER TABLE catalogue_manifest ADD COLUMN steam_manifest_sha256 TEXT;")
            .unwrap();
        db.execute(
            "UPDATE catalogue_manifest SET steam_manifest_sha256=?1",
            [discovery::steam_manifest(&manifest).unwrap().sha256],
        )
        .unwrap();
        drop(db);
        write_manifest(&manifest, "123", "456", "english", "999");
        let after = game_data::inventory(&root).unwrap();
        assert_ne!(before.fingerprint, after.fingerprint);
        assert_eq!(
            content_fingerprint(&before).unwrap(),
            content_fingerprint(&after).unwrap()
        );
        assert!(same_content(&old, &after).unwrap());
        old.source_fingerprint = Some(content_fingerprint(&before).unwrap());
        assert!(same_content(&old, &after).unwrap());
        fs::write(root.join("Content/Paks/test.pak"), b"different archives").unwrap();
        assert!(!same_content(&old, &game_data::inventory(&root).unwrap()).unwrap());
        old.source_fingerprint = Some(before.fingerprint);
        assert!(!same_content(&old, &game_data::inventory(&root).unwrap()).unwrap());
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
    #[test]
    fn choosing_the_paks_subdirectory_finds_the_installation_root() {
        let f = Fixture::new();
        let root = f.0.join("client");
        let paks = root.join("Aion2/Content/Paks");
        fs::create_dir_all(&paks).unwrap();
        assert_eq!(
            installation_root(&paks).unwrap(),
            root.canonicalize().unwrap()
        );
        assert_eq!(
            installation_root(&root).unwrap(),
            root.canonicalize().unwrap()
        );
        assert!(installation_root(&f.0).is_err());
    }
    #[test]
    fn automatic_request_selects_table_translations_among_three_locale_catalogues() {
        let f = Fixture::new();
        let profile = Profile {
            format: 1,
            client: None,
            archive_key_file: None,
            manifest_material_file: None,
            steam_manifest: None,
            schema_set: None,
            mapping: None,
            locale: locale(),
            images: None,
        };
        let request = catalogue_request(
            &f.0,
            profile,
            &ClientIdentity {
                version: "26581260".into(),
                region: "global".into(),
            },
            Path::new("prepared"),
            Path::new("appmanifest_3393110.acf"),
            &Control::new(&AtomicBool::new(false), &mut |_| {}),
        )
        .unwrap();
        assert_eq!(
            request.english,
            "AION2/Content/Data/Table/L10N/en-US/L10NString.dat"
        );
        assert_eq!(
            request.localized,
            "AION2/Content/Data/Table/L10N/fr-FR/L10NString.dat"
        );
    }
    #[test]
    fn automatic_request_matches_an_unlisted_build_and_rejects_changed_columns() {
        let f = Fixture::new();
        let prepared = f.0.join("prepared");
        let client = ClientIdentity {
            version: "99999999".into(),
            region: "global".into(),
        };
        let reference = SchemaSet::parse(include_bytes!(
            "../../resources/game-data/steam-27137957-global.schemas.json"
        ))
        .unwrap();
        assert!(reference.require_client(&client).is_err());
        let profile = || Profile {
            format: 1,
            client: None,
            archive_key_file: None,
            manifest_material_file: None,
            steam_manifest: None,
            schema_set: None,
            mapping: None,
            locale: locale(),
            images: None,
        };
        let cancel = AtomicBool::new(false);
        let mut progress = |_| {};
        let control = Control::new(&cancel, &mut progress);
        let manifest = f.0.join("appmanifest_3393110.acf");
        write_manifest(&manifest, &client.version, "1", "french", "1");

        for changed_columns in [false, true] {
            let mut files = Vec::new();
            for name in ["Item", "Skill"] {
                let path = format!("Aion2/Content/Data/Table/{name}.dat");
                let Entry::Table {
                    table_version,
                    column_hashes,
                    ..
                } = &reference.entries[&path]
                else {
                    unreachable!();
                };
                let mut hashes = column_hashes.join(",");
                if changed_columns && name == "Skill" {
                    hashes.push_str(",123");
                }
                let mut bytes = table_version.to_le_bytes().to_vec();
                bytes.extend(((hashes.len() + 1) as i32).to_le_bytes());
                bytes.extend(hashes.bytes());
                bytes.push(0);
                bytes.extend(0_i32.to_le_bytes());
                let output = prepared.join(Path::new(&path).with_extension("bin"));
                fs::create_dir_all(output.parent().unwrap()).unwrap();
                fs::write(output, &bytes).unwrap();
                let hash = hex::encode(Sha256::digest(&bytes));
                files.push(game_data::assets::DecodedAsset {
                    path,
                    source_sha256: hash.clone(),
                    output_sha256: hash,
                    family: "table".into(),
                    bytes: bytes.len(),
                });
            }
            let report = game_data::assets::Decryption {
                reader_revision: Some(game_data::schema_set::reader_revision()),
                protection: Some(reference.protection.clone()),
                payload_stage: Some("decrypted".into()),
                app_version: Some("2.0.15".into()),
                files,
                errors: vec![],
            };
            fs::write(
                prepared.join("decryption.json"),
                serde_json::to_vec(&report).unwrap(),
            )
            .unwrap();

            let request =
                catalogue_request(&f.0, profile(), &client, &prepared, &manifest, &control);
            if changed_columns {
                let error = request.err().unwrap().to_string();
                assert!(
                    error.contains("Skill.dat : column hashes mismatch"),
                    "{error}"
                );
            } else {
                let request = request.unwrap();
                assert_eq!(request.client, client);
                let set = SchemaSet::parse(&fs::read(request.schema_set).unwrap()).unwrap();
                assert_eq!(set.id, reference.id);
                assert_eq!(set.mapping_sha256, reference.mapping_sha256);
                assert_eq!(set.app_version.as_deref(), Some("2.0.15"));
                set.require_client(&client).unwrap();
                let other_region = ClientIdentity {
                    region: "unknown".into(),
                    ..client.clone()
                };
                assert!(
                    catalogue_request(
                        &f.0,
                        profile(),
                        &other_region,
                        &prepared,
                        &manifest,
                        &control
                    )
                    .is_err()
                );
            }
        }
    }

    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT and fresh AETHERIS_TEST_WORK for real automatic images"]
    fn real_auto_images_extract_icons_sprites_maps_and_levels() {
        let root = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let work = PathBuf::from(std::env::var_os("AETHERIS_TEST_WORK").unwrap());
        fs::create_dir_all(&work).unwrap();
        let material = include_bytes!("../../resources/game-data/steam-26581260.reader");
        let cancel = AtomicBool::new(false);
        let mut last = std::time::Instant::now();
        let mut progress = |p: crate::game_data::reader::Progress| {
            if last.elapsed().as_secs() >= 10 {
                eprintln!(
                    "{:?} {}/{} · {}",
                    p.phase,
                    p.completed,
                    p.total,
                    p.path.as_deref().unwrap_or("")
                );
                last = std::time::Instant::now();
            }
        };
        let images = extract_images(
            &paks(&root).unwrap(),
            Path::new("resources/game-data/steam-26581260.usmap"),
            material[..32].try_into().unwrap(),
            &work,
            &mut Control::new(&cancel, &mut progress),
        )
        .unwrap();
        let summary: serde_json::Value =
            serde_json::from_slice(&fs::read(work.join("images.json")).unwrap()).unwrap();
        eprintln!("Automatic images: {summary}");
        assert!(images.join("extraction.json").is_file());
        assert!(images.join("ui-sprites.json").is_file());
        assert!(images.join("world-maps.json").is_file());
        assert!(summary["icons"]["sprites"].as_u64().unwrap() > 1000);
        assert!(summary["maps"]["levels"].as_u64().unwrap() > 100);
        assert!(summary["maps"]["textures"].as_u64().unwrap() > 1000);
        assert_eq!(summary["maps"]["level_errors"], 0);
        assert_eq!(summary["maps"]["texture_errors"], 0);
    }

    #[test]
    #[ignore = "requires an already read client in AETHERIS_TEST_PREPARED, AETHERIS_TEST_MANIFEST and AETHERIS_TEST_STORE"]
    fn real_prepared_client_normalizes_with_automatic_inputs() {
        let store = PathBuf::from(std::env::var_os("AETHERIS_TEST_STORE").unwrap());
        std::fs::create_dir_all(&store).unwrap();
        let prepared = PathBuf::from(std::env::var_os("AETHERIS_TEST_PREPARED").unwrap());
        let manifest = PathBuf::from(std::env::var_os("AETHERIS_TEST_MANIFEST").unwrap());
        let steam = discovery::steam_manifest(&manifest).unwrap();
        let client = ClientIdentity {
            version: steam.build_id,
            region: client_distribution(prepared.parent().unwrap())
                .unwrap()
                .into(),
        };
        let profile = Profile {
            format: 1,
            client: None,
            archive_key_file: None,
            manifest_material_file: None,
            steam_manifest: None,
            schema_set: None,
            mapping: None,
            locale: locale(),
            images: None,
        };
        let cancel = AtomicBool::new(false);
        let request = catalogue_request(
            &store,
            profile,
            &client,
            &prepared,
            &manifest,
            &Control::new(&cancel, &mut |_| {}),
        )
        .unwrap();
        let output = catalogue_path(&store, &random().unwrap());
        let mut last = std::time::Instant::now();
        let mut progress = |p: crate::game_data::reader::Progress| {
            if last.elapsed() > std::time::Duration::from_secs(15) {
                eprintln!(
                    "{:?} {}/{} · {}",
                    p.phase,
                    p.completed,
                    p.total,
                    p.path.as_deref().unwrap_or("")
                );
                last = std::time::Instant::now();
            }
        };
        pipeline::export(&request, &output, &mut Control::new(&cancel, &mut progress)).unwrap();
        let db = rusqlite::Connection::open(&output).unwrap();
        let items: i64 = db
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
            .unwrap();
        assert!(items > 0);
        assert_eq!(catalogue_identity(&output).unwrap(), client);
        assert_eq!(
            db.query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
                .unwrap(),
            "ok"
        );
        eprintln!("Validated catalogue: {items} items; {}", output.display());
    }
}
