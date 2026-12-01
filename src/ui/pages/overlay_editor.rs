mod network;
use crate::ui::{components::ScrollContainer, theme};
use aetheris::overlay::Settings;
use gpui::{Context, Render, Window, div, prelude::*, rgb};

pub(crate) struct OverlayEditor {
    settings: Settings,
    network: aetheris::overlay::network::Runtime,
    network_frames: Vec<aetheris::overlay::widget::TextFrame>,
    error: Option<String>,
}
impl OverlayEditor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let loaded = Settings::path().and_then(|path| Settings::load(&path));
        let mut error = loaded.as_ref().err().map(ToString::to_string);
        let settings = loaded.unwrap_or_default();
        let mut network = aetheris::overlay::network::Runtime::default();
        if let Err(problem) = network.configure(&settings.network) {
            error = Some(problem.to_string());
        }
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(250))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let frames = this.network.frames();
                        if frames != this.network_frames {
                            this.network_frames = frames;
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        Self {
            settings,
            network,
            network_frames: Vec::new(),
            error,
        }
    }
}
impl Render for OverlayEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let network = self.network_controls(cx);
        let content = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(div().text_2xl().child("Overlay Editor"))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("Choisissez les widgets à afficher en jeu."),
            )
            .child(network)
            .when_some(self.error.clone(), |d, error| {
                d.child(div().text_color(rgb(theme::ACCENT)).child(error))
            });
        ScrollContainer::new("overlay-editor", content).size_full()
    }
}
