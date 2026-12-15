//! Source-owned catalogue edges and interpreted business relations.
use super::*;
type CatalogueRow = super::super::Record;

fn root_family(table: &str, row: &CatalogueRow) -> Option<Family> {
    families().into_iter().find(|family| {
        family.table() == table
            && match family {
                Family::Resources(resource) if resource.table() == "recipes" => {
                    row.get("source_name") == Some(&Value::Text(resource.source().into()))
                }
                _ => true,
            }
    })
}

fn relation_label(table: &str) -> &str {
    match table {
        "recipe_components" | "recipe_component_options" => "Ingrédients",
        "recipe_results" => "Produits",
        "item_set_members" | "item_set_bonuses" => "Ensemble",
        "quest_rewards" => "Récompenses de quête",
        "quest_steps" | "quest_objectives" => "Étapes et objectifs",
        "title_stats" => "Effets du titre",
        "world_npc_skills" => "Compétences",
        "world_npc_loot" | "item_rewards" | "world_gather_results" => "Butin et obtention",
        "skill_effect_links" | "skill_specializations" => "Effets et spécialisations",
        "battle_passes" => "Pass Daeva",
        "quests" => "Quêtes précédentes",
        _ => "Relations",
    }
}

pub(super) fn load(db: &Connection, key: Key) -> Result<(Vec<Relation>, bool)> {
    let predicate = match key.family {
        Family::Resources(f) => f.predicate(),
        _ => "id=?".into(),
    };
    let row = records(
        db,
        key.family.table(),
        &predicate,
        &[Value::Integer(key.id)],
        1,
    )?
    .pop()
    .ok_or_else(|| invalid("Fiche absente du catalogue actif."))?;
    let mut output = Vec::new();
    let mut seen = BTreeSet::new();
    let mut truncated = false;
    let append = |table: &str,
                  record: &CatalogueRow,
                  section: &str,
                  output: &mut Vec<Relation>,
                  seen: &mut BTreeSet<String>|
     -> Result<()> {
        for fk in foreign_keys(db, table)? {
            let section = if table == "item_rewards" && key.family == Family::Items {
                if record.get("container_item_id") == Some(&Value::Integer(key.id)) {
                    match record.get("mode") {
                        Some(Value::Text(mode)) if mode == "choice" => "Récompenses au choix",
                        Some(Value::Text(mode)) if mode == "draw" => "Pools de butin",
                        _ => "Contenu",
                    }
                } else {
                    "Obtention"
                }
            } else if table == "quests" && fk.fields.iter().any(|(from, _)| from == "next_quest_id")
            {
                "Quête suivante"
            } else {
                section
            };
            let args: Vec<_> = fk
                .fields
                .iter()
                .map(|(from, _)| record.get(from).cloned().unwrap_or(Value::Null))
                .collect();
            let has_null = args.iter().any(|v| matches!(v, Value::Null));
            if has_null {
                for (from, _) in &fk.fields {
                    let reference = from.strip_suffix("_id").map(|s| format!("{s}_reference"));
                    if let Some(Value::Text(reference)) =
                        reference.as_ref().and_then(|r| record.get(r))
                        && seen.insert(format!("unresolved/{table}/{from}/{reference}"))
                    {
                        output.push(Relation {
                            section: section.into(),
                            target: None,
                            name: reference.clone(),
                            detail: "Référence non résolue".into(),
                        });
                    }
                }
                continue;
            }
            if !families().iter().any(|f| f.table() == fk.table) {
                continue;
            }
            let predicate = fk
                .fields
                .iter()
                .map(|(_, to)| format!("{}=?", quote(to)))
                .collect::<Vec<_>>()
                .join(" AND ");
            if let Some(target) = records(db, &fk.table, &predicate, &args, 1)?.first()
                && let Some(family) = root_family(&fk.table, target)
                && let Some(Value::Integer(id)) = target.get("id")
            {
                let target_key = Key { family, id: *id };
                if target_key == key
                    || !seen.insert(format!("{section}/{family:?}/{id}/{record:?}"))
                {
                    continue;
                }
                let name = target
                    .get("name_localized")
                    .or_else(|| target.get("name_en"))
                    .filter(|v| !matches!(v, Value::Null))
                    .and_then(|v| {
                        if let Value::Text(s) = v {
                            Some(s.clone())
                        } else {
                            None
                        }
                    })
                    .unwrap_or_else(|| format!("{} · #{id}", label(family)));
                let mut detail = Vec::new();
                for (field, title) in [
                    ("quantity", "Quantité"),
                    ("quantity_min", "Quantité minimale"),
                    ("quantity_max", "Quantité maximale"),
                    ("role", "Rôle"),
                    ("mode", "Contenu"),
                    ("weight_raw", "Poids source (probabilité inconnue)"),
                    ("required_level", "Niveau requis"),
                ] {
                    if let Some(v) = record.get(field)
                        && !matches!(v, Value::Null)
                    {
                        detail.push(format!("{title} : {}", display(v, "")));
                    }
                }
                output.push(Relation {
                    section: section.into(),
                    target: Some(target_key),
                    name,
                    detail: detail.join(" · "),
                });
            }
        }
        Ok(())
    };
    append(
        key.family.table(),
        &row,
        "Relations",
        &mut output,
        &mut seen,
    )?;
    let tables = db
        .prepare("SELECT name FROM sqlite_schema WHERE type='table' ORDER BY name")?
        .query_map([], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    for table in tables {
        if table.starts_with("catalogue_") || table.starts_with("sqlite_") {
            continue;
        }
        for fk in foreign_keys(db, &table)?
            .into_iter()
            .filter(|f| f.table == key.family.table())
        {
            let args: Vec<_> = fk
                .fields
                .iter()
                .map(|(_, to)| row.get(to).cloned().unwrap_or(Value::Null))
                .collect();
            let predicate = fk
                .fields
                .iter()
                .map(|(from, _)| format!("{}=?", quote(from)))
                .collect::<Vec<_>>()
                .join(" AND ");
            let related = records(db, &table, &predicate, &args, 201)?;
            truncated |= related.len() > 200;
            for child in related.into_iter().take(200) {
                if let Some(family) = root_family(&table, &child)
                    && let Some(Value::Integer(id)) = child.get("id")
                {
                    let target = Key { family, id: *id };
                    if target != key && seen.insert(format!("root/{family:?}/{id}")) {
                        let name = child
                            .get("name_localized")
                            .filter(|v| !matches!(v, Value::Null))
                            .or_else(|| child.get("name_en"))
                            .and_then(|v| {
                                if let Value::Text(s) = v {
                                    Some(s.clone())
                                } else {
                                    None
                                }
                            })
                            .unwrap_or_else(|| format!("{} · #{id}", label(family)));
                        output.push(Relation {
                            section: relation_label(&table).into(),
                            target: Some(target),
                            name,
                            detail: String::new(),
                        });
                    }
                }
                append(
                    &table,
                    &child,
                    relation_label(&table),
                    &mut output,
                    &mut seen,
                )?;
            }
        }
    }
    shared_relations(db, key, &mut output)?;
    business_relations(db, key, &mut output)?;
    truncated |= output.len() > 500;
    output.truncate(500);
    Ok((output, truncated))
}

fn business_relations(db: &Connection, key: Key, output: &mut Vec<Relation>) -> Result<()> {
    let locale: String = db.query_row(
        "SELECT locale FROM catalogue_manifest WHERE id=1",
        [],
        |r| r.get(0),
    )?;
    let family = family_key(key.family);
    if matches!(key.family, Family::Skills | Family::Abnormals) {
        let (sql, target_family) = if key.family == Family::Skills {
            (
                "SELECT DISTINCT a.abnormal_id,a.resolved FROM skill_effect_links l JOIN skill_effect_kinds k ON k.id=l.kind_id JOIN skill_abnormal_links a ON a.effect_kind=k.code AND a.effect_id=l.effect_id WHERE l.skill_id=?1 LIMIT 501",
                Family::Abnormals,
            )
        } else {
            (
                "SELECT DISTINCT l.skill_id,1 FROM skill_abnormal_links a JOIN skill_effect_kinds k ON k.code=a.effect_kind JOIN skill_effect_links l ON l.kind_id=k.id AND l.effect_id=a.effect_id WHERE a.abnormal_id=?1 LIMIT 501",
                Family::Skills,
            )
        };
        for row in db.prepare(sql)?.query_map([key.id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, bool>(1)?))
        })? {
            let (id, resolved) = row?;
            let target = resolved.then_some(Key {
                family: target_family,
                id,
            });
            output.push(Relation {
                section: "Compétences et états".into(),
                name: if let Some(target) = target {
                    key_name(db, target)?
                } else {
                    format!("État non résolu · #{id}")
                },
                target,
                detail: "Lien candidat : l’application de cet état n’est pas validée.".into(),
            });
        }
    }
    if family == "quests" || key.family == Family::Items {
        let (sql, target_family) = if family == "quests" {
            (
                "SELECT r.item_id,r.item_reference,r.quantity,r.mode FROM quest_reward_groups g JOIN quest_rewards r ON r.source_name=g.source_name AND r.source_row=g.source_row WHERE g.quest_id=?1 ORDER BY r.source_name,r.source_row,r.position LIMIT 501",
                Some(Family::Items),
            )
        } else {
            (
                "SELECT g.quest_id,g.group_reference,r.quantity,r.mode FROM quest_rewards r JOIN quest_reward_groups g ON g.source_name=r.source_name AND g.source_row=r.source_row WHERE r.item_id=?1 ORDER BY g.quest_id,r.position LIMIT 501",
                key_from_family("quests", 0).map(|k| k.family),
            )
        };
        for row in db.prepare(sql)?.query_map([key.id], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
            ))
        })? {
            let (id, reference, quantity, mode) = row?;
            let target = id.zip(target_family).map(|(id, family)| Key { family, id });
            output.push(Relation {
                section: "Récompenses de quête".into(),
                name: if let Some(target) = target {
                    key_name(db, target)?
                } else {
                    reference
                },
                target,
                detail: format!(
                    "Attribution au groupe candidate · mode source : {mode}{}",
                    quantity
                        .map(|n| format!(" · quantité : {n}"))
                        .unwrap_or_default()
                ),
            });
        }
    }
    if family == "loot_tables" {
        for row in db.prepare("SELECT item_id,item_reference,probability_percent,weight,quantity_min,quantity_max FROM reward_pool_entries WHERE pool_id IN(SELECT id FROM reward_pools WHERE loot_table_id=?1) ORDER BY pool_id,position LIMIT 501")?.query_map([key.id],|r|Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,String>(1)?,r.get::<_,Option<f64>>(2)?,r.get::<_,i64>(3)?,r.get::<_,Option<i64>>(4)?,r.get::<_,Option<i64>>(5)?)))? {
            let (id,reference,probability,weight,min,max)=row?;let target=id.map(|id|Key{family:Family::Items,id});
            output.push(Relation {section:"Contenu du pool".into(),name:if let Some(target)=target {key_name(db,target)?}else {reference},target,detail:format!("{} · quantité {}–{}",probability.map(|p|format!("Dans le pool : {}",display_numbers::number(&locale,p,display_numbers::Presentation::Percent(6)))).unwrap_or_else(||format!("Probabilité inconnue · poids {weight}")),min.map(|n|n.to_string()).unwrap_or_else(||"inconnue".into()),max.map(|n|n.to_string()).unwrap_or_else(||"inconnue".into()))});
        }
        for row in db.prepare("SELECT r.result_item_id,r.result_reference,r.mode,r.quantity_min,r.quantity_max,r.weight_raw FROM item_rewards r JOIN loot_tables l ON l.source_name=r.source_name AND l.source_key=r.group_reference WHERE l.id=?1 ORDER BY r.source_row,r.source_path LIMIT 501")?.query_map([key.id],|r|Ok((r.get::<_,Option<i64>>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,Option<i64>>(3)?,r.get::<_,Option<i64>>(4)?,r.get::<_,Option<String>>(5)?)))? {
            let (id,reference,mode,min,max,weight)=row?;let target=id.map(|id|Key{family:Family::Items,id});
            output.push(Relation{section:"Contenu".into(),name:if let Some(target)=target {key_name(db,target)?}else {reference},target,detail:format!("Mode source : {mode} · quantité {}–{}{}",min.map(|n|n.to_string()).unwrap_or_else(||"inconnue".into()),max.map(|n|n.to_string()).unwrap_or_else(||"inconnue".into()),weight.map(|w|format!(" · probabilité inconnue, poids {w}")).unwrap_or_default())});
        }
    }
    if family == "world_dungeons" || family == "loot_tables" {
        let sql = if family == "world_dungeons" {
            "SELECT r.item_id,p.loot_table_id,r.dungeon_id,r.guaranteed_draws,r.extra_draw_percent,r.race FROM dungeon_reward_rolls r LEFT JOIN reward_pools p ON p.id=r.pool_id WHERE r.dungeon_id=?1 AND r.allocation_raw>0 ORDER BY r.id LIMIT 501"
        } else {
            "SELECT r.item_id,p.loot_table_id,r.dungeon_id,r.guaranteed_draws,r.extra_draw_percent,r.race FROM dungeon_reward_rolls r JOIN reward_pools p ON p.id=r.pool_id WHERE p.loot_table_id=?1 AND r.allocation_raw>0 ORDER BY r.id LIMIT 501"
        };
        for row in db.prepare(sql)?.query_map([key.id], |r| {
            Ok((
                r.get::<_, Option<i64>>(0)?,
                r.get::<_, Option<i64>>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, f64>(4)?,
                r.get::<_, String>(5)?,
            ))
        })? {
            let (item, pool, dungeon, draws, extra, race) = row?;
            let target = if family == "loot_tables" {
                key_from_family("world_dungeons", dungeon)
            } else {
                item.map(|id| Key {
                    family: Family::Items,
                    id,
                })
                .or_else(|| pool.and_then(|id| key_from_family("loot_tables", id)))
            };
            output.push(Relation {
                section: "Butin de donjon".into(),
                name: if let Some(target) = target {
                    key_name(db, target)?
                } else {
                    "Pool non résolu".into()
                },
                target,
                detail: format!(
                    "{draws} tirages garantis · chance de tirage supplémentaire : {} · {race}",
                    display_numbers::number(
                        &locale,
                        extra,
                        display_numbers::Presentation::Percent(6)
                    )
                ),
            });
        }
    }
    Ok(())
}

fn key_from_family(family: &str, id: i64) -> Option<Key> {
    families()
        .into_iter()
        .find(|f| family_key(*f) == family)
        .map(|family| Key { family, id })
}
fn key_name(db: &Connection, key: Key) -> Result<String> {
    let sql = match key.family {
        Family::Resources(resource) => format!(
            "SELECT localized FROM ({}) WHERE id=?1",
            resource_card::listing_query(db, resource)?
        ),
        _ => format!(
            "SELECT COALESCE(name_localized,name_en,'Sans nom') FROM {} WHERE id=?1",
            key.family.table()
        ),
    };
    Ok(db
        .query_row(&sql, [key.id], |r| r.get(0))
        .optional()?
        .unwrap_or_else(|| format!("{} · #{}", label(key.family), key.id)))
}
fn shared_relations(db: &Connection, key: Key, output: &mut Vec<Relation>) -> Result<()> {
    let family = family_key(key.family);
    let sql = if key.family == Family::Items {
        "SELECT family,source_id,role,quantity_raw,item_reference FROM catalogue_item_links WHERE item_id=?1 ORDER BY family,source_id,position LIMIT 501"
    } else {
        "SELECT 'items',item_id,role,quantity_raw,item_reference FROM catalogue_item_links WHERE source_id=?1 AND family=?2 ORDER BY source_name,source_row,position LIMIT 501"
    };
    let mut statement = db.prepare(sql)?;
    let args = if key.family == Family::Items {
        vec![Value::Integer(key.id)]
    } else {
        vec![Value::Integer(key.id), Value::Text(family.into())]
    };
    for row in statement.query_map(rusqlite::params_from_iter(args), |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, Option<i64>>(3)?,
            r.get::<_, String>(4)?,
        ))
    })? {
        let (family, id, role, quantity, reference) = row?;
        let target = id.and_then(|id| key_from_family(&family, id));
        let name = if let Some(target) = target {
            key_name(db, target)?
        } else {
            reference
        };
        output.push(Relation {
            section: "Objets et récompenses".into(),
            target,
            name,
            detail: format!(
                "{role}{}{}",
                quantity
                    .map(|n| format!(" · quantité source : {n}"))
                    .unwrap_or_default(),
                if target.is_none() {
                    " · référence non résolue"
                } else {
                    ""
                }
            ),
        });
    }
    // These are source-owned reference edges, not inferred matches between
    // names or IDs. Candidate interpretation remains explicit in the player UI.
    let mut statement=db.prepare("SELECT e.family,e.source_id,r.target_reference,r.resolution_state,r.interpretation_state,r.source_path FROM catalogue_references r LEFT JOIN catalogue_entity_sources e ON e.source_name=r.target_table AND e.source_row=r.target_row WHERE r.family=?1 AND r.source_id=?2 ORDER BY r.source_name,r.source_row,r.source_path LIMIT 501")?;
    for row in statement.query_map(rusqlite::params![family, key.id], |r| {
        Ok((
            r.get::<_, Option<String>>(0)?,
            r.get::<_, Option<i64>>(1)?,
            r.get::<_, String>(2)?,
            r.get::<_, String>(3)?,
            r.get::<_, String>(4)?,
            r.get::<_, String>(5)?,
        ))
    })? {
        let (target_family, id, reference, resolution, interpretation, _path) = row?;
        let target = target_family
            .as_deref()
            .zip(id)
            .and_then(|(f, id)| key_from_family(f, id));
        if target == Some(key) {
            continue;
        }
        if target.is_none() && resolution == "resolved" {
            continue;
        }
        let name = if let Some(target) = target {
            key_name(db, target)?
        } else {
            reference
        };
        let detail = if interpretation == "candidate" {
            "Lien candidat : interprétation non validée"
        } else if target.is_none() {
            match resolution.as_str() {
                "ambiguous" => "Référence ambiguë",
                "group" => "Groupe de références",
                "not_researched" => "Résolution non recherchée",
                _ => "Référence non résolue",
            }
        } else {
            "Lien source vérifié"
        };
        output.push(Relation {
            section: "Références".into(),
            target,
            name,
            detail: detail.into(),
        });
    }
    let mut statement=db.prepare("SELECT DISTINCT r.family,r.source_id,r.interpretation_state FROM catalogue_references r JOIN catalogue_entity_sources e ON e.source_name=r.target_table AND e.source_row=r.target_row WHERE e.family=?1 AND e.source_id=?2 ORDER BY r.family,r.source_id LIMIT 501")?;
    for row in statement.query_map(rusqlite::params![family, key.id], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, i64>(1)?,
            r.get::<_, String>(2)?,
        ))
    })? {
        let (family, id, interpretation) = row?;
        if let Some(target) = key_from_family(&family, id)
            && target != key
        {
            output.push(Relation {
                section: "Référencé par".into(),
                target: Some(target),
                name: key_name(db, target)?,
                detail: if interpretation == "candidate" {
                    "Lien candidat : interprétation non validée"
                } else {
                    "Lien source vérifié"
                }
                .into(),
            });
        }
    }
    Ok(())
}
