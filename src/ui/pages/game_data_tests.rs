use super::*;
use gpui::{Entity, TestAppContext, VisualTestContext};
use std::{fs, time::Instant};

struct Fixture {
    root: PathBuf,
    client: PathBuf,
    manifest: PathBuf,
    service: Service,
}
impl Fixture {
    fn new() -> Self {
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let root =
            std::env::temp_dir().join(format!("aetheris-game-selection-{}", hex::encode(random)));
        let client = root.join("client");
        fs::create_dir_all(client.join("Content/Paks")).unwrap();
        fs::write(client.join("Content/Paks/test.pak"), b"fixture").unwrap();
        let manifest = root.join("appmanifest_3393110.acf");
        fs::write(&manifest, r#""AppState" { "appid" "3393110" "installdir" "client" "buildid" "26581260" "StateFlags" "4" }"#).unwrap();
        let service = Service::start(root.join("game-data")).unwrap();
        service.set_playing(false);
        Self {
            root,
            client,
            manifest,
            service,
        }
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        self.service.stop_and_join();
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn pump_until(
    cx: &mut VisualTestContext,
    page: &Entity<GameDataPage>,
    predicate: impl Fn(&GameDataPage) -> bool,
) {
    let until = Instant::now() + Duration::from_secs(8);
    loop {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
        if cx.update(|_, cx| predicate(page.read(cx))) {
            break;
        }
        assert!(
            Instant::now() < until,
            "selection never completed: {:?}",
            cx.update(|_, cx| page.read(cx).state.clone())
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    cx.update(|window, cx| window.draw(cx).clear(cx));
}
fn click(cx: &mut VisualTestContext, selector: &'static str) {
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let position = cx.debug_bounds(selector).unwrap().center();
    cx.simulate_click(position, gpui::Modifiers::default());
}
#[gpui::test]
fn native_selections_reach_the_service_and_update_the_form(cx: &mut TestAppContext) {
    cx.update(|cx| crate::ui::theme::register_fonts(cx));
    let fixture = Fixture::new();
    let service = fixture.service.clone();
    let (page, cx) = cx.add_window_view(|_, cx| {
        GameDataPage::observing(Some(service.clone()), service.snapshot(), cx)
    });
    pump_until(cx, &page, |p| !p.state.busy);
    // Discovery/inspection must not disable manual selection.
    page.update(cx, |p, cx| {
        p.state.busy = true;
        cx.notify();
    });
    click(cx, "catalogue-add");
    assert!(cx.did_prompt_for_paths());
    cx.simulate_path_prompt_response(|options| {
        assert!(options.directories && !options.files && !options.multiple);
        Some(vec![fixture.client.clone()])
    });
    pump_until(cx, &page, |p| {
        p.state.selected.is_some() && !p.state.busy && p.awaiting.is_none()
    });
    cx.update(|_, cx| {
        let p = page.read(cx);
        assert!(p.notice.as_ref().is_some_and(|n| !n.error));
        assert_eq!(
            p.state.installations[0].root,
            fixture.client.canonicalize().unwrap()
        );
    });
    click(cx, "catalogue-manifest");
    cx.simulate_path_prompt_response(|options| {
        assert!(options.files && !options.directories && !options.multiple);
        Some(vec![fixture.manifest.clone()])
    });
    pump_until(cx, &page, |p| {
        p.state
            .installations
            .first()
            .is_some_and(|i| i.manifest.is_some())
            && !p.state.busy
            && p.awaiting.is_none()
    });
    cx.update(|_, cx| {
        let p = page.read(cx);
        assert_eq!(
            p.state.installations[0].manifest,
            Some(fixture.manifest.canonicalize().unwrap())
        );
        assert!(p.notice.as_ref().is_some_and(|n| !n.error));
        assert!(
            p.state.progress.is_none(),
            "selection must not launch extraction"
        );
    });
    // A rejected path keeps the valid installation and surfaces its diagnostic.
    click(cx, "catalogue-add");
    cx.simulate_path_prompt_response(|_| Some(vec![fixture.root.clone()]));
    pump_until(cx, &page, |p| {
        p.notice.as_ref().is_some_and(|n| n.error) && p.awaiting.is_none()
    });
    assert!(cx.debug_bounds("catalogue-selection-notice").is_some());
    cx.update(|_, cx| {
        assert_eq!(
            page.read(cx).state.installations[0].root,
            fixture.client.canonicalize().unwrap()
        )
    });
}

#[gpui::test]
fn closed_manager_is_reported_instead_of_silently_discarding_the_selection(
    cx: &mut TestAppContext,
) {
    cx.update(|cx| crate::ui::theme::register_fonts(cx));
    let fixture = Fixture::new();
    fixture.service.stop_and_join();
    let (page, cx) = cx.add_window_view(|_, cx| {
        GameDataPage::observing(Some(fixture.service.clone()), Snapshot::default(), cx)
    });
    click(cx, "catalogue-add");
    cx.simulate_path_prompt_response(|_| Some(vec![fixture.client.clone()]));
    cx.run_until_parked();
    cx.update(|window, cx| {
        let p = page.read(cx);
        assert!(
            p.notice
                .as_ref()
                .is_some_and(|n| n.error && n.message.contains("arrêté"))
        );
        assert!(!p.picking);
        assert!(p.awaiting.is_none());
        window.draw(cx).clear(cx);
    });
    assert!(cx.debug_bounds("catalogue-selection-notice").is_some());
    // Cancellation must leave the current installation unchanged.
    click(cx, "catalogue-add");
    cx.simulate_path_prompt_response(|_| None);
    cx.run_until_parked();
    cx.update(|_, cx| {
        let p = page.read(cx);
        assert!(!p.picking);
        assert!(p.notice.as_ref().is_some_and(|n| !n.error));
        assert!(p.state.selected.is_none());
    });
}
