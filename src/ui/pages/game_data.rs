//! Production lifecycle controls; all catalogue I/O belongs to the local service.
use crate::ui::{
    components::{Button, ButtonVariant, ScrollContainer, icons},
    theme::{
        aion2 as theme,
        aion2::{PANEL, PANEL_MUTED, TEXT_MUTED, WARNING},
    },
};
use aetheris::game_data::{
    local::{self, Command, SelectionKind, SelectionState, Service, Snapshot},
    reader::Phase,
};
use gpui::{
    AnyElement, Context, FontWeight, PathPromptOptions, Render, Window, div, prelude::*, px, rgb,
};
use std::{path::PathBuf, time::Duration};

struct SelectionNotice {
    kind: SelectionKind,
    message: String,
    error: bool,
}

pub(crate) struct GameDataPage {
    service: Option<Service>,
    pub(crate) state: Snapshot,
    progress_elapsed_seconds: u64,
    picking: bool,
    awaiting: Option<(SelectionKind, PathBuf)>,
    notice: Option<SelectionNotice>,
}
impl GameDataPage {
    #[cfg(all(test, feature = "ui-tests"))]
    pub(super) fn idle() -> Self {
        Self {
            service: None,
            state: Snapshot::default(),
            progress_elapsed_seconds: 0,
            picking: false,
            awaiting: None,
            notice: None,
        }
    }
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let result = local::directory().and_then(|path| Ok(Service::start(path)?));
        let (service, state) = match result {
            Ok(service) => {
                let state = service.snapshot();
                (Some(service), state)
            }
            Err(error) => (
                None,
                Snapshot {
                    message: format!("Gestionnaire indisponible : {error}"),
                    ..Snapshot::default()
                },
            ),
        };
        Self::observing(service, state, cx)
    }
    fn observing(service: Option<Service>, state: Snapshot, cx: &mut Context<Self>) -> Self {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if this
                    .update(cx, |page, cx| {
                        if let Some(service) = &page.service {
                            let next = service.snapshot();
                            let elapsed = next
                                .progress_started_at
                                .map(|started| started.elapsed().as_secs())
                                .unwrap_or(0);
                            if next.revision != page.state.revision
                                || elapsed != page.progress_elapsed_seconds
                            {
                                page.selection_update(&next);
                                page.state = next;
                                page.progress_elapsed_seconds = elapsed;
                                cx.notify();
                            }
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
            service,
            state,
            progress_elapsed_seconds: 0,
            picking: false,
            awaiting: None,
            notice: None,
        }
    }
    pub(crate) fn service(&self) -> Option<Service> {
        self.service.clone()
    }
    pub(crate) fn send(&self, command: Command) {
        if let Some(s) = &self.service {
            s.send(command);
        }
    }
    fn selection_update(&mut self, snapshot: &Snapshot) {
        let Some((kind, path)) = &self.awaiting else {
            return;
        };
        let Some(feedback) = &snapshot.selection else {
            return;
        };
        if *kind != feedback.kind || *path != feedback.path {
            return;
        }
        let (message, error) = match &feedback.state {
            SelectionState::Validating => return,
            SelectionState::Applied(path) => {
                (format!("Sélection confirmée : {}", path.display()), false)
            }
            SelectionState::Failed(error) => (
                format!("Sélection impossible pour {} : {error}", path.display()),
                true,
            ),
            SelectionState::Cancelled => (
                "Validation annulée ; la sélection précédente est conservée.".into(),
                false,
            ),
        };
        self.notice = Some(SelectionNotice {
            kind: *kind,
            message,
            error,
        });
        self.awaiting = None;
    }
    fn finish_choice(&mut self, kind: SelectionKind, result: Result<Option<Vec<PathBuf>>, String>) {
        self.picking = false;
        let path = match result {
            Ok(None) => {
                self.notice = Some(SelectionNotice {
                    kind,
                    message: "Sélection annulée ; la sélection précédente est conservée.".into(),
                    error: false,
                });
                return;
            }
            Ok(Some(paths)) if paths.len() == 1 => paths.into_iter().next().unwrap(),
            Ok(Some(_)) => {
                self.notice = Some(SelectionNotice {
                    kind,
                    message: "Le dialogue doit renvoyer un seul chemin. Réessayez.".into(),
                    error: true,
                });
                return;
            }
            Err(error) => {
                self.notice = Some(SelectionNotice {
                    kind,
                    message: format!("Dialogue de sélection impossible : {error}"),
                    error: true,
                });
                return;
            }
        };
        self.notice = Some(SelectionNotice {
            kind,
            message: format!("Vérification en cours : {}", path.display()),
            error: false,
        });
        let command = match kind {
            SelectionKind::Installation => Command::Add(path.clone()),
            SelectionKind::Manifest => Command::Manifest(path.clone()),
        };
        let sent = self
            .service
            .as_ref()
            .ok_or_else(|| {
                "Le gestionnaire de données est indisponible. Relancez Aetheris.".to_owned()
            })
            .and_then(|service| service.try_send(command).map_err(|error| error.to_string()));
        match sent {
            Ok(()) => self.awaiting = Some((kind, path)),
            Err(error) => {
                self.notice = Some(SelectionNotice {
                    kind,
                    message: format!("Sélection impossible pour {} : {error}", path.display()),
                    error: true,
                })
            }
        }
    }
    fn choose(&mut self, kind: SelectionKind, cx: &mut Context<Self>) {
        if self.picking || self.awaiting.is_some() {
            return;
        }
        self.picking = true;
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: kind == SelectionKind::Manifest,
            directories: kind == SelectionKind::Installation,
            multiple: false,
            prompt: Some(
                match kind {
                    SelectionKind::Manifest => "Sélectionner le manifeste",
                    SelectionKind::Installation => "Sélectionner le dossier",
                }
                .into(),
            ),
        });
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = match receiver.await {
                Ok(result) => result.map_err(|error| error.to_string()),
                Err(error) => Err(format!("Le dialogue n’a pas renvoyé de résultat : {error}")),
            };
            // A dropped page has no view left to notify; dialog/service errors
            // are handled by finish_choice while the page is alive.
            let _ = this.update(cx, |page, cx| {
                page.finish_choice(kind, result);
                cx.notify();
            });
        })
        .detach();
    }
}
impl Render for GameDataPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        let selected = s
            .installations
            .iter()
            .find(|i| Some(&i.id) == s.selected.as_ref());
        let pending = |kind| {
            self.awaiting
                .as_ref()
                .filter(|(k, _)| *k == kind)
                .map(|(_, p)| p)
        };
        let selecting = self.picking || self.awaiting.is_some();
        let panel_title = if self.awaiting.is_some() {
            "Vérification de la sélection"
        } else if s.busy && s.progress.is_some() {
            "Extraction en cours"
        } else if s.failure.is_some() {
            "Récupération interrompue"
        } else if selected.is_some() {
            "Installation sélectionnée"
        } else {
            "Sélection des fichiers"
        };
        let mut panel=div().flex().flex_col().w_full().gap_4().p_6().rounded_md().border_1().border_color(rgb(crate::ui::theme::tokens::TOKEN_AION2_PALETTE_BORDER)).bg(rgb(PANEL))
            .child(div().text_lg().font_weight(FontWeight::BOLD).child(panel_title))
            .child(div().text_sm().text_color(rgb(TEXT_MUTED)).child(if s.busy {"Les fichiers sont traités localement. Le dernier catalogue valide reste disponible."}else {"Sélectionnez l’installation du jeu et son manifeste Steam pour autoriser la lecture locale."}));
        panel = panel.child(file_row(
            "Dossier du jeu",
            pending(SelectionKind::Installation)
                .map(|p| p.display().to_string())
                .or_else(|| selected.map(|i| i.root.display().to_string()))
                .unwrap_or_else(|| {
                    "Steam : AION2 → Propriétés → Fichiers installés → Parcourir.".into()
                }),
            if pending(SelectionKind::Installation).is_some() {
                "Vérification en cours"
            } else if selected.is_some() {
                "Sélectionné"
            } else {
                "Non sélectionné"
            },
            selected.is_some(),
            Button::new("catalogue-add", "Sélectionner le dossier")
                .disabled(selecting)
                .element()
                .debug_selector(|| "catalogue-add".into())
                .on_click(cx.listener(|p, _, _, cx| p.choose(SelectionKind::Installation, cx)))
                .into_any_element(),
        ));
        panel = selection_notice(
            panel,
            self.notice
                .as_ref()
                .filter(|n| n.kind == SelectionKind::Installation),
        );
        panel=panel.child(file_row(
            "appmanifest_3393110.acf",
            pending(SelectionKind::Manifest).map(|p|p.display().to_string()).or_else(|| selected.and_then(|i|i.manifest.as_ref()).map(|p|p.display().to_string())).unwrap_or_else(||"Recherché automatiquement dans la bibliothèque Steam. Pour une copie du jeu, sélectionnez le manifeste d’origine.".into()),
            if pending(SelectionKind::Manifest).is_some() {"Vérification en cours"} else if selected.and_then(|i|i.manifest.as_ref()).is_some() {"Sélectionné"}else {"À vérifier"},
            selected.and_then(|i|i.manifest.as_ref()).is_some(),
            Button::new("catalogue-manifest","Sélectionner le fichier").disabled(selecting || selected.is_none()).element().debug_selector(|| "catalogue-manifest".into()).on_click(cx.listener(|p,_,_,cx|p.choose(SelectionKind::Manifest,cx))).into_any_element(),
        ));
        panel = selection_notice(
            panel,
            self.notice
                .as_ref()
                .filter(|n| n.kind == SelectionKind::Manifest),
        );
        if !s.busy {
            panel = panel.child(
                Button::new("catalogue-discover", "Détecter les installations")
                    .element()
                    .on_click(cx.listener(|p, _, _, _| p.send(Command::Discover))),
            );
        }
        for installation in &s.installations {
            let id = installation.id.clone();
            panel = panel.child(
                Button::new(
                    format!("installation-{id}"),
                    format!(
                        "{} · {}",
                        installation.root.display(),
                        installation
                            .client
                            .as_ref()
                            .map(|c| format!("{} / {}", c.version, c.region))
                            .unwrap_or_else(|| "Version à identifier".into())
                    ),
                )
                .selected(s.selected.as_ref() == Some(&id))
                .element()
                .justify_start()
                .on_click(cx.listener(move |p, _, _, _| p.send(Command::Select(id.clone())))),
            );
        }
        if let Some(progress) = &s.progress {
            let fraction = if progress.total > 0 {
                (progress.completed as f32 / progress.total as f32).clamp(0., 1.)
            } else {
                0.
            };
            panel = panel.child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .child(phase(progress.phase))
                            .child(format!("{} / {}", progress.completed, progress.total)),
                    )
                    .child(
                        div()
                            .w_full()
                            .h(px(8.))
                            .rounded_full()
                            .bg(rgb(PANEL_MUTED))
                            .child(
                                div()
                                    .h_full()
                                    .w(gpui::relative(fraction))
                                    .rounded_full()
                                    .bg(rgb(theme::ACCENT)),
                            ),
                    )
                    .when_some(progress.path.as_deref(), |d, path| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(progress_detail(path).to_owned()),
                        )
                    })
                    .when(s.busy, |d| {
                        d.child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(format!(
                            "Sous-étape en cours depuis {} min {:02} s",
                            self.progress_elapsed_seconds / 60,
                            self.progress_elapsed_seconds % 60
                        )))
                    }),
            );
        }
        if !s.message.is_empty() {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(rgb(TEXT_MUTED))
                    .child(s.message.clone()),
            );
        }
        if let Some(failure) = &s.failure {
            panel = panel.child(div().text_sm().text_color(rgb(WARNING)).child(format!(
                "{} · {}",
                failure.kind.label(),
                failure.detail
            )));
        }
        if let Some(catalogue) = &s.active {
            panel = panel.child(
                div()
                    .text_sm()
                    .text_color(rgb(if catalogue.stale {
                        WARNING
                    } else {
                        theme::ACCENT
                    }))
                    .child(catalogue.notice()),
            );
        }
        panel = panel.child(
            div()
                .flex()
                .gap_2()
                .child(
                    Button::new("catalogue-accept", "Lancer l’extraction locale")
                        .variant(ButtonVariant::Primary)
                        .disabled(
                            s.busy || selecting || selected.is_none() || self.service.is_none(),
                        )
                        .element()
                        .flex_1()
                        .on_click(cx.listener(|p, _, _, _| p.send(Command::Accept))),
                )
                .when(s.busy, |d| {
                    d.child(
                        Button::new("catalogue-cancel", "Annuler")
                            .element()
                            .on_click(cx.listener(|p, _, _, _| p.send(Command::Cancel))),
                    )
                })
                .when(!s.busy, |d| {
                    d.child(
                        Button::new("catalogue-defer", "Plus tard")
                            .element()
                            .on_click(cx.listener(|p, _, _, _| p.send(Command::Defer))),
                    )
                }),
        );
        if let Some(path) = &s.report {
            panel = panel
                .child(
                    Button::new("catalogue-report", "Lire le rapport local")
                        .element()
                        .on_click(cx.listener(|p, _, _, _| p.send(Command::Report))),
                )
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(path.display().to_string()),
                );
        }
        if let Some(text) = &s.report_text {
            panel = panel.child(
                div()
                    .text_xs()
                    .child(text.lines().take(120).collect::<Vec<_>>().join("\n")),
            );
        }
        ScrollContainer::new("game-data-recovery",
            div().flex().flex_col().items_center().p_8().gap_6().child(
                div().flex().items_center().justify_center().size(px(64.)).rounded_md().bg(rgb(PANEL_MUTED)).child(icons::CloudDownload::new(px(36.),px(36.),rgb(theme::ACCENT)))
            ).child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child(if s.busy {"Récupération des données du jeu"}else {"Récupérer les données du jeu"}))
            .child(div().text_sm().text_color(rgb(TEXT_MUTED)).child("Les données locales d’Aion 2 permettent la consultation hors ligne, sans personnage connecté."))
            .child(div().w_full().max_w(px(800.)).child(panel))
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child("Les données sont extraites depuis les fichiers locaux du jeu. Aucun catalogue fourni ni transfert vers un serveur."))
        ).size_full().min_h_0()
    }
}
fn selection_notice(panel: gpui::Div, notice: Option<&SelectionNotice>) -> gpui::Div {
    panel.when_some(notice, |panel, notice| {
        panel.child(
            div()
                .debug_selector(|| "catalogue-selection-notice".into())
                .text_sm()
                .text_color(rgb(if notice.error { WARNING } else { TEXT_MUTED }))
                .child(notice.message.clone()),
        )
    })
}
fn file_row(
    title: &str,
    detail: String,
    status: &str,
    ready: bool,
    action: AnyElement,
) -> gpui::Div {
    div()
        .flex()
        .items_center()
        .gap_4()
        .p_4()
        .rounded_md()
        .border_1()
        .border_color(rgb(crate::ui::theme::tokens::TOKEN_AION2_PALETTE_BORDER))
        .bg(rgb(PANEL_MUTED))
        .child(icons::TablesIcon::new(px(24.), px(24.), rgb(TEXT_MUTED)))
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .gap_1()
                .child(div().font_weight(FontWeight::BOLD).child(title.to_owned()))
                .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(detail)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .gap_2()
                .child(
                    div()
                        .text_xs()
                        .text_color(rgb(if ready { theme::SUCCESS } else { WARNING }))
                        .child(status.to_owned()),
                )
                .child(action),
        )
}

fn phase(p: Phase) -> &'static str {
    match p {
        Phase::Inventory => "Vérification des fichiers",
        Phase::Publish => "Publication du catalogue",
        Phase::Mount => "Ouverture des archives",
        Phase::Extract => "Extraction",
        Phase::Images => "Extraction des images",
        Phase::KeySearch => "Recherche du contexte AppVersion",
        Phase::Decrypt => "Lecture protégée",
        Phase::Decode => "Décodage",
        Phase::Normalize => "Construction du catalogue",
        Phase::Complete => "Terminé",
    }
}

fn progress_detail(detail: &str) -> &str {
    match detail {
        "items" => "Écriture des items",
        "skills" => "Écriture des compétences",
        "item and effect relations" => "Relations des items et effets",
        "crafting_quests" => "Recettes et quêtes",
        "achievements" => "Succès",
        "companions" => "Compagnons et apparences",
        "daevanion" => "Plateaux de Daevanion",
        "world" => "Cartes et créatures",
        "changes" => "Détection des changements",
        "coverage" => "Contrôle de la couverture des données",
        "commit" => "Validation de la transaction SQLite",
        "compact" => "Compactage de la base SQLite (VACUUM)",
        "catalogue integrity" => "Contrôle d’intégrité SQLite (integrity_check)",
        "catalogue foreign keys" => "Contrôle des clés étrangères (foreign_key_check)",
        "previous catalogue integrity" => "Contrôle d’intégrité du précédent catalogue",
        "previous catalogue foreign keys" => "Contrôle des clés étrangères du précédent catalogue",
        "summary" => "Comptage des données du catalogue",
        "catalogue publication" => "Publication du fichier du catalogue",
        "catalogue ready" => "Catalogue construit et vérifié",
        _ => detail,
    }
}

#[cfg(all(test, feature = "ui-tests"))]
#[path = "game_data_selection_tests.rs"]
mod selection_tests;

#[cfg(all(test, feature = "ui-tests"))]
#[path = "game_data_tests.rs"]
mod integration_tests;
