//! Player catalogue queries. Read-only snapshots, with no extraction or network I/O.
//! An index holds names and facets, never archive payloads or image BLOBs.
use super::*;
use rusqlite::OptionalExtension;
use std::{cmp::Ordering, collections::HashMap, sync::Arc};
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

pub const PAGE_SIZE: usize = 40;

/// Navigation categories from the player mockup, independent of SQL families.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrowseCategory {
    pub id: &'static str,
    pub title: &'static str,
    pub families: &'static [&'static str],
}
pub const BROWSE_CATEGORIES: &[BrowseCategory] = &[
    BrowseCategory {
        id: "items",
        title: "OBJETS",
        families: &["items"],
    },
    BrowseCategory {
        id: "item_sets",
        title: "ENSEMBLES D’OBJETS",
        families: &["item_sets"],
    },
    BrowseCategory {
        id: "recipes",
        title: "RECETTES",
        families: &["craft_recipes", "conversion_recipes"],
    },
    BrowseCategory {
        id: "quests",
        title: "QUÊTES",
        families: &["quests"],
    },
    BrowseCategory {
        id: "achievements",
        title: "EXPLOITS ET COLLECTIONS",
        families: &["achievements"],
    },
    BrowseCategory {
        id: "regions",
        title: "RÉGIONS",
        families: &["world_maps"],
    },
    BrowseCategory {
        id: "dungeons",
        title: "DONJONS",
        families: &["world_dungeons"],
    },
    BrowseCategory {
        id: "supply_requests",
        title: "REQUÊTES DE RAVITAILLEMENT DES ABYSSES",
        families: &["supply_requests"],
    },
    BrowseCategory {
        id: "titles",
        title: "TITRES",
        families: &["titles"],
    },
    BrowseCategory {
        id: "battle_passes",
        title: "PASS DAEVA",
        families: &["battle_passes"],
    },
    BrowseCategory {
        id: "npcs",
        title: "PNJ",
        families: &["world_npcs"],
    },
    BrowseCategory {
        id: "wings",
        title: "AILES",
        families: &["wings"],
    },
    #[cfg(debug_assertions)]
    BrowseCategory {
        id: "sprites",
        title: "SPRITES",
        families: &["ui_sprites"],
    },
];
impl BrowseCategory {
    pub fn contains(self, family: Family) -> bool {
        self.families.contains(&family_key(family))
    }
    pub fn representative(self) -> Family {
        families()
            .into_iter()
            .find(|f| self.contains(*f))
            .expect("catalogue category has a family")
    }
}
pub fn player_entry(family: Family) -> bool {
    matches!(family, Family::Skills | Family::Abnormals)
        || BROWSE_CATEGORIES.iter().any(|c| c.contains(family))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Key {
    pub family: Family,
    pub id: i64,
}

pub fn families() -> Vec<Family> {
    [
        Family::Items,
        Family::Skills,
        Family::Abnormals,
        #[cfg(debug_assertions)]
        Family::Sprites,
    ]
    .into_iter()
    .chain(ResourceFamily::ALL.iter().copied().map(Family::Resources))
    .collect()
}

pub fn label(family: Family) -> &'static str {
    match family {
        Family::Items => "Objets",
        Family::Skills => "Compétences",
        _ => family.label(),
    }
}

fn family_key(family: Family) -> &'static str {
    family.evidence_family()
}

pub fn fold(text: &str) -> String {
    if text.is_ascii() {
        return text.to_ascii_lowercase();
    }
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

pub fn valid_query(query: &str) -> bool {
    let query = query.trim();
    query.parse::<i64>().is_ok() || fold(query).chars().count() >= 3
}

#[derive(Clone, Debug)]
pub struct Record {
    pub key: Key,
    pub name: String,
    pub name_en: String,
    pub english_fallback: bool,
    pub rarity: Option<String>,
    pub level: Option<i64>,
    pub kind: Option<String>,
    pub classes: Vec<String>,
    pub change: Option<String>,
    folded: String,
    folded_en: String,
    folded_aliases: String,
}

#[derive(Clone, Debug)]
pub struct Category {
    pub family: Family,
    pub count: usize,
    pub available: bool,
    pub diagnostic: String,
}

#[derive(Clone, Debug)]
pub struct Coverage {
    pub subject: String,
    pub state: String,
    pub diagnostic: String,
}

#[derive(Clone, Debug)]
pub struct Change {
    pub key: Key,
    pub kind: String,
    pub observed: String,
    pub reference: Option<String>,
    pub incomplete: bool,
}

#[derive(Debug)]
pub struct Index {
    pub build: String,
    pub locale: String,
    pub records: Vec<Record>,
    pub categories: Vec<Category>,
    pub coverage: Vec<Coverage>,
    pub changes: Vec<Change>,
    pub comparison_notice: String,
    positions: HashMap<Key, usize>,
    facets: Vec<(Family, [Vec<String>; 3])>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    Relevance,
    Name,
    Id,
    Level,
}

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub text: String,
    pub family: Option<Family>,
    pub category: Option<BrowseCategory>,
    pub player_only: bool,
    pub rarity: Option<String>,
    pub kind: Option<String>,
    pub class: Option<String>,
    pub sort: Sort,
    pub page: usize,
}

#[derive(Clone, Debug, Default)]
pub struct Results {
    pub total: usize,
    pub entries: Vec<usize>,
    pub families: Vec<(Family, usize)>,
}

pub struct Thumbnail {
    pub key: Key,
    pub png: Vec<u8>,
}

/// Decode and shrink only the visible page's icons on the catalogue worker.
/// A missing/unsupported image keeps the category placeholder in the UI.
pub fn thumbnails(path: &Path, keys: &[Key]) -> Result<Vec<Thumbnail>> {
    let mut db = open(path)?;
    let tx = db.transaction()?;
    let mut query=tx.prepare("SELECT i.image FROM catalogue_entity_icons e JOIN catalogue_icons i ON i.id=e.icon_id WHERE e.family=?1 AND e.source_id=?2 AND i.image IS NOT NULL AND length(i.image)<=4194304")?;
    let mut output = Vec::new();
    for &key in keys.iter().take(PAGE_SIZE) {
        let bytes: Option<Vec<u8>> = if key.family == Family::Sprites {
            tx.query_row("SELECT i.image FROM ui_sprites s JOIN catalogue_icons i ON i.id=s.icon_id WHERE s.id=?1 AND i.image IS NOT NULL AND length(i.image)<=4194304", [key.id], |r| r.get(0)).optional()?
        } else {
            query
                .query_row(rusqlite::params![family_key(key.family), key.id], |r| {
                    r.get(0)
                })
                .optional()?
        };
        if let Some(bytes) = bytes {
            let mut reader =
                image::ImageReader::new(std::io::Cursor::new(bytes)).with_guessed_format()?;
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(4096);
            limits.max_image_height = Some(4096);
            limits.max_alloc = Some(64 * 1024 * 1024);
            reader.limits(limits);
            if let Ok(image) = reader.decode() {
                let mut png = std::io::Cursor::new(Vec::new());
                if image
                    .thumbnail(64, 64)
                    .write_to(&mut png, image::ImageFormat::Png)
                    .is_ok()
                {
                    output.push(Thumbnail {
                        key,
                        png: png.into_inner(),
                    });
                }
            }
        }
    }
    Ok(output)
}

impl Index {
    pub fn load(path: &Path) -> Result<Self> {
        let mut db = open(path)?;
        let tx = db.transaction()?;
        Self::read(&tx)
    }

    fn read(db: &Connection) -> Result<Self> {
        let (build, locale) = db.query_row(
            "SELECT v.steam_build,m.locale FROM catalogue_manifest m JOIN client_version v ON v.id=m.build_id WHERE m.id=1",
            [], |r| Ok((r.get(0)?, r.get(1)?)),
        )?;
        let coverage = db
            .prepare("SELECT subject,state,diagnostic FROM catalogue_coverage ORDER BY subject")?
            .query_map([], |r| {
                Ok(Coverage {
                    subject: r.get(0)?,
                    state: r.get(1)?,
                    diagnostic: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let mut records = Vec::new();
        let mut categories = Vec::new();
        for family in families() {
            let exists = db
                .query_row(
                    "SELECT 1 FROM sqlite_schema WHERE type='table' AND name=?1",
                    [family.table()],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            let evidence = coverage.iter().find(|c| c.subject == family_key(family));
            let start = records.len();
            if exists {
                let sql = match family {
                    Family::Resources(resource) => resource_card::listing_query(db, resource)?,
                    Family::Sprites => "SELECT s.id,s.asset_path AS localized,s.asset_path AS english,1 AS localized_available,COALESCE(a.names,'') AS aliases FROM ui_sprites s LEFT JOIN (SELECT sprite_id,group_concat(table_name || '/' || row_key,' ') AS names FROM ui_sprite_aliases GROUP BY sprite_id) a ON a.sprite_id=s.id".into(),
                    _ => format!(
                        "SELECT id,name_localized AS localized,name_en AS english,NULLIF(name_localized,'') IS NOT NULL AS localized_available FROM {}",
                        family.table()
                    ),
                };
                let aliases = if family == Family::Sprites {
                    "n.aliases"
                } else {
                    "''"
                };
                let mut stmt = db.prepare(&format!(
                    "SELECT n.id,n.localized,n.english,e.change_type,e.comparison_state,COALESCE(t.localized_state='fallback_en',0) OR NOT n.localized_available,{aliases} FROM ({sql}) n LEFT JOIN catalogue_entries e ON e.family=?1 AND e.source_id=n.id LEFT JOIN catalogue_texts t ON n.localized_available AND t.family=?1 AND t.source_id=n.id AND t.field='name' WHERE COALESCE(e.present,1)=1"
                ))?;
                for row in stmt.query_map([family_key(family)], |r| {
                    let id = r.get(0)?;
                    let localized: Option<String> = r.get(1)?;
                    let english: Option<String> = r.get(2)?;
                    let fallback = localized.as_ref().is_none_or(|s| s.trim().is_empty())
                        || r.get::<_, bool>(5)?;
                    let name = localized
                        .filter(|s| !s.trim().is_empty())
                        .or_else(|| english.clone())
                        .unwrap_or_else(|| format!("Sans nom · #{id}"));
                    let name_en = english.unwrap_or_default();
                    let change = if r.get::<_, Option<String>>(4)?.as_deref() == Some("comparable")
                    {
                        r.get(3)?
                    } else {
                        None
                    };
                    let folded = fold(&name);
                    let folded_en = if name == name_en {
                        folded.clone()
                    } else {
                        fold(&name_en)
                    };
                    Ok(Record {
                        key: Key { family, id },
                        folded,
                        folded_en,
                        folded_aliases: fold(&r.get::<_, String>(6)?),
                        name,
                        name_en,
                        english_fallback: fallback,
                        rarity: None,
                        level: None,
                        kind: None,
                        classes: vec![],
                        change,
                    })
                })? {
                    records.push(row?);
                }
                add_facets(db, family, &mut records[start..])?;
            }
            let count = records.len() - start;
            let source_available = if family.source().is_empty() {
                false
            } else {
                db.query_row(
                    "SELECT 1 FROM catalogue_sources WHERE name=?1",
                    [family.source()],
                    |_| Ok(()),
                )
                .optional()?
                .is_some()
            };
            let available = count > 0
                || evidence.is_some_and(|c| matches!(c.state.as_str(), "verified" | "partial"))
                || source_available;
            categories.push(Category {
                family,
                count,
                available,
                diagnostic: evidence
                    .map(|c| format!("{} · {}", c.state, c.diagnostic))
                    .unwrap_or_else(|| {
                        if available {
                            "Données extraites localement".into()
                        } else {
                            "Cette famille n’est pas disponible dans ce catalogue.".into()
                        }
                    }),
            });
        }
        let states: Vec<(String, bool)> = db
            .prepare("SELECT comparison_state,interval_incomplete FROM catalogue_comparisons")?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let comparison_notice = if states.is_empty() || states.iter().all(|(s,_)|s=="initial") {
            "Première extraction : elle établit la référence. Aucun ajout n’est déduit de cette seule extraction."
        } else if states.iter().all(|(s,_)|s!="comparable") {
            "Comparaison indisponible : les catalogues ne permettent pas d’établir les changements."
        } else if states.iter().any(|(s,incomplete)|s!="comparable" || *incomplete) {
            "Comparaison partielle : certaines familles ou certains intervalles ne sont pas comparables."
        } else {"Derniers changements effectivement observés. Les entrées inchangées sont exclues."}.into();
        let mut changes = Vec::new();
        let families_by_key: HashMap<_, _> = families()
            .into_iter()
            .map(|family| (family_key(family), family))
            .collect();
        let mut stmt = db.prepare("SELECT e.family,e.source_id,e.change_type,o.steam_build,r.steam_build,COALESCE(c.interval_incomplete,1) OR e.comparison_state!='comparable' FROM catalogue_entries e JOIN client_version o ON o.id=e.change_build_id LEFT JOIN client_version r ON r.id=e.change_reference_build_id LEFT JOIN catalogue_comparisons c ON c.family=e.family WHERE e.change_type IS NOT NULL ORDER BY e.family,e.source_id")?;
        for row in stmt.query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
            ))
        })? {
            let (family, id, kind, observed, reference, incomplete) = row?;
            if let Some(&family) = families_by_key.get(family.as_str()) {
                changes.push(Change {
                    key: Key { family, id },
                    kind,
                    observed,
                    reference,
                    incomplete,
                });
            }
        }
        let mut index = Self {
            build,
            locale,
            records,
            categories,
            coverage,
            changes,
            comparison_notice,
            positions: HashMap::new(),
            facets: vec![],
        };
        index.prepare();
        Ok(index)
    }

    fn prepare(&mut self) {
        self.positions = self
            .records
            .iter()
            .enumerate()
            .map(|(i, r)| (r.key, i))
            .collect();
        let mut by_family = HashMap::<Family, [BTreeSet<String>; 3]>::new();
        for record in &self.records {
            if record.rarity.is_none() && record.kind.is_none() && record.classes.is_empty() {
                continue;
            }
            let values = by_family.entry(record.key.family).or_default();
            values[0].extend(record.rarity.iter().cloned());
            values[1].extend(record.kind.iter().cloned());
            values[2].extend(record.classes.iter().cloned());
        }
        self.facets = by_family
            .into_iter()
            .map(|(family, values)| (family, values.map(|set| set.into_iter().collect())))
            .collect();
    }

    pub fn find(&self, key: Key) -> Option<&Record> {
        self.positions.get(&key).map(|&i| &self.records[i])
    }

    pub fn search(&self, query: &Query, limit: usize) -> Results {
        let text = fold(query.text.trim());
        if !text.is_empty() && !valid_query(query.text.trim()) {
            return Results::default();
        }
        let id = text.parse::<i64>().ok();
        let mut matches = Vec::new();
        let mut counts = vec![];
        for (i, r) in self.records.iter().enumerate() {
            if query.player_only && !player_entry(r.key.family) {
                continue;
            }
            let rank = if id == Some(r.key.id) {
                0
            } else if id.is_some() && text.chars().count() < 3 {
                continue;
            } else if text.is_empty() || r.folded == text || r.folded_en == text {
                0
            } else if r.folded.starts_with(&text) || r.folded_en.starts_with(&text) {
                1
            } else if r.folded.contains(&text)
                || r.folded_en.contains(&text)
                || r.folded_aliases.contains(&text)
            {
                2
            } else {
                continue;
            };
            if query
                .rarity
                .as_ref()
                .is_some_and(|s| r.rarity.as_ref() != Some(s))
                || query
                    .kind
                    .as_ref()
                    .is_some_and(|s| r.kind.as_ref() != Some(s))
                || query.class.as_ref().is_some_and(|s| !r.classes.contains(s))
            {
                continue;
            }
            if let Some((_, count)) = counts.iter_mut().find(|(f, _)| *f == r.key.family) {
                *count += 1;
            } else {
                counts.push((r.key.family, 1));
            }
            if query.family.is_none_or(|f| f == r.key.family)
                && query.category.is_none_or(|c| c.contains(r.key.family))
            {
                matches.push((i, rank));
            }
        }
        matches.sort_unstable_by(|(ai, ar), (bi, br)| {
            let (a, b) = (&self.records[*ai], &self.records[*bi]);
            let primary = match query.sort {
                Sort::Relevance => ar.cmp(br),
                Sort::Name => Ordering::Equal,
                Sort::Id => a.key.id.cmp(&b.key.id),
                Sort::Level => b.level.cmp(&a.level),
            };
            primary
                .then_with(|| a.folded.cmp(&b.folded))
                .then_with(|| family_key(a.key.family).cmp(family_key(b.key.family)))
                .then(a.key.id.cmp(&b.key.id))
        });
        Results {
            total: matches.len(),
            families: counts,
            entries: matches
                .into_iter()
                .skip(query.page.saturating_mul(PAGE_SIZE))
                .take(limit.min(PAGE_SIZE))
                .map(|(i, _)| i)
                .collect(),
        }
    }

    pub fn facet_values(&self, family: Family, facet: &str) -> Vec<String> {
        let field = match facet {
            "rarity" => 0,
            "class" => 2,
            _ => 1,
        };
        self.facets
            .iter()
            .find(|(f, _)| *f == family)
            .map(|(_, values)| values[field].clone())
            .unwrap_or_default()
    }
}

fn add_facets(db: &Connection, family: Family, records: &mut [Record]) -> Result<()> {
    let sql = match family {
        Family::Items => Some(
            "SELECT i.id,COALESCE(l.name_localized,l.name_en,replace(r.rarity_source,'EItemGrade::','')),i.item_level,c.code FROM items i JOIN rarities r ON r.id=i.rarity_id JOIN item_categories c ON c.id=i.category_id LEFT JOIN catalogue_labels l ON l.enum_type='EItemGrade' AND l.code=replace(r.rarity_source,'EItemGrade::','')",
        ),
        Family::Skills => Some(
            "SELECT s.id,NULL,NULL,t.code FROM skills s LEFT JOIN skill_types t ON t.id=s.type_id",
        ),
        _ => None,
    };
    if let Some(sql) = sql {
        let by_id: BTreeMap<i64, usize> = records
            .iter()
            .enumerate()
            .map(|(i, r)| (r.key.id, i))
            .collect();
        for row in db.prepare(sql)?.query_map([], |r| {
            Ok((r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })? {
            let (id, rarity, level, kind) = row?;
            if let Some(&i) = by_id.get(&id) {
                records[i].rarity = rarity;
                records[i].level = level;
                records[i].kind = kind;
            }
        }
        if family == Family::Skills {
            for row in db.prepare("SELECT p.skill_id,c.code FROM skill_class_permissions p JOIN skill_classes c ON c.id=p.class_id WHERE p.is_listed=1")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?)))? {
                let (id,class)=row?;if let Some(&i)=by_id.get(&id) {records[i].classes.push(class);}
            }
        }
    }
    Ok(())
}

#[derive(Debug)]
pub struct Relation {
    pub section: String,
    pub target: Option<Key>,
    pub name: String,
    pub detail: String,
}

pub struct Detail {
    pub item: Option<ItemCard>,
    pub definition: Option<DefinitionCard>,
    pub sprite: Option<SpriteCard>,
    /// Source-owned records consumed by the selected fiche panels, not home categories.
    pub attributes: Vec<DefinitionCard>,
    pub relations: Vec<Relation>,
    pub truncated: bool,
    pub technical: Vec<String>,
    pub notices: Vec<String>,
    pub obtaining: Option<RelationPage>,
    pub uses: Option<RelationPage>,
}

pub fn detail(path: &Path, key: Key) -> Result<Detail> {
    let mut db = open(path)?;
    let tx = db.transaction()?;
    if key.family == Family::Sprites {
        return Ok(Detail {
            item: None,
            definition: None,
            sprite: Some(sprite_card::load(&tx, key.id)?),
            attributes: vec![],
            relations: vec![],
            truncated: false,
            technical: vec![],
            notices: vec![],
            obtaining: None,
            uses: None,
        });
    }
    let item = if key.family == Family::Items {
        Some(item_card::load(&tx, key.id)?)
    } else {
        None
    };
    let mut definition = if !matches!(key.family, Family::Items | Family::Sprites) {
        Some(definition_in(&tx, key.family, key.id)?)
    } else {
        None
    };
    // Generic inspection retains all fields in the technical view. The player
    // card includes only fields with an explicit business label.
    if let Some(card) = &mut definition {
        for level in &mut card.levels {
            for section in &mut level.sections {
                section.fields.retain(|f| {
                    f.name_en != "Field"
                        && !f.name_en.contains("raw")
                        && f.name_en != "Last changed in build"
                });
            }
        }
    }
    let mut attributes = definition
        .as_mut()
        .map(|card| std::mem::take(&mut card.related))
        .unwrap_or_default();
    for child in &mut attributes {
        for level in &mut child.levels {
            for section in &mut level.sections {
                section.fields.retain(|f| {
                    f.name_en != "Field"
                        && !f.name_en.contains("raw")
                        && f.name_en != "Last changed in build"
                });
            }
        }
    }
    let (relations, truncated) = relations(&tx, key)?;
    let mut notices = Vec::new();
    if let Some((data,observed))=tx.query_row("SELECT d.steam_build,o.steam_build FROM catalogue_entries e JOIN client_version d ON d.id=e.data_build_id JOIN client_version o ON o.id=e.observed_build_id WHERE e.family=?1 AND e.source_id=?2",rusqlite::params![family_key(key.family),key.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?))).optional()? {
        notices.push(format!("Données de la fiche : build {data} · dernier build observé : {observed}."));
        if data!=observed {notices.push("Cette fiche conserve des données d’un build antérieur.".into());}
    }
    for row in tx.prepare("SELECT field,localized_state FROM catalogue_texts WHERE family=?1 AND source_id=?2 AND localized_state!='available'")?.query_map(rusqlite::params![family_key(key.family),key.id],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?)))? {
        let (field,state)=row?;let field=if field=="name" {"Nom"}else if field=="description" {"Description"}else {"Texte"};
        notices.push(format!("{field} : {}.",match state.as_str() {"fallback_en"=>"repli anglais, traduction indisponible","no_reference"=>"aucune référence de texte dans la source",_=>"texte non résolu"}));
    }
    Ok(Detail {
        item,
        definition,
        sprite: None,
        attributes,
        relations,
        truncated,
        technical: detail_in(&tx, key.family, key.id, false)?,
        notices,
        obtaining: if key.family == Family::Items {
            Some(item_relation_card::page(&tx, key.id, "source", 0)?)
        } else {
            None
        },
        uses: if key.family == Family::Items {
            Some(item_relation_card::page(&tx, key.id, "use", 0)?)
        } else {
            None
        },
    })
}

#[path = "explorer/relations.rs"]
mod relation_reader;
use relation_reader::load as relations;

/// A shared immutable index can be searched on a background worker while a new
/// catalogue is prepared. The UI rejects replies from earlier generations.
pub type SharedIndex = Arc<Index>;

#[cfg(test)]
#[path = "../../tests/fixtures/explorer.rs"]
mod fixture;

#[cfg(test)]
#[path = "explorer/tests.rs"]
mod tests;
