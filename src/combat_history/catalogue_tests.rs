use super::{catalogue::*, tests::*, *};
use crate::game_data::{
    ClientIdentity,
    local::{Catalogue, Origin},
};
use rusqlite::Connection;
use std::{fs, path::PathBuf};

struct Fixture(PathBuf);
impl Fixture {
    fn skill_links(&self, rows: serde_json::Value) {
        let compressed = lz4_flex::compress_prepend_size(&serde_json::to_vec(&rows).unwrap());
        Connection::open(self.path()).unwrap().execute(
            "INSERT INTO catalogue_sources VALUES('Skill',1,'mapping','payload','SkillTableItem',1,'decoded',?1,?2)",
            rusqlite::params![rows.as_array().unwrap().len() as i64, compressed],
        ).unwrap();
    }
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let root =
            std::env::temp_dir().join(format!("aetheris-combat-names-{}", hex::encode(random)));
        fs::create_dir(&root).unwrap();
        let f = Self(root);
        let db = Connection::open(f.path()).unwrap();
        // Use the production schemas so foreign keys and optional fields are real.
        for sql in [
            include_str!("../game_data/items.sql"),
            include_str!("../game_data/catalogue.sql"),
            include_str!("../game_data/catalogue_projection.sql"),
            include_str!("../game_data/skills.sql"),
            include_str!("../game_data/world.sql"),
        ] {
            db.execute_batch(sql).unwrap();
        }
        db.execute_batch("INSERT INTO client_version VALUES(1,'synthetic-1');
            INSERT INTO catalogue_manifest VALUES(1,1,'fr-FR','manifest','mapping','reader','revision','test','verified');
            INSERT INTO skills(id,client_version_id,name_en,name_localized,max_level) VALUES
                (999,1,'Skill English','Compétence française',1),
                (1000,1,'English fallback','',1),(1001,1,NULL,NULL,1),
                (17730001,1,'First variant','Première variante',1),
                (17730002,1,'Second variant','Seconde variante',1);
            INSERT INTO skill_abnormals(id,name_en,name_localized) VALUES(999,'Abnormal English','État français');
            INSERT INTO world_npcs(id,client_version_id,name_en,name_localized) VALUES
                (999,1,'Creature English','Créature française'),(9,1,'Wrong runtime match','Faux rapprochement');").unwrap();
        f
    }
    fn path(&self) -> PathBuf {
        self.0.join("catalogue.sqlite")
    }
    fn cache(&self) -> Catalogue {
        Catalogue {
            path: self.path(),
            sha256: "00".repeat(32),
            client: ClientIdentity {
                version: "synthetic-1".into(),
                region: "test".into(),
            },
            origin: Origin::Local,
            stale: false,
            installation: "installation-a".into(),
            stamp: "stamp-a".into(),
            source_fingerprint: None,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn names_keep_namespaces_translations_and_missing_values_separate() {
    let f = Fixture::new();
    let cache = f.cache();
    let refs = [
        (Kind::Skill, 999),
        (Kind::Abnormal, 999),
        (Kind::Creature, 999),
        (Kind::Skill, 1000),
        (Kind::Skill, 1001),
        (Kind::Skill, 1002),
    ];
    let names = Names::load(&cache, Some(&cache.client), "fr-FR", refs).unwrap();
    assert_eq!(
        names.get(Kind::Skill, 999).unwrap().text,
        "Compétence française"
    );
    assert_eq!(
        names.get(Kind::Abnormal, 999).unwrap().text,
        "État français"
    );
    assert_eq!(
        names.get(Kind::Creature, 999).unwrap().text,
        "Créature française"
    );
    assert_eq!(
        names.get(Kind::Skill, 1000).unwrap().language,
        Language::English
    );
    assert!(names.get(Kind::Skill, 1001).is_none());
    assert!(names.get(Kind::Skill, 1002).is_none());
    assert!(!names.provenance.stale);
    for locale in ["en-US", "de-DE"] {
        let n = Names::load(&cache, None, locale, refs).unwrap();
        assert_eq!(n.get(Kind::Skill, 999).unwrap().text, "Skill English");
        assert!(n.provenance.notice().contains("capture inconnues"));
    }
}

#[test]
fn selection_checks_identity_staleness_and_database_format_without_writing() {
    let f = Fixture::new();
    let mut cache = f.cache();
    let before = fs::read(f.path()).unwrap();
    let other_build = ClientIdentity {
        version: "synthetic-2".into(),
        region: "test".into(),
    };
    let names = Names::load(&cache, Some(&other_build), "fr-FR", [(Kind::Skill, 999)]).unwrap();
    assert!(names.provenance.stale);
    assert!(
        names
            .get(Kind::Skill, 999)
            .unwrap()
            .provenance
            .contains("périmés")
    );
    cache.stale = true;
    assert!(
        Names::load(&cache, Some(&cache.client), "fr-FR", [])
            .unwrap()
            .provenance
            .stale
    );
    let other_region = ClientIdentity {
        version: "synthetic-1".into(),
        region: "other".into(),
    };
    assert!(Names::load(&cache, Some(&other_region), "fr-FR", []).is_err());
    cache.client = other_build;
    assert!(Names::load(&cache, None, "fr-FR", []).is_err());
    assert_eq!(fs::read(f.path()).unwrap(), before);
    Connection::open(f.path())
        .unwrap()
        .execute_batch("PRAGMA user_version=999")
        .unwrap();
    assert!(Names::load(&f.cache(), None, "fr-FR", []).is_err());
}

#[test]
fn names_do_not_change_damage_ownership_or_runtime_entity_identity() {
    let f = Fixture::new();
    let mut analysis = group();
    analysis.entities[2].npc_code = Some(999);
    let selection = analysis.select(9, 1, 0, 100).unwrap();
    let original = analysis.report(selection).unwrap();
    analysis
        .resolve_catalogue(Some(&f.cache()), None, "fr-FR")
        .unwrap();
    let report = analysis.report(selection).unwrap();
    assert_eq!(
        report.participants[0].skills[0].label,
        "Compétence française"
    );
    assert_eq!(
        report.participants[0].totals.damage,
        original.participants[0].totals.damage
    );
    assert_eq!(report.participants[0].totals.summon_damage, 100);
    assert_eq!(report.unattributed.len(), original.unattributed.len());
    assert_eq!(report.events.len(), original.events.len());
    assert!(report.target.catalogue_name.is_none()); // runtime ID 9 is not NpcData.ID
    assert!(analysis.entities[2].name.is_none()); // owner resolution uses captured identities
    assert_eq!(
        analysis.entities[2].catalogue_name.as_ref().unwrap().text,
        "Créature française"
    );

    // Missing a definition leaves a raw ID; a differently named variant never
    // inherits its neighbour's name or gets collapsed by the old reference map.
    analysis.damage[0].skill = 1001;
    analysis.damage[1].skill = 17730001;
    analysis.damage.push(Damage {
        skill: 17730002,
        ..analysis.damage[0].clone()
    });
    analysis
        .resolve_catalogue(Some(&f.cache()), None, "fr-FR")
        .unwrap();
    let report = analysis.report(selection).unwrap();
    let skills = &report.participants[0].skills;
    assert!(skills.iter().any(|s| s.label == "Compétence 1001"));
    assert!(
        skills
            .iter()
            .any(|s| s.label == "Première variante" && s.skill_ids == vec![17730001])
    );
    assert!(
        skills
            .iter()
            .any(|s| s.label == "Seconde variante" && s.skill_ids == vec![17730002])
    );
}

#[test]
fn saved_reports_keep_their_names_when_catalogue_changes_and_old_reports_still_open() {
    let f = Fixture::new();
    let mut analysis = group();
    let selection = analysis.select(9, 1, 0, 100).unwrap();
    analysis
        .resolve_catalogue(Some(&f.cache()), None, "fr-FR")
        .unwrap();
    let history = storage::History::open(&f.0.join("reports.sqlite")).unwrap();
    history.save(&analysis, selection).unwrap();
    Connection::open(f.path())
        .unwrap()
        .execute("UPDATE skills SET name_localized='Replacement'", [])
        .unwrap();
    let report = history.entries().unwrap().remove(0).report;
    assert_eq!(
        report.participants[0].skills[0].label,
        "Compétence française"
    );
    assert_eq!(
        report.catalogue.as_ref().unwrap().installation,
        "installation-a"
    );
    let mut legacy = serde_json::to_value(report).unwrap();
    legacy.as_object_mut().unwrap().remove("catalogue");
    legacy["target"]
        .as_object_mut()
        .unwrap()
        .remove("catalogue_name");
    for participant in legacy["participants"].as_array_mut().unwrap() {
        for skill in participant["skills"].as_array_mut().unwrap() {
            skill.as_object_mut().unwrap().remove("catalogue_skill_id");
        }
    }
    let legacy: Report = serde_json::from_value(legacy).unwrap();
    assert!(legacy.catalogue.is_none());
    assert!(legacy.target.catalogue_name.is_none());
    analysis.resolve_catalogue(None, None, "fr-FR").unwrap();
    let raw = analysis.report(selection).unwrap();
    assert_eq!(raw.participants[0].skills[0].label, "Compétence 999");
    assert!(raw.catalogue.is_none());
    assert_eq!(raw.participants[0].totals.damage, 200);
}

#[test]
#[ignore = "requires AETHERIS_TEST_CATALOGUE and optional AETHERIS_TEST_BUILD (default 26581260), global; read-only"]
fn real_catalogue_resolves_independently_recorded_zikel_ids() {
    let path = PathBuf::from(std::env::var_os("AETHERIS_TEST_CATALOGUE").unwrap());
    let fixture = Fixture::new();
    let cache = Catalogue {
        path,
        client: ClientIdentity {
            version: std::env::var("AETHERIS_TEST_BUILD").unwrap_or_else(|_| "26581260".into()),
            region: "global".into(),
        },
        ..fixture.cache()
    };
    let mut analysis = reference();
    let selection = analysis
        .select(38153, 4085, 7_500_000_000, analysis.duration_ns)
        .unwrap();
    let baseline = analysis.report(selection).unwrap();
    analysis
        .resolve_catalogue(Some(&cache), None, "fr-FR")
        .unwrap();
    let report = analysis.report(selection).unwrap();
    let expected = [
        (17352450, "Condemnation"),
        (17440037, "Nobble Aura"),
        (17040020, "Judgment Thunder"),
        (17050020, "Divine Punishment"),
        (17150452, "Divine Aura"),
        (17060343, "Bolt"),
        (17730001, "Empyrean Lord's Grace"),
        (17730002, "Empyrean Lord's Grace"),
        (17400040, "Earth Punishment"),
        (17080240, "Debilitating Mark"),
        (17070240, "Chain of Torment"),
        (17010240, "Earth's Retribution"),
        (17020240, "Thunder and Lightning"),
        (17030240, "Discharge"),
    ];
    let names = Names::load(
        &cache,
        None,
        "en-US",
        expected.iter().map(|(id, _)| (Kind::Skill, *id)),
    )
    .unwrap();
    for (id, english) in expected {
        // Retain the two differences from the supplied Questlog reference;
        // catalogue spelling must win without rewriting the captured evidence.
        let catalogue_english = match id {
            17440037 => "Noble Aura", // reference: Nobble Aura
            17060343 => "Bolt MAX",   // reference: Bolt
            _ => english,
        };
        assert_eq!(names.get(Kind::Skill, id).unwrap().text, catalogue_english);
        assert!(
            report.participants[0]
                .skills
                .iter()
                .any(|s| s.skill_ids.contains(&id)
                    && s.name_provenance.contains("Noms du catalogue"))
        );
    }
    assert!(
        analysis
            .entities
            .iter()
            .any(|e| e.npc_code == Some(2920652))
    );
    assert!(
        analysis
            .entities
            .iter()
            .filter(|e| e.npc_code == Some(2920652))
            .all(|e| e.catalogue_name.as_ref().unwrap().text == "Aura sacrée")
    );
    assert_eq!(report.participants[0].totals.damage, 4_807_725);
    assert_eq!(report.participants[0].totals.summon_damage, 369_626);
    let skills = &report.participants[0].skills;
    let bolt = skills
        .iter()
        .find(|s| s.catalogue_skill_id == Some(17060000))
        .unwrap();
    assert_eq!(bolt.label, "Fulguration");
    assert_eq!(bolt.skill_ids, [17060343]);
    let passive = skills
        .iter()
        .find(|s| s.catalogue_skill_id == Some(17730000))
        .unwrap();
    assert_eq!(passive.skill_ids, [17730001, 17730002]);
    assert_eq!(passive.totals.damage, 258_473);
    assert_eq!(skills.len(), 13);
    assert_eq!(report.catalogue.as_ref().unwrap().client, cache.client);
    assert!(report.catalogue.as_ref().unwrap().capture_client.is_none());
    assert!(
        report
            .catalogue
            .as_ref()
            .unwrap()
            .notice()
            .contains("correspondance non vérifiée")
    );
    assert_eq!(
        serde_json::to_value(&report.events).unwrap(),
        serde_json::to_value(&baseline.events).unwrap()
    );
    assert_eq!(
        report.participants[0]
            .skills
            .iter()
            .map(|s| s.totals.damage)
            .sum::<u64>(),
        4_807_725
    );
    let history_path = fixture.0.join("history.sqlite");
    let history = storage::History::open(&history_path).unwrap();
    history.save(&analysis, selection).unwrap();
    drop(history);
    analysis.resolve_catalogue(None, None, "fr-FR").unwrap();
    let history = storage::History::open(&history_path).unwrap();
    assert_eq!(
        serde_json::to_value(&history.entries().unwrap()[0].report).unwrap(),
        serde_json::to_value(&report).unwrap()
    );
    drop(history);
    let stale = Catalogue {
        stale: true,
        ..cache.clone()
    };
    analysis
        .resolve_catalogue(Some(&stale), None, "fr-FR")
        .unwrap();
    let stale_report = analysis.report(selection).unwrap();
    assert!(stale_report.catalogue.unwrap().notice().contains("périmés"));
    assert_eq!(stale_report.participants[0].totals.damage, 4_807_725);
    assert_eq!(stale_report.limitations, baseline.limitations);
    assert_eq!(
        serde_json::to_value(&stale_report.events).unwrap(),
        serde_json::to_value(&baseline.events).unwrap()
    );
    eprintln!(
        "Verified build {}: 14 skill IDs and NPC 2920652 against the Zikel/Questlog reference; 4,807,725 damage unchanged; saved report survives catalogue unavailability; stale warning preserved. Capture build remains unknown.",
        cache.client.version
    );
}

#[test]
fn client_damage_analyzer_links_combine_charges_and_dependent_skills() {
    let f = Fixture::new();
    Connection::open(f.path())
        .unwrap()
        .execute_batch(
            "INSERT INTO skills(id,client_version_id,name_en,name_localized,max_level) VALUES
        (17060000,1,'Bolt','Fulguration',1),(17060001,1,'Bolt 1','Fulguration 1',1),
        (17060002,1,'Bolt 2','Fulguration 2',1),(17060003,1,'Bolt MAX','Fulguration MAX',1),
        (17730000,1,'Passive','Grâce des Seigneurs Empyréens',1);",
        )
        .unwrap();
    let link = |id, target| serde_json::json!({"ID":{"Value":id},"DamageAnalyzerSkillIdOverride":{"Value":target}});
    f.skill_links(serde_json::json!([
        link(17060000, 17060000),
        link(17060001, 17060000),
        link(17060002, 17060000),
        link(17060003, 17060000),
        link(17730000, 17730000),
        link(17730001, 17730000),
        link(17730002, 17730000)
    ]));
    let mut analysis = group();
    let selection = analysis.select(9, 1, 0, 100).unwrap();
    analysis.damage = [17060001, 17060002, 17060003, 17730000, 17730001, 17730002]
        .into_iter()
        .map(|skill| Damage {
            skill,
            ..analysis.damage[0].clone()
        })
        .collect();
    let original_events = serde_json::to_value(&analysis.damage).unwrap();
    analysis
        .resolve_catalogue(Some(&f.cache()), None, "fr-FR")
        .unwrap();
    let report = analysis.report(selection).unwrap();
    let player = &report.participants[0];
    assert_eq!(player.totals.damage, 600);
    assert_eq!(player.skills.len(), 2);
    for (id, label, observed) in [
        (17060000, "Fulguration", vec![17060001, 17060002, 17060003]),
        (
            17730000,
            "Grâce des Seigneurs Empyréens",
            vec![17730000, 17730001, 17730002],
        ),
    ] {
        let skill = player
            .skills
            .iter()
            .find(|s| s.catalogue_skill_id == Some(id))
            .unwrap();
        assert_eq!(skill.label, label);
        assert_eq!(skill.skill_ids, observed);
        assert_eq!(skill.totals.damage, 300);
        assert_eq!(skill.totals.hits, 3);
    }
    assert_eq!(
        original_events,
        serde_json::to_value(report.events.iter().map(|e| &e.event).collect::<Vec<_>>()).unwrap()
    );
    let history = storage::History::open(&f.0.join("groups.sqlite")).unwrap();
    history.save(&analysis, selection).unwrap();
    assert_eq!(
        history.entries().unwrap()[0].report.participants[0].skills[0].catalogue_skill_id,
        player.skills[0].catalogue_skill_id
    );
}

#[test]
fn ambiguous_missing_cyclic_or_unnamed_representatives_cannot_merge_skills() {
    let f = Fixture::new();
    Connection::open(f.path())
        .unwrap()
        .execute(
            "UPDATE skills SET name_localized='Nom partagé' WHERE id IN(999,1000)",
            [],
        )
        .unwrap();
    let link = |id, target| serde_json::json!({"ID":{"Value":id},"DamageAnalyzerSkillIdOverride":{"Value":target},"GroupCoolTimeId":777});
    for rows in [
        serde_json::json!([link(999, 1000), link(1000, 999)]), // cycle
        serde_json::json!([link(999, 777), link(1000, 777)]),  // missing definition
        serde_json::json!([link(999, 1001), link(1000, 1001), link(1001, 1001)]), // unnamed representative
        serde_json::json!([link(999, 1000), link(999, 1001), link(1000, 1000)]), // ambiguous source
        serde_json::json!([link(999, 999), link(1000, 1000)]), // shared cooldown is insufficient
    ] {
        Connection::open(f.path())
            .unwrap()
            .execute("DELETE FROM catalogue_sources", [])
            .unwrap();
        f.skill_links(rows);
        let names = Names::load(
            &f.cache(),
            None,
            "fr-FR",
            [(Kind::Skill, 999), (Kind::Skill, 1000)],
        )
        .unwrap();
        assert_eq!(names.skill(999).0, 999);
        assert_eq!(names.skill(1000).0, 1000);
    }
    Connection::open(f.path())
        .unwrap()
        .execute("DELETE FROM catalogue_sources", [])
        .unwrap();
    f.skill_links(serde_json::json!([
        link(999, 1000),
        link(1000, 17730001),
        link(17730001, 0)
    ]));
    let names = Names::load(&f.cache(), None, "fr-FR", [(Kind::Skill, 999)]).unwrap();
    assert_eq!(names.skill(999).0, 17730001); // explicit transitive chain
}

#[test]
fn catalogue_retries_replace_their_warning_and_preserve_capture_limitations() {
    let f = Fixture::new();
    let mut analysis = group();
    analysis
        .limitations
        .push("Limite du décodage réseau".into());
    for _ in 0..2 {
        analysis.resolve_catalogue(None, None, "fr-FR").unwrap();
        assert_eq!(analysis.limitations.len(), 2);
    }
    let missing = Catalogue {
        path: f.0.join("missing.sqlite"),
        ..f.cache()
    };
    assert!(
        analysis
            .resolve_catalogue(Some(&missing), None, "fr-FR")
            .is_err()
    );
    assert_eq!(analysis.limitations.len(), 2);
    assert!(analysis.limitations[1].contains("indisponibles"));
    analysis
        .resolve_catalogue(Some(&f.cache()), None, "fr-FR")
        .unwrap();
    assert_eq!(analysis.limitations, ["Limite du décodage réseau"]);
    let report = analysis
        .report(analysis.select(9, 1, 0, 100).unwrap())
        .unwrap();
    assert_eq!(report.limitations, ["Limite du décodage réseau"]);
    assert!(report.catalogue.is_some());
}
#[test]
fn switching_installations_and_missing_catalogues_cannot_reuse_previous_names() {
    let a = Fixture::new();
    let b = Fixture::new();
    let mut cache_b = b.cache();
    cache_b.installation = "installation-b".into();
    Connection::open(b.path())
        .unwrap()
        .execute("UPDATE skills SET name_localized='Nom B' WHERE id=999", [])
        .unwrap();
    let mut analysis = group();
    let selection = analysis.select(9, 1, 0, 100).unwrap();
    for (cache, expected) in [
        (a.cache(), "Compétence française"),
        (cache_b, "Nom B"),
        (a.cache(), "Compétence française"),
    ] {
        analysis
            .resolve_catalogue(Some(&cache), Some(&cache.client), "fr-FR")
            .unwrap();
        let report = analysis.report(selection).unwrap();
        assert_eq!(report.participants[0].skills[0].label, expected);
        assert_eq!(report.catalogue.unwrap().installation, cache.installation);
    }
    let missing = Catalogue {
        path: a.0.join("missing.sqlite"),
        ..a.cache()
    };
    assert!(
        analysis
            .resolve_catalogue(Some(&missing), None, "fr-FR")
            .is_err()
    );
    assert!(!missing.path.exists());
    assert!(analysis.catalogue().is_none());
    assert_eq!(
        analysis.report(selection).unwrap().participants[0].skills[0].label,
        "Compétence 999"
    );
}
