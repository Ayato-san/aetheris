//! Client-bound normalization. A JSON request selects local inputs explicitly;
//! no maintainer checkout paths or community server overrides are consumed.
use super::*;
use crate::game_data::{
    ClientIdentity,
    reader::Control,
    schema::LayoutProbe,
    schema_set::{Data, Entry, InputStage, Prepared, SchemaSet},
};
use serde::Deserialize;

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub client: ClientIdentity,
    pub schema_set: PathBuf,
    pub mapping: PathBuf,
    pub prepared: PathBuf,
    pub steam_manifest: PathBuf,
    /// Original virtual localization .dat paths in the schema contract.
    pub english: String,
    pub localized: String,
    pub locale: String,
    pub images: Option<PathBuf>,
}
impl Request {
    /// Relative disk paths are resolved from the request's directory, not CWD.
    pub fn load(path: &Path) -> Result<Self> {
        let bytes = read_bounded(path, 64 * 1024)?;
        let mut request: Self = serde_json::from_slice(&bytes)?;
        let parent = path.canonicalize()?.parent().unwrap().to_owned();
        for path in [
            &mut request.schema_set,
            &mut request.mapping,
            &mut request.prepared,
            &mut request.steam_manifest,
        ] {
            if path.is_relative() {
                *path = parent.join(&*path);
            }
        }
        if let Some(path) = &mut request.images
            && path.is_relative()
        {
            *path = parent.join(&*path);
        }
        Ok(request)
    }
}

pub(super) struct Context {
    pub(super) client: ClientIdentity,
    set: SchemaSet,
    prepared: Prepared,
    prefix: String,
    pub(super) directory: PathBuf,
    pub(super) inputs: BTreeMap<PathBuf, String>,
    pub(super) steam_installation: String,
    english: Localization,
    localized: Localization,
    evidence: Value,
}
impl Context {
    fn open(request: &Request) -> Result<Self> {
        let set_bytes = read_bounded(&request.schema_set, 16 * 1024 * 1024)?;
        let set = SchemaSet::parse(&set_bytes)?;
        set.require_client(&request.client)?;
        let steam = discovery::steam_manifest(&request.steam_manifest)?;
        if steam.app_id != "3393110" || steam.build_id != request.client.version {
            return Err(invalid("selected client and Steam manifest do not match").into());
        }
        let mapping_bytes = read_bounded(&request.mapping, 64 * 1024 * 1024)?;
        let mapping = Mapping::parse(&mapping_bytes)?;
        set.validate_mapping(&mapping)?;
        let prepared = Prepared::open(&request.prepared)?;
        if prepared.report.app_version != set.app_version {
            return Err(
                invalid("prepared protection context does not match selected schema set").into(),
            );
        }
        let anchors: Vec<_> = set.entries.iter().filter(|(path, entry)| {
            path.ends_with("/Item.dat") && matches!(entry, Entry::Table { row_struct, .. } if row_struct == "ItemTableItem")
        }).collect();
        let [(item_path, _)] = anchors.as_slice() else {
            return Err(
                invalid("catalogue contract requires exactly one Item table anchor").into(),
            );
        };
        let prefix = item_path.strip_suffix("/Item.dat").unwrap().to_owned();
        let directory = prepared.root.join(&prefix);
        let mut inputs = BTreeMap::new();
        inputs.insert(request.schema_set.clone(), hash(&set_bytes));
        inputs.insert(request.mapping.clone(), hash(&mapping_bytes));
        inputs.insert(request.steam_manifest.clone(), steam.sha256.clone());
        inputs.insert(
            prepared.root.join("decryption.json"),
            prepared.report_sha256.clone(),
        );
        let mut localizations = Vec::new();
        for (virtual_path, locale) in [
            (&request.english, "en-US"),
            (&request.localized, request.locale.as_str()),
        ] {
            if !virtual_path.split('/').any(|part| part == locale) || locale.is_empty() {
                return Err(invalid("localization path must declare the selected locale").into());
            }
            let payload = prepared.read(virtual_path, false)?;
            let Data::Localization(data) = set.decode(
                &mapping,
                virtual_path,
                InputStage::Decrypted,
                &payload,
                Some(&request.client),
            )?
            else {
                return Err(invalid("expected a declared localization input").into());
            };
            inputs.insert(
                prepared
                    .root
                    .join(Path::new(virtual_path).with_extension("bin")),
                hash(&payload),
            );
            localizations.push(data);
        }
        let localized = localizations.pop().unwrap();
        let english = localizations.pop().unwrap();
        if english.namespace != localized.namespace {
            return Err(invalid("English and localized inputs use different namespaces").into());
        }
        let evidence = serde_json::json!({
            "schema_set": set.id, "schema_set_sha256": hash(&set_bytes),
            "mapping_sha256": set.mapping_sha256, "decoder_revision": set.reader_revision,
            "protection": set.protection, "app_version": set.app_version,
            "client": request.client,
            "localizations": {"english":request.english,"localized":request.localized,"locale":request.locale},
            "preparation_errors":prepared.report.errors,
            "scope":"declared table and localization contracts; map readers retain separate coverage"
        });
        Ok(Self {
            client: request.client.clone(),
            set,
            prepared,
            prefix,
            directory,
            inputs,
            steam_installation: steam.installed_fingerprint()?,
            english,
            localized,
            evidence,
        })
    }

    fn virtual_path(&self, name: &str) -> String {
        format!("{}/{name}.dat", self.prefix)
    }

    pub(super) fn expected_or_failed(&self, name: &str) -> bool {
        let path = self.virtual_path(name);
        self.prepared
            .report
            .files
            .iter()
            .any(|f| f.path.eq_ignore_ascii_case(&path))
            || self.prepared.report.errors.iter().any(|e| {
                e.split_once(": ")
                    .is_none_or(|(p, _)| p.eq_ignore_ascii_case(&path))
            })
    }

    pub(super) fn table(
        &self,
        mapping: &Mapping,
        name: &str,
        structure: &str,
        payload: &[u8],
    ) -> Result<TableProbe> {
        let path = self.virtual_path(name);
        let Some(Entry::Table {
            row_struct,
            table_version,
            column_hashes,
        }) = self.set.entries.get(&path)
        else {
            return Err(invalid(format!("{path}: no compatible table contract declared")).into());
        };
        if row_struct != structure {
            return Err(invalid(format!(
                "{path}: normalizer row structure differs from declared contract"
            ))
            .into());
        }
        let verified = self.prepared.read(&path, true)?;
        if verified != payload {
            return Err(invalid("payload changed while reading selected client").into());
        }
        let Data::Table(rows) = self
            .set
            .decode(
                mapping,
                &path,
                InputStage::Decrypted,
                payload,
                Some(&self.client),
            )
            .map_err(|error| invalid(format!("{path}: {error}")))?
        else {
            unreachable!()
        };
        Ok(TableProbe {
            mapping_sha256: self.set.mapping_sha256.clone(),
            mapping_version: 0,
            mapping_ambiguous_structures: BTreeSet::new(),
            row_struct: row_struct.clone(),
            payload_sha256: hash(payload),
            payload_bytes: payload.len(),
            layout: LayoutProbe {
                compatibility_verified: true,
                table_version: *table_version,
                column_hashes: column_hashes.clone(),
                rows,
            },
        })
    }

    pub(super) fn verify_resources(&self, batch: &BTreeMap<String, TableProbe>) -> Result<()> {
        let data_prefix = self
            .prefix
            .strip_suffix("/Table")
            .ok_or_else(|| invalid("validated Item anchor must have a Data/Table directory"))?;
        for (name, table) in batch {
            if !crate::game_data::map_resources::is_source(name) {
                continue;
            }
            let path = format!("{data_prefix}/{name}.dat");
            let asset = self
                .prepared
                .report
                .files
                .iter()
                .find(|f| f.path == path)
                .ok_or_else(|| {
                    invalid(format!(
                        "map resource is missing from preparation provenance: {path}"
                    ))
                })?;
            let family = name.split('/').next().unwrap_or("");
            let expected = match family {
                "Map" => "map",
                "MapEvent" => "map_event",
                "MapDataHierarchy" => "map_hierarchy",
                "WorldMap" => "world_map",
                _ => unreachable!(),
            };
            if asset.output_sha256 != table.payload_sha256
                || asset.bytes != table.payload_bytes
                || asset.family != expected
            {
                return Err(
                    invalid(format!("map resource differs from prepared client: {path}")).into(),
                );
            }
        }
        Ok(())
    }

    pub(super) fn check_retained(
        &self,
        old: &Connection,
        build: &str,
        mapping: &str,
        compatible: bool,
    ) -> Result<()> {
        let region: Option<String> = old
            .query_row(
                "SELECT region FROM catalogue_manifest WHERE id=1 AND region_state='verified'",
                [],
                |r| r.get(0),
            )
            .optional()?
            .flatten();
        let client = ClientIdentity {
            version: build.into(),
            region: region.unwrap_or_default(),
        };
        if !compatible
            || mapping != self.set.mapping_sha256
            || self.set.require_client(&client).is_err()
        {
            return Err(invalid(
                "cannot retain an unverified or incompatible source in a client-bound catalogue",
            )
            .into());
        }
        Ok(())
    }
}

/// Normalize validated local client inputs. Publication remains an atomic file
/// replacement; this does not change the active-catalogue selection of #44/46.
pub fn export(request: &Request, output: &Path, control: &mut Control<'_>) -> Result<Summary> {
    control.check()?;
    let context = control.measure(
        "catalogue.prepare_contract",
        request.prepared.to_str(),
        1,
        |_| Context::open(request),
    )?;
    let mut ancestor = output;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
    }
    if ancestor.canonicalize()?.starts_with(&context.prepared.root) {
        return Err(invalid("catalogue output must remain outside prepared client inputs").into());
    }
    let parent = output
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let mut random = [0; 16];
    getrandom::fill(&mut random).map_err(|e| std::io::Error::other(e.to_string()))?;
    let work = Temporary(parent.join(format!(".catalogue-inputs-{}", hex::encode(random))));
    fs::create_dir(&work.0)?;
    let english = work.0.join("en-US.json");
    let localized = work.0.join("localized.json");
    fs::write(&english, serde_json::to_vec(&context.english)?)?;
    fs::write(&localized, serde_json::to_vec(&context.localized)?)?;
    export_inner(
        &request.mapping,
        &context.directory,
        &english,
        &localized,
        &request.steam_manifest,
        output,
        &request.locale,
        request.images.as_deref(),
        Some(&context),
        control,
    )
}

pub(super) fn retain_stat_labels(
    db: &Connection,
    previous: Option<&Connection>,
    locale: &str,
) -> Result<()> {
    let mut retained = Vec::new();
    if let Some(old) = previous {
        let same_locale = old
            .query_row(
                "SELECT locale FROM localization_language WHERE id=1",
                [],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .as_deref()
            == Some(locale);
        for result in old
            .prepare("SELECT code,name_en,name_localized FROM stats")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?
        {
            let (code, en, localized) = result?;
            let localized = if same_locale { localized } else { None };
            let changed=db.execute("UPDATE stats SET name_en=COALESCE(name_en,?1),name_localized=COALESCE(name_localized,?2) WHERE code=?3 AND ((name_en IS NULL AND ?1 IS NOT NULL) OR (name_localized IS NULL AND ?2 IS NOT NULL))",params![en,localized,code])?;
            if changed > 0 {
                retained.push(code);
            }
        }
    }
    coverage(db,"stats.retained_labels",if retained.is_empty(){"verified"}else{"partial"},&serde_json::json!({
        "codes":retained,"origin":"previous catalogue; original provenance not established",
        "rule":"current extracted labels win; older labels only fill missing values; localized values require the same locale"
    }).to_string())?;
    Ok(())
}

pub(super) fn coverage_report(
    db: &Connection,
    context: Option<&Context>,
    batch: &BTreeMap<String, TableProbe>,
) -> Result<()> {
    coverage(
        db,
        "pipeline.schema_set",
        if context.is_some() {
            "verified"
        } else {
            "not_researched"
        },
        &context
            .map(|c| c.evidence.to_string())
            .unwrap_or_else(|| "exploration: no compatible client contract selected".into()),
    )?;
    for (family, table) in [
        ("items", "items"),
        ("skills", "skills"),
        ("abnormals", "skill_abnormals"),
        ("recipes", "recipes"),
        ("quests", "quests"),
        ("achievements", "achievements"),
        ("titles", "titles"),
        ("battle_passes", "battle_passes"),
        ("pets", "pets"),
        ("wings", "wings"),
        ("skins", "skins"),
        ("daevanion_nodes", "daevanion_nodes"),
        ("world_npcs", "world_npcs"),
    ] {
        let rows: i64 = db.query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))?;
        let (first, second) = if family == "recipes" {
            ("craft_recipes", "conversion_recipes")
        } else {
            (family, family)
        };
        let entity_sources: i64 = db.query_row(
            "SELECT count(*) FROM catalogue_entity_sources WHERE family IN(?1,?2)",
            [first, second],
            |r| r.get(0),
        )?;
        let missing: i64 = db.query_row("SELECT count(*) FROM catalogue_references WHERE family IN(?1,?2) AND resolution_state NOT IN('resolved','group')", [first, second], |r| r.get(0))?;
        let text_states: BTreeMap<String,i64> = db.prepare("SELECT localized_state,count(*) FROM catalogue_texts WHERE family IN(?1,?2) GROUP BY localized_state")?
            .query_map([first, second], |r| Ok((r.get(0)?,r.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
        let diagnostic = serde_json::json!({"projected_rows":rows,"entity_source_links":entity_sources,"unresolved_references":missing,
            "localized_text_states":text_states,
            "interpretation":"field-specific; source values retained without inferred units or live availability"});
        coverage(
            db,
            &format!("family.{family}.metrics"),
            "uninterpreted",
            &diagnostic.to_string(),
        )?;
    }
    let compatible = batch
        .values()
        .filter(|t| t.layout.compatibility_verified)
        .count();
    coverage(db, "pipeline.source_contracts", "uninterpreted", &serde_json::json!({
        "decoded_sources":batch.len(),"compatible_table_sources":compatible,
        "other_sources":batch.len()-compatible,
        "note":"maps and extracted images have independent provenance; structural success alone grants no table compatibility"
    }).to_string())?;
    let references = skills::check_relations(batch)?;
    let incomplete = references
        .iter()
        .any(|r| r.missing > 0 && !r.target_may_be_partial);
    coverage(
        db,
        "pipeline.skill_relations",
        if incomplete { "partial" } else { "verified" },
        &serde_json::to_string(&references)?,
    )?;
    let npc_skills: (i64, i64) = db.query_row(
        "SELECT count(*),count(skill_id) FROM world_npc_skills",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    let abnormal_links: (i64, i64) = db.query_row(
        "SELECT count(*),COALESCE(sum(resolved),0) FROM skill_abnormal_links",
        [],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )?;
    coverage(db, "pipeline.relation_metrics", "uninterpreted", &serde_json::json!({
        "npc_skills":{"references":npc_skills.0,"resolved":npc_skills.1},
        "effect_abnormal_candidates":{"references":abnormal_links.0,"resolved":abnormal_links.1},
        "rule":"ID resolution is distinct from interpretation, live availability and network identity"
    }).to_string())?;
    Ok(())
}

#[cfg(test)]
#[path = "catalogue_pipeline_tests.rs"]
mod tests;
