use crate::ui::{
    components::{Button, ScrollContainer, Switch, SwitchChanged, SwitchVariant},
    theme,
};
use aetheris::overlay::{
    Settings,
    drops::{self, Config, Runtime, Widget},
};
use gpui::{Context, Entity, Render, Subscription, Window, div, prelude::*, rgb};

#[cfg(all(windows, debug_assertions))]
use crate::ui::components::{
    Selector, SelectorKind,
    state::{Invalid, OptionItem, Selection, Validation},
};
#[cfg(all(windows, debug_assertions))]
use aetheris::overlay::DebugTarget;

pub(crate) struct OverlayEditor {
    #[cfg(all(windows, debug_assertions))]
    selector: Entity<Selector>,
    #[cfg(all(windows, debug_assertions))]
    targets: Vec<DebugTarget>,
    #[cfg(all(windows, debug_assertions))]
    refresh_error: Option<String>,
    #[cfg(all(windows, debug_assertions))]
    debug_preview: bool,
    settings: Settings,
    toggle: Entity<Switch>,
    runtime: Runtime,
    error: Option<String>,
    last_status: String,
    preview: Widget,
    _observer: Subscription,
}
impl OverlayEditor {
    pub fn new(cx: &mut Context<Self>) -> Self {
        #[cfg(all(windows, debug_assertions))]
        let selector = {
            let editor = cx.entity().downgrade();
            cx.new(|cx| {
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
        let loaded = Settings::path().and_then(|path| Settings::load(&path));
        let error = loaded.as_ref().err().map(ToString::to_string);
        let settings = loaded.unwrap_or_default();
        let toggle = cx.new(|cx| {
            Switch::new(
                "Widget Twitch Drops",
                settings.drops.enabled,
                SwitchVariant::Card,
                cx,
            )
        });
        let observer = cx.subscribe(&toggle, |this, _, event: &SwitchChanged, cx| {
            let mut config = this.settings.drops.clone();
            config.enabled = event.0;
            this.save(config, cx);
        });
        let runtime = Runtime::start(settings.drops.clone())
            .expect("configuration Drops validée au chargement");
        let mut preview = Widget::default();
        preview.update(&drops::preview(), 0, true);
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(std::time::Duration::from_millis(500))
                    .await;
                if this
                    .update(cx, |this, cx| {
                        let status = this.runtime.status();
                        if status != this.last_status {
                            this.last_status = status;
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
            toggle,
            runtime,
            error,
            last_status: String::new(),
            preview,
            _observer: observer,
            #[cfg(all(windows, debug_assertions))]
            selector,
            #[cfg(all(windows, debug_assertions))]
            targets: Vec::new(),
            #[cfg(all(windows, debug_assertions))]
            refresh_error: None,
            #[cfg(all(windows, debug_assertions))]
            debug_preview: false,
        }
    }
    fn save(&mut self, config: Config, cx: &mut Context<Self>) {
        match Settings::path()
            .and_then(|path| Settings::save_drops(&path, config.clone()))
            .and_then(|settings| self.runtime.configure(config).map(|()| settings))
        {
            Ok(settings) => {
                self.settings = settings;
                self.error = None;
            }
            Err(error) => {
                self.error = Some(format!("Paramètres non sauvegardés : {error}"));
                self.toggle.update(cx, |toggle, cx| {
                    toggle.set_value(self.settings.drops.enabled, cx)
                });
            }
        }
        cx.notify();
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let config = &self.settings.drops;
        let mut content = div()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .child(div().text_3xl().child("Overlay Editor"))
            .child(div().text_color(rgb(theme::TEXT_MUTED)).child(
                "Ajoutez le widget Drops pour consulter les campagnes de visionnage en jeu.",
            ))
            .child(self.toggle.clone())
            .child(div().text_sm().child(self.runtime.status()))
            .child(div().text_sm().child(format!(
                "Position : {:.0} % / {:.0} % · Taille : {:.0} %",
                config.x * 100.0,
                config.y * 100.0,
                config.scale * 100.0
            )));
        let mut controls = div().flex().flex_wrap().gap_2();
        for (id, label, dx, dy, ds) in [
            ("drops-left", "←", -0.05, 0.0, 0.0),
            ("drops-right", "→", 0.05, 0.0, 0.0),
            ("drops-up", "↑", 0.0, -0.05, 0.0),
            ("drops-down", "↓", 0.0, 0.05, 0.0),
            ("drops-smaller", "Réduire", 0.0, 0.0, -0.1),
            ("drops-larger", "Agrandir", 0.0, 0.0, 0.1),
        ] {
            controls = controls.child(Button::new(id, label).element().on_click(cx.listener(
                move |this, _, _, cx| {
                    let mut config = this.settings.drops.clone();
                    config.x = (config.x + dx).clamp(0.0, 1.0);
                    config.y = (config.y + dy).clamp(0.0, 1.0);
                    config.scale = (config.scale + ds).clamp(0.5, 2.0);
                    this.save(config, cx);
                },
            )));
        }
        content = content.child(controls);
        #[cfg(all(windows, debug_assertions))]
        {
            content = content.child(div().text_lg().child("Test sur la fenêtre cible (debug)"));
            content = content.child(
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
                                .on_click(cx.listener(|page, _, _, cx| page.refresh_targets(cx))),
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
            content = content.child(
                Button::new(
                    "drops-debug-preview",
                    if self.debug_preview {
                        "Désactiver la campagne fictive (debug)"
                    } else {
                        "Afficher une campagne fictive dans le widget (debug)"
                    },
                )
                .element()
                .on_click(cx.listener(|page, _, _, cx| {
                    page.debug_preview = !page.debug_preview;
                    page.runtime.set_debug_preview(page.debug_preview);
                    cx.notify();
                })),
            );
        }
        content = content.child(div().text_lg().child("Aperçu dans l’éditeur"));
        let mut preview = div()
            .flex()
            .flex_col()
            .gap_2()
            .p_4()
            .rounded_lg()
            .bg(rgb(theme::PANEL))
            .child(
                Button::new("drops-preview-toggle", "Drops · 1")
                    .element()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview.toggle();
                        cx.notify();
                    })),
            );
        if self.preview.popup_open() {
            if let Some(campaign) = self.preview.selected() {
                preview = preview.child(div().child(campaign.title.clone().unwrap_or_default()));
                if let Some(rewards) = &campaign.rewards {
                    for reward in rewards {
                        preview = preview.child(div().child(format!(
                            "Image d’exemple · {} · {} min de visionnage",
                            reward.name.as_deref().unwrap_or("Récompense inconnue"),
                            reward.required_minutes.unwrap_or(0)
                        )));
                    }
                }
            }
            preview = preview.child(
                Button::new("drops-preview-hide", "Masquer cette campagne (aperçu)")
                    .element()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.preview.update(&Default::default(), 0, true);
                        cx.notify();
                    })),
            );
        }
        if self.preview.campaigns().is_empty() {
            preview = div()
                .p_4()
                .child("Toutes les campagnes fictives sont masquées.")
                .child(
                    Button::new("drops-preview-reset", "Réinitialiser l’aperçu")
                        .element()
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.preview.update(&drops::preview(), 0, true);
                            cx.notify();
                        })),
                );
        }
        content = content.child(preview)
            .child(div().text_sm().text_color(rgb(theme::TEXT_MUTED)).child("Cet aperçu reste dans l’éditeur. Pour afficher le widget sur une autre fenêtre, utilisez les commandes de test debug. Les campagnes réelles doivent être actives, fraîches et non masquées."))
            .when_some(self.error.clone(), |d, error| d.child(div().text_color(rgb(theme::ACCENT)).child(error)));
        ScrollContainer::new("overlay-editor", content).size_full()
    }
}
