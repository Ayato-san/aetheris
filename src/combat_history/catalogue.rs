//! Read-only name snapshots for the protocol fields decoded by combat history.
//! Runtime entity IDs, definition IDs and abnormal IDs are separate namespaces.
use super::{CaptureAnalysis, Identity, Result};
use crate::game_data::{ClientIdentity, local::Catalogue};
use rusqlite::{Connection, OpenFlags, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Kind {
    Skill,
    Abnormal,
    Creature,
}
impl Kind {
    fn table(self) -> &'static str {
        match self {
            Self::Skill => "skills",
            Self::Abnormal => "skill_abnormals",
            Self::Creature => "world_npcs",
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Language {
    Localized,
    English,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Name {
    pub text: String,
    pub language: Language,
    pub provenance: String,
}

/// Saved with the report, never refreshed from the currently installed client.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Provenance {
    pub client: ClientIdentity,
    pub installation: String,
    pub locale: String,
    pub stale: bool,
    pub capture_client: Option<ClientIdentity>,
}
impl Provenance {
    pub fn notice(&self) -> String {
        format!(
            "Noms du catalogue {} / {} · {}{}{}",
            self.client.version,
            self.client.region,
            self.locale,
            if self.stale {
                " · noms potentiellement périmés"
            } else {
                ""
            },
            if self.capture_client.is_none() {
                " · version et distribution de la capture inconnues : correspondance non vérifiée"
            } else {
                ""
            },
        )
    }
}

/// Owned names outlive both the SQLite transaction and catalogue replacement.
#[derive(Clone, Debug)]
pub struct Names {
    pub provenance: Provenance,
    names: BTreeMap<(Kind, u32), Name>,
    skill_groups: BTreeMap<u32, u32>,
}
impl Names {
    /// Callers supply definition IDs from established protocol fields only.
    /// An equal integer in another namespace is never a fallback match.
    pub fn load(
        catalogue: &Catalogue,
        capture_client: Option<&ClientIdentity>,
        locale: &str,
        references: impl IntoIterator<Item = (Kind, u32)>,
    ) -> Result<Self> {
        let mut db =
            Connection::open_with_flags(&catalogue.path, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
        db.busy_timeout(Duration::from_secs(2))?;
        db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF;")?;
        let tx = db.transaction()?;
        if tx.query_row("PRAGMA application_id", [], |r| r.get::<_, i64>(0))? != 0x41454954
            || tx.query_row("PRAGMA user_version", [], |r| r.get::<_, i64>(0))? != 18
        {
            return Err("Catalogue de noms incompatible".into());
        }
        let (version, region, stored_locale): (String, String, String) = tx.query_row(
            "SELECT v.steam_build,m.region,m.locale FROM catalogue_manifest m JOIN client_version v ON v.id=m.build_id WHERE m.id=1 AND m.region_state='verified'",
            [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let client = ClientIdentity { version, region };
        if client != catalogue.client {
            return Err("Le catalogue de noms a été remplacé pendant sa sélection".into());
        }
        if capture_client.is_some_and(|c| c.region != client.region) {
            return Err("Aucun catalogue de noms pour la distribution de cette capture".into());
        }
        let provenance = Provenance {
            stale: catalogue.stale || capture_client.is_some_and(|c| c != &client),
            client,
            installation: catalogue.installation.clone(),
            locale: locale.into(),
            capture_client: capture_client.cloned(),
        };
        let mut references = references.into_iter().collect::<BTreeSet<_>>();
        let skill_groups = skill_groups(&tx, &references)?;
        references.extend(skill_groups.values().map(|id| (Kind::Skill, *id)));
        let mut names = BTreeMap::new();
        for (kind, id) in references {
            let sql = format!(
                "SELECT name_en,name_localized FROM {} WHERE id=?1",
                kind.table()
            );
            let row: Option<(Option<String>, Option<String>)> = tx
                .prepare_cached(&sql)?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            let Some((english, localized)) = row else {
                continue;
            };
            let nonempty = |s: Option<String>| s.filter(|s| !s.trim().is_empty());
            let localized = (locale == stored_locale && locale != "en-US")
                .then(|| nonempty(localized))
                .flatten();
            let resolved = localized
                .map(|s| (s, Language::Localized))
                .or_else(|| nonempty(english).map(|s| (s, Language::English)));
            if let Some((text, language)) = resolved {
                let source_locale = if language == Language::Localized {
                    &stored_locale
                } else {
                    "en-US"
                };
                names.insert(
                    (kind, id),
                    Name {
                        text,
                        language,
                        provenance: format!("{} · texte {source_locale}", provenance.notice()),
                    },
                );
            }
        }
        Ok(Self {
            provenance,
            names,
            skill_groups,
        })
    }

    pub fn get(&self, kind: Kind, id: u32) -> Option<&Name> {
        self.names.get(&(kind, id))
    }

    /// Only a client-declared damage-analyzer relation can aggregate variants.
    /// A nameless or unavailable representative keeps the observed ID's label.
    pub fn skill(&self, id: u32) -> (u32, Option<&Name>) {
        if let Some(group) = self.skill_groups.get(&id)
            && let Some(name) = self.get(Kind::Skill, *group)
        {
            return (*group, Some(name));
        }
        (id, self.get(Kind::Skill, id))
    }
}

fn skill_groups(db: &Connection, references: &BTreeSet<(Kind, u32)>) -> Result<BTreeMap<u32, u32>> {
    if !references.iter().any(|(kind, _)| *kind == Kind::Skill)
        || !db
            .prepare("SELECT 1 FROM catalogue_sources WHERE name='Skill'")?
            .exists([])?
    {
        return Ok(BTreeMap::new());
    }
    let rows = crate::game_data::target_export::source_rows(db, "Skill")?;
    let id = |value: &serde_json::Value| {
        value
            .get("Value")
            .unwrap_or(value)
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .filter(|n| *n != 0)
    };
    let mut edges = BTreeMap::new();
    let mut ambiguous = BTreeSet::new();
    for row in rows {
        if let Some(source) = id(&row["ID"]) {
            // Duplicate source IDs cannot establish an unambiguous relation.
            let target = id(&row["DamageAnalyzerSkillIdOverride"]).unwrap_or(source);
            if edges.insert(source, target).is_some() {
                ambiguous.insert(source);
            }
        }
    }
    let mut groups = BTreeMap::new();
    for (_, observed) in references.iter().filter(|(kind, _)| *kind == Kind::Skill) {
        let mut current = *observed;
        let mut seen = BTreeSet::new();
        while seen.insert(current) {
            if ambiguous.contains(&current) {
                break;
            }
            match edges.get(&current) {
                Some(next) if *next != current => current = *next,
                Some(_) => {
                    if current != *observed {
                        groups.insert(*observed, current);
                    }
                    break;
                }
                _ => break, // missing, conflicting or cyclic links keep raw IDs
            }
        }
    }
    Ok(groups)
}

impl CaptureAnalysis {
    /// Failure only affects names; original identities, ownership and damage
    /// remain usable. Imported captures have no implicit client identity.
    pub fn resolve_local_catalogue(
        &mut self,
        capture_client: Option<&ClientIdentity>,
        locale: &str,
    ) {
        self.clear_catalogue_names();
        let result = crate::game_data::local::active()
            .and_then(|cache| self.resolve_catalogue(cache.as_ref(), capture_client, locale));
        if let Err(error) = result {
            self.catalogue_error(error.as_ref());
        }
    }

    pub fn resolve_catalogue(
        &mut self,
        catalogue: Option<&Catalogue>,
        capture_client: Option<&ClientIdentity>,
        locale: &str,
    ) -> Result<()> {
        self.clear_catalogue_names();
        let Some(catalogue) = catalogue else {
            self.set_catalogue_limitation("Aucun catalogue local disponible ; noms de référence ou identifiants réseau conservés.".into());
            return Ok(());
        };
        let references = self.damage.iter().map(|d| (Kind::Skill, d.skill)).chain(
            self.entities
                .iter()
                .filter(|e| e.identity == Identity::Npc)
                .filter_map(|e| e.npc_code.map(|id| (Kind::Creature, id))),
        );
        let names = match Names::load(catalogue, capture_client, locale, references) {
            Ok(names) => names,
            Err(error) => {
                self.catalogue_error(error.as_ref());
                return Err(error);
            }
        };
        for entity in &mut self.entities {
            if entity.identity == Identity::Npc && entity.name.is_none() {
                entity.catalogue_name = entity
                    .npc_code
                    .and_then(|id| names.get(Kind::Creature, id))
                    .cloned();
            }
        }
        self.names = Some(names);
        Ok(())
    }

    fn clear_catalogue_names(&mut self) {
        self.clear_catalogue_limitation();
        self.names = None;
        for entity in &mut self.entities {
            entity.catalogue_name = None;
        }
    }

    fn clear_catalogue_limitation(&mut self) {
        if let Some(previous) = self.catalogue_limitation.take()
            && let Some(index) = self
                .limitations
                .iter()
                .rposition(|message| *message == previous)
        {
            self.limitations.remove(index);
        }
    }

    fn set_catalogue_limitation(&mut self, message: String) {
        self.clear_catalogue_limitation();
        self.catalogue_limitation = Some(message.clone());
        self.limitations.push(message);
    }

    fn catalogue_error(&mut self, error: &dyn std::error::Error) {
        self.set_catalogue_limitation(format!("Noms du catalogue indisponibles : {error}. Les identifiants et les replis restent accessibles."));
    }
}
