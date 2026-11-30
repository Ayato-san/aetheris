//! Field provenance for priority families, backed by lossless source rows.
//! Unmapped semantics stay explicit; no server estimates are imported.
use super::*;

pub(super) fn write(db: &Connection, batch: &BTreeMap<String, TableProbe>) -> Result<()> {
    let mut insert =
        db.prepare("INSERT OR IGNORE INTO catalogue_entity_sources VALUES(?1,?2,?3,?4)")?;
    for (family, source) in [
        ("items", "Item"),
        ("skills", "Skill"),
        ("abnormals", "SkillAbnormal"),
        ("se", "SkillEffect"),
        ("abe", "SkillAbnormalEffect"),
        ("se_level", "SkillEffectLv"),
        ("abe_level", "SkillAbnormalEffectLv"),
    ] {
        for (row, value) in catalogue_projection::rows(batch, source).iter().enumerate() {
            if let Some(id) = number(value, "ID") {
                insert.execute(params![family, id, source, row as i64])?;
            }
        }
    }
    for (family, source, key, string_table) in [
        ("skills", "Skill", "SkillString_Key", "SkillString"),
        (
            "abnormals",
            "SkillAbnormal",
            "SkillAbnormalString_Key",
            "SkillAbnormalString",
        ),
    ] {
        let mut index: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for (row, value) in catalogue_projection::rows(batch, string_table)
            .iter()
            .enumerate()
        {
            if let Some(name) = string(&value["Name"]) {
                index.entry(name).or_default().push(row);
            }
        }
        for value in catalogue_projection::rows(batch, source) {
            if let (Some(id), Some(key)) = (number(value, "ID"), string(&value[key])) {
                for row in index.get(key).into_iter().flatten() {
                    insert.execute(params![family, id, string_table, *row as i64])?;
                }
            }
        }
    }
    Ok(())
}

#[derive(Debug, Serialize)]
pub struct SourceValue {
    pub source: String,
    pub row: usize,
    pub path: String,
    pub build: String,
    pub payload_sha256: String,
    /// Client extraction, distinct from external observations or server values.
    pub origin: &'static str,
    pub interpretation: &'static str,
    pub value: Value,
}

#[derive(Debug, Serialize)]
pub struct FieldEvidence {
    /// available, unavailable (no reliable row), not_present, or not_mapped.
    /// A present null value is retained as such in SourceValue, never zero.
    pub state: &'static str,
    pub values: Vec<SourceValue>,
}

/// Inspect a precise original JSON pointer. Build and hash belong to that
/// source, including retained older sources, not the current catalogue build.
pub fn source_field(
    db: &Connection,
    source: &str,
    row: usize,
    pointer: &str,
) -> Result<Option<SourceValue>> {
    if !pointer.is_empty() && !pointer.starts_with('/') {
        return Err(invalid("source field requires a JSON pointer").into());
    }
    let provenance = db.query_row("SELECT v.steam_build,s.payload_sha256 FROM catalogue_sources s JOIN client_version v ON v.id=s.build_id WHERE s.name=?1", [source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?;
    let Some((build, payload_sha256)) = provenance else {
        return Ok(None);
    };
    let rows = source_rows(db, source)?;
    let Some(value) = rows.get(row).and_then(|row| row.pointer(pointer)) else {
        return Ok(None);
    };
    Ok(Some(SourceValue {
        source: source.into(),
        row,
        path: pointer.into(),
        build,
        payload_sha256,
        origin: "client",
        interpretation: "uninterpreted",
        value: value.clone(),
    }))
}

/// Normalize no new values: these rules locate the source inputs of the
/// displayed field. Several inputs (e.g. stigma classification) stay separate.
pub fn field(db: &Connection, family: &str, id: i64, field: &str) -> Result<FieldEvidence> {
    let rule: Option<(&str, &[&str])> = match (family, field) {
        ("items", "id") => Some(("Item", &["/ID/Value"])),
        ("items", "name_en" | "name_localized") => Some(("Item", &["/Desc/Key"])),
        ("items", "description_en" | "description_localized") => Some(("Item", &["/DescLong/Key"])),
        ("items", "item_level") => Some(("Item", &["/ItemLevel"])),
        ("items", "required_level_min") => Some(("Item", &["/PermitLevelMin"])),
        ("items", "sell_price") => Some(("Item", &["/SellPrice"])),
        ("items", "icon_id") => Some(("Item", &["/IconRes"])),
        ("items", "main_stats") => Some(("Item", &["/$variant/MainStats"])),
        ("items", "sets") => Some(("Item", &["/$variant/SetNames"])),
        ("items", "sell_currency_id") => Some(("Item", &["/SellCurrencyType"])),
        ("items", "rarity_id") => Some(("Item", &["/ItemGrade"])),
        ("items", "race_id") => Some(("Item", &["/ItemRace"])),
        ("items", "category_id") => Some((
            "Item",
            &[
                "/ItemType",
                "/$variant/EquipCategory",
                "/$variant/UsableCategory",
                "/$variant/MiscCategory",
                "/$variant/CurrencyCategory",
            ],
        )),
        ("items", "armor_type_id") => Some(("Item", &["/$variant/ArmorType"])),
        ("items", "magic_stone_slots") => Some(("Item", &["/$variant/MagicStoneSlotCount"])),
        ("items", "godstone_slots") => Some(("Item", &["/$variant/GodStoneSlotCount"])),
        ("skills", "id") => Some(("Skill", &["/ID/Value"])),
        ("skills", "name_en" | "name_localized") => Some(("SkillString", &["/SkillName/Key"])),
        ("skills", "description_en" | "description_localized") => {
            Some(("SkillString", &["/SkillDescEffect/Key"]))
        }
        ("skills", "icon_id") => Some(("Skill", &["/SkillIcon"])),
        ("skills", "type_id") => Some(("Skill", &["/bIsStigmaSkill", "/SkillType"])),
        ("skills", "damage_type_id") => Some(("Skill", &["/SkillDamageType"])),
        ("skills", "mp_cost") => Some(("Skill", &["/NeedCostMp"])),
        ("skills", "cooldown") => Some(("Skill", &["/NeedCoolTime"])),
        ("skills", "range") => Some(("Skill", &["/NeedSkillUseRange"])),
        ("skills", "uses_weapon_range") => Some(("Skill", &["/NeedWeaponUseRange"])),
        ("skills", "max_level") => Some(("Skill", &["/SkillLvMax"])),
        ("skills", "casting_time") => Some(("Skill", &["/CastingTime"])),
        ("skills", "weapons") => Some(("Skill", &["/NeedMainWeaponTypes"])),
        _ => None,
    };
    let Some((source, pointers)) = rule else {
        return Ok(FieldEvidence {
            state: "not_mapped",
            values: vec![],
        });
    };
    let positions: Vec<usize> = db.prepare("SELECT source_row FROM catalogue_entity_sources WHERE family=?1 AND source_id=?2 AND source_name=?3 ORDER BY source_row")?
        .query_map(params![family,id,source], |r| r.get::<_, u32>(0).map(|row| row as usize))?.collect::<rusqlite::Result<_>>()?;
    if positions.is_empty() {
        return Ok(FieldEvidence {
            state: "unavailable",
            values: vec![],
        });
    }
    let provenance = db.query_row("SELECT v.steam_build,s.payload_sha256 FROM catalogue_sources s JOIN client_version v ON v.id=s.build_id WHERE s.name=?1", [source], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))).optional()?;
    let Some((build, payload_sha256)) = provenance else {
        return Ok(FieldEvidence {
            state: "unavailable",
            values: vec![],
        });
    };
    let rows = source_rows(db, source)?;
    let mut values = vec![];
    for row in positions {
        for pointer in pointers {
            if let Some(value) = rows.get(row).and_then(|value| value.pointer(pointer)) {
                values.push(SourceValue {
                    source: source.into(),
                    row,
                    path: (*pointer).into(),
                    build: build.clone(),
                    payload_sha256: payload_sha256.clone(),
                    origin: "client",
                    interpretation: "uninterpreted",
                    value: value.clone(),
                });
            }
        }
    }
    Ok(FieldEvidence {
        state: if values.is_empty() {
            "not_present"
        } else {
            "available"
        },
        values,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn field_evidence_keeps_null_zero_original_models_and_older_source_builds_distinct() {
        let db = Connection::open_in_memory().unwrap();
        db.execute_batch(include_str!("items.sql")).unwrap();
        db.execute_batch(include_str!("catalogue.sql")).unwrap();
        db.execute_batch(include_str!("catalogue_projection.sql"))
            .unwrap();
        db.execute("INSERT INTO client_version VALUES(1,'123')", [])
            .unwrap();
        let mut batch = BTreeMap::new();
        for (name, rows) in [
            (
                "Item",
                vec![
                    json!({"ID":{"Value":1},"ItemLevel":0,"SellPrice":null,"Desc":{"Key":"item-name"}}),
                ],
            ),
            (
                "Skill",
                vec![json!({"ID":{"Value":8},"NeedCostMp":0,"SkillString_Key":"skill-text"})],
            ),
            (
                "SkillString",
                vec![
                    json!({"Name":"skill-text","SkillDescEffect":{"Key":"original-{se:1:effect_value01:none}"}}),
                ],
            ),
        ] {
            db.execute(
                "INSERT INTO catalogue_sources VALUES(?1,1,?2,?3,?4,0,'retained',?5,?6)",
                params![
                    name,
                    "11".repeat(32),
                    "22".repeat(32),
                    format!("{name}TableItem"),
                    rows.len() as i64,
                    lz4_flex::compress_prepend_size(&serde_json::to_vec(&rows).unwrap())
                ],
            )
            .unwrap();
            batch.insert(
                name.into(),
                TableProbe {
                    mapping_sha256: String::new(),
                    mapping_version: 0,
                    mapping_ambiguous_structures: BTreeSet::new(),
                    row_struct: String::new(),
                    payload_sha256: String::new(),
                    payload_bytes: 0,
                    layout: crate::game_data::schema::LayoutProbe {
                        compatibility_verified: false,
                        table_version: 13,
                        column_hashes: vec![],
                        rows,
                    },
                },
            );
        }
        write(&db, &batch).unwrap();
        let result = field(&db, "items", 1, "sell_price").unwrap();
        assert_eq!(result.state, "available");
        assert_eq!(result.values[0].value, Value::Null);
        assert_eq!(result.values[0].build, "123");
        assert_eq!(result.values[0].origin, "client");
        assert_eq!(
            field(&db, "skills", 8, "mp_cost").unwrap().values[0].value,
            0
        );
        assert_eq!(
            field(&db, "items", 1, "item_level").unwrap().values[0].value,
            0
        );
        assert_eq!(
            field(&db, "items", 1, "magic_stone_slots").unwrap().state,
            "not_present"
        );
        assert_eq!(
            field(&db, "items", 999, "item_level").unwrap().state,
            "unavailable"
        );
        assert_eq!(
            field(&db, "world_npcs", 1, "estimated_hp").unwrap().state,
            "not_mapped"
        );
        let text = field(&db, "skills", 8, "description_en").unwrap();
        assert_eq!(text.values[0].source, "SkillString");
        assert_eq!(text.values[0].value, "original-{se:1:effect_value01:none}");
        assert!(source_field(&db, "Item", 0, "SellPrice").is_err());
        assert!(
            source_field(&db, "Item", 100, "/SellPrice")
                .unwrap()
                .is_none()
        );
    }
}
