//! A responsive coordinator owns consent/persistence; isolated blocking jobs
//! perform reads. UI callers exchange commands and small snapshots only.
use super::*;
use crate::game_data::{self, reader::Control};
use std::{
    collections::VecDeque,
    fs, io,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime},
};

pub enum Command {
    Discover,
    Add(PathBuf),
    Select(String),
    Profile(PathBuf),
    Manifest(PathBuf),
    Accept,
    Defer,
    Cancel,
    Report,
    Stop,
}
struct Shared {
    snapshot: Mutex<Snapshot>,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    epoch: AtomicU64,
    playing: AtomicBool,
    terminal_error: Mutex<Option<String>>,
}
impl Shared {
    fn cancel(&self) {
        let cancel = self.cancel.lock().unwrap();
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Some(c) = cancel.as_ref() {
            c.store(true, Ordering::Release);
        }
    }
}
struct Inner {
    tx: mpsc::Sender<Command>,
    shared: Arc<Shared>,
    join: Mutex<Option<thread::JoinHandle<()>>>,
}
impl Drop for Inner {
    fn drop(&mut self) {
        self.shared.cancel();
        let _ = self.tx.send(Command::Stop);
    }
}
#[derive(Clone)]
pub struct Service(Arc<Inner>);
impl Service {
    pub fn start(store: PathBuf) -> std::io::Result<Self> {
        let (tx, rx) = mpsc::channel();
        let shared = Arc::new(Shared {
            snapshot: Mutex::new(Snapshot {
                message: "Vérification du catalogue local…".into(),
                ..Snapshot::default()
            }),
            cancel: Mutex::new(None),
            epoch: AtomicU64::new(0),
            playing: AtomicBool::new(true),
            terminal_error: Mutex::new(None),
        });
        let worker = shared.clone();
        let join = thread::Builder::new()
            .name("catalogue-coordinator".into())
            .spawn(move || {
                if let Err(error) = coordinate(&store, &rx, &worker) {
                    *worker.terminal_error.lock().unwrap() = Some(error.to_string());
                    service_failure(&worker, &error.to_string());
                }
            })?;
        Ok(Self(Arc::new(Inner {
            tx,
            shared,
            join: Mutex::new(Some(join)),
        })))
    }
    pub fn snapshot(&self) -> Snapshot {
        self.0.shared.snapshot.lock().unwrap().clone()
    }
    pub fn send(&self, command: Command) {
        // Legacy fire-and-forget callers still get an observable failure.
        let _ = self.try_send(command);
    }
    fn report_send_error(&self, error: &io::Error) {
        let mut state = self.0.shared.snapshot.lock().unwrap();
        state.revision += 1;
        state.busy = false;
        state.message = error.to_string();
        state.failure = Some(Failure {
            kind: FailureKind::Storage,
            detail: error.to_string(),
        });
        if let Some(selection) = &mut state.selection
            && selection.state == SelectionState::Validating
        {
            selection.state = SelectionState::Failed(error.to_string());
        }
    }
    pub fn try_send(&self, command: Command) -> io::Result<()> {
        if let Command::Select(id) = &command
            && self
                .0
                .join
                .lock()
                .unwrap()
                .as_ref()
                .is_some_and(|j| !j.is_finished())
            && self.0.shared.snapshot.lock().unwrap().selected.as_ref() == Some(id)
        {
            return Ok(());
        }
        if matches!(
            command,
            Command::Select(_)
                | Command::Add(_)
                | Command::Profile(_)
                | Command::Manifest(_)
                | Command::Defer
                | Command::Cancel
                | Command::Accept
                | Command::Stop
        ) {
            self.0.shared.cancel();
            let mut state = self.0.shared.snapshot.lock().unwrap();
            let selection = match &command {
                Command::Add(path) => Some((SelectionKind::Installation, path)),
                Command::Manifest(path) => Some((SelectionKind::Manifest, path)),
                _ => None,
            };
            if let Some((kind, path)) = selection {
                state.selection = Some(SelectionFeedback {
                    kind,
                    path: path.clone(),
                    state: SelectionState::Validating,
                });
                state.revision += 1;
            } else if let Some(selection) = &mut state.selection
                && selection.state == SelectionState::Validating
            {
                selection.state = SelectionState::Cancelled;
                state.revision += 1;
            }
        }
        self.0.tx.send(command).map_err(|_| {
            let detail = self
                .0
                .shared
                .terminal_error
                .lock()
                .unwrap()
                .clone()
                .map(|cause| format!("Gestionnaire de données interrompu : {cause}"))
                .unwrap_or_else(|| {
                    "Le gestionnaire de données est arrêté. Relancez Aetheris.".into()
                });
            let error = io::Error::new(io::ErrorKind::BrokenPipe, detail);
            self.report_send_error(&error);
            error
        })
    }
    pub fn set_playing(&self, playing: bool) {
        self.0.shared.playing.store(playing, Ordering::Release);
    }
    /// Only the coordinator is joined. A bounded native read can finish
    /// after shutdown was requested, but its cancelled job can no longer activate.
    pub fn stop_and_join(&self) {
        self.send(Command::Stop);
        if let Some(join) = self.0.join.lock().unwrap().take() {
            let _ = join.join();
        }
    }
}

#[derive(Clone, PartialEq, Eq)]
struct CatalogueFileStamp {
    size: u64,
    modified: SystemTime,
    created: Option<SystemTime>,
}

impl CatalogueFileStamp {
    fn read(path: &Path) -> io::Result<Self> {
        let metadata = fs::metadata(path)?;
        Ok(Self {
            size: metadata.len(),
            modified: metadata.modified()?,
            created: metadata.created().ok(),
        })
    }
}

#[derive(Clone)]
struct VerifiedCatalogue {
    catalogue: Catalogue,
    file: CatalogueFileStamp,
}

impl VerifiedCatalogue {
    fn matches(&self, cache: &Catalogue) -> bool {
        cache.path == self.catalogue.path
            && cache.sha256 == self.catalogue.sha256
            && cache.client == self.catalogue.client
            && CatalogueFileStamp::read(&cache.path).is_ok_and(|stamp| stamp == self.file)
    }
}

enum Task {
    Discover {
        prefs: Preferences,
        added: Option<PathBuf>,
    },
    Inspect(Installation, Option<VerifiedCatalogue>),
    Profile {
        installation: Installation,
        path: PathBuf,
        manifest: bool,
    },
    Build {
        installation: Installation,
        run: String,
    },
    Activate(Catalogue),
    Report(PathBuf),
    Bootstrap(Preferences),
}
impl Task {
    fn selection(&self) -> Option<(SelectionKind, &Path)> {
        match self {
            Self::Discover {
                added: Some(path), ..
            } => Some((SelectionKind::Installation, path)),
            Self::Profile {
                path,
                manifest: true,
                ..
            } => Some((SelectionKind::Manifest, path)),
            _ => None,
        }
    }
    fn installation(&self) -> Option<&str> {
        match self {
            Self::Inspect(i, _)
            | Self::Profile {
                installation: i, ..
            }
            | Self::Build {
                installation: i, ..
            } => Some(&i.id),
            Self::Activate(c) => Some(&c.installation),
            _ => None,
        }
    }
}
enum Output {
    Discovered {
        found: Vec<(PathBuf, String)>,
        added: Option<PathBuf>,
    },
    Inspected {
        stamp: String,
        client: Option<ClientIdentity>,
        local: Option<Catalogue>,
    },
    Profile(PathBuf),
    Manifest(PathBuf),
    Built(std::result::Result<disk::Built, disk::BuildFailure>),
    PreparedPublication(Catalogue, disk::Publication),
    Activated(Catalogue),
    Report(String),
    Bootstrap(Option<Catalogue>, Option<VerifiedCatalogue>),
}
struct Job {
    task: Task,
    epoch: u64,
    rx: mpsc::Receiver<Result<Output>>,
    handle: thread::JoinHandle<()>,
}
fn eligible(
    job_epoch: u64,
    current_epoch: u64,
    scope: Option<&str>,
    selected: Option<&str>,
) -> bool {
    job_epoch == current_epoch && scope.is_none_or(|id| Some(id) == selected)
}
fn enqueue(queue: &mut VecDeque<Task>, task: Task) {
    if matches!(&task, Task::Discover { added: None, .. })
        && queue
            .iter()
            .any(|t| matches!(t, Task::Discover { added: Some(_), .. }))
    {
        return;
    }
    // Keep at most the newest pending operation of each kind and installation.
    queue.retain(|old| {
        std::mem::discriminant(old) != std::mem::discriminant(&task)
            || old.installation() != task.installation()
    });
    queue.push_back(task);
}
fn selected(prefs: &Preferences) -> Option<Installation> {
    prefs
        .selected
        .as_ref()
        .and_then(|id| prefs.installations.get(id))
        .cloned()
}
fn snapshot(
    shared: &Shared,
    prefs: &Preferences,
    active: &Option<Catalogue>,
    busy: bool,
    message: &str,
) {
    let selected = selected(prefs);
    let mut s = shared.snapshot.lock().unwrap();
    s.revision += 1;
    if s.selected != prefs.selected {
        s.report_text = None;
    }
    s.selected = prefs.selected.clone();
    s.active = active.clone();
    s.busy = busy;
    if !busy {
        s.progress = None;
        s.progress_started_at = None;
    }
    s.installations = prefs
        .installations
        .values()
        .map(|i| InstallationView {
            id: i.id.clone(),
            root: i.root.clone(),
            client: i.client.clone(),
            consent: i.consent,
            manifest: i.manifest.clone(),
            current: i
                .catalogue
                .as_ref()
                .is_some_and(|c| !c.stale && c.stamp == i.stamp),
        })
        .collect();
    s.offer = !prefs.dismissed
        && selected.as_ref().is_none_or(|i| {
            i.consent == Consent::Offered
                && !i
                    .catalogue
                    .as_ref()
                    .is_some_and(|c| !c.stale && c.stamp == i.stamp)
        })
        && !prefs.installations.is_empty();
    s.failure = selected.as_ref().and_then(|i| i.failure.clone());
    s.report = selected.as_ref().and_then(|i| i.report.clone());
    s.message = message.into();
}
fn best(i: &Installation) -> Option<Catalogue> {
    i.catalogue.clone().map(|mut c| {
        c.stale |= i.client.as_ref() != Some(&c.client)
            || (c.origin == Origin::Local && c.stamp != i.stamp);
        c
    })
}

fn save_active(store: &Path, cache: &Catalogue) -> Result<()> {
    crate::engine_ini::storage::atomic_replace(
        &super::metadata_path(store, "active.json"),
        &serde_json::to_vec(cache)?,
        None,
    )?;
    Ok(())
}

fn invalidate_active(
    store: &Path,
    prefs: &Preferences,
    active: &mut Option<Catalogue>,
) -> Result<()> {
    if let Some(cache) = active {
        let matches = selected(prefs).is_some_and(|i| {
            i.id == cache.installation
                && i.client.as_ref() == Some(&cache.client)
                && (cache.origin != Origin::Local || i.stamp == cache.stamp)
        });
        if !matches && !cache.stale {
            cache.stale = true;
            save_active(store, cache)?;
        }
    }
    Ok(())
}

fn timing_directory(store: &Path) -> PathBuf {
    store.parent().unwrap().join("logs/game-data")
}
fn timing_run(task: &Task) -> Option<String> {
    let run = match task {
        Task::Build { run, .. } => run.as_str(),
        Task::Activate(c) => c.path.file_stem()?.to_str()?,
        _ => return None,
    };
    (run.len() == 32 && run.bytes().all(|b| b.is_ascii_hexdigit())).then(|| run.to_owned())
}

fn remember_activation(store: &Path, prefs: &mut Preferences, cache: &Catalogue) -> Result<()> {
    save_active(store, cache)?;
    // Only the published database survives a successful import.
    // Drop per-installation candidates that cleanup will remove.
    for i in prefs.installations.values_mut() {
        if i.id == cache.installation {
            i.catalogue = Some(cache.clone());
        } else {
            i.catalogue = None;
        }
        i.report = None;
    }
    save(store, prefs)?;
    Ok(())
}

fn service_failure(shared: &Shared, error: &str) {
    let mut state = shared.snapshot.lock().unwrap();
    state.revision += 1;
    state.busy = false;
    state.progress = None;
    state.progress_started_at = None;
    state.failure = Some(Failure {
        kind: FailureKind::Storage,
        detail: error.into(),
    });
    state.message = format!("Gestionnaire de données indisponible : {error}");
    if let Some(selection) = &mut state.selection
        && selection.state == SelectionState::Validating
    {
        selection.state = SelectionState::Failed(error.into());
    }
}

fn initialize(store: &Path) -> Result<(crate::companion::Lease, Preferences)> {
    fs::create_dir_all(store)
        .map_err(|error| format!("Création du dossier {} : {error}", store.display()))?;
    let lock = super::metadata_path(store, "manager.lock");
    let lease = crate::companion::Lease::acquire(&lock)
        .map_err(|error| format!("Accès exclusif à {} : {error}", lock.display()))?;
    let prefs = load(store).map_err(|error| {
        format!(
            "Lecture des préférences {} (ou ancien fichier {}) : {error}",
            super::metadata_path(store, "preferences.json").display(),
            store.join("preferences.json").display()
        )
    })?;
    Ok((lease, prefs))
}

// Initialization is internal to aetheris.exe. Keep receiving commands after an
// initialization failure so an explicit new choice can retry without a restart.
// Never repair/reset preferences or retry extraction on a timer.
fn coordinate(store: &Path, rx: &mpsc::Receiver<Command>, shared: &Arc<Shared>) -> Result<()> {
    let mut first = None;
    loop {
        match initialize(store) {
            Ok((lease, prefs)) => return run(store, rx, shared, lease, prefs, first),
            Err(error) => service_failure(shared, &error.to_string()),
        }
        first = match rx.recv() {
            Ok(Command::Stop) | Err(_) => return Ok(()),
            Ok(command) => Some(command),
        };
    }
}

fn run(
    store: &Path,
    rx: &mpsc::Receiver<Command>,
    shared: &Arc<Shared>,
    _lease: crate::companion::Lease,
    mut prefs: Preferences,
    mut first: Option<Command>,
) -> Result<()> {
    let mut active = None;
    let mut startup_verification = None;
    let mut job: Option<Job> = None;
    let mut queue = VecDeque::from([
        Task::Bootstrap(prefs.clone()),
        Task::Discover {
            prefs: prefs.clone(),
            added: None,
        },
    ]);
    let mut inspected = BTreeMap::<String, String>::new();
    let mut message = "Vérification du catalogue local…".to_owned();
    let mut last_scan = Instant::now();
    snapshot(shared, &prefs, &active, true, &message);
    loop {
        let command = match first.take() {
            Some(command) => Ok(command),
            None => rx.recv_timeout(Duration::from_millis(100)),
        };
        match command {
            Ok(Command::Stop) | Err(mpsc::RecvTimeoutError::Disconnected) => {
                shared.cancel();
                save(store, &prefs)?;
                break;
            }
            Ok(command) => {
                // Invalidate again when consuming the command: a queued job might
                // have started between send() cancelling and this receive.
                if matches!(
                    command,
                    Command::Select(_)
                        | Command::Add(_)
                        | Command::Profile(_)
                        | Command::Manifest(_)
                        | Command::Accept
                        | Command::Defer
                        | Command::Cancel
                ) {
                    shared.cancel();
                    queue.retain(|t| !matches!(t, Task::Build { .. }) && t.selection().is_none());
                }
                let manifest_selection = matches!(command, Command::Manifest(_));
                match command {
                    Command::Discover => enqueue(
                        &mut queue,
                        Task::Discover {
                            prefs: prefs.clone(),
                            added: None,
                        },
                    ),
                    Command::Add(path) => enqueue(
                        &mut queue,
                        Task::Discover {
                            prefs: prefs.clone(),
                            added: Some(path),
                        },
                    ),
                    Command::Select(id) => {
                        if prefs.installations.contains_key(&id) {
                            inspected.remove(&id);
                            prefs.selected = Some(id);
                            prefs.dismissed = false;
                            if let Some(i) = selected(&prefs) {
                                enqueue(&mut queue, Task::Inspect(i, None));
                            }
                        }
                    }
                    Command::Profile(path) | Command::Manifest(path) => {
                        if let Some(installation) = selected(&prefs) {
                            message = if manifest_selection {
                                "Vérification du manifeste Steam…"
                            } else {
                                "Vérification du profil de test…"
                            }
                            .into();
                            enqueue(
                                &mut queue,
                                Task::Profile {
                                    installation,
                                    path,
                                    manifest: manifest_selection,
                                },
                            );
                        } else {
                            let error =
                                "Choisissez d’abord une installation avant son manifeste Steam.";
                            message = error.into();
                            if let Some(selection) = &mut shared.snapshot.lock().unwrap().selection
                            {
                                selection.state = SelectionState::Failed(error.into());
                            }
                        }
                    }
                    // The only entry point that queues an extraction. Persisted
                    // consent, discovery and schema changes never start one.
                    Command::Accept => {
                        if let Some(id) = prefs.selected.clone()
                            && let Some(i) = prefs.installations.get_mut(&id)
                        {
                            i.decide(Consent::Accepted);
                            i.failure = None;
                            enqueue(
                                &mut queue,
                                Task::Build {
                                    installation: i.clone(),
                                    run: disk::random()?,
                                },
                            );
                        }
                    }
                    Command::Defer | Command::Cancel => {
                        prefs.dismissed = true;
                        if let Some(id) = prefs.selected.clone()
                            && let Some(i) = prefs.installations.get_mut(&id)
                        {
                            i.decide(if matches!(command, Command::Cancel) {
                                Consent::Cancelled
                            } else {
                                Consent::Deferred
                            });
                        }
                        queue.retain(|t| !matches!(t, Task::Build { .. } | Task::Activate(_)));
                        message = "Le catalogue précédent reste accessible.".into();
                    }
                    Command::Report => {
                        if let Some(path) = selected(&prefs).and_then(|i| i.report) {
                            enqueue(&mut queue, Task::Report(path));
                        }
                    }
                    Command::Stop => unreachable!(),
                }
                invalidate_active(store, &prefs, &mut active)?;
                save(store, &prefs)?;
                snapshot(shared, &prefs, &active, job.is_some(), &message);
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
        if job.as_ref().is_some_and(|j| j.handle.is_finished()) {
            let finished = job.take().unwrap();
            let scope = finished.task.installation().map(str::to_owned);
            let result = finished
                .rx
                .recv()
                .unwrap_or_else(|_| Err("Catalogue worker stopped unexpectedly".into()));
            let _ = finished.handle.join();
            let result = {
                let mut cancel = shared.cancel.lock().unwrap();
                *cancel = None;
                eligible(
                    finished.epoch,
                    shared.epoch.load(Ordering::Acquire),
                    scope.as_deref(),
                    prefs.selected.as_deref(),
                )
                .then(|| match result {
                    Ok(Output::PreparedPublication(cache, publication)) => {
                        publication.commit().map(|()| Output::Activated(cache))
                    }
                    result => result,
                })
            };
            if let Some(result) = result {
                let selection_outcome = finished.task.selection().map(|(kind, path)| {
                    let state = match &result {
                        Ok(Output::Discovered {
                            added: Some(path), ..
                        })
                        | Ok(Output::Manifest(path)) => SelectionState::Applied(path.clone()),
                        Err(error) => SelectionState::Failed(error.to_string()),
                        _ => {
                            SelectionState::Failed("La sélection n’a pas pu être appliquée.".into())
                        }
                    };
                    (kind, path.to_path_buf(), state)
                });
                let is_manifest = matches!(result, Ok(Output::Manifest(_)));
                match result {
                    Ok(Output::Bootstrap(cache, verification)) => {
                        startup_verification = verification;
                        if let Some(cache) = &cache {
                            if let Some(i) = prefs.installations.get_mut(&cache.installation) {
                                i.catalogue = Some(cache.clone());
                            }
                            save_active(store, cache)?;
                            message = cache.notice();
                        }
                        active = cache;
                    }
                    Ok(Output::Discovered { found, added }) => {
                        for (root, stamp) in found {
                            let id = key(&root);
                            let is_new = !prefs.installations.contains_key(&id);
                            let i = prefs.installations.entry(id.clone()).or_insert_with(|| {
                                Installation {
                                    id: id.clone(),
                                    root: root.clone(),
                                    stamp: stamp.clone(),
                                    profile: None,
                                    manifest: None,
                                    client: None,
                                    consent: Consent::Offered,
                                    consent_stamp: None,
                                    catalogue: None,
                                    failure: None,
                                    report: None,
                                    waiting_schema: false,
                                    attempted_schema: None,
                                }
                            });
                            let changed = i.stamp != stamp;
                            i.observe(stamp);
                            if i.catalogue.is_none()
                                && let Some(cache) =
                                    active.as_ref().filter(|c| c.installation == i.id)
                            {
                                i.catalogue = Some(cache.clone());
                            }
                            if changed || is_new {
                                prefs.dismissed = false;
                            }
                            if added.as_ref() == Some(&root) {
                                i.failure = None;
                                i.report = None;
                                prefs.selected = Some(id);
                            }
                        }
                        if prefs.selected.is_none() {
                            prefs.selected = active
                                .as_ref()
                                .filter(|c| prefs.installations.contains_key(&c.installation))
                                .map(|c| c.installation.clone())
                                .or_else(|| {
                                    if prefs.installations.len() == 1 {
                                        prefs.installations.keys().next().cloned()
                                    } else {
                                        None
                                    }
                                });
                        }
                        if let Some(i) = selected(&prefs)
                            && inspected.get(&i.id) != Some(&i.stamp)
                        {
                            enqueue(&mut queue, Task::Inspect(i, None));
                        }
                        message=if prefs.installations.is_empty(){"Aucune installation détectée. Vous pouvez sélectionner un dossier copié."}else{"Choisissez le client dont vous souhaitez utiliser les données."}.into();
                    }
                    Ok(Output::Inspected {
                        stamp,
                        client,
                        local,
                    }) => {
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            if local.as_ref().is_some_and(|c| !c.stale && c.stamp == stamp) {
                                if i.consent_stamp.as_deref() == Some(&i.stamp) {
                                    i.consent_stamp = Some(stamp.clone());
                                }
                                i.stamp = stamp;
                            } else {
                                i.observe(stamp);
                            }
                            inspected.insert(i.id.clone(), i.stamp.clone());
                            i.client = client;
                            i.catalogue = local;
                            if let Some(cache) = best(i)
                                && active.as_ref() != Some(&cache)
                            {
                                if active.as_ref().is_some_and(|published| {
                                    cache.path == published.path && cache.sha256 == published.sha256
                                }) {
                                    save_active(store, &cache)?;
                                    message = cache.notice();
                                    active = Some(cache);
                                } else {
                                    enqueue(&mut queue, Task::Activate(cache));
                                }
                            }
                        }
                    }
                    Ok(Output::Profile(path)) | Ok(Output::Manifest(path)) => {
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            if is_manifest {
                                i.profile = None;
                                i.manifest = Some(path);
                            } else {
                                i.profile = Some(path);
                            }
                            i.decide(Consent::Offered);
                            i.failure = None;
                            i.waiting_schema = false;
                            inspected.remove(&i.id);
                            message =
                                "Configuration détectée. Vérification de l’installation…".into();
                            enqueue(&mut queue, Task::Inspect(i.clone(), None));
                        }
                    }
                    Ok(Output::Built(result)) => {
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            match result {
                                Ok(built) if i.accepted() && built.catalogue.stamp == i.stamp => {
                                    i.client = Some(built.client);
                                    i.failure = None;
                                    i.waiting_schema = false;
                                    i.report = Some(built.report);
                                    enqueue(&mut queue, Task::Activate(built.catalogue));
                                    message = "Catalogue construit et vérifié. Publication…".into();
                                }
                                Ok(_) => (),
                                Err(failed) => {
                                    if failed.client.is_some() {
                                        i.client = failed.client;
                                    }
                                    i.waiting_schema =
                                        failed.failure.kind == FailureKind::Schema && i.accepted();
                                    i.attempted_schema = Some(disk::schema_token(i));
                                    message = failed.failure.kind.label().into();
                                    i.failure = Some(failed.failure);
                                    i.report = Some(failed.report);
                                }
                            }
                        }
                    }
                    Ok(Output::Activated(cache)) => {
                        remember_activation(store, &mut prefs, &cache)?;
                        message = cache.notice();
                        active = Some(cache);
                        let mut journal = timing_run(&finished.task).and_then(|run| {
                            game_data::timing::Journal::open(&timing_directory(store), &run, true)
                                .ok()
                        });
                        let cancel = AtomicBool::new(false);
                        let mut events = |event| {
                            if let Some(j) = journal.as_mut() {
                                j.record(event);
                            }
                        };
                        let result = Control::new(&cancel, &mut |_| {})
                            .with_timing(&mut events)
                            .measure("local.cleanup", None, 1, |_| {
                                disk::clear_working_directory(store)
                            });
                        if let Some(journal) = journal {
                            let _ = journal.finish(if result.is_ok() {
                                "complete"
                            } else {
                                "cleanup_failed"
                            });
                        }
                        if let Err(error) = result {
                            message.push_str(&format!(" · Nettoyage incomplet : {error}"));
                        }
                    }
                    Ok(Output::PreparedPublication(..)) => unreachable!(),
                    Ok(Output::Report(text)) => {
                        shared.snapshot.lock().unwrap().report_text = Some(text);
                    }
                    Err(error) => {
                        message = format!("Traitement impossible : {error}");
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            i.failure = Some(Failure {
                                kind: match finished.task {
                                    Task::Profile { manifest: true, .. } => FailureKind::Identity,
                                    Task::Profile { .. } => FailureKind::Profile,
                                    _ => FailureKind::Storage,
                                },
                                detail: error.to_string(),
                            });
                            let report = store
                                .join("reports")
                                .join(format!("{}.json", disk::random()?));
                            fs::create_dir_all(report.parent().unwrap())?;
                            crate::engine_ini::storage::atomic_replace(
                                &report,
                                &serde_json::to_vec_pretty(
                                    &serde_json::json!({"format":1,"installation":i.id,"state":"failed","failure":i.failure}),
                                )?,
                                None,
                            )?;
                            i.report = Some(report);
                        }
                    }
                }
                invalidate_active(store, &prefs, &mut active)?;
                save(store, &prefs)?;
                if let Some((kind, path, outcome)) = selection_outcome {
                    let mut state = shared.snapshot.lock().unwrap();
                    if let Some(selection) = &mut state.selection
                        && finished.epoch == shared.epoch.load(Ordering::Acquire)
                        && selection.kind == kind
                        && selection.path == path
                        && selection.state == SelectionState::Validating
                    {
                        selection.state = outcome;
                    }
                }
            } else if matches!(finished.task, Task::Bootstrap(_)) && active.is_none() {
                queue.push_front(Task::Bootstrap(prefs.clone()));
            }
            snapshot(shared, &prefs, &active, false, &message);
        }
        if job.is_none() {
            if last_scan.elapsed() > Duration::from_secs(30) {
                enqueue(
                    &mut queue,
                    Task::Discover {
                        prefs: prefs.clone(),
                        added: None,
                    },
                );
                last_scan = Instant::now();
            }
            if let Some(mut task) = queue.pop_front() {
                // Commands may have changed profiles or consent while this task waited.
                // Discovery and inspection always use current preferences.
                match &mut task {
                    Task::Discover { prefs: queued, .. } => *queued = prefs.clone(),
                    Task::Inspect(installation, verified) => {
                        // Only the first inspection may use the digest calculated
                        // at startup. Later jobs verify their candidate normally.
                        *verified = startup_verification.take();
                        if let Some(current) = prefs.installations.get(&installation.id) {
                            *installation = current.clone();
                        }
                    }
                    _ => (),
                }
                if task
                    .installation()
                    .is_some_and(|id| Some(id) != prefs.selected.as_deref())
                {
                    continue;
                }
                if let Task::Build { installation, run } = &mut task {
                    if !prefs
                        .installations
                        .get(&installation.id)
                        .is_some_and(|current| {
                            current.accepted()
                                && current.stamp == installation.stamp
                                && current.profile == installation.profile
                        })
                    {
                        continue;
                    }
                    if let Some(i) = prefs.installations.get_mut(&installation.id) {
                        i.report = Some(store.join("reports").join(format!("{run}.json")));
                        installation.catalogue = i.catalogue.clone().or_else(|| active.clone());
                    }
                    save(store, &prefs)?;
                }
                let cancel = Arc::new(AtomicBool::new(false));
                *shared.cancel.lock().unwrap() = Some(cancel.clone());
                let epoch = shared.epoch.load(Ordering::Acquire);
                let shared_worker = shared.clone();
                let store = store.to_path_buf();
                let task_worker = clone_task(&task);
                let (tx, rx) = mpsc::channel();
                let handle = thread::Builder::new()
                    .name("catalogue-worker".into())
                    .spawn(move || {
                        let mut journal = timing_run(&task_worker).and_then(|run| {
                            let directory = timing_directory(&store);
                            let append = !matches!(task_worker, Task::Build { .. });
                            if append && !game_data::timing::Journal::path(&directory, &run).is_file() { return None; }
                            match game_data::timing::Journal::open(&directory, &run, append) {
                                Ok(journal) => Some(journal),
                                Err(error) => { eprintln!("Unable to create extraction timings: {error}"); None }
                            }
                        });
                        let started = Instant::now();
                        let mut step_started = started;
                        let mut last_step = None;
                        let mut log = if let Task::Build { run, .. } = &task_worker {
                            let reports = store.join("reports");
                            let _ = fs::create_dir_all(&reports);
                            fs::File::create(reports.join(format!("{run}.progress.jsonl"))).ok()
                        } else {
                            None
                        };
                        let mut last = started - Duration::from_secs(1);
                        let mut progress = |p: Progress| {
                            let now = Instant::now();
                            let step = (p.phase, p.path.clone());
                            let changed = last_step.as_ref() != Some(&step);
                            let immediate = changed && (p.phase == game_data::reader::Phase::Normalize
                                || last_step.as_ref().is_none_or(|(phase, _)| *phase != p.phase));
                            if changed {
                                if p.phase == game_data::reader::Phase::Normalize
                                    && let Some(log) = log.as_mut()
                                {
                                    use std::io::Write;
                                    let _ = writeln!(log, "{}", serde_json::json!({
                                        "progress": &p,
                                        "elapsed_ms": now.duration_since(started).as_millis(),
                                        "previous_step_ms": now.duration_since(step_started).as_millis()
                                    }));
                                }
                                step_started = now;
                                last_step = Some(step);
                            }
                            if shared_worker.playing.load(Ordering::Acquire) {
                                thread::sleep(Duration::from_millis(4));
                            }
                            if shared_worker.epoch.load(Ordering::Acquire) == epoch
                                && (immediate || last.elapsed() >= Duration::from_millis(200))
                            {
                                let mut s = shared_worker.snapshot.lock().unwrap();
                                s.progress = Some(p);
                                s.progress_started_at = Some(step_started);
                                s.revision += 1;
                                last = Instant::now();
                            }
                        };
                        let block = if matches!(task_worker, Task::Build { .. }) { "local.build" } else { "local.publish" };
                        let mut events = |event| { if let Some(journal) = journal.as_mut() { journal.record(event); } };
                        let mut control = Control::new(&cancel, &mut progress).with_timing(&mut events);
                        let result = disk::priority(&mut control).and_then(|_| {
                            control.measure(block, None, 1, |control| execute(&store, task_worker, control))
                        });
                        if let Some(journal) = journal {
                            let status = if cancel.load(Ordering::Acquire) { "cancelled" } else if matches!(&result, Err(_) | Ok(Output::Built(Err(_)))) { "failed" } else if block == "local.build" { "built" } else { "prepared" };
                            if let Err(error) = journal.finish(status) { eprintln!("Unable to finish extraction timings: {error}"); }
                        }
                        if let Some(log) = log.as_mut() {
                            use std::io::Write;
                            let _ = writeln!(log, "{}", serde_json::json!({
                                "event": "worker_finished",
                                "elapsed_ms": started.elapsed().as_millis(),
                                "last_step_ms": step_started.elapsed().as_millis()
                            }));
                        }
                        let _ = tx.send(result);
                    })?;
                job = Some(Job {
                    task,
                    epoch,
                    rx,
                    handle,
                });
                snapshot(shared, &prefs, &active, true, &message);
            }
        }
    }
    Ok(())
}

fn clone_task(t: &Task) -> Task {
    match t {
        Task::Discover { prefs, added } => Task::Discover {
            prefs: prefs.clone(),
            added: added.clone(),
        },
        Task::Inspect(i, verified) => Task::Inspect(i.clone(), verified.clone()),
        Task::Profile {
            installation,
            path,
            manifest,
        } => Task::Profile {
            installation: installation.clone(),
            path: path.clone(),
            manifest: *manifest,
        },
        Task::Build { installation, run } => Task::Build {
            installation: installation.clone(),
            run: run.clone(),
        },
        Task::Activate(c) => Task::Activate(c.clone()),
        Task::Report(p) => Task::Report(p.clone()),
        Task::Bootstrap(prefs) => Task::Bootstrap(prefs.clone()),
    }
}

fn execute(store: &Path, task: Task, control: &mut Control<'_>) -> Result<Output> {
    match task {
        Task::Profile { path, manifest, .. } => {
            if manifest {
                let m = game_data::discovery::steam_manifest(&path)?;
                if m.app_id != "3393110" {
                    return Err(
                        "Le manifeste sélectionné ne correspond pas à AION2 (3393110).".into(),
                    );
                }
                Ok(Output::Manifest(path.canonicalize()?))
            } else {
                Ok(Output::Profile(disk::validate_profile(&path)?))
            }
        }
        Task::Bootstrap(prefs) => {
            let path = super::shared_path(store);
            let initial_stamp = CatalogueFileStamp::read(&path).ok();
            if let Ok(client) = disk::catalogue_identity(&path) {
                let sha256 = disk::hash(&path, control)?;
                let checked_stamp = CatalogueFileStamp::read(&path).ok();
                if initial_stamp != checked_stamp {
                    return Err("Le catalogue local a changé pendant sa vérification.".into());
                }
                let canonical = path.canonicalize()?;
                let recorded = super::active_from(store).ok().flatten();
                let cache =
                    recorded
                        .iter()
                        .chain(prefs.installations.values().filter_map(|i| {
                            i.catalogue.as_ref().filter(|c| c.installation == i.id)
                        }))
                        .filter(|c| c.sha256 == sha256 && c.client == client)
                        .filter(|c| c.path.canonicalize().ok().as_ref() == Some(&canonical))
                        .find(|c| c.origin == Origin::Local)
                        .cloned()
                        .unwrap_or(Catalogue {
                            path,
                            sha256,
                            client,
                            origin: Origin::Previous,
                            stale: true,
                            installation: "unassigned".into(),
                            stamp: "unassigned".into(),
                            source_fingerprint: None,
                        });
                let verified = checked_stamp.map(|file| VerifiedCatalogue {
                    catalogue: cache.clone(),
                    file,
                });
                return Ok(Output::Bootstrap(Some(cache), verified));
            }
            Ok(Output::Bootstrap(None, None))
        }
        Task::Discover { prefs, added } => {
            let mut found = if added.is_some() {
                Vec::new()
            } else {
                disk::discover(&prefs)?
            };
            let added = added.map(|p| disk::installation_root(&p)).transpose()?;
            if let Some(root) = &added {
                let storage = store.canonicalize()?;
                if root.starts_with(&storage) || storage.starts_with(root) {
                    return Err("Game installation and catalogue storage must be separate".into());
                }
                let profile = prefs
                    .installations
                    .get(&key(root))
                    .and_then(|i| i.profile.as_deref());
                let stamp = disk::stamp(root, profile)?;
                found.retain(|(p, _)| p != root);
                found.push((root.clone(), stamp));
            }
            Ok(Output::Discovered { found, added })
        }
        Task::Inspect(i, verified) => {
            let stamp = disk::stamp_installation(&i)?;
            let client = disk::identity(&i);
            let mut local = i.catalogue.clone().filter(|c| {
                verified.as_ref().is_some_and(|checked| checked.matches(c))
                    || disk::cached(store, c, control).is_ok()
            });
            if let Some(c) = &mut local {
                // Discovery is metadata-only. Full archive verification also
                // waits for a new explicit launch, including legacy migrations.
                c.stale = client.as_ref() != Some(&c.client) || c.stamp != stamp;
            }
            Ok(Output::Inspected {
                stamp,
                client,
                local,
            })
        }
        Task::Build { installation, run } => Ok(Output::Built(disk::build(
            store,
            &installation,
            &run,
            control,
        ))),
        Task::Activate(mut cache) => {
            let publication = disk::prepare_publication(store, &cache, control)?;
            cache.path = super::shared_path(store);
            Ok(Output::PreparedPublication(cache, publication))
        }
        Task::Report(path) => {
            if !path.canonicalize()?.starts_with(store.canonicalize()?) {
                return Err("Report resolves outside local data".into());
            }
            use std::io::Read;
            let mut bytes = vec![];
            fs::File::open(&path)?.take(32768).read_to_end(&mut bytes)?;
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            if let Ok(file) = fs::File::open(path.with_extension("progress.jsonl")) {
                let mut extra = vec![];
                file.take(32768usize.saturating_sub(text.len()) as u64)
                    .read_to_end(&mut extra)?;
                text.push_str("\nprogress.jsonl\n");
                text.push_str(&String::from_utf8_lossy(&extra));
            }
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(work) = value.get("work_directory").and_then(|v| v.as_str())
                && let Ok(work) = Path::new(work).canonicalize()
                && work.starts_with(store.join("work").canonicalize()?)
            {
                for name in ["reader.json", "images.json", "catalogue.json"] {
                    if let Ok(file) = fs::File::open(work.join(name)) {
                        let remaining = 32768usize.saturating_sub(text.len());
                        if remaining == 0 {
                            break;
                        }
                        let mut extra = vec![];
                        file.take(remaining as u64).read_to_end(&mut extra)?;
                        text.push_str(&format!("\n{name}\n"));
                        text.push_str(&String::from_utf8_lossy(&extra));
                    }
                }
            }
            Ok(Output::Report(text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn publication_cleans_workspace_and_restarts_from_the_shared_database() {
        let root =
            std::env::temp_dir().join(format!("aetheris-published-{}", disk::random().unwrap()));
        let store = root.join("game-data");
        let work = store.join("work/run/images");
        fs::create_dir_all(&work).unwrap();
        fs::write(work.join("decoded.png"), b"temporary image").unwrap();
        let path = disk::catalogue_path(&store, "candidate");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA application_id=1095059796; PRAGMA user_version=18; CREATE TABLE client_version(id INTEGER,steam_build TEXT);INSERT INTO client_version VALUES(1,'123');CREATE TABLE catalogue_manifest(id INTEGER,build_id INTEGER,region TEXT,region_state TEXT);INSERT INTO catalogue_manifest VALUES(1,1,'global','verified'); CREATE TABLE images(data BLOB); INSERT INTO images VALUES(X'010203');").unwrap();
        drop(db);
        let cancel = AtomicBool::new(false);
        let mut progress = |_| {};
        let mut control = Control::new(&cancel, &mut progress);
        let candidate = Catalogue {
            sha256: disk::hash(&path, &mut control).unwrap(),
            path,
            client: game_data::ClientIdentity {
                version: "123".into(),
                region: "global".into(),
            },
            origin: Origin::Local,
            stale: false,
            installation: key(&root.join("client")),
            stamp: "one".into(),
            source_fingerprint: None,
        };
        let Output::PreparedPublication(published, publication) =
            execute(&store, Task::Activate(candidate.clone()), &mut control).unwrap()
        else {
            panic!("expected publication")
        };
        publication.commit().unwrap();
        let installation = Installation {
            id: candidate.installation.clone(),
            root: root.join("client"),
            stamp: candidate.stamp.clone(),
            profile: None,
            manifest: None,
            client: Some(candidate.client.clone()),
            consent: Consent::Accepted,
            consent_stamp: Some(candidate.stamp.clone()),
            catalogue: None,
            failure: None,
            report: Some(store.join("reports/old.json")),
            waiting_schema: false,
            attempted_schema: None,
        };
        let mut other = installation.clone();
        other.root = root.join("other-client");
        other.id = key(&other.root);
        other.catalogue = Some(Catalogue {
            installation: other.id.clone(),
            ..candidate
        });
        let other_id = other.id.clone();
        let mut prefs = Preferences {
            selected: Some(installation.id.clone()),
            ..Preferences::default()
        };
        prefs
            .installations
            .insert(installation.id.clone(), installation);
        prefs.installations.insert(other.id.clone(), other);
        remember_activation(&store, &mut prefs, &published).unwrap();
        disk::clear_working_directory(&store).unwrap();
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
        assert_eq!(published.path, root.join("data.sqlite"));
        assert_eq!(
            super::super::active_from(&store).unwrap(),
            Some(published.clone())
        );
        assert!(super::super::metadata_path(&store, "preferences.json").is_file());
        let saved = load(&store).unwrap();
        assert_eq!(selected(&saved).unwrap().catalogue, Some(published.clone()));
        assert!(saved.installations[&other_id].catalogue.is_none());
        let installation = selected(&saved).unwrap();
        let packs = installation.root.join("Content/Paks");
        fs::create_dir_all(&packs).unwrap();
        fs::write(packs.join("test.pak"), b"fixture").unwrap();
        let Output::Bootstrap(Some(restarted), verified) =
            execute(&store, Task::Bootstrap(saved), &mut control).unwrap()
        else {
            panic!("expected existing database")
        };
        assert_eq!(restarted, published);
        let verified = verified.unwrap();
        assert!(verified.matches(&published));
        assert_eq!(fs::read_dir(&store).unwrap().count(), 0);
        let db = rusqlite::Connection::open(&restarted.path).unwrap();
        assert_eq!(
            db.query_row("SELECT data FROM images", [], |r| r.get::<_, Vec<u8>>(0))
                .unwrap(),
            vec![1, 2, 3]
        );
        drop(db);
        // A subsequent import can start from the published database after cleanup.
        let next = disk::catalogue_path(&store, "next");
        fs::create_dir_all(next.parent().unwrap()).unwrap();
        disk::copy(&restarted.path, &next, &mut control).unwrap();
        assert_eq!(disk::catalogue_identity(&next).unwrap(), restarted.client);
        let mut events = Vec::new();
        let Output::Inspected { local, .. } = execute(
            &store,
            Task::Inspect(installation.clone(), Some(verified.clone())),
            &mut Control::new(&cancel, &mut |_| {}).with_timing(&mut |event| events.push(event)),
        )
        .unwrap() else {
            panic!("expected inspection of the verified catalogue");
        };
        assert!(local.is_some());
        assert!(!events.iter().any(|e| e.block == "filesystem.hash_bytes"));

        fs::OpenOptions::new()
            .write(true)
            .open(&restarted.path)
            .unwrap()
            .set_len(0)
            .unwrap();
        let Output::Inspected { local, .. } = execute(
            &store,
            Task::Inspect(installation, Some(verified)),
            &mut Control::new(&cancel, &mut |_| {}).with_timing(&mut |event| events.push(event)),
        )
        .unwrap() else {
            panic!("expected revalidation of the modified catalogue");
        };
        assert!(local.is_none());
        assert!(events.iter().any(|e| e.block == "filesystem.hash_bytes"));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn legacy_verification_waits_for_launch_then_reuses_catalogue_after_restart() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-steam-restart-{}",
            disk::random().unwrap()
        ));
        let store = root.join("game-data");
        let client = root.join("steamapps/common/AION2");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::create_dir_all(&store).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"same archives").unwrap();
        let manifest = root.join("steamapps/appmanifest_3393110.acf");
        let acf = r#""AppState" { "appid" "3393110" "installdir" "AION2" "buildid" "26581260" "StateFlags" "4" "LastPlayed" "1" }"#;
        fs::write(&manifest, acf).unwrap();
        let full = game_data::inventory(&client).unwrap();
        let path = disk::catalogue_path(&store, "existing");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("PRAGMA application_id=1095059796; PRAGMA user_version=18; CREATE TABLE client_version(id INTEGER,steam_build TEXT);INSERT INTO client_version VALUES(1,'26581260');CREATE TABLE catalogue_manifest(id INTEGER,build_id INTEGER,region TEXT,region_state TEXT,steam_manifest_sha256 TEXT);INSERT INTO catalogue_manifest VALUES(1,1,'global','verified',NULL);").unwrap();
        db.execute(
            "UPDATE catalogue_manifest SET steam_manifest_sha256=?1",
            [game_data::discovery::steam_manifest(&manifest)
                .unwrap()
                .sha256],
        )
        .unwrap();
        drop(db);
        let cancel = AtomicBool::new(false);
        let cache = Catalogue {
            sha256: disk::hash(&path, &mut Control::new(&cancel, &mut |_| {})).unwrap(),
            path,
            client: game_data::ClientIdentity {
                version: "26581260".into(),
                region: "global".into(),
            },
            origin: Origin::Local,
            stale: false,
            installation: key(&client),
            stamp: "legacy".into(),
            source_fingerprint: Some(full.fingerprint),
        };
        let installation = Installation {
            id: key(&client),
            root: client,
            stamp: "legacy".into(),
            profile: None,
            manifest: None,
            client: None,
            consent: Consent::Accepted,
            consent_stamp: Some("legacy".into()),
            catalogue: Some(cache),
            failure: None,
            report: None,
            waiting_schema: false,
            attempted_schema: None,
        };
        let mut prefs = Preferences {
            selected: Some(installation.id.clone()),
            ..Preferences::default()
        };
        prefs
            .installations
            .insert(installation.id.clone(), installation);
        save(&store, &prefs).unwrap();
        fs::write(
            &manifest,
            acf.replace("LastPlayed\" \"1", "LastPlayed\" \"999"),
        )
        .unwrap();
        let service = Service::start(store.clone()).unwrap();
        let pending = wait(&service, |s| !s.busy && s.selected.is_some());
        assert!(pending.failure.is_none());
        assert!(pending.report.is_none());
        assert!(!store.join("work").exists());
        let saved = load(&store).unwrap();
        let mut events = Vec::new();
        execute(
            &store,
            Task::Inspect(selected(&saved).unwrap(), None),
            &mut Control::new(&cancel, &mut |_| {}).with_timing(&mut |event| events.push(event)),
        )
        .unwrap();
        assert!(!events.iter().any(|e| e.block.starts_with("inventory.")));
        service.send(Command::Accept);
        let verified = wait(&service, |s| {
            !s.busy && s.installations.iter().any(|i| i.current)
        });
        assert!(verified.failure.is_none());
        service.stop_and_join();
        fs::remove_file(super::super::metadata_path(&store, "active.json")).unwrap();
        for recover_from_active in [false, true] {
            if recover_from_active {
                let mut saved = load(&store).unwrap();
                let id = saved.selected.clone().unwrap();
                let i = saved.installations.get_mut(&id).unwrap();
                i.catalogue = None;
                i.client = None;
                save(&store, &saved).unwrap();
            }
            let service = Service::start(store.clone()).unwrap();
            let state = wait(&service, |s| {
                !s.busy && s.installations.iter().any(|i| i.current)
            });
            assert!(!state.offer);
            assert!(state.failure.is_none());
            assert!(!state.active.unwrap().stale);
            assert!(!store.join("work").exists());
            service.stop_and_join();
            let saved = load(&store).unwrap();
            let i = selected(&saved).unwrap();
            assert!(i.accepted());
            assert!(
                i.catalogue
                    .unwrap()
                    .source_fingerprint
                    .unwrap()
                    .starts_with("content-v1:")
            );
        }
        let saved = load(&store).unwrap();
        let mut events = Vec::new();
        let Output::Inspected { local, .. } = execute(
            &store,
            Task::Inspect(selected(&saved).unwrap(), None),
            &mut Control::new(&cancel, &mut |_| {}).with_timing(&mut |event| events.push(event)),
        )
        .unwrap() else {
            panic!("expected inspection");
        };
        assert!(!local.unwrap().stale);
        assert!(!events.iter().any(|e| e.block.starts_with("inventory.")));
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn persisted_acceptance_and_new_schema_never_start_without_a_new_click() {
        for waiting_schema in [false, true] {
            let root = std::env::temp_dir().join(format!(
                "aetheris-manual-launch-{}",
                disk::random().unwrap()
            ));
            let store = root.join("game-data");
            let client = root.join("steamapps/common/AION2");
            fs::create_dir_all(client.join("Content/Paks")).unwrap();
            fs::create_dir_all(&store).unwrap();
            fs::write(
                client.join("Content/Paks/test.pak"),
                b"invalid archive for explicit launch",
            )
            .unwrap();
            fs::write(root.join("steamapps/appmanifest_3393110.acf"),r#""AppState" { "appid" "3393110" "installdir" "AION2" "buildid" "26581260" "StateFlags" "4" }"#).unwrap();
            let stamp = disk::stamp(&client, None).unwrap();
            let installation = Installation {
                id: key(&client),
                root: client,
                stamp: stamp.clone(),
                profile: None,
                manifest: None,
                client: Some(game_data::ClientIdentity {
                    version: "26581260".into(),
                    region: "global".into(),
                }),
                consent: Consent::Accepted,
                consent_stamp: Some(stamp),
                catalogue: None,
                failure: None,
                report: None,
                waiting_schema,
                attempted_schema: Some("old-reader-schema".into()),
            };
            let mut prefs = Preferences {
                selected: Some(installation.id.clone()),
                ..Preferences::default()
            };
            prefs
                .installations
                .insert(installation.id.clone(), installation);
            save(&store, &prefs).unwrap();
            for _ in 0..2 {
                let service = Service::start(store.clone()).unwrap();
                service.set_playing(true);
                let idle = wait(&service, |s| !s.busy && s.selected.is_some());
                assert!(idle.failure.is_none());
                assert!(idle.report.is_none());
                assert!(!store.join("work").exists());
                service.send(Command::Discover);
                wait(&service, |s| !s.busy && s.revision > idle.revision + 1);
                service.stop_and_join();
                let saved = selected(&load(&store).unwrap()).unwrap();
                assert!(saved.failure.is_none());
                assert!(saved.report.is_none());
            }
            // The same pending request now runs only after a new button click.
            let service = Service::start(store.clone()).unwrap();
            wait(&service, |s| !s.busy && s.selected.is_some());
            service.send(Command::Accept);
            let launched = wait(&service, |s| s.failure.is_some());
            assert!(launched.report.unwrap().is_file());
            service.stop_and_join();
            fs::remove_dir_all(root).unwrap();
        }
    }
    #[test]
    fn late_results_cannot_activate_after_a_to_b_to_a_or_cancel() {
        assert!(eligible(1, 1, Some("a"), Some("a")));
        assert!(!eligible(1, 2, Some("a"), Some("b")));
        assert!(!eligible(1, 3, Some("a"), Some("a")));
        assert!(!eligible(1, 2, Some("a"), Some("a")));
    }
    #[test]
    fn accepted_failure_report_and_cancellation_survive_restart() {
        let root =
            std::env::temp_dir().join(format!("aetheris-lifecycle-{}", disk::random().unwrap()));
        let store = root.join("game-data");
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::create_dir_all(&store).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"fixture").unwrap();
        let service = Service::start(store.clone()).unwrap();
        service.set_playing(false);
        service.send(Command::Add(client));
        wait(&service, |s| s.selected.is_some() && !s.busy);
        service.send(Command::Accept);
        let failed = wait(&service, |s| {
            s.failure
                .as_ref()
                .is_some_and(|f| f.kind == FailureKind::Identity)
        });
        assert!(failed.report.as_ref().unwrap().is_file());
        let run = failed
            .report
            .as_ref()
            .unwrap()
            .file_stem()
            .unwrap()
            .to_str()
            .unwrap();
        let timing = fs::read_to_string(game_data::timing::Journal::path(
            &timing_directory(&store),
            run,
        ))
        .unwrap();
        assert!(timing.contains("local.build"));
        assert!(timing.contains("block_finished"));
        let summary: serde_json::Value = serde_json::from_slice(
            &fs::read(timing_directory(&store).join(format!("extraction-{run}.summary.json")))
                .unwrap(),
        )
        .unwrap();
        assert_eq!(summary["status"], "failed");
        service.send(Command::Report);
        let report = wait(&service, |s| s.report_text.is_some());
        let report_text = report.report_text.unwrap();
        assert!(report_text.contains("Manifeste Steam introuvable"));
        assert!(report_text.contains("progress.jsonl"));
        assert!(report_text.contains("worker_finished"));
        service.send(Command::Cancel);
        wait(&service, |s| {
            s.installations
                .iter()
                .any(|i| i.consent == Consent::Cancelled)
        });
        service.stop_and_join();
        let prefs = load(&store).unwrap();
        assert_eq!(selected(&prefs).unwrap().consent, Consent::Cancelled);
        let service = Service::start(store.clone()).unwrap();
        let restarted = wait(&service, |s| !s.busy && s.selected.is_some());
        assert!(!restarted.offer);
        assert_eq!(
            restarted
                .installations
                .iter()
                .find(|i| Some(&i.id) == restarted.selected.as_ref())
                .unwrap()
                .consent,
            Consent::Cancelled
        );
        service.stop_and_join();
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn steam_manifest_is_accepted_without_creating_or_loading_a_json_profile() {
        let root =
            std::env::temp_dir().join(format!("aetheris-manifest-{}", disk::random().unwrap()));
        let store = root.join("game-data");
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"fixture").unwrap();
        let manifest = root.join("appmanifest_3393110.acf");
        fs::write(&manifest,r#""AppState" { "appid" "3393110" "installdir" "client" "buildid" "26581260" "StateFlags" "4" }"#).unwrap();
        let service = Service::start(store.clone()).unwrap();
        service.set_playing(false);
        service.send(Command::Add(client));
        wait(&service, |s| s.selected.is_some() && !s.busy);
        service.send(Command::Manifest(manifest.clone()));
        wait(&service, |s| {
            !s.busy && s.installations.iter().any(|i| i.manifest.is_some())
        });
        let saved = selected(&load(&store).unwrap()).unwrap();
        assert!(saved.profile.is_none());
        assert_eq!(saved.manifest, Some(manifest.canonicalize().unwrap()));
        service.send(Command::Accept);
        let result = wait(&service, |s| s.failure.is_some());
        assert!(!matches!(
            result.failure.unwrap().kind,
            FailureKind::Profile | FailureKind::Identity | FailureKind::Key
        ));
        // A bad subsequent file must preserve the working manifest selection.
        let invalid = root.join("wrong.json");
        fs::write(&invalid, b"{}").unwrap();
        service.send(Command::Manifest(invalid));
        wait(&service, |s| {
            s.failure
                .as_ref()
                .is_some_and(|f| f.kind == FailureKind::Identity)
        });
        assert_eq!(
            selected(&load(&store).unwrap()).unwrap().manifest,
            saved.manifest
        );
        service.stop_and_join();
        let _ = fs::remove_dir_all(root);
    }
    #[test]
    fn background_discovery_does_not_replace_a_pending_manual_selection() {
        let mut queue = VecDeque::new();
        enqueue(
            &mut queue,
            Task::Discover {
                prefs: Preferences::default(),
                added: Some(PathBuf::from("manual-client")),
            },
        );
        enqueue(
            &mut queue,
            Task::Discover {
                prefs: Preferences::default(),
                added: None,
            },
        );
        assert!(queue.iter().any(|task| matches!(task,Task::Discover {added:Some(path),..} if path == Path::new("manual-client"))));
    }
    #[test]
    fn locked_manager_retries_in_process_after_the_lock_is_released() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-manager-retry-{}",
            disk::random().unwrap()
        ));
        let store = root.join("game-data");
        fs::create_dir_all(&store).unwrap();
        let lock =
            crate::companion::Lease::acquire(&super::super::metadata_path(&store, "manager.lock"))
                .unwrap();
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"fixture").unwrap();
        let service = Service::start(store.clone()).unwrap();
        let failed = wait(&service, |s| s.failure.is_some());
        assert!(
            failed
                .failure
                .unwrap()
                .detail
                .contains("game-data-manager.lock")
        );
        drop(lock);
        service.try_send(Command::Add(client)).unwrap();
        let recovered = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Applied(_),
                    ..
                })
            )
        });
        assert!(recovered.failure.is_none());
        assert!(
            recovered
                .installations
                .iter()
                .all(|i| i.consent == Consent::Offered)
        );
        assert!(!store.join("work").exists());
        service.stop_and_join();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn fatal_storage_error_remains_visible_on_subsequent_commands() {
        let root =
            std::env::temp_dir().join(format!("aetheris-fatal-cause-{}", disk::random().unwrap()));
        let store = root.join("game-data");
        let service = Service::start(store.clone()).unwrap();
        wait(&service, |s| s.revision > 0 && !s.busy);
        let preferences = super::super::metadata_path(&store, "preferences.json");
        if preferences.exists() {
            fs::remove_file(&preferences).unwrap();
        }
        fs::create_dir(&preferences).unwrap();
        service.try_send(Command::Discover).unwrap();
        wait(&service, |s| s.failure.is_some());
        while !service
            .0
            .join
            .lock()
            .unwrap()
            .as_ref()
            .unwrap()
            .is_finished()
        {
            thread::yield_now();
        }
        let error = service
            .try_send(Command::Add(root.join("client")))
            .unwrap_err();
        assert!(error.to_string().contains("Écriture des préférences"));
        assert!(error.to_string().contains("game-data-preferences.json"));
        assert!(
            matches!(service.snapshot().selection.unwrap().state, SelectionState::Failed(message) if message.contains("game-data-preferences.json"))
        );
        service.stop_and_join();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn startup_failure_preserves_its_cause_and_manual_selection_can_retry() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-startup-retry-{}",
            disk::random().unwrap()
        ));
        let store = root.join("game-data");
        fs::create_dir_all(&store).unwrap();
        let preferences = super::super::metadata_path(&store, "preferences.json");
        fs::write(&preferences, b"invalid preferences fixture").unwrap();
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"fixture").unwrap();
        let service = Service::start(store.clone()).unwrap();
        let failed = wait(&service, |s| s.failure.is_some());
        assert!(
            failed
                .failure
                .unwrap()
                .detail
                .contains("game-data-preferences.json")
        );
        service.try_send(Command::Add(client.clone())).unwrap();
        let rejected = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Failed(_),
                    ..
                })
            )
        });
        assert!(
            matches!(rejected.selection.unwrap().state, SelectionState::Failed(error) if error.contains("game-data-preferences.json"))
        );
        assert_eq!(
            fs::read(&preferences).unwrap(),
            b"invalid preferences fixture"
        );
        // Repair only the disposable fixture, without discarding user preferences.
        save(&store, &Preferences::default()).unwrap();
        service.try_send(Command::Add(client)).unwrap();
        let recovered = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Applied(_),
                    ..
                })
            )
        });
        assert!(recovered.failure.is_none());
        assert!(
            recovered
                .installations
                .iter()
                .all(|i| i.consent == Consent::Offered)
        );
        assert!(!store.join("work").exists());
        service.stop_and_join();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn sending_to_a_stopped_service_reports_the_error() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-stopped-selection-{}",
            disk::random().unwrap()
        ));
        let service = Service::start(root.join("game-data")).unwrap();
        service.stop_and_join();
        service.send(Command::Add(PathBuf::from("unused-selection")));
        assert!(service.snapshot().failure.is_some());
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn manual_paths_are_acknowledged_during_discovery_and_invalid_choices_preserve_them() {
        let root =
            std::env::temp_dir().join(format!("aetheris-manual-paths-{}", disk::random().unwrap()));
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::write(
            client.join("Content/Paks/test.pak"),
            b"metadata-only fixture",
        )
        .unwrap();
        let manifest = root.join("appmanifest_3393110.acf");
        fs::write(&manifest,r#""AppState" {"appid" "3393110" "installdir" "client" "buildid" "26581260" "StateFlags" "4"}"#).unwrap();
        let store = root.join("app/game-data");
        let service = Service::start(store.clone()).unwrap();
        // Submit immediately, without waiting for automatic discovery to finish.
        service
            .try_send(Command::Add(client.join("Content/Paks")))
            .unwrap();
        let chosen = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Applied(_),
                    ..
                })
            )
        });
        let id = chosen.selected.unwrap();
        assert_eq!(
            chosen
                .installations
                .iter()
                .find(|i| i.id == id)
                .unwrap()
                .root,
            client.canonicalize().unwrap()
        );
        service
            .try_send(Command::Manifest(manifest.clone()))
            .unwrap();
        let selected = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    kind: SelectionKind::Manifest,
                    state: SelectionState::Applied(_),
                    ..
                })
            )
        });
        assert_eq!(
            selected
                .installations
                .iter()
                .find(|i| i.id == id)
                .unwrap()
                .manifest,
            Some(manifest.canonicalize().unwrap())
        );
        let invalid = root.join("wrong.json");
        fs::write(&invalid, b"{}").unwrap();
        service
            .try_send(Command::Manifest(invalid.clone()))
            .unwrap();
        wait(
            &service,
            |s| matches!(&s.selection,Some(SelectionFeedback {path,state:SelectionState::Failed(_),..}) if *path==invalid),
        );
        service
            .try_send(Command::Add(root.join("missing-client")))
            .unwrap();
        let rejected = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    kind: SelectionKind::Installation,
                    state: SelectionState::Failed(_),
                    ..
                })
            )
        });
        assert_eq!(rejected.selected.as_deref(), Some(id.as_str()));
        let previous = rejected.installations.iter().find(|i| i.id == id).unwrap();
        assert_eq!(previous.root, client.canonicalize().unwrap());
        assert_eq!(previous.manifest, Some(manifest.canonicalize().unwrap()));
        service.try_send(Command::Add(client)).unwrap();
        let restored = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    kind: SelectionKind::Installation,
                    state: SelectionState::Applied(_),
                    ..
                })
            )
        });
        assert!(restored.failure.is_none());
        assert!(!store.join("work").exists());
        assert!(
            restored
                .installations
                .iter()
                .all(|i| i.consent == Consent::Offered)
        );
        service.stop_and_join();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    fn manifest_without_installation_returns_a_selection_error() {
        let root = std::env::temp_dir().join(format!(
            "aetheris-missing-selection-{}",
            disk::random().unwrap()
        ));
        let service = Service::start(root.join("game-data")).unwrap();
        service
            .try_send(Command::Manifest(root.join("not-read.acf")))
            .unwrap();
        let result = wait(&service, |s| {
            matches!(
                &s.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Failed(_),
                    ..
                })
            )
        });
        assert!(result.selected.is_none());
        service.stop_and_join();
        fs::remove_dir_all(root).unwrap();
    }
    #[test]
    #[ignore = "requires AETHERIS_TEST_CLIENT and AETHERIS_TEST_MANIFEST; selects metadata only, without extraction"]
    fn real_client_selection_does_not_start_extraction() {
        let client = PathBuf::from(std::env::var_os("AETHERIS_TEST_CLIENT").unwrap());
        let manifest = PathBuf::from(std::env::var_os("AETHERIS_TEST_MANIFEST").unwrap());
        let root = std::env::temp_dir().join(format!(
            "aetheris-real-selection-{}",
            disk::random().unwrap()
        ));
        let store = root.join("game-data");
        let service = Service::start(store.clone()).unwrap();
        service.set_playing(false);
        service.try_send(Command::Add(client.clone())).unwrap();
        let added = wait(&service, |s| {
            !s.busy && (s.selected.is_some() || s.message.starts_with("Traitement impossible :"))
        });
        assert!(added.selected.is_some(), "{}", added.message);
        service
            .try_send(Command::Manifest(manifest.clone()))
            .unwrap();
        let saved = wait(&service, |s| {
            !s.busy && (s.installations.iter().any(|i| i.manifest.is_some()) || s.failure.is_some())
        });
        service.stop_and_join();
        let prefs = load(&store).unwrap();
        let installation = selected(&prefs).unwrap();
        assert!(saved.failure.is_none(), "{:?}", saved.failure);
        assert_eq!(installation.root, disk::installation_root(&client).unwrap());
        assert_eq!(
            installation.manifest,
            Some(manifest.canonicalize().unwrap())
        );
        assert_eq!(installation.consent, Consent::Offered);
        assert!(saved.active.is_none());
        assert!(!store.join("work").exists());
        fs::remove_dir_all(root).unwrap();
    }

    fn wait(service: &Service, predicate: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let until = Instant::now() + Duration::from_secs(15);
        loop {
            let s = service.snapshot();
            if predicate(&s) {
                return s;
            }
            assert!(Instant::now() < until, "Timed out: {:?}", s);
            thread::sleep(Duration::from_millis(20));
        }
    }
}
