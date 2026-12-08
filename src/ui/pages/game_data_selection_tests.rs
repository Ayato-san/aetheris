use super::*;
use aetheris::game_data::local::{SelectionFeedback, SelectionState};
use gpui::TestAppContext;
use std::{fs, time::Instant};

fn page(service: Option<Service>) -> GameDataPage {
    GameDataPage {
        service,
        state: Snapshot {
            selected: Some("previous-selection".into()),
            ..Snapshot::default()
        },
        progress_elapsed_seconds: 0,
        picking: false,
        awaiting: None,
        notice: None,
    }
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let mut id = [0; 16];
        getrandom::fill(&mut id).unwrap();
        let root = std::env::temp_dir().join(format!("aetheris-picker-{}", hex::encode(id)));
        fs::create_dir_all(root.join("AION2 test é/Content/Paks")).unwrap();
        fs::write(
            root.join("AION2 test é/Content/Paks/test.pak"),
            b"metadata-only test fixture",
        )
        .unwrap();
        Self(root)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn wait_selection(service: &Service, applied: bool) -> Snapshot {
    let until = Instant::now() + Duration::from_secs(15);
    loop {
        let state = service.snapshot();
        if matches!(
            &state.selection,
            Some(SelectionFeedback {
                state: SelectionState::Applied(_),
                ..
            })
        ) && applied
            || matches!(
                &state.selection,
                Some(SelectionFeedback {
                    state: SelectionState::Failed(_),
                    ..
                })
            ) && !applied
        {
            return state;
        }
        assert!(Instant::now() < until, "Timed out: {state:?}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn dialog_transmits_paths_and_shows_validation_and_errors(cx: &mut TestAppContext) {
    let fixture = Fixture::new();
    let service = Service::start(fixture.0.join("app/game-data")).unwrap();
    let entity = cx.new(|_| page(Some(service.clone())));
    let path = fixture.0.join("AION2 test é");
    entity.update(cx, |p, cx| {
        p.state.busy = true; // Automatic discovery must not disable manual selection.
        p.choose(SelectionKind::Installation, cx);
    });
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![path.clone()])
    });
    cx.run_until_parked();
    entity.update(cx, |p, _| {
        assert_eq!(
            p.awaiting,
            Some((SelectionKind::Installation, path.clone()))
        );
        assert!(
            p.notice
                .as_ref()
                .unwrap()
                .message
                .contains(&path.display().to_string())
        );
        assert!(
            p.notice
                .as_ref()
                .unwrap()
                .message
                .starts_with("Vérification en cours")
        );
        // An unrelated completed task/revision cannot acknowledge this choice.
        p.selection_update(&Snapshot {
            revision: 999,
            busy: false,
            ..Snapshot::default()
        });
        assert!(p.awaiting.is_some());
    });
    let selected = wait_selection(&service, true);
    entity.update(cx, |p, _| {
        p.selection_update(&selected);
        p.state = selected;
        assert!(p.awaiting.is_none());
        assert!(!p.notice.as_ref().unwrap().error);
        assert!(
            p.notice
                .as_ref()
                .unwrap()
                .message
                .starts_with("Sélection confirmée")
        );
    });
    let manifest = fixture.0.join("appmanifest_3393110.acf");
    fs::write(&manifest,r#""AppState" {"appid" "3393110" "installdir" "AION2 test é" "buildid" "26581260" "StateFlags" "4"}"#).unwrap();
    entity.update(cx, |p, cx| p.choose(SelectionKind::Manifest, cx));
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![manifest.clone()])
    });
    cx.run_until_parked();
    let selected = wait_selection(&service, true);
    let previous = selected.selected.clone();
    assert_eq!(
        selected
            .installations
            .iter()
            .find(|i| Some(&i.id) == selected.selected.as_ref())
            .unwrap()
            .manifest,
        Some(manifest.canonicalize().unwrap())
    );
    entity.update(cx, |p, _| {
        p.selection_update(&selected);
        p.state = selected;
    });
    let invalid = fixture.0.join("missing-client");
    entity.update(cx, |p, cx| p.choose(SelectionKind::Installation, cx));
    cx.simulate_path_prompt_response(|_| Some(vec![invalid]));
    cx.run_until_parked();
    let rejected = wait_selection(&service, false);
    entity.update(cx, |p, _| {
        p.selection_update(&rejected);
        assert!(p.notice.as_ref().unwrap().error);
        assert!(
            p.notice
                .as_ref()
                .unwrap()
                .message
                .contains("missing-client")
        );
    });
    assert_eq!(rejected.selected, previous);
    assert!(!fixture.0.join("app/game-data/work").exists());
    service.stop_and_join();
}

#[gpui::test]
fn native_dialog_cancellation_preserves_the_previous_selection(cx: &mut TestAppContext) {
    let entity = cx.new(|_| page(None));
    for kind in [SelectionKind::Installation, SelectionKind::Manifest] {
        entity.update(cx, |p, cx| p.choose(kind, cx));
        cx.simulate_path_prompt_response(|_| None);
        cx.run_until_parked();
        entity.update(cx, |p, _| {
            assert_eq!(p.state.selected.as_deref(), Some("previous-selection"));
            assert!(!p.picking);
            assert!(p.awaiting.is_none());
            assert!(!p.notice.as_ref().unwrap().error);
            assert!(p.notice.as_ref().unwrap().message.contains("annulée"));
        });
    }
}

#[test]
fn dialog_errors_and_empty_responses_are_explicit_and_preserve_selection() {
    let mut p = page(None);
    for result in [
        Err("native dialog failure".into()),
        Ok(Some(vec![])),
        Ok(Some(vec![PathBuf::from("a"), PathBuf::from("b")])),
    ] {
        p.picking = true;
        p.finish_choice(SelectionKind::Installation, result);
        assert!(!p.picking);
        assert!(p.awaiting.is_none());
        assert!(p.notice.as_ref().unwrap().error);
        assert_eq!(p.state.selected.as_deref(), Some("previous-selection"));
    }
    p.finish_choice(
        SelectionKind::Manifest,
        Ok(Some(vec![PathBuf::from("chosen.acf")])),
    );
    assert!(p.notice.as_ref().unwrap().message.contains("indisponible"));
}

#[test]
fn stopped_service_error_is_shown_next_to_the_chosen_path() {
    let fixture = Fixture::new();
    let service = Service::start(fixture.0.join("app/game-data")).unwrap();
    service.stop_and_join();
    let mut p = page(Some(service));
    p.finish_choice(
        SelectionKind::Installation,
        Ok(Some(vec![fixture.0.join("AION2 test é")])),
    );
    assert!(p.awaiting.is_none());
    assert!(p.notice.as_ref().unwrap().error);
    assert!(p.notice.as_ref().unwrap().message.contains("arrêté"));
    assert!(p.notice.as_ref().unwrap().message.contains("AION2 test é"));
    assert_eq!(p.state.selected.as_deref(), Some("previous-selection"));
}
