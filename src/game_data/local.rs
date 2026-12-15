//! Player-owned catalogue lifecycle. Consent is scoped to an installation and
//! its observed inputs; workers never own the decision to activate a result.
use super::{ClientIdentity, catalog::Result, reader::Progress};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

#[path = "local_builtin.rs"]
mod builtin;
#[path = "local_io.rs"]
mod disk;
#[path = "local_service.rs"]
mod service;
pub use service::{Command, Service};

pub fn directory() -> Result<PathBuf> {
    Ok(crate::companion::data_directory()?.join("game-data"))
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Consent {
    #[default]
    Offered,
    Accepted,
    Deferred,
    Cancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureKind {
    Profile,
    Identity,
    Container,
    Codec,
    Key,
    Context,
    Schema,
    Coverage,
    SourceChanged,
    Cancelled,
    Storage,
}
impl FailureKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Profile => "La lecture de ce client n’est pas configurée.",
            Self::Identity => {
                "La version ou la distribution de cette installation n’est pas établie."
            }
            Self::Container => {
                "Un conteneur du jeu n’est pas pris en charge ou ne peut pas être lu."
            }
            Self::Codec => "Un codec nécessaire n’est pas pris en charge.",
            Self::Key => "Le matériel de lecture local est absent ou incompatible.",
            Self::Context => "Le contexte de protection AppVersion n’a pas été trouvé.",
            Self::Schema => "Aucun schéma compatible n’est disponible pour ce client.",
            Self::Coverage => {
                "La lecture est incomplète ; le dernier catalogue valide est conservé."
            }
            Self::SourceChanged => {
                "Le client a changé pendant la lecture. Relancez après sa mise à jour."
            }
            Self::Cancelled => "Traitement annulé ; le dernier catalogue valide est conservé.",
            Self::Storage => "Le catalogue n’a pas pu être enregistré ou vérifié.",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Failure {
    pub kind: FailureKind,
    pub detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Origin {
    Local,
    Previous,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Catalogue {
    pub path: PathBuf,
    pub sha256: String,
    pub client: ClientIdentity,
    pub origin: Origin,
    pub stale: bool,
    pub installation: String,
    pub stamp: String,
    pub source_fingerprint: Option<String>,
}
impl Catalogue {
    pub fn notice(&self) -> String {
        format!(
            "{} · {} / {}{}",
            match self.origin {
                Origin::Local => "Catalogue local",
                Origin::Previous => "Catalogue précédent",
            },
            self.client.version,
            self.client.region,
            if self.stale {
                " · données et noms potentiellement périmés"
            } else {
                ""
            }
        )
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Installation {
    id: String,
    root: PathBuf,
    stamp: String,
    profile: Option<PathBuf>,
    #[serde(default)]
    manifest: Option<PathBuf>,
    client: Option<ClientIdentity>,
    consent: Consent,
    consent_stamp: Option<String>,
    catalogue: Option<Catalogue>,
    failure: Option<Failure>,
    report: Option<PathBuf>,
    waiting_schema: bool,
    attempted_schema: Option<String>,
}
impl Installation {
    fn accepted(&self) -> bool {
        self.consent == Consent::Accepted && self.consent_stamp.as_deref() == Some(&self.stamp)
    }
    fn observe(&mut self, stamp: String) {
        if self.stamp != stamp {
            self.stamp = stamp;
            self.consent = Consent::Offered;
            self.consent_stamp = None;
            self.waiting_schema = false;
            self.attempted_schema = None;
            self.failure = None;
            self.client = None;
            if let Some(cache) = &mut self.catalogue {
                cache.stale = true;
            }
        }
    }
    fn decide(&mut self, consent: Consent) {
        self.consent = consent;
        self.consent_stamp = Some(self.stamp.clone());
        if consent != Consent::Accepted {
            self.waiting_schema = false;
        }
    }
}

#[derive(Clone, Serialize, Deserialize)]
// Ignore retired preferences; only the current local lifecycle is persisted.
struct Preferences {
    format: u32,
    selected: Option<String>,
    installations: BTreeMap<String, Installation>,
    dismissed: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            format: 1,
            selected: None,
            installations: BTreeMap::new(),
            dismissed: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct InstallationView {
    pub id: String,
    pub root: PathBuf,
    pub client: Option<ClientIdentity>,
    pub consent: Consent,
    pub manifest: Option<PathBuf>,
    pub current: bool,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum SelectionKind {
    Installation,
    Manifest,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum SelectionState {
    Validating,
    Applied(PathBuf),
    Failed(String),
    Cancelled,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct SelectionFeedback {
    pub kind: SelectionKind,
    pub path: PathBuf,
    pub state: SelectionState,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub revision: u64,
    pub selection: Option<SelectionFeedback>,
    pub installations: Vec<InstallationView>,
    pub selected: Option<String>,
    pub active: Option<Catalogue>,
    pub progress: Option<Progress>,
    pub progress_started_at: Option<std::time::Instant>,
    pub busy: bool,
    pub offer: bool,
    pub message: String,
    pub failure: Option<Failure>,
    pub report: Option<PathBuf>,
    pub report_text: Option<String>,
}

fn key(path: &Path) -> String {
    hex::encode(Sha256::digest(path.to_string_lossy().as_bytes()))
}
fn metadata_path(store: &Path, name: &str) -> PathBuf {
    store
        .parent()
        .expect("game-data has an application parent")
        .join(format!("game-data-{name}"))
}
fn shared_path(store: &Path) -> PathBuf {
    store
        .parent()
        .expect("game-data has an application parent")
        .join("data.sqlite")
}
fn save(store: &Path, prefs: &Preferences) -> Result<()> {
    crate::engine_ini::storage::atomic_replace(
        &metadata_path(store, "preferences.json"),
        &serde_json::to_vec_pretty(prefs)?,
        None,
    )
    .map_err(|error| {
        format!(
            "Écriture des préférences {} : {error}",
            metadata_path(store, "preferences.json").display()
        )
    })?;
    Ok(())
}
fn load(store: &Path) -> Result<Preferences> {
    use std::io::Read;
    let path = metadata_path(store, "preferences.json");
    let file = match std::fs::File::open(path).or_else(|e| {
        if e.kind() == std::io::ErrorKind::NotFound {
            std::fs::File::open(store.join("preferences.json"))
        } else {
            Err(e)
        }
    }) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Preferences::default()),
        Err(e) => return Err(e.into()),
    };
    let mut bytes = vec![];
    file.take(1024 * 1024 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > 1024 * 1024 {
        return Err("Local catalogue preferences exceed limit".into());
    }
    let prefs: Preferences = serde_json::from_slice(&bytes)?;
    if prefs.format != 1
        || prefs
            .selected
            .as_ref()
            .is_some_and(|id| !prefs.installations.contains_key(id))
        || prefs
            .installations
            .iter()
            .any(|(id, i)| id != &i.id || id != &key(&i.root))
    {
        return Err("Invalid local catalogue preferences".into());
    }
    Ok(prefs)
}

/// Consumers use the published data.sqlite and its stale-name indication.
pub fn active() -> Result<Option<Catalogue>> {
    active_from(&directory()?)
}
fn active_from(store: &Path) -> Result<Option<Catalogue>> {
    let path = metadata_path(store, "active.json");
    use std::io::Read;
    let mut bytes = Vec::new();
    match std::fs::File::open(path) {
        Ok(file) => {
            file.take(16385).read_to_end(&mut bytes)?;
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    if bytes.len() > 16384 {
        return Err("Invalid active catalogue metadata".into());
    }
    let active: Catalogue = serde_json::from_slice(&bytes)?;
    if !active.path.is_file() {
        return Ok(None);
    }
    if active.path.canonicalize()? != shared_path(store).canonicalize()?
        || active.sha256.len() != 64
        || !active.sha256.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return Err("Invalid active catalogue path or hash".into());
    }
    Ok(Some(active))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_bundle_preferences_preserve_only_the_local_catalogue_decision() {
        let mut i = installation();
        i.id = key(&i.root);
        i.decide(Consent::Deferred);
        let id = i.id.clone();
        let prefs = Preferences {
            selected: Some(id.clone()),
            installations: BTreeMap::from([(id.clone(), i)]),
            ..Preferences::default()
        };
        let mut legacy = serde_json::to_value(prefs).unwrap();
        legacy["network_updates"] = serde_json::json!(true);
        legacy["installations"][&id]["supplied"] =
            serde_json::json!({"path":"retired-catalogue.sqlite"});
        let restored: Preferences = serde_json::from_value(legacy).unwrap();
        assert_eq!(restored.installations[&id].consent, Consent::Deferred);
        assert!(restored.installations[&id].catalogue.is_none());
        let current = serde_json::to_value(restored).unwrap();
        assert!(current.get("network_updates").is_none());
        assert!(current["installations"][&id].get("supplied").is_none());
    }

    pub(super) fn installation() -> Installation {
        Installation {
            id: "a".into(),
            root: "client".into(),
            stamp: "build-a".into(),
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
    }
    #[test]
    fn consent_is_scoped_to_the_same_observed_inputs() {
        for decision in [
            Consent::Offered,
            Consent::Accepted,
            Consent::Deferred,
            Consent::Cancelled,
        ] {
            let mut i = installation();
            i.decide(decision);
            i.waiting_schema = true;
            i.attempted_schema = Some("old".into());
            assert_eq!(i.accepted(), decision == Consent::Accepted);
            i.observe("build-b".into());
            assert!(!i.accepted());
            assert_eq!(i.consent, Consent::Offered);
        }
    }
    #[test]
    fn returning_to_an_installation_does_not_copy_another_installations_consent() {
        let mut a = installation();
        a.decide(Consent::Accepted);
        a.waiting_schema = true;
        let mut b = installation();
        b.stamp = "build-b".into();
        b.decide(Consent::Deferred);
        assert!(a.accepted());
        assert!(!b.accepted());
        a.decide(Consent::Cancelled);
        assert!(!a.accepted());
    }
}
