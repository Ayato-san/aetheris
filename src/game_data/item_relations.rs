//! Display projection built once during export; card reads never decode bulk tables.
use super::*;
use std::cell::RefCell;

fn rows<'a>(batch: &'a BTreeMap<String, TableProbe>, table: &str) -> &'a [Value] {
    batch
        .get(table)
        .map(|t| t.layout.rows.as_slice())
        .unwrap_or(&[])
}
type EntityIndex<'a> = BTreeMap<String, BTreeMap<String, &'a Value>>;
struct Labels<'a> {
    en: &'a Localization,
    loc: &'a Localization,
    items: BTreeMap<&'a str, (i64, String, Option<String>)>,
    currencies: BTreeMap<&'a str, i64>,
    batch: &'a BTreeMap<String, TableProbe>,
    entities: RefCell<EntityIndex<'a>>,
}
impl<'a> Labels<'a> {
    fn entity(&self, table: &str, reference: &str) -> Option<&'a Value> {
        let mut entities = self.entities.borrow_mut();
        if !entities.contains_key(table) {
            let mut keys = BTreeMap::new();
            for row in rows(self.batch, table) {
                for field in ["ID", "AchievementId", "DataId", "Name", "Group"] {
                    let key = number(row, field)
                        .map(|n| n.to_string())
                        .or_else(|| string(&row[field]).map(str::to_owned));
                    if let Some(key) = key {
                        keys.insert(key, row);
                    }
                }
            }
            entities.insert(table.to_owned(), keys);
        }
        entities
            .get(table)
            .and_then(|keys| keys.get(reference))
            .copied()
    }
    fn name(
        &self,
        table: &str,
        row: &Value,
        fallback: &str,
    ) -> (String, Option<String>, Option<i64>) {
        if table == "Item"
            && let Some((id, en, loc)) = string(&row["Name"]).and_then(|n| self.items.get(n))
        {
            return (en.clone(), loc.clone(), Some(*id));
        }
        let product = ["Product", "ItemName", "ArcanaName"]
            .into_iter()
            .find_map(|f| string(&row[f]).and_then(|n| self.items.get(n)));
        if let Some((id, en, loc)) = product {
            return (en.clone(), loc.clone(), Some(*id));
        }
        for field in ["Title", "Desc", "QuestText", "ProductString"] {
            if let Some(key) = string(&row[field]["Key"])
                && let Some(en) = text(self.en, Some(key))
            {
                return (en, text(self.loc, Some(key)), None);
            }
        }
        if let Some(npc) =
            number(row, "NpcId").and_then(|id| self.entity("NpcData", &id.to_string()))
        {
            return self.name("NpcData", npc, fallback);
        }
        let name = ["Name", "Group", "PackageName", "GroupName"]
            .into_iter()
            .find_map(|f| string(&row[f]))
            .unwrap_or(fallback);
        (name.into(), None, None)
    }
}
struct Relation<'a> {
    item: i64,
    direction: &'a str,
    kind: &'a str,
    table: &'a str,
    row: usize,
    path: &'a str,
    name: (String, Option<String>, Option<i64>),
    min: Option<i64>,
    max: Option<i64>,
    weight: Option<String>,
}
fn insert(statement: &mut rusqlite::CachedStatement<'_>, r: Relation<'_>) -> Result<()> {
    statement.execute(params![
        r.item,
        r.direction,
        r.kind,
        r.table,
        r.row as i64,
        r.path,
        r.name.0,
        r.name.1,
        r.name.2,
        r.min,
        r.max,
        r.weight,
        if r.weight.is_some() {
            "unknown_scale"
        } else {
            "not_provided"
        }
    ])?;
    Ok(())
}
pub(super) fn write(
    db: &Connection,
    batch: &BTreeMap<String, TableProbe>,
    en: &Localization,
    loc: &Localization,
) -> Result<()> {
    let mut labels = Labels {
        en,
        loc,
        items: BTreeMap::new(),
        currencies: BTreeMap::new(),
        batch,
        entities: RefCell::new(BTreeMap::new()),
    };
    let mut insert_statement = db.prepare_cached("INSERT OR IGNORE INTO item_relations VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,NULL)")?;
    {
        let names = db
            .prepare_cached("SELECT id,name_en,name_localized FROM items")?
            .query_map([], |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    (
                        r.get::<_, Option<String>>(1)?,
                        r.get::<_, Option<String>>(2)?,
                    ),
                ))
            })?
            .collect::<rusqlite::Result<BTreeMap<_, _>>>()?;
        for row in rows(batch, "Item") {
            if let (Some(id), Some(name)) = (number(row, "ID"), string(&row["Name"])) {
                let names = names
                    .get(&id)
                    .cloned()
                    .ok_or(rusqlite::Error::QueryReturnedNoRows)?;
                if let Some(category) = string(&row["$variant"]["CurrencyCategory"]) {
                    labels.currencies.insert(category, id);
                }
                labels
                    .items
                    .insert(name, (id, names.0.unwrap_or_else(|| name.into()), names.1));
            }
        }
    }
    let routes=db.prepare_cached("SELECT item_id,route_type,source_row,source_path,target_table,target_reference FROM item_obtaining_routes WHERE target_table IS NOT NULL AND target_table NOT IN ('Map','Subzone','SeasonSchedule') AND source_path NOT LIKE '%KibeliskIds%' ORDER BY item_id,source_row,source_path")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,i64>(2)? as usize,r.get::<_,String>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    let mut routed = BTreeSet::new();
    let mut unique = BTreeSet::new();
    for (item, kind, pos, path, table, reference) in routes {
        routed.insert((item, kind.clone()));
        if !unique.insert((item, kind.clone(), table.clone(), reference.clone())) {
            continue;
        }
        let fallback = format!("{table} #{reference}");
        let name = labels
            .entity(&table, &reference)
            .map(|row| labels.name(&table, row, &fallback))
            .unwrap_or((fallback, None, None));
        insert(
            &mut insert_statement,
            Relation {
                item,
                direction: "source",
                kind: &kind,
                table: "ItemGetRoute",
                row: pos,
                path: &path,
                name,
                min: None,
                max: None,
                weight: None,
            },
        )?;
    }
    let mut box_owners: BTreeMap<usize, Vec<i64>> = BTreeMap::new();
    for row in db.prepare_cached("SELECT DISTINCT source_row,container_item_id FROM item_rewards WHERE source_name='BoxReward' AND container_item_id IS NOT NULL ORDER BY source_row,container_item_id")?.query_map([], |r| Ok((r.get::<_, i64>(0)? as usize, r.get::<_, i64>(1)?)))? {
        let (row, owner) = row?;
        box_owners.entry(row).or_default().push(owner);
    }
    let sources=db.prepare_cached("SELECT s.item_id,t.code,s.source_name,s.source_row,s.source_path,s.evidence,s.quantity_min,s.quantity_max,s.weight_raw FROM item_obtaining_sources s JOIN item_obtaining_types t ON t.id=s.type_id")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,String>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)? as usize,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,Option<i64>>(6)?,r.get::<_,Option<i64>>(7)?,r.get::<_,Option<String>>(8)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (item, kind, table, pos, path, evidence, min, max, weight) in sources {
        if evidence == "client_route" && routed.contains(&(item, kind.clone())) {
            continue;
        }
        let row = &rows(batch, &table)[pos];
        let fallback = format!("{table} #{}", pos + 1);
        let name = if evidence == "client_route" {
            (String::new(), None, None)
        } else {
            labels.name(&table, row, &fallback)
        };
        if table == "BoxReward" {
            let owners = box_owners.get(&pos).map(Vec::as_slice).unwrap_or(&[]);
            for owner in owners {
                let owner_name = labels
                    .entity("Item", &owner.to_string())
                    .map(|r| labels.name("Item", r, "Chest"))
                    .unwrap_or((format!("Item #{owner}"), None, Some(*owner)));
                insert(
                    &mut insert_statement,
                    Relation {
                        item,
                        direction: "source",
                        kind: &kind,
                        table: &table,
                        row: pos,
                        path: &format!("{path}/owner/{owner}"),
                        name: owner_name,
                        min,
                        max,
                        weight: weight.clone(),
                    },
                )?;
            }
            if !owners.is_empty() {
                continue;
            }
        }
        insert(
            &mut insert_statement,
            Relation {
                item,
                direction: "source",
                kind: &kind,
                table: &table,
                row: pos,
                path: &path,
                name,
                min,
                max,
                weight,
            },
        )?;
    }
    let contents=db.prepare_cached("SELECT container_item_id,result_item_id,source_name,source_row,source_path,quantity_min,quantity_max,weight_raw FROM item_rewards WHERE container_item_id IS NOT NULL AND result_item_id IS NOT NULL")?.query_map([],|r|Ok((r.get::<_,i64>(0)?,r.get::<_,i64>(1)?,r.get::<_,String>(2)?,r.get::<_,i64>(3)? as usize,r.get::<_,String>(4)?,r.get::<_,Option<i64>>(5)?,r.get::<_,Option<i64>>(6)?,r.get::<_,Option<String>>(7)?)))?.collect::<rusqlite::Result<Vec<_>>>()?;
    for (owner, result, table, pos, path, min, max, weight) in contents {
        if let Some(row) = labels.entity("Item", &result.to_string()) {
            insert(
                &mut insert_statement,
                Relation {
                    item: owner,
                    direction: "use",
                    kind: "RewardBoxInfo",
                    table: &table,
                    row: pos,
                    path: &path,
                    name: labels.name("Item", row, "Item"),
                    min,
                    max,
                    weight,
                },
            )?;
        }
    }
    for (table, data) in batch {
        for (pos, row) in data.layout.rows.iter().enumerate() {
            let fields: &[&str] = match table.as_str() {
                "CraftRecipe" | "ConversionRecipe" => {
                    &["ComponentList", "SuccessionComponentCandidateList"]
                }
                "ArcanaCreate" => &["MaterialName"],
                "PeriodItemCollectionList" => &["TargetItems"],
                "ItemSoulAdd" => &["CostItem"],
                "ItemSuccession" => &["CostItem"],
                "ItemSurpass" | "Enchant" | "ExceedEnchant" | "ArcanaEnchant" => {
                    &["CostItems", "CostItem", "MaterialName"]
                }
                "FieldEvent" => &["EntranceTeleportItem"],
                "ContentsSweepTicket" => &["ItemName"],
                _ => &[],
            };
            for (slot, price) in row["ItemPriceList"]
                .as_array()
                .into_iter()
                .flatten()
                .enumerate()
            {
                if let Some(item) =
                    string(&price["ItemCurrencyType"]).and_then(|c| labels.currencies.get(c))
                {
                    let count = number(price, "ItemPrice");
                    insert(
                        &mut insert_statement,
                        Relation {
                            item: *item,
                            direction: "use",
                            kind: table,
                            table,
                            row: pos,
                            path: &format!("ItemPriceList/{slot}"),
                            name: labels.name(table, row, table),
                            min: count,
                            max: count,
                            weight: None,
                        },
                    )?;
                }
            }
            if let Some(item) =
                string(&row["CostCurrencyType"]).and_then(|c| labels.currencies.get(c))
            {
                for field in ["CostGold", "CostCurrencyValue"] {
                    if let Some(count) = number(row, field).filter(|v| *v > 0) {
                        insert(
                            &mut insert_statement,
                            Relation {
                                item: *item,
                                direction: "use",
                                kind: table,
                                table,
                                row: pos,
                                path: field,
                                name: labels.name(table, row, table),
                                min: Some(count),
                                max: Some(count),
                                weight: None,
                            },
                        )?;
                    }
                }
            }
            for field in fields {
                let count = match *field {
                    "MaterialName" => number(row, "MaterialCount"),
                    "CostItem" => number(row, "CostItemCount"),
                    "EntranceTeleportItem" => number(row, "EntranceTeleportItemCount"),
                    _ => None,
                };
                inputs(
                    &mut insert_statement,
                    &labels,
                    &Relation {
                        item: 0,
                        direction: "use",
                        kind: table,
                        table,
                        row: pos,
                        path: field,
                        name: labels.name(table, row, &format!("{table} #{}", pos + 1)),
                        min: count,
                        max: count,
                        weight: None,
                    },
                    &row[field],
                    field,
                )?;
            }
        }
    }
    coverage(
        db,
        "items.relations",
        "partial",
        "display names and explicit material uses indexed; route hints are distinct from reward definitions; drop scales and package-chain probabilities remain unverified",
    )
}
fn inputs(
    insert_statement: &mut rusqlite::CachedStatement<'_>,
    labels: &Labels<'_>,
    origin: &Relation<'_>,
    value: &Value,
    path: &str,
) -> Result<()> {
    if let Some(name) = string(value).or_else(|| string(&value["Item"])) {
        if let Some((item, _, _)) = labels.items.get(name) {
            let count = number(value, "Count").or(origin.min);
            insert(
                insert_statement,
                Relation {
                    item: *item,
                    path,
                    min: count,
                    max: count,
                    name: origin.name.clone(),
                    weight: None,
                    ..*origin
                },
            )?;
        }
    } else if let Some(array) = value.as_array() {
        for (i, entry) in array.iter().enumerate() {
            inputs(
                insert_statement,
                labels,
                origin,
                entry,
                &format!("{path}/{i}"),
            )?;
        }
    }
    // ReplacementItem is a source group, never an item technical name.
    for (field, table, members) in [
        (
            "ReplacementItem",
            if origin.table == "CraftRecipe" {
                "CraftComponentReplacement"
            } else {
                "ConversionComponentReplacement"
            },
            "ReplacementItemList",
        ),
        ("CombineName", "ComponentCombine", "CombineList"),
    ] {
        if let Some(reference) = string(&value[field])
            && let Some(group) = labels.entity(table, reference)
        {
            inputs(
                insert_statement,
                labels,
                &Relation {
                    min: None,
                    max: None,
                    name: origin.name.clone(),
                    weight: None,
                    ..*origin
                },
                &group[members],
                &format!("{path}/{field}/@{table}/{reference}/{members}"),
            )?;
        }
    }
    Ok(())
}
