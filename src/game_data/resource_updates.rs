//! Bounded HTTPS downloads, authenticated before payload retrieval. Scheduling
//! is advisory; neither availability nor the retry file establishes trust.
use super::super::reader::{Control, Phase};
use super::*;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const RETRY: u64 = 15 * 60;
const INTERVAL: u64 = 60 * 60;

/// Resource tags are ignored by the companion's SemVer application updater.
pub fn channel(region: &str) -> Result<String> {
    if region.is_empty()
        || !region
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"_-".contains(&b))
    {
        return Err(invalid("invalid resource distribution region").into());
    }
    Ok(format!(
        "https://github.com/{}/releases/download/game-data-{region}/",
        crate::companion::releases::repository()?
    ))
}

/// A narrow transport seam permits offline/failure tests without weakening HTTPS.
pub trait Fetch {
    fn open(&mut self, path: &str) -> Result<Box<dyn Read>>;
}
pub struct Https {
    base: reqwest::Url,
    client: reqwest::blocking::Client,
}
impl Https {
    pub fn new(base: &str) -> Result<Self> {
        let base = reqwest::Url::parse(base)?;
        if base.scheme() != "https"
            || !base.path().ends_with('/')
            || base.query().is_some()
            || base.fragment().is_some()
            || !base.username().is_empty()
            || base.password().is_some()
        {
            return Err(
                invalid("resource channel requires a credential-free HTTPS directory URL").into(),
            );
        }
        Ok(Self {
            base,
            client: reqwest::blocking::Client::builder()
                .https_only(true)
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(1800))
                .user_agent("Aetheris game-data updater")
                .build()?,
        })
    }
}
impl Fetch for Https {
    fn open(&mut self, path: &str) -> Result<Box<dyn Read>> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| invalid("invalid resource base URL"))?
            .pop_if_empty()
            .extend(path.split('/'));
        Ok(Box::new(self.client.get(url).send()?.error_for_status()?))
    }
}

#[derive(Clone, Copy, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum State {
    Updated,
    Current,
    Deferred,
    Offline,
    Unavailable,
}
#[derive(Debug, Serialize)]
pub struct Report {
    pub state: State,
    pub revision: Option<u64>,
    pub directory: Option<PathBuf>,
    pub catalogue: Option<PathBuf>,
    pub next_check: u64,
    pub error: Option<String>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Schedule {
    checked_at: u64,
    next_check: u64,
}

fn copy(
    mut input: Box<dyn Read>,
    output: &mut dyn Write,
    limit: u64,
    control: &mut Control<'_>,
) -> Result<u64> {
    let mut size = 0u64;
    let mut buffer = [0; 65536];
    loop {
        control.check()?;
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        size += n as u64;
        if size > limit {
            return Err(invalid("resource download exceeds declared bound").into());
        }
        output.write_all(&buffer[..n])?;
    }
    Ok(size)
}
fn bytes(
    fetch: &mut dyn Fetch,
    path: &str,
    limit: u64,
    control: &mut Control<'_>,
) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    copy(fetch.open(path)?, &mut out, limit, control)?;
    Ok(out)
}
fn download(
    fetch: &mut dyn Fetch,
    store: &Path,
    client: &ClientIdentity,
    key: &VerifyingKey,
    control: &mut Control<'_>,
) -> Result<Bundle> {
    let manifest_bytes = bytes(fetch, MANIFEST, MAX_MANIFEST as u64, control)?;
    let signature = bytes(fetch, SIGNATURE, 64, control)?;
    let manifest = authenticate(&manifest_bytes, &signature, key)?;
    if !manifest.compatible_clients.contains(client) {
        return Err(invalid("resource bundle incompatible with selected client").into());
    }
    check_revision(store, &manifest, &manifest_bytes, key)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| io::Error::other(e.to_string()))?;
    let staging = Staging(store.join(format!(".download-{}", hex::encode(random))));
    fs::create_dir(&staging.0)?;
    for (index, file) in manifest.files.iter().enumerate() {
        control.emit(
            Phase::Download,
            index,
            manifest.files.len(),
            Some(&file.path),
        )?;
        let destination = staging.0.join(&file.path);
        fs::create_dir_all(destination.parent().unwrap())?;
        let mut output = fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(&destination)?;
        if copy(fetch.open(&file.path)?, &mut output, file.size, control)? != file.size {
            return Err(invalid("truncated resource download").into());
        }
        sync(&output)?;
        if crate::companion::manifest::hash(&destination)? != file.sha256 {
            return Err(invalid("resource download checksum mismatch").into());
        }
    }
    fs::write(staging.0.join(MANIFEST), manifest_bytes)?;
    fs::write(staging.0.join(SIGNATURE), signature)?;
    control.check()?;
    install(&staging.0, store, client, key)
}

/// Offline returns only an authenticated compatible cache. Online failures
/// preserve it, with a bounded retry delay. The caller runs this on its worker.
pub fn refresh(
    store: &Path,
    client: &ClientIdentity,
    key: &VerifyingKey,
    channel: &str,
    offline: bool,
    force: bool,
    control: &mut Control<'_>,
) -> Result<Report> {
    let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs();
    if offline {
        return refresh_with(store, client, key, channel, None, force, now, control);
    }
    let mut transport = Https::new(channel)?;
    refresh_with(
        store,
        client,
        key,
        channel,
        Some(&mut transport),
        force,
        now,
        control,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn refresh_with(
    store: &Path,
    client: &ClientIdentity,
    key: &VerifyingKey,
    channel: &str,
    mut fetch: Option<&mut dyn Fetch>,
    force: bool,
    now: u64,
    control: &mut Control<'_>,
) -> Result<Report> {
    control.check()?;
    let cached = active(store, key);
    let cache_error = cached.as_ref().err().map(ToString::to_string);
    let cached = cached
        .ok()
        .flatten()
        .filter(|b| b.manifest.compatible_clients.contains(client));
    let mut report = Report {
        state: State::Offline,
        revision: cached.as_ref().map(|b| b.manifest.revision),
        directory: cached.as_ref().map(|b| b.directory.clone()),
        catalogue: cached.as_ref().and_then(|b| b.catalogue(client)),
        next_check: now,
        error: cache_error,
    };
    if fetch.is_none() {
        return Ok(report);
    }
    fs::create_dir_all(store)?;
    let _lease = crate::companion::Lease::acquire(&store.join(".download.lock"))?;
    let id = hex::encode(Sha256::digest(serde_json::to_vec(&(client, channel))?));
    let schedule = store.join(format!("check-{id}.json"));
    if !force
        && let Ok(bytes) = read_bounded(&schedule, 1024)
        && let Ok(s) = serde_json::from_slice::<Schedule>(&bytes)
        && now >= s.checked_at
        && s.next_check > now
        && s.next_check - now <= INTERVAL
    {
        report.state = State::Deferred;
        report.next_check = s.next_check;
        return Ok(report);
    }
    // Checking the small signed manifest first permits reuse without downloading
    // gigabytes of an already verified revision. install still rechecks races.
    let result = (|| {
        let transport = fetch.as_mut().unwrap();
        let manifest_bytes = bytes(*transport, MANIFEST, MAX_MANIFEST as u64, control)?;
        let signature = bytes(*transport, SIGNATURE, 64, control)?;
        let manifest = authenticate(&manifest_bytes, &signature, key)?;
        if !manifest.compatible_clients.contains(client) {
            return Err(invalid("resource bundle incompatible with selected client").into());
        }
        check_revision(store, &manifest, &manifest_bytes, key)?;
        if let Some(old) = &cached
            && read_bounded(&old.directory.join(MANIFEST), MAX_MANIFEST)? == manifest_bytes
        {
            return Ok(None);
        }
        // Avoid a second, potentially different manifest request.
        struct Pinned<'a> {
            inner: &'a mut dyn Fetch,
            manifest: Vec<u8>,
            signature: Vec<u8>,
        }
        impl Fetch for Pinned<'_> {
            fn open(&mut self, path: &str) -> Result<Box<dyn Read>> {
                match path {
                    MANIFEST => Ok(Box::new(io::Cursor::new(self.manifest.clone()))),
                    SIGNATURE => Ok(Box::new(io::Cursor::new(self.signature.clone()))),
                    _ => self.inner.open(path),
                }
            }
        }
        download(
            &mut Pinned {
                inner: *transport,
                manifest: manifest_bytes,
                signature,
            },
            store,
            client,
            key,
            control,
        )
        .map(Some)
    })();
    match result {
        Ok(Some(bundle)) => {
            report.state = State::Updated;
            report.revision = Some(bundle.manifest.revision);
            report.catalogue = bundle.catalogue(client);
            report.directory = Some(bundle.directory);
            report.error = None;
            report.next_check = now.saturating_add(INTERVAL);
        }
        Ok(None) => {
            report.state = State::Current;
            report.error = None;
            report.next_check = now.saturating_add(INTERVAL);
        }
        Err(e) => {
            control.check()?;
            report.state = State::Unavailable;
            report.error = Some(e.to_string());
            report.next_check = now.saturating_add(RETRY);
        }
    }
    // Retry bookkeeping must never turn a successful activation into a failure.
    let _ = crate::engine_ini::storage::atomic_replace(
        &schedule,
        &serde_json::to_vec(&Schedule {
            checked_at: now,
            next_check: report.next_check,
        })?,
        None,
    );
    Ok(report)
}
