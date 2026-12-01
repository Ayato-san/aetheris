use crate::ui::{components::ScrollContainer, theme};
use gpui::{Context, Render, Window, div, prelude::*, rgb};

pub(crate) struct OverlayEditor;
impl OverlayEditor {
    pub fn new(_: &mut Context<Self>) -> Self {
        Self
    }
}
impl Render for OverlayEditor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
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
                    .child("Aucun widget disponible."),
            );
        ScrollContainer::new("overlay-editor", content).size_full()
    }
}
