use crate::ui::{components::ScrollContainer, theme};
use gpui::{Context, Render, Window, div, prelude::*, rgb};

#[cfg(all(windows, debug_assertions))]
use crate::ui::components::{
    Button, Selector, SelectorKind,
    state::{Invalid, OptionItem, Selection, Validation},
};
#[cfg(all(windows, debug_assertions))]
use aetheris::overlay::DebugTarget;
#[cfg(all(windows, debug_assertions))]
use gpui::Entity;

pub(crate) struct OverlayEditor {
    #[cfg(all(windows, debug_assertions))]
    selector: Entity<Selector>,
    #[cfg(all(windows, debug_assertions))]
    targets: Vec<DebugTarget>,
    #[cfg(all(windows, debug_assertions))]
    refresh_error: Option<String>,
}

impl OverlayEditor {
    pub fn new(_cx: &mut Context<Self>) -> Self {
        #[cfg(all(windows, debug_assertions))]
        let selector = {
            let editor = _cx.entity().downgrade();
            _cx.new(|cx| {
                let mut selector = Selector::new(
                    SelectorKind::Select,
                    "Processus cible de l’overlay (debug)",
                    Self::selection(&[]),
                    cx,
                )
                .expect("valid overlay targets");
                selector.on_change_requested(move |selection, cx| {
                    let id = selection
                        .first()
                        .ok_or_else(|| Invalid::from("Processus cible manquant"))?;
                    editor
                        .update(cx, |page, _| page.select_target(id))
                        .unwrap_or_else(|_| Err(Invalid::from("Éditeur indisponible")))
                });
                selector
            })
        };
        Self {
            #[cfg(all(windows, debug_assertions))]
            selector,
            #[cfg(all(windows, debug_assertions))]
            targets: Vec::new(),
            #[cfg(all(windows, debug_assertions))]
            refresh_error: None,
        }
    }

    #[cfg(all(windows, debug_assertions))]
    fn selection(targets: &[DebugTarget]) -> Selection {
        let mut options = vec![OptionItem::new("game", "Aion 2 (automatique)")];
        options.extend(targets.iter().map(|target| {
            OptionItem::new(
                target.pid.to_string(),
                format!("PID {} · {}", target.pid, target.title),
            )
        }));
        let selected = match DebugTarget::selected() {
            None => "game".into(),
            Some(target)
                if target.is_running() && targets.iter().any(|entry| entry.pid == target.pid) =>
            {
                target.pid.to_string()
            }
            Some(target) => {
                let mut option = OptionItem::new(
                    "unavailable",
                    format!("PID {} indisponible · {}", target.pid, target.title),
                );
                option.disabled = true;
                options.push(option);
                "unavailable".into()
            }
        };
        Selection::new(options, [selected].into(), 1, 1).expect("unique overlay target IDs")
    }

    #[cfg(all(windows, debug_assertions))]
    pub(crate) fn refresh_targets(&mut self, cx: &mut Context<Self>) {
        match DebugTarget::list() {
            Ok(targets) => {
                self.selector
                    .update(cx, |selector, cx| {
                        selector.configure(Self::selection(&targets), cx)
                    })
                    .expect("valid overlay targets");
                self.targets = targets;
                self.refresh_error = None;
            }
            Err(error) => {
                self.refresh_error = Some(format!("Liste des processus indisponible : {error}"));
            }
        }
        cx.notify();
    }

    #[cfg(all(windows, debug_assertions))]
    fn select_target(&self, id: &str) -> Validation<()> {
        let target = if id == "game" {
            None
        } else {
            let target = id
                .parse::<u32>()
                .ok()
                .and_then(|pid| self.targets.iter().find(|target| target.pid == pid))
                .filter(|target| target.is_running())
                .ok_or_else(|| Invalid::from("Processus indisponible. Actualisez la liste."))?;
            Some(target.clone())
        };
        DebugTarget::select(target);
        Ok(())
    }
}
impl Render for OverlayEditor {
    fn render(&mut self, _: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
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
        #[cfg(all(windows, debug_assertions))]
        let content = content.child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_end()
                        .gap_2()
                        .child(self.selector.clone())
                        .child(
                            Button::new("refresh-overlay-targets", "Actualiser")
                                .element()
                                .on_click(_cx.listener(|page, _, _, cx| page.refresh_targets(cx))),
                        ),
                )
                .child(
                    div()
                        .text_sm()
                        .text_color(rgb(theme::TEXT_MUTED))
                        .child("Les widgets s’affichent lorsque la fenêtre du processus choisi est au premier plan."),
                )
                .children(self.refresh_error.clone()),
        );
        ScrollContainer::new("overlay-editor", content).size_full()
    }
}
