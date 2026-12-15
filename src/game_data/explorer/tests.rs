use super::*;

use super::fixture::database;

#[test]
#[ignore = "requires AETHERIS_TEST_CATALOGUE; reads every exposed family without mutating the local catalogue"]
fn real_catalogue_explorer_opens_every_exposed_family() {
    let path = std::path::PathBuf::from(
        std::env::var_os("AETHERIS_TEST_CATALOGUE").expect("AETHERIS_TEST_CATALOGUE"),
    );
    let before = std::fs::metadata(&path).unwrap();
    let started = std::time::Instant::now();
    let index = Index::load(&path).unwrap();
    eprintln!(
        "Explorer index: build {}, {} entries, {:?}",
        index.build,
        index.records.len(),
        started.elapsed()
    );
    assert!(!index.records.is_empty());
    for category in index.categories.iter().filter(|c| c.count > 0) {
        let query = Query {
            family: Some(category.family),
            ..Query::default()
        };
        let results = index.search(&query, PAGE_SIZE);
        assert_eq!(results.total, category.count);
        let record = &index.records[results.entries[0]];
        let started = std::time::Instant::now();
        let detail = super::detail(&path, record.key)
            .unwrap_or_else(|e| panic!("{} #{}: {e}", label(category.family), record.key.id));
        assert!(detail.item.is_some() || detail.definition.is_some() || detail.sprite.is_some());
        eprintln!(
            "{} #{}: {} relations, {:?}",
            label(category.family),
            record.key.id,
            detail.relations.len(),
            started.elapsed()
        );
    }
    let after = std::fs::metadata(path).unwrap();
    assert_eq!(before.len(), after.len());
    assert_eq!(before.modified().unwrap(), after.modified().unwrap());
}

#[test]
fn index_reads_all_families_scopes_recipe_ids_and_excludes_tombstones() {
    let db = database();
    let index = Index::read(&db).unwrap();
    assert_eq!(index.build, "200");
    let results = index.search(
        &Query {
            text: "1".into(),
            ..Query::default()
        },
        40,
    );
    assert_eq!(
        results.total, 4,
        "item, skill and two scoped recipes must survive the collision"
    );
    assert_eq!(
        index
            .search(
                &Query {
                    text: "2".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        0
    );
    let item = index
        .find(Key {
            family: Family::Items,
            id: 1,
        })
        .unwrap();
    assert_eq!(item.change.as_deref(), Some("modified"));
    assert_eq!(item.rarity.as_deref(), Some("Unique"));
    assert_eq!(item.level, Some(50));
    let quests = index
        .categories
        .iter()
        .find(|c| family_key(c.family) == "quests")
        .unwrap();
    assert!(quests.available);
    assert_eq!(quests.count, 0);
    assert!(
        !index
            .categories
            .iter()
            .find(|c| family_key(c.family) == "wings")
            .unwrap()
            .available
    );
    assert_eq!(index.changes.len(), 2);
    assert!(
        index
            .changes
            .iter()
            .any(|c| c.kind == "deleted" && c.reference.as_deref() == Some("100"))
    );
}

#[test]
fn relations_navigate_scoped_recipes_in_both_directions_and_keep_missing_targets() {
    let db = database();
    let craft = Family::Resources(
        ResourceFamily::ALL
            .iter()
            .find(|r| r.key() == "craft_recipes")
            .copied()
            .unwrap(),
    );
    let conversion = Family::Resources(
        ResourceFamily::ALL
            .iter()
            .find(|r| r.key() == "conversion_recipes")
            .copied()
            .unwrap(),
    );
    let (forward, _) = relations(
        &db,
        Key {
            family: craft,
            id: 1,
        },
    )
    .unwrap();
    assert!(forward.iter().any(|r| r.target
        == Some(Key {
            family: Family::Items,
            id: 1
        })
        && r.detail.contains('3')));
    let (reverse, _) = relations(
        &db,
        Key {
            family: Family::Items,
            id: 1,
        },
    )
    .unwrap();
    assert!(reverse.iter().any(|r| r.target
        == Some(Key {
            family: craft,
            id: 1
        })));
    assert!(!reverse.iter().any(|r| r.target
        == Some(Key {
            family: conversion,
            id: 1
        })));
    let (unresolved, _) = relations(
        &db,
        Key {
            family: conversion,
            id: 1,
        },
    )
    .unwrap();
    assert!(
        unresolved
            .iter()
            .any(|r| r.target.is_none() && r.name == "missing")
    );
}

#[test]
fn loot_keeps_pool_probability_separate_from_draws_and_skill_links_remain_candidates() {
    let db = database();
    db.execute_batch("INSERT INTO loot_tables VALUES(10,'CraftRecipe','pool',2);
        INSERT INTO reward_pools VALUES(1,'pool',3,0,10);
        INSERT INTO reward_pool_entries VALUES(1,0,'sword',1,1,33.333333,1,2);
        INSERT INTO world_dungeons(id,client_version_id,name_en,name_localized) VALUES(99,2,'Dungeon','Donjon');
        INSERT INTO dungeon_reward_rolls(id,dungeon_id,name_en,difficulty,reward_group,race,pool_id,allocation_raw,guaranteed_draws,extra_draw_percent,source_name,source_row,source_path) VALUES(1,99,'Dungeon','Normal','pool','Light',1,150,1,50,'CraftRecipe',0,'pool/0');
        INSERT INTO skill_effect_kinds VALUES(1,'se');
        INSERT INTO skill_effects(kind_id,id) VALUES(1,4);
        INSERT INTO skill_effect_links(skill_id,position,kind_id,effect_id) VALUES(1,0,1,4);
        INSERT INTO skill_abnormals(id,name_en,max_level) VALUES(5,'Status',1);
        INSERT INTO skill_abnormal_links VALUES('se',4,0,5,1,'candidate');").unwrap();
    let (loot, _) = relations(&db, key_from("loot_tables", 10)).unwrap();
    let content = loot
        .iter()
        .find(|r| r.section == "Contenu du pool")
        .unwrap();
    assert_eq!(
        content.target,
        Some(Key {
            family: Family::Items,
            id: 1
        })
    );
    assert!(content.detail.contains("Dans le pool"));
    let attribution = loot
        .iter()
        .find(|r| r.section == "Butin de donjon")
        .unwrap();
    assert_eq!(attribution.target, Some(key_from("world_dungeons", 99)));
    assert!(attribution.detail.contains("1 tirages garantis"));
    assert!(attribution.detail.contains("50"));
    let (skill, _) = relations(
        &db,
        Key {
            family: Family::Skills,
            id: 1,
        },
    )
    .unwrap();
    let status = skill
        .iter()
        .find(|r| {
            r.target
                == Some(Key {
                    family: Family::Abnormals,
                    id: 5,
                })
        })
        .unwrap();
    assert!(status.detail.contains("candidat"));
    let (reverse, _) = relations(
        &db,
        Key {
            family: Family::Abnormals,
            id: 5,
        },
    )
    .unwrap();
    assert!(reverse.iter().any(|r| r.target
        == Some(Key {
            family: Family::Skills,
            id: 1
        })
        && r.detail.contains("candidat")));
}
fn key_from(family: &str, id: i64) -> Key {
    Key {
        family: families()
            .into_iter()
            .find(|f| family_key(*f) == family)
            .unwrap(),
        id,
    }
}

#[test]
fn first_extraction_and_failed_comparison_do_not_invent_new_badges() {
    let db = database();
    db.execute_batch("UPDATE catalogue_entries SET comparison_state='initial',change_type=NULL,change_build_id=NULL,change_reference_build_id=NULL; UPDATE catalogue_comparisons SET comparison_state='initial';").unwrap();
    let initial = Index::read(&db).unwrap();
    assert!(initial.changes.is_empty());
    assert!(initial.comparison_notice.contains("Première extraction"));
    assert!(initial.records.iter().all(|r| r.change.is_none()));
    db.execute_batch("UPDATE catalogue_entries SET comparison_state='impossible'; UPDATE catalogue_comparisons SET comparison_state='impossible',interval_incomplete=1;").unwrap();
    let impossible = Index::read(&db).unwrap();
    assert!(impossible.comparison_notice.contains("indisponible"));
    assert!(impossible.changes.is_empty());
}
fn record(family: Family, id: i64, name: &str, en: &str) -> Record {
    Record {
        key: Key { family, id },
        name: name.into(),
        name_en: en.into(),
        english_fallback: false,
        rarity: None,
        level: None,
        kind: None,
        classes: vec![],
        change: None,
        folded: fold(name),
        folded_en: fold(en),
        folded_aliases: String::new(),
    }
}
fn index() -> Index {
    let mut index = Index {
        build: "test".into(),
        locale: "fr-FR".into(),
        records: vec![
            record(Family::Items, 1, "Grande épée", "Great sword"),
            record(Family::Skills, 1, "Épée", "Sword"),
            record(Family::Items, 12, "Quête", "Quest"),
        ],
        categories: vec![],
        coverage: vec![],
        changes: vec![],
        comparison_notice: String::new(),
        positions: HashMap::new(),
        facets: vec![],
    };
    index.prepare();
    index
}
#[test]
fn search_accents_decomposed_unicode_exact_names_and_short_ids() {
    let index = index();
    let results = index.search(
        &Query {
            text: "EPEE".into(),
            ..Query::default()
        },
        40,
    );
    assert_eq!(results.total, 2);
    assert_eq!(index.records[results.entries[0]].key.family, Family::Skills);
    assert_eq!(
        index
            .search(
                &Query {
                    text: "e\u{301}pe\u{301}e".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        2
    );
    assert!(!valid_query("e\u{301}p"));
    assert!(valid_query("e\u{301}pe"));
    assert_eq!(
        index
            .search(
                &Query {
                    text: "swor".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        2
    );
    assert_eq!(
        index
            .search(
                &Query {
                    text: "1".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        2
    );
    assert_eq!(
        index
            .search(
                &Query {
                    text: "12".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        1
    );
    assert_eq!(
        index
            .search(
                &Query {
                    text: "ep".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        0
    );
    assert_eq!(
        index
            .search(
                &Query {
                    text: "introuvable".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        0
    );
}

#[test]
fn three_digit_queries_search_names_as_well_as_exact_ids_but_short_ids_stay_exact() {
    let mut index = index();
    index
        .records
        .push(record(Family::Items, 123, "Autre objet", "Other item"));
    index
        .records
        .push(record(Family::Skills, 444, "Potion 123", "Potion 123"));
    index
        .records
        .push(record(Family::Items, 555, "Potion 12", "Potion 12"));
    let result = index.search(
        &Query {
            text: "123".into(),
            ..Query::default()
        },
        40,
    );
    assert_eq!(result.total, 2);
    assert_eq!(index.records[result.entries[0]].key.id, 123);
    assert_eq!(
        index
            .search(
                &Query {
                    text: "12".into(),
                    ..Query::default()
                },
                40
            )
            .total,
        1
    );
}
#[test]
fn filters_and_pagination_preserve_cross_family_counts() {
    let mut index = index();
    index.records[0].rarity = Some("Unique".into());
    let results = index.search(
        &Query {
            text: "epee".into(),
            family: Some(Family::Items),
            ..Query::default()
        },
        40,
    );
    assert_eq!(results.total, 1);
    assert_eq!(results.families.len(), 2);
    assert_eq!(
        index
            .search(
                &Query {
                    rarity: Some("Unique".into()),
                    ..Query::default()
                },
                40
            )
            .total,
        1
    );
    for id in 100..200 {
        index
            .records
            .push(record(Family::Items, id, "Objet", "Item"));
    }
    let first = index.search(
        &Query {
            text: "objet".into(),
            sort: Sort::Id,
            ..Query::default()
        },
        40,
    );
    let second = index.search(
        &Query {
            text: "objet".into(),
            sort: Sort::Id,
            page: 1,
            ..Query::default()
        },
        40,
    );
    assert_eq!(first.total, 100);
    assert_eq!(first.entries.len(), 40);
    assert_eq!(index.records[second.entries[0]].key.id, 140);
}

#[test]
fn player_categories_combine_recipe_sources_and_exclude_grouping_records() {
    let db = database();
    db.execute_batch("INSERT INTO battle_pass_groups(id,source_key,client_version_id,name_en) VALUES(7,'group',2,'Sword group');").unwrap();
    let index = Index::read(&db).unwrap();
    let recipes = BROWSE_CATEGORIES
        .iter()
        .find(|c| c.id == "recipes")
        .copied()
        .unwrap();
    let results = index.search(
        &Query {
            category: Some(recipes),
            player_only: true,
            ..Query::default()
        },
        PAGE_SIZE,
    );
    assert_eq!(results.total, 2);
    let sources = results
        .entries
        .iter()
        .map(|&i| family_key(index.records[i].key.family))
        .collect::<BTreeSet<_>>();
    assert_eq!(
        sources,
        BTreeSet::from(["craft_recipes", "conversion_recipes"])
    );
    let all = index.search(
        &Query {
            player_only: true,
            ..Query::default()
        },
        PAGE_SIZE,
    );
    assert!(
        all.entries
            .iter()
            .all(|&i| family_key(index.records[i].key.family) != "battle_pass_groups")
    );
    let group = families()
        .into_iter()
        .find(|f| family_key(*f) == "battle_pass_groups")
        .unwrap();
    assert_eq!(
        index
            .search(
                &Query {
                    family: Some(group),
                    ..Query::default()
                },
                PAGE_SIZE
            )
            .total,
        1,
        "group remains available to technical inspection"
    );
}

#[test]
fn chest_sections_keep_direct_contents_choices_and_draws_distinct() {
    let db = database();
    db.execute_batch("INSERT INTO item_rewards(source_name,source_row,source_path,container_item_id,group_reference,mode,result_kind,result_reference,result_item_id,quantity_min,quantity_max) VALUES
        ('CraftRecipe',0,'contents',1,'direct','reward','item','old sword',2,1,1),
        ('CraftRecipe',1,'choices',1,'choice','choice','item','old sword',2,2,2),
        ('CraftRecipe',2,'draws',1,'draw','draw','item','old sword',2,3,3);").unwrap();
    let (contents, _) = relations(
        &db,
        Key {
            family: Family::Items,
            id: 1,
        },
    )
    .unwrap();
    for (section, quantity) in [
        ("Contenu", "1"),
        ("Récompenses au choix", "2"),
        ("Pools de butin", "3"),
    ] {
        let entry = contents
            .iter()
            .find(|r| r.section == section)
            .unwrap_or_else(|| panic!("missing {section}"));
        assert_eq!(
            entry.target,
            Some(Key {
                family: Family::Items,
                id: 2
            })
        );
        assert!(entry.detail.contains(quantity));
    }
}

#[test]
fn pass_and_achievement_groups_are_loaded_inside_their_owning_fiche() {
    let db = database();
    db.execute_batch("INSERT INTO battle_pass_groups(id,source_key,client_version_id,name_en,season_id) VALUES(7,'pass-group',2,'Pass group',NULL);
        INSERT INTO battle_passes(id,source_key,client_version_id,name_en,group_id) VALUES(8,'pass',2,'Pass',7);
        INSERT INTO achievement_groups(id,source_key,client_version_id,name_en) VALUES(9,'achievement-group',2,'Achievement group');
        INSERT INTO achievements(id,client_version_id,name_en,group_id,objective_values_json) VALUES(10,2,'Achievement',9,'[]');").unwrap();
    for (key, group, name) in [
        (
            key_from("battle_passes", 8),
            "battle_pass_groups",
            "Pass group",
        ),
        (
            key_from("achievements", 10),
            "achievement_groups",
            "Achievement group",
        ),
    ] {
        let card = definition_in(&db, key.family, key.id).unwrap();
        assert!(
            card.related
                .iter()
                .any(|r| r.tag == group && r.name_en.as_deref() == Some(name))
        );
    }
}
