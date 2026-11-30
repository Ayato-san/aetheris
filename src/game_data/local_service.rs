//! A responsive coordinator owns consent/persistence; isolated blocking jobs
//! perform reads. UI callers exchange commands and small snapshots only.
use super::*;
use crate::game_data::{self, reader::Control, resources};
use std::{
    collections::VecDeque,
    fs,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

pub enum Command {
    Discover,
    Add(PathBuf),
    Select(String),
    Profile(PathBuf),
    Accept,
    Defer,
    Cancel,
    Resources,
    ImportResources(PathBuf),
    Offline,
    Report,
    Stop,
}
struct Shared {
    snapshot: Mutex<Snapshot>,
    cancel: Mutex<Option<Arc<AtomicBool>>>,
    epoch: AtomicU64,
    playing: AtomicBool,
}
impl Shared {
    fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::AcqRel);
        if let Some(c) = self.cancel.lock().unwrap().as_ref() {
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
                message: "Recherche des installations…".into(),
                ..Snapshot::default()
            }),
            cancel: Mutex::new(None),
            epoch: AtomicU64::new(0),
            playing: AtomicBool::new(true),
        });
        let worker = shared.clone();
        let join = thread::Builder::new()
            .name("catalogue-coordinator".into())
            .spawn(move || {
                if let Err(error) = run(&store, &rx, &worker) {
                    let mut state = worker.snapshot.lock().unwrap();
                    state.revision += 1;
                    state.busy = false;
                    state.failure = Some(Failure { kind: FailureKind::Storage, detail: error.to_string() });
                    state.message = "Gestionnaire de données indisponible ; le reste de l’application reste accessible.".into();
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
        if let Command::Select(id) = &command
            && self.0.shared.snapshot.lock().unwrap().selected.as_ref() == Some(id)
        {
            return;
        }
        if matches!(
            command,
            Command::Select(_)
                | Command::Add(_)
                | Command::Profile(_)
                | Command::Defer
                | Command::Cancel
                | Command::Accept
                | Command::Stop
        ) {
            self.0.shared.cancel();
        }
        let _ = self.0.tx.send(command);
    }
    pub fn set_playing(&self, playing: bool) {
        self.0.shared.playing.store(playing, Ordering::Release);
    }
    /// Only the coordinator is joined. A bounded native/network read can finish
    /// after shutdown was requested, but its cancelled job can no longer activate.
    pub fn stop_and_join(&self) {
        self.send(Command::Stop);
        if let Some(join) = self.0.join.lock().unwrap().take() {
            let _ = join.join();
        }
    }
}

enum Task {
    Discover {
        prefs: Preferences,
        added: Option<PathBuf>,
    },
    Inspect(Installation),
    Build {
        installation: Installation,
        run: String,
    },
    Activate(Catalogue),
    Resources {
        installation: Installation,
        online: bool,
        force: bool,
        source: Option<PathBuf>,
    },
    Report(PathBuf),
    Bootstrap,
}
impl Task {
    fn installation(&self) -> Option<&str> {
        match self {
            Self::Inspect(i)
            | Self::Build {
                installation: i, ..
            }
            | Self::Resources {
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
        supplied: Option<Catalogue>,
        schema: String,
    },
    Built(std::result::Result<disk::Built, disk::BuildFailure>),
    Activated(Catalogue),
    Resources {
        catalogue: Option<Catalogue>,
        message: String,
    },
    Report(String),
    Bootstrap(Option<Catalogue>),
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
    }
    s.installations = prefs
        .installations
        .values()
        .map(|i| InstallationView {
            id: i.id.clone(),
            root: i.root.clone(),
            client: i.client.clone(),
            consent: i.consent,
            configured: i.profile.is_some(),
            current: i
                .catalogue
                .as_ref()
                .is_some_and(|c| !c.stale && c.stamp == i.stamp),
        })
        .collect();
    s.offer = !prefs.dismissed
        && selected
            .as_ref()
            .is_none_or(|i| i.consent == Consent::Offered)
        && !prefs.installations.is_empty();
    s.failure = selected.as_ref().and_then(|i| i.failure.clone());
    s.report = selected.as_ref().and_then(|i| i.report.clone());
    s.network_updates = prefs.network_updates;
    s.message = message.into();
}
fn best(i: &Installation) -> Option<Catalogue> {
    let current = i
        .catalogue
        .as_ref()
        .filter(|c| !c.stale && c.stamp == i.stamp && i.client.as_ref() == Some(&c.client));
    current
        .or_else(|| {
            i.supplied
                .as_ref()
                .filter(|c| i.client.as_ref() == Some(&c.client))
        })
        .or(i.catalogue.as_ref())
        .or(i.supplied.as_ref())
        .cloned()
        .map(|mut c| {
            c.stale |= i.client.as_ref() != Some(&c.client)
                || (c.origin == Origin::Local && c.stamp != i.stamp);
            c
        })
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
        if !matches || cache.stale {
            cache.stale = true;
            crate::engine_ini::storage::atomic_replace(
                &store.join("active.json"),
                &serde_json::to_vec(cache)?,
                None,
            )?;
        }
    }
    Ok(())
}

fn run(store: &Path, rx: &mpsc::Receiver<Command>, shared: &Arc<Shared>) -> Result<()> {
    fs::create_dir_all(store)?;
    let _lease = crate::companion::Lease::acquire(&store.join(".manager.lock"))?;
    let mut prefs = load(store)?;
    let mut active = None;
    let mut job: Option<Job> = None;
    let mut queue = VecDeque::from([
        Task::Bootstrap,
        Task::Discover {
            prefs: prefs.clone(),
            added: None,
        },
    ]);
    let mut inspected = BTreeMap::<String, String>::new();
    let mut message = "Recherche des installations…".to_owned();
    let mut last_scan = Instant::now();
    let mut last_resources = Instant::now();
    snapshot(shared, &prefs, &active, true, &message);
    loop {
        match rx.recv_timeout(Duration::from_millis(100)) {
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
                        | Command::Accept
                        | Command::Defer
                        | Command::Cancel
                ) {
                    shared.cancel();
                }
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
                            if let Some(c) = &mut active {
                                c.stale = true;
                            }
                            if let Some(i) = selected(&prefs) {
                                enqueue(&mut queue, Task::Inspect(i));
                            }
                        }
                    }
                    Command::Profile(path) => {
                        if let Some(id) = prefs.selected.clone()
                            && let Some(i) = prefs.installations.get_mut(&id)
                        {
                            i.profile = Some(path);
                            i.decide(Consent::Offered);
                            i.failure = None;
                            i.waiting_schema = false;
                            enqueue(&mut queue, Task::Inspect(i.clone()));
                        }
                    }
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
                    Command::Resources | Command::ImportResources(_) => {
                        if job
                            .as_ref()
                            .is_some_and(|j| matches!(j.task, Task::Resources { .. }))
                        {
                            shared.cancel();
                        }
                        prefs.network_updates = matches!(command, Command::Resources);
                        if let Some(i) = selected(&prefs) {
                            let source = if let Command::ImportResources(path) = command {
                                Some(path)
                            } else {
                                None
                            };
                            enqueue(
                                &mut queue,
                                Task::Resources {
                                    installation: i,
                                    online: prefs.network_updates,
                                    force: true,
                                    source,
                                },
                            );
                        }
                    }
                    Command::Offline => {
                        if job
                            .as_ref()
                            .is_some_and(|j| matches!(j.task, Task::Resources { .. }))
                        {
                            shared.cancel();
                        }
                        prefs.network_updates = false;
                        queue.retain(|t| !matches!(t, Task::Resources { online: true, .. }));
                        message="Mode hors ligne : seules les ressources déjà présentes sont utilisées.".into();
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
        if job.as_ref().is_some_and(|j| {
            j.epoch != shared.epoch.load(Ordering::Acquire)
                && matches!(j.task, Task::Resources { .. })
        }) {
            // A cancelled network read may remain blocked until its transport
            // timeout. It cannot activate; keep local extraction responsive.
            job = None;
            *shared.cancel.lock().unwrap() = None;
        }
        if job.as_ref().is_some_and(|j| j.handle.is_finished()) {
            let finished = job.take().unwrap();
            let scope = finished.task.installation().map(str::to_owned);
            let result = finished
                .rx
                .recv()
                .unwrap_or_else(|_| Err("Catalogue worker stopped unexpectedly".into()));
            let _ = finished.handle.join();
            *shared.cancel.lock().unwrap() = None;
            if eligible(
                finished.epoch,
                shared.epoch.load(Ordering::Acquire),
                scope.as_deref(),
                prefs.selected.as_deref(),
            ) {
                match result {
                    Ok(Output::Bootstrap(cache)) => active = cache,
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
                                    client: None,
                                    consent: Consent::Offered,
                                    consent_stamp: None,
                                    catalogue: None,
                                    supplied: None,
                                    failure: None,
                                    report: None,
                                    waiting_schema: false,
                                    attempted_schema: None,
                                }
                            });
                            let changed = i.stamp != stamp;
                            i.observe(stamp);
                            if changed || is_new {
                                prefs.dismissed = false;
                            }
                            if added.as_ref() == Some(&root) {
                                prefs.selected = Some(id);
                            }
                        }
                        if prefs.selected.is_none() && prefs.installations.len() == 1 {
                            prefs.selected = prefs.installations.keys().next().cloned();
                        }
                        if let Some(i) = selected(&prefs) {
                            if inspected.get(&i.id) != Some(&i.stamp) {
                                enqueue(&mut queue, Task::Inspect(i));
                            } else if i.may_retry(&disk::schema_token(store, &i)) {
                                enqueue(
                                    &mut queue,
                                    Task::Build {
                                        installation: i,
                                        run: disk::random()?,
                                    },
                                );
                            }
                        }
                        message=if prefs.installations.is_empty(){"Aucune installation détectée. Vous pouvez sélectionner un dossier copié."}else{"Choisissez le client dont vous souhaitez utiliser les données."}.into();
                    }
                    Ok(Output::Inspected {
                        stamp,
                        client,
                        local,
                        supplied,
                        schema,
                    }) => {
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            i.observe(stamp);
                            inspected.insert(i.id.clone(), i.stamp.clone());
                            i.client = client;
                            i.catalogue = local;
                            i.supplied = supplied;
                            if let Some(cache) = best(i)
                                && active.as_ref() != Some(&cache)
                            {
                                enqueue(&mut queue, Task::Activate(cache));
                            }
                            if let Some(client) = &i.client
                                && (prefs.network_updates
                                    || disk::resource_store(store, client)
                                        .join("active.json")
                                        .is_file())
                            {
                                enqueue(
                                    &mut queue,
                                    Task::Resources {
                                        installation: i.clone(),
                                        online: prefs.network_updates,
                                        force: false,
                                        source: None,
                                    },
                                );
                            }
                            // Resume schema waits or an accepted attempt interrupted by shutdown.
                            // Deferred/cancelled decisions never satisfy either gate.
                            if i.may_retry(&schema)
                                || (i.accepted()
                                    && !i.waiting_schema
                                    && i.catalogue.as_ref().is_none_or(|c| c.stamp != i.stamp)
                                    && i.failure.is_none())
                            {
                                enqueue(
                                    &mut queue,
                                    Task::Build {
                                        installation: i.clone(),
                                        run: disk::random()?,
                                    },
                                );
                            }
                        }
                    }
                    Ok(Output::Built(result)) => {
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            match result {
                                Ok(built) if i.accepted() && built.catalogue.stamp == i.stamp => {
                                    i.client = Some(built.client);
                                    i.catalogue = Some(built.catalogue.clone());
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
                                    i.attempted_schema = Some(disk::schema_token(store, i));
                                    message = failed.failure.kind.label().into();
                                    i.failure = Some(failed.failure);
                                    i.report = Some(failed.report);
                                }
                            }
                        }
                    }
                    Ok(Output::Activated(cache)) => {
                        crate::engine_ini::storage::atomic_replace(
                            &store.join("active.json"),
                            &serde_json::to_vec(&cache)?,
                            None,
                        )?;
                        message = cache.notice();
                        active = Some(cache);
                    }
                    Ok(Output::Resources {
                        catalogue,
                        message: m,
                    }) => {
                        message = m;
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            if catalogue.is_some() {
                                i.supplied = catalogue;
                            }
                            if let Some(cache) = best(i)
                                && active.as_ref() != Some(&cache)
                            {
                                enqueue(&mut queue, Task::Activate(cache));
                            }
                            let schema = disk::schema_token(store, i);
                            if i.may_retry(&schema) {
                                enqueue(
                                    &mut queue,
                                    Task::Build {
                                        installation: i.clone(),
                                        run: disk::random()?,
                                    },
                                );
                            }
                        }
                    }
                    Ok(Output::Report(text)) => {
                        shared.snapshot.lock().unwrap().report_text = Some(text);
                    }
                    Err(error) => {
                        message = format!("Traitement impossible : {error}");
                        if let Some(id) = &prefs.selected
                            && let Some(i) = prefs.installations.get_mut(id)
                        {
                            i.failure = Some(Failure {
                                kind: FailureKind::Storage,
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
            if last_resources.elapsed() > Duration::from_secs(15 * 60)
                && let Some(i) = selected(&prefs)
            {
                if prefs.network_updates && i.client.is_some() {
                    enqueue(
                        &mut queue,
                        Task::Resources {
                            installation: i,
                            online: true,
                            force: false,
                            source: None,
                        },
                    );
                }
                last_resources = Instant::now();
            }
            if let Some(mut task) = queue.pop_front() {
                // Commands may have changed profiles or consent while this task waited.
                // Discovery and resource inspection always use current preferences.
                match &mut task {
                    Task::Discover { prefs: queued, .. } => *queued = prefs.clone(),
                    Task::Inspect(installation) | Task::Resources { installation, .. } => {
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
                if let Task::Build { installation, run } = &task {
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
                        let mut last = Instant::now() - Duration::from_secs(1);
                        let mut progress = |p: Progress| {
                            if shared_worker.playing.load(Ordering::Acquire) {
                                thread::sleep(Duration::from_millis(4));
                            }
                            if shared_worker.epoch.load(Ordering::Acquire) == epoch
                                && last.elapsed() >= Duration::from_millis(200)
                            {
                                let mut s = shared_worker.snapshot.lock().unwrap();
                                s.progress = Some(p);
                                s.revision += 1;
                                last = Instant::now();
                            }
                        };
                        let result = disk::priority().and_then(|_| {
                            execute(
                                &store,
                                task_worker,
                                &mut Control::new(&cancel, &mut progress),
                            )
                        });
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
        Task::Inspect(i) => Task::Inspect(i.clone()),
        Task::Build { installation, run } => Task::Build {
            installation: installation.clone(),
            run: run.clone(),
        },
        Task::Activate(c) => Task::Activate(c.clone()),
        Task::Resources {
            installation,
            online,
            force,
            source,
        } => Task::Resources {
            installation: installation.clone(),
            online: *online,
            force: *force,
            source: source.clone(),
        },
        Task::Report(p) => Task::Report(p.clone()),
        Task::Bootstrap => Task::Bootstrap,
    }
}

fn execute(store: &Path, task: Task, control: &mut Control<'_>) -> Result<Output> {
    match task {
        Task::Bootstrap => {
            let cache = super::active_from(store).ok().flatten();
            if let Some(cache) = cache
                && disk::cached(store, &cache, control).is_ok()
            {
                return Ok(Output::Bootstrap(Some(cache)));
            }
            // Existing development/user data remains usable but is not assigned
            // to an installation without a verified source fingerprint.
            let existing = store.parent().unwrap().join("data.sqlite");
            if existing.exists()
                && let Ok(client) = disk::catalogue_identity(&existing)
            {
                let output = store
                    .join("existing")
                    .join(disk::random()?)
                    .join("data.sqlite");
                fs::create_dir_all(output.parent().unwrap())?;
                let sha256 = disk::copy(&existing, &output, control)?;
                let cache = Catalogue {
                    path: output,
                    sha256,
                    client,
                    origin: Origin::Previous,
                    stale: true,
                    installation: "unassigned".into(),
                    stamp: "unassigned".into(),
                    source_fingerprint: None,
                };
                crate::engine_ini::storage::atomic_replace(
                    &store.join("active.json"),
                    &serde_json::to_vec(&cache)?,
                    None,
                )?;
                return Ok(Output::Bootstrap(Some(cache)));
            }
            Ok(Output::Bootstrap(None))
        }
        Task::Discover { prefs, added } => {
            let mut found = disk::discover(&prefs)?;
            let added = added.map(|p| p.canonicalize()).transpose()?;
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
        Task::Inspect(i) => {
            let stamp = disk::stamp(&i.root, i.profile.as_deref())?;
            let client = disk::identity(&i);
            let mut local = i
                .catalogue
                .clone()
                .filter(|c| disk::cached(store, c, control).is_ok());
            if let Some(c) = &mut local {
                c.stale = c.stamp != stamp || client.as_ref() != Some(&c.client);
                if !c.stale {
                    let full = game_data::inventory_with_control(&i.root, control)?;
                    c.stale = c.source_fingerprint.as_deref() != Some(&full.fingerprint);
                }
            }
            let supplied = i
                .supplied
                .clone()
                .filter(|c| disk::cached(store, c, control).is_ok());
            Ok(Output::Inspected {
                stamp,
                client,
                local,
                supplied,
                schema: disk::schema_token(store, &i),
            })
        }
        Task::Build { installation, run } => Ok(Output::Built(disk::build(
            store,
            &installation,
            &run,
            control,
        ))),
        Task::Activate(cache) => {
            disk::mirror(store, &cache, control)?;
            Ok(Output::Activated(cache))
        }
        Task::Resources {
            installation: i,
            online,
            force,
            source,
        } => {
            let client = disk::identity(&i).or(i.client.clone()).ok_or(
                "Sélectionnez un profil identifiant le client avant de préparer ses ressources.",
            )?;
            let key = crate::companion::manifest::public_key()?;
            let resource_store = disk::resource_store(store, &client);
            let (bundle, message) = if let Some(source) = source {
                (
                    Some(resources::install(&source, &resource_store, &client, &key)?),
                    "Ressources signées installées.".into(),
                )
            } else {
                let channel = resources::updates::channel(&client.region)?;
                let report = resources::updates::refresh(
                    &resource_store,
                    &client,
                    &key,
                    &channel,
                    !online,
                    force,
                    control,
                )?;
                let message = report.error.map_or_else(
                    || "Ressources vérifiées.".into(),
                    |e| format!("Ressources en ligne indisponibles ; cache conservé : {e}"),
                );
                let bundle = if let Some(directory) = report.directory {
                    Some(resources::Bundle {
                        manifest: resources::package::manifest(&directory, &key)?,
                        directory,
                    })
                } else {
                    None
                };
                (bundle, message)
            };
            let catalogue = bundle.and_then(|b| {
                b.catalogue(&client).and_then(|path| {
                    b.manifest
                        .files
                        .iter()
                        .find(|f| b.directory.join(&f.path) == path)
                        .map(|f| Catalogue {
                            path,
                            sha256: f.sha256.clone(),
                            client: client.clone(),
                            origin: Origin::Supplied,
                            stale: false,
                            installation: i.id.clone(),
                            stamp: i.stamp.clone(),
                            source_fingerprint: None,
                        })
                })
            });
            Ok(Output::Resources { catalogue, message })
        }
        Task::Report(path) => {
            if !path.canonicalize()?.starts_with(store.canonicalize()?) {
                return Err("Report resolves outside local data".into());
            }
            use std::io::Read;
            let mut bytes = vec![];
            fs::File::open(path)?.take(32768).read_to_end(&mut bytes)?;
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            if let Ok(value) = serde_json::from_slice::<serde_json::Value>(&bytes)
                && let Some(work) = value.get("work_directory").and_then(|v| v.as_str())
                && let Ok(work) = Path::new(work).canonicalize()
                && work.starts_with(store.join("work").canonicalize()?)
            {
                for name in ["reader.json", "catalogue.json"] {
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
                .is_some_and(|f| f.kind == FailureKind::Profile)
        });
        assert!(failed.report.as_ref().unwrap().is_file());
        service.send(Command::Report);
        let report = wait(&service, |s| s.report_text.is_some());
        assert!(
            report
                .report_text
                .unwrap()
                .contains("Choose a local reading profile")
        );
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
