//! Offline preparation and signing, separate from application releases.
use super::*;
use ed25519_dalek::{Signer, SigningKey};

fn write_synced(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut file = fs::File::create(path)?;
    file.write_all(bytes)?;
    // Windows FlushFileBuffers requires a handle opened for writing.
    sync(&file)?;
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plan {
    pub revision: u64,
    pub compatible_clients: Vec<ClientIdentity>,
    pub files: Vec<Input>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Input {
    pub source: PathBuf,
    pub path: String,
    pub kind: Kind,
}
impl Plan {
    pub fn load(path: &Path) -> Result<Self> {
        let mut plan: Self = serde_json::from_slice(&read_bounded(path, MAX_MANIFEST)?)?;
        let parent = path.canonicalize()?.parent().unwrap().to_owned();
        for file in &mut plan.files {
            if file.source.is_relative() {
                file.source = parent.join(&file.source);
            }
        }
        Ok(plan)
    }
}

/// This describes compiled production capabilities, not every native capability
/// of a neighboring research checkout. No runtime DLL download is involved.
pub fn reader_profile() -> serde_json::Value {
    serde_json::json!({
        "format":1,"engine":"unreal","implementation":"aetheris-rust",
        "decoder_revision":super::super::schema_set::reader_revision(),
        "cargo_lock_sha256":hex::encode(Sha256::digest(include_bytes!("../../Cargo.lock"))),
        "codecs":["none","oodle/oozextract@0.5.7","lz4/lz4_flex@0.11.6"],
        "external_native_libraries":[],"acl":false,"dotnet":false,"repak":false,
        "research_references":[
            {"project":"KiskEmu vendored CUE4Parse","revision":"8fa7095fe2566fd847fcdb81d745616135cd0a63","vendored_tree":"11aab6111219ea72a0bf831008cbaeb5b06a9b12","role":"format reference, not a distributed binary"},
            {"project":"CUE4Parse icon preparation","revision":"4d2301a8eb129f593f1c76ff82612400801f1a94","role":"offline maintainer tool only","patches":["Microsoft.Bcl.Memory=10.0.15","CentralPackageTransitivePinningEnabled=true"],"submodules_built":[]}
        ],
        "limits":"PAK v11 compact entries; IoStore v5; explicit supported DAT families; no ACL animation conversion or Unity TPK support"
    })
}
pub(super) fn verify_reader(path: &Path) -> Result<()> {
    let mut supplied: serde_json::Value =
        serde_json::from_slice(&read_bounded(path, MAX_MANIFEST)?)?;
    let mut expected = reader_profile();
    // The complete lockfile is provenance, not a compatibility switch: changing
    // an unrelated GUI dependency must not invalidate a prepared data bundle.
    if !supplied["cargo_lock_sha256"].as_str().is_some_and(hash_key) {
        return Err(invalid("resource reader has no valid lockfile provenance").into());
    }
    supplied
        .as_object_mut()
        .ok_or_else(|| invalid("invalid reader profile"))?
        .remove("cargo_lock_sha256");
    expected
        .as_object_mut()
        .unwrap()
        .remove("cargo_lock_sha256");
    if supplied != expected {
        return Err(
            invalid("resource reader capabilities differ from this compiled reader").into(),
        );
    }
    Ok(())
}

/// Produce a reviewable, unsigned bundle. Private keys are never created here.
pub fn prepare(plan: &Plan, output: &Path) -> Result<Manifest> {
    if output.exists() {
        return Err(invalid("resource preparation requires a fresh directory").into());
    }
    let mut manifest = Manifest {
        format: 1,
        revision: plan.revision,
        compatible_clients: plan.compatible_clients.clone(),
        files: vec![],
    };
    for file in &plan.files {
        let size = fs::metadata(&file.source)?.len();
        manifest.files.push(Resource {
            path: file.path.clone(),
            size,
            sha256: "0".repeat(64),
            kind: file.kind,
        });
    }
    // Validate every destination and bound before writing anything.
    validate(&manifest)?;
    if plan
        .compatible_clients
        .iter()
        .any(|c| c.version.is_empty() || c.region.is_empty())
    {
        return Err(invalid("empty resource client identity").into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
    let staging = Staging(parent.join(format!(".resource-package-{}", hex::encode(random))));
    fs::create_dir(&staging.0)?;
    for (input, resource) in plan.files.iter().zip(&mut manifest.files) {
        let destination = staging.0.join(&resource.path);
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&destination)?;
        if io::copy(
            &mut fs::File::open(&input.source)?.take(resource.size + 1),
            &mut file,
        )? != resource.size
        {
            return Err(invalid("resource input changed during preparation").into());
        }
        sync(&file)?;
        resource.sha256 = crate::companion::manifest::hash(&destination)?;
    }
    verify_files(&staging.0, &manifest)?;
    let bytes = serde_json::to_vec_pretty(&manifest)?;
    if bytes.len() > MAX_MANIFEST {
        return Err(invalid("resource manifest exceeds limit").into());
    }
    write_synced(&staging.0.join(MANIFEST), &bytes)?;
    fs::rename(&staging.0, output)?;
    Ok(manifest)
}

/// Sign exactly the reviewed manifest, after rechecking every payload.
pub fn sign(directory: &Path, key: &SigningKey) -> Result<Manifest> {
    let bytes = read_bounded(&directory.join(MANIFEST), MAX_MANIFEST)?;
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    validate(&manifest)?;
    verify_files(directory, &manifest)?;
    let signature = key.sign(&bytes).to_bytes();
    authenticate(&bytes, &signature, &key.verifying_key())?;
    crate::engine_ini::storage::atomic_replace(&directory.join(SIGNATURE), &signature, None)?;
    Ok(manifest)
}

/// Verify a prepared distribution without installing or selecting it.
pub fn verify(directory: &Path, key: &VerifyingKey) -> Result<Manifest> {
    Ok(read_bundle(directory, key)?.manifest)
}

/// Authenticate metadata only, for publication rollback checks. This does not
/// certify the presence or integrity of any payload.
pub fn manifest(directory: &Path, key: &VerifyingKey) -> Result<Manifest> {
    authenticate(
        &read_bounded(&directory.join(MANIFEST), MAX_MANIFEST)?,
        &read_bounded(&directory.join(SIGNATURE), 64)?,
        key,
    )
}

/// Transfer container for maintainers. Players download the individual signed
/// resources, so a corrupt ZIP can never bypass the normal installation checks.
pub fn archive(directory: &Path, output: &Path) -> Result<()> {
    let bytes = read_bounded(&directory.join(MANIFEST), MAX_MANIFEST)?;
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    validate(&manifest)?;
    verify_files(directory, &manifest)?;
    let file = fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    let result = (|| {
        let mut zip = zip::ZipWriter::new(file);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated);
        zip.start_file(MANIFEST, options)?;
        zip.write_all(&bytes)?;
        for resource in &manifest.files {
            zip.start_file(&resource.path, options)?;
            if io::copy(
                &mut fs::File::open(check_path(directory, &resource.path)?)?
                    .take(resource.size + 1),
                &mut zip,
            )? != resource.size
            {
                return Err(invalid("resource changed during archiving").into());
            }
        }
        sync(&zip.finish()?)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(output);
    }
    result
}

/// Unpack only declared files from a reviewed archive with an explicit SHA-256.
/// The result is unsigned until the separate signing step rechecks its files.
pub fn stage(archive: &Path, sha256: &str, output: &Path) -> Result<Manifest> {
    if output.exists()
        || !hash_key(sha256)
        || fs::metadata(archive)?.len() > MAX_BUNDLE
        || crate::companion::manifest::hash(archive)? != sha256
    {
        return Err(
            invalid("fresh staging directory and matching bounded archive hash required").into(),
        );
    }
    let mut zip = zip::ZipArchive::new(fs::File::open(archive)?)?;
    let mut bytes = Vec::new();
    zip.by_name(MANIFEST)?
        .take(MAX_MANIFEST as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > MAX_MANIFEST {
        return Err(invalid("archive manifest exceeds limit").into());
    }
    let manifest: Manifest = serde_json::from_slice(&bytes)?;
    validate(&manifest)?;
    let mut names: BTreeSet<String> = manifest.files.iter().map(|f| f.path.clone()).collect();
    names.insert(MANIFEST.into());
    if names.len() != zip.len() || zip.file_names().any(|p| !names.contains(p)) {
        return Err(invalid("archive has undeclared or duplicate entries").into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
    let staging = Staging(parent.join(format!(".resource-stage-{}", hex::encode(random))));
    fs::create_dir(&staging.0)?;
    for resource in &manifest.files {
        let mut entry = zip.by_name(&resource.path)?;
        if entry.size() != resource.size
            || entry.unix_mode().is_some_and(|m| m & 0o170000 == 0o120000)
            || entry.is_dir()
        {
            return Err(invalid("archive entry differs from declared regular file").into());
        }
        let destination = staging.0.join(&resource.path);
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(destination)?;
        if io::copy(&mut (&mut entry).take(resource.size + 1), &mut file)? != resource.size {
            return Err(invalid("archive entry size mismatch").into());
        }
        sync(&file)?;
    }
    verify_files(&staging.0, &manifest)?;
    write_synced(&staging.0.join(MANIFEST), &bytes)?;
    fs::rename(&staging.0, output)?;
    Ok(manifest)
}
