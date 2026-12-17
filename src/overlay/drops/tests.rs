use super::*;
use crate::twitch_drops::{Catalog, MAX_AGE, UserState};

fn campaigns() -> Snapshot {
    let mut snapshot = preview();
    snapshot.campaigns[0].id = "b".into();
    snapshot.campaigns[0].end_at = MAX_AGE * 2;
    let mut second = snapshot.campaigns[0].clone();
    second.id = "a".into();
    snapshot.campaigns.push(second);
    snapshot
}

#[test]
fn opt_in_default_selection_and_tab_reconciliation_are_stable() {
    let mut snapshot = campaigns();
    let mut widget = Widget::default();
    widget.update(&snapshot, 0, false);
    assert!(widget.campaigns().is_empty());
    widget.toggle();
    assert!(!widget.popup_open());
    widget.update(&snapshot, 0, true);
    widget.toggle();
    assert_eq!(widget.selected().unwrap().id, "a");
    widget.select("b");
    snapshot.campaigns.reverse();
    widget.update(&snapshot, 1, true);
    assert_eq!(widget.selected().unwrap().id, "b");
    snapshot
        .campaigns
        .iter_mut()
        .find(|c| c.id == "b")
        .unwrap()
        .user
        .hidden = true;
    widget.update(&snapshot, 1, true);
    assert!(widget.popup_open());
    assert_eq!(widget.selected().unwrap().id, "a");
    widget.close();
    widget.toggle();
    assert_eq!(widget.selected().unwrap().id, "a");
    snapshot.campaigns[0].end_at = 100;
    snapshot.campaigns[0].user.hidden = false;
    widget.close();
    widget.update(&snapshot, 1, true);
    widget.toggle();
    assert_eq!(widget.selected().unwrap().id, snapshot.campaigns[0].id);
}

#[test]
fn hiding_all_removal_and_new_overlapping_campaigns_do_not_leak_popup_state() {
    let mut snapshot = campaigns();
    let mut widget = Widget::default();
    widget.update(&snapshot, 0, true);
    widget.toggle();
    for campaign in &mut snapshot.campaigns {
        campaign.user.hidden = true;
    }
    widget.update(&snapshot, 0, true);
    assert!(widget.campaigns().is_empty());
    assert!(!widget.popup_open());
    widget.update(&snapshot, 0, false);
    widget.update(&snapshot, 0, true);
    assert!(widget.campaigns().is_empty());
    let mut new = snapshot.campaigns[0].clone();
    new.id = "new".into();
    new.user.hidden = false;
    snapshot.campaigns.push(new);
    widget.update(&snapshot, 0, true);
    assert_eq!(widget.campaigns().len(), 1);
    assert!(!widget.popup_open());
    widget.toggle();
    assert_eq!(widget.selected().unwrap().id, "new");
}

#[test]
fn offline_expiration_source_disappearance_and_unhiding_reconcile_without_auto_adding() {
    let mut snapshot = campaigns();
    let mut widget = Widget::default();
    widget.update(&snapshot, 0, true);
    widget.toggle();
    widget.update(&snapshot, MAX_AGE, true);
    assert!(widget.campaigns().is_empty());
    assert!(!widget.popup_open());
    snapshot.refreshed_at = Some(MAX_AGE);
    widget.update(&snapshot, MAX_AGE, true);
    assert_eq!(widget.campaigns().len(), 2);
    snapshot.campaigns[0].present = false;
    snapshot.campaigns[1].end_at = MAX_AGE;
    widget.update(&snapshot, MAX_AGE, true);
    assert!(widget.campaigns().is_empty());
    snapshot.campaigns[0].present = true;
    widget.update(&snapshot, MAX_AGE, false);
    assert!(widget.campaigns().is_empty());
    widget.update(&snapshot, MAX_AGE, true);
    assert_eq!(widget.campaigns().len(), 1);
}

#[test]
fn missing_rewards_images_and_metadata_are_preserved_as_unknown() {
    let mut snapshot = campaigns();
    snapshot.campaigns[0].rewards = None;
    snapshot.campaigns[1].title = None;
    let mut widget = Widget::default();
    widget.update(&snapshot, 0, true);
    assert_eq!(widget.campaigns().len(), 2);
    widget.toggle();
    widget.select("b");
    assert!(widget.selected().unwrap().rewards.is_none());
}

#[test]
fn hidden_updates_preserve_other_user_decisions_and_survive_reopen() {
    let path = std::env::temp_dir().join(format!(
        "aetheris-drops-widget-{}.sqlite3",
        std::process::id()
    ));
    let mut catalog = Catalog::open(&path).unwrap();
    let user = UserState {
        delivered_reminders: ["start".into()].into(),
        ..Default::default()
    };
    catalog.set_user_state("b", user).unwrap();
    catalog.set_hidden("b", true).unwrap();
    drop(catalog);
    let mut catalog = Catalog::open(&path).unwrap();
    // Load the table independently; changing only hidden must preserve reminders.
    let db = rusqlite::Connection::open(&path).unwrap();
    let json: String = db
        .query_row("SELECT json FROM drops_user_state WHERE id='b'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let user: UserState = serde_json::from_str(&json).unwrap();
    assert!(user.hidden);
    assert!(user.delivered_reminders.contains("start"));
    catalog.set_hidden("b", false).unwrap();
    let json: String = db
        .query_row("SELECT json FROM drops_user_state WHERE id='b'", [], |r| {
            r.get(0)
        })
        .unwrap();
    let user: UserState = serde_json::from_str(&json).unwrap();
    assert!(!user.hidden);
    assert!(user.delivered_reminders.contains("start"));
    drop(db);
    drop(catalog);
    std::fs::remove_file(path).unwrap();
}

#[test]
fn settings_are_backwards_compatible_validate_and_persist_placement() {
    let path = std::env::temp_dir().join(format!(
        "aetheris-drops-settings-{}.json",
        std::process::id()
    ));
    std::fs::write(&path, r#"{"compass":true}"#).unwrap();
    let mut settings = crate::overlay::Settings::load(&path).unwrap();
    assert!(settings.compass);
    assert!(!settings.drops.enabled);
    settings.drops = Config {
        enabled: true,
        x: 0.3,
        y: 0.4,
        scale: 1.5,
    };
    settings.save(&path).unwrap();
    assert_eq!(
        crate::overlay::Settings::load(&path).unwrap().drops,
        settings.drops
    );
    settings.drops.scale = f32::NAN;
    assert!(settings.save(&path).is_err());
    assert_eq!(
        crate::overlay::Settings::load(&path).unwrap().drops.scale,
        1.5
    );
    std::fs::remove_file(path).unwrap();
}

#[test]
fn updating_drops_reloads_preferences_owned_by_sibling_widgets() {
    let path = std::env::temp_dir().join(format!(
        "aetheris-drops-sibling-settings-{}.json",
        std::process::id()
    ));
    std::fs::write(
        &path,
        r#"{"compass":false,"hidden_cubes":{"enabled":true,"zoom":2}}"#,
    )
    .unwrap();
    let config = Config {
        enabled: true,
        ..Default::default()
    };
    let settings = crate::overlay::Settings::save_drops(&path, config.clone()).unwrap();
    assert_eq!(settings.extensions["hidden_cubes"]["zoom"], 2);
    // Another widget changes after the editor has loaded its initial snapshot.
    let mut sibling = settings.clone();
    sibling.compass = true;
    sibling.extensions.get_mut("hidden_cubes").unwrap()["zoom"] = serde_json::json!(3);
    sibling.save(&path).unwrap();
    crate::overlay::Settings::save_drops(
        &path,
        Config {
            enabled: false,
            ..config
        },
    )
    .unwrap();
    let saved = crate::overlay::Settings::load(&path).unwrap();
    assert!(saved.compass);
    assert!(!saved.drops.enabled);
    assert_eq!(saved.extensions["hidden_cubes"]["zoom"], 3);
    std::fs::remove_file(path).unwrap();
}
