//! Signed, independently versioned data resources. Installation is entirely
//! local; the updater downloads only authenticated resources, never game files.
use super::{
    ClientIdentity,
    catalog::{Catalog, Result},
    schema::Schema,
};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeSet,
    fs,
    io::{self, Read, Write},
    path::{Path, PathBuf},
};

const MANIFEST: &str = "resources.json";
const SIGNATURE: &str = "resources.sig";
const MAX_MANIFEST: usize = 64 * 1024;
const MAX_FILE: u64 = 2 * 1024 * 1024 * 1024;
const MAX_BUNDLE: u64 = 4 * 1024 * 1024 * 1024;

#[path = "resource_catalogue.rs"]
mod catalogue;
#[path = "resource_package.rs"]
pub mod package;
#[path = "resource_updates.rs"]
pub mod updates;

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Manifest {
    pub format: u32,
    pub revision: u64,
    pub compatible_clients: Vec<ClientIdentity>,
    pub files: Vec<Resource>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Resource {
    pub path: String,
    pub sha256: String,
    pub size: u64,
    pub kind: Kind,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Schema,
    SchemaSet,
    Mapping,
    Catalogue,
    ReaderProfile,
    Notice,
}

pub struct Bundle {
    pub directory: PathBuf,
    pub manifest: Manifest,
}
fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}
fn read_bounded(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(invalid("resource exceeds size limit").into());
    }
    Ok(bytes)
}
fn hash_key(key: &str) -> bool {
    key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit())
}
fn valid_path(path: &str) -> bool {
    !path.is_empty()
        && !path.contains(['\\', ':', '\0', '?', '#', '%', '*', '<', '>', '|', '"'])
        && !path.chars().any(char::is_control)
        && path.split('/').all(|p| {
            let base = p.split('.').next().unwrap_or("").to_ascii_uppercase();
            !p.is_empty()
                && p != "."
                && p != ".."
                && !p.ends_with(['.', ' '])
                && !matches!(
                    base.as_str(),
                    "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$"
                )
                && !(base.len() == 4
                    && (base.starts_with("COM") || base.starts_with("LPT"))
                    && matches!(base.as_bytes()[3], b'1'..=b'9'))
        })
        && !path
            .split('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(MANIFEST)
        && !path
            .split('/')
            .next()
            .unwrap_or("")
            .eq_ignore_ascii_case(SIGNATURE)
}

fn authenticate(bytes: &[u8], signature: &[u8], key: &VerifyingKey) -> Result<Manifest> {
    if bytes.len() > MAX_MANIFEST {
        return Err(invalid("resource manifest exceeds limit").into());
    }
    key.verify_strict(bytes, &Signature::from_slice(signature)?)
        .map_err(|_| invalid("invalid resource signature"))?;
    let manifest: Manifest = serde_json::from_slice(bytes)?;
    validate(&manifest)?;
    Ok(manifest)
}

fn validate(manifest: &Manifest) -> Result<()> {
    if manifest.format != 1
        || manifest.revision == 0
        || manifest.compatible_clients.is_empty()
        || manifest.files.is_empty()
    {
        return Err(invalid("unsupported or incomplete resource manifest").into());
    }
    if manifest
        .compatible_clients
        .iter()
        .any(|c| c.version.trim().is_empty() || c.region.trim().is_empty())
    {
        return Err(invalid("empty resource client identity").into());
    }
    let mut paths = BTreeSet::new();
    let mut total = 0u64;
    for file in &manifest.files {
        total = total
            .checked_add(file.size)
            .ok_or_else(|| invalid("resource bundle size overflow"))?;
        if !valid_path(&file.path)
            || !hash_key(&file.sha256)
            || file.size > MAX_FILE
            || total > MAX_BUNDLE
            || !paths.insert(file.path.to_lowercase())
        {
            return Err(invalid("invalid resource path, size or duplicate file").into());
        }
        for other in &manifest.files {
            if file
                .path
                .to_lowercase()
                .starts_with(&format!("{}/", other.path.to_lowercase()))
            {
                return Err(invalid("conflicting resource file and directory paths").into());
            }
        }
    }
    Ok(())
}

fn check_path(root: &Path, path: &str) -> Result<PathBuf> {
    let mut current = root.to_path_buf();
    if !fs::symlink_metadata(root)?.is_dir() {
        return Err(invalid("resource root is not a directory").into());
    }
    for part in path.split('/') {
        current.push(part);
        if fs::symlink_metadata(&current)?.file_type().is_symlink() {
            return Err(invalid("symbolic resource paths are not supported").into());
        }
    }
    if !fs::metadata(&current)?.is_file() {
        return Err(invalid("resource is not a regular file").into());
    }
    Ok(current)
}

fn verify_files(directory: &Path, manifest: &Manifest) -> Result<()> {
    for file in &manifest.files {
        let path = check_path(directory, &file.path)?;
        if fs::metadata(&path)?.len() != file.size
            || crate::companion::manifest::hash(&path)? != file.sha256
        {
            return Err(invalid("resource checksum or size mismatch").into());
        }
        match file.kind {
            Kind::SchemaSet => {
                let set =
                    super::schema_set::SchemaSet::parse(&read_bounded(&path, 16 * 1024 * 1024)?)?;
                if set.compatible_clients.is_empty()
                    || set
                        .compatible_clients
                        .iter()
                        .any(|c| !manifest.compatible_clients.contains(c))
                {
                    return Err(invalid(
                        "schema set compatibility is not covered by signed manifest",
                    )
                    .into());
                }
                let mapping = manifest
                    .files
                    .iter()
                    .find(|r| r.kind == Kind::Mapping && r.sha256 == set.mapping_sha256)
                    .ok_or_else(|| invalid("schema set mapping is absent from signed bundle"))?;
                let mapping = super::usmap::Mapping::parse(&read_bounded(
                    &check_path(directory, &mapping.path)?,
                    64 * 1024 * 1024,
                )?)?;
                set.validate_mapping(&mapping)?;
            }
            Kind::Schema => {
                let schema: Schema =
                    serde_json::from_slice(&read_bounded(&path, MAX_MANIFEST * 16)?)?;
                if schema.id.is_empty()
                    || schema.compatible_clients.is_empty()
                    || schema
                        .compatible_clients
                        .iter()
                        .any(|c| !manifest.compatible_clients.contains(c))
                {
                    return Err(
                        invalid("schema compatibility is not covered by signed manifest").into(),
                    );
                }
            }
            Kind::Catalogue => {
                catalogue::verify(&path, manifest)?;
            }
            Kind::ReaderProfile => package::verify_reader(&path)?,
            Kind::Notice => (),
            Kind::Mapping => (), // Integrity checked; parsing/compatibility still belongs to its reader.
        }
    }
    Ok(())
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Authenticity, all file hashes and client compatibility are checked before
/// changing a pointer. Earlier bundles remain available after any failure.
pub fn install(
    source: &Path,
    store: &Path,
    client: &ClientIdentity,
    key: &VerifyingKey,
) -> Result<Bundle> {
    let bytes = read_bounded(&source.join(MANIFEST), MAX_MANIFEST)?;
    let signature = read_bounded(&source.join(SIGNATURE), 64)?;
    let manifest = authenticate(&bytes, &signature, key)?;
    if !manifest.compatible_clients.contains(client) {
        return Err(invalid("resource bundle incompatible with selected client").into());
    }
    fs::create_dir_all(store)?;
    let _lease = crate::companion::Lease::acquire(&store.join(".resources.lock"))?;
    check_revision(store, &manifest, &bytes, key)?;
    let versions = store.join("versions");
    fs::create_dir_all(&versions)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
    let staging = Staging(versions.join(format!(".resources-{}", hex::encode(random))));
    fs::create_dir(&staging.0)?;
    for file in &manifest.files {
        let source = check_path(source, &file.path)?;
        let destination = staging.0.join(&file.path);
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut output = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)?;
        let mut input = fs::File::open(source)?.take(file.size + 1);
        if io::copy(&mut input, &mut output)? != file.size {
            return Err(invalid("resource changed while copying").into());
        }
        sync(&output)?;
    }
    for (name, contents) in [
        (MANIFEST, bytes.as_slice()),
        (SIGNATURE, signature.as_slice()),
    ] {
        let mut output = fs::File::create(staging.0.join(name))?;
        output.write_all(contents)?;
        sync(&output)?;
    }
    verify_files(&staging.0, &manifest)?;
    let id = hex::encode(Sha256::digest(&bytes));
    let directory = versions.join(&id);
    if directory.exists() {
        let existing = read_bundle(&directory, key)?;
        if read_bounded(&existing.directory.join(MANIFEST), MAX_MANIFEST)? != bytes {
            return Err(invalid("resource store content mismatch").into());
        }
    } else {
        fs::rename(&staging.0, &directory)?;
    }
    crate::engine_ini::storage::atomic_replace(
        &store.join("active.json"),
        &serde_json::to_vec(&id)?,
        None,
    )?;
    Ok(Bundle {
        directory,
        manifest,
    })
}

fn check_revision(
    store: &Path,
    manifest: &Manifest,
    bytes: &[u8],
    key: &VerifyingKey,
) -> Result<()> {
    if let Some(id) = active_id(store)? {
        // Authenticate the previous revision without requiring its payloads to
        // be intact: a new signed bundle must be able to repair damaged data.
        let directory = store.join("versions").join(&id);
        let previous_bytes = read_bounded(&directory.join(MANIFEST), MAX_MANIFEST)?;
        let previous_signature = read_bounded(&directory.join(SIGNATURE), 64)?;
        let previous = authenticate(&previous_bytes, &previous_signature, key)?;
        if hex::encode(Sha256::digest(&previous_bytes)) != id {
            return Err(
                invalid("previous resource metadata differs from its active identity").into(),
            );
        }
        if previous.revision > manifest.revision {
            return Err(invalid("resource rollback rejected").into());
        }
        if previous.revision == manifest.revision && previous_bytes.as_slice() != bytes {
            return Err(invalid("resource revision reused with different content").into());
        }
    }
    Ok(())
}

fn sync(file: &fs::File) -> io::Result<()> {
    match file.sync_all() {
        Err(error)
            if error.kind() == io::ErrorKind::Unsupported
                || (cfg!(windows) && error.raw_os_error() == Some(50)) =>
        {
            Ok(())
        }
        result => result,
    }
}
fn read_bundle(directory: &Path, key: &VerifyingKey) -> Result<Bundle> {
    let bytes = read_bounded(&directory.join(MANIFEST), MAX_MANIFEST)?;
    let signature = read_bounded(&directory.join(SIGNATURE), 64)?;
    let manifest = authenticate(&bytes, &signature, key)?;
    verify_files(directory, &manifest)?;
    Ok(Bundle {
        directory: directory.into(),
        manifest,
    })
}

/// Offline verification uses the pinned public key and the installed bytes;
/// an unavailable update source never requires deleting these resources.
pub fn active(store: &Path, key: &VerifyingKey) -> Result<Option<Bundle>> {
    let Some(id) = active_id(store)? else {
        return Ok(None);
    };
    let directory = store.join("versions").join(&id);
    let bundle = read_bundle(&directory, key)?;
    if hex::encode(Sha256::digest(read_bounded(
        &directory.join(MANIFEST),
        MAX_MANIFEST,
    )?)) != id
    {
        return Err(invalid("resource pointer hash mismatch").into());
    }
    Ok(Some(bundle))
}

impl Bundle {
    /// The supplied catalogue remains immutable. Local publication/selection is
    /// separate and must give a compatible locally extracted catalogue priority.
    pub fn catalogue(&self, client: &ClientIdentity) -> Option<PathBuf> {
        self.manifest
            .compatible_clients
            .contains(client)
            .then(|| {
                self.manifest
                    .files
                    .iter()
                    .find(|f| {
                        f.kind == Kind::Catalogue
                            && catalogue::client(&self.directory.join(&f.path))
                                .is_ok_and(|id| id == *client)
                    })
                    .map(|f| self.directory.join(&f.path))
            })
            .flatten()
    }
}

fn active_id(store: &Path) -> Result<Option<String>> {
    let pointer = store.join("active.json");
    let bytes = match read_bounded(&pointer, 1024) {
        Ok(bytes) => bytes,
        Err(error)
            if error
                .downcast_ref::<io::Error>()
                .is_some_and(|e| e.kind() == io::ErrorKind::NotFound) =>
        {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    let id: String = serde_json::from_slice(&bytes)?;
    if !hash_key(&id) {
        return Err(invalid("invalid active resource pointer").into());
    }
    Ok(Some(id))
}
