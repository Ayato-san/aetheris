//! Production lifecycle controls; all catalogue I/O belongs to the local service.
use crate::ui::{
    components::Button,
    theme::{BORDER, PANEL, TEXT_MUTED, WARNING},
};
use aetheris::game_data::{
    local::{self, Command, Service, Snapshot},
    reader::Phase,
};
use gpui::{Context, PathPromptOptions, Render, Window, div, prelude::*, rgb};
use std::time::Duration;

pub(crate) struct GameDataPage {
    service: Option<Service>,
    pub(crate) state: Snapshot,
}
impl GameDataPage {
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
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(200))
                    .await;
                if this
                    .update(cx, |page, cx| {
                        if let Some(service) = &page.service {
                            let next = service.snapshot();
                            if next.revision != page.state.revision {
                                page.state = next;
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
        Self { service, state }
    }
    pub(crate) fn service(&self) -> Option<Service> {
        self.service.clone()
    }
    pub(crate) fn send(&self, command: Command) {
        if let Some(s) = &self.service {
            s.send(command);
        }
    }
    fn choose(&mut self, kind: u8, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: kind == 1,
            directories: kind != 1,
            multiple: false,
            prompt: Some(
                match kind {
                    1 => "Choisir le profil local de lecture",
                    2 => "Choisir un dossier de ressources signées",
                    _ => "Choisir le dossier du jeu",
                }
                .into(),
            ),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(mut paths))) = receiver.await
                && let Some(path) = paths.pop()
            {
                let _ = this.update(cx, |page, _| {
                    page.send(match kind {
                        1 => Command::Profile(path),
                        2 => Command::ImportResources(path),
                        _ => Command::Add(path),
                    })
                });
            }
        })
        .detach();
    }
}
impl Render for GameDataPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let s = &self.state;
        div().id("game-data-page").flex().flex_col().size_full().min_h_0().p_8().gap_4().overflow_y_scroll()
            .child(div().text_2xl().child("Données du jeu"))
            .child(div().text_sm().text_color(rgb(TEXT_MUTED)).child("Choisissez une installation, puis autorisez sa lecture. Le traitement reste local et conserve le dernier catalogue valide."))
            .child(div().flex().flex_wrap().gap_2()
                .child(Button::new("catalogue-discover","Rechercher les installations").element().on_click(cx.listener(|p,_,_,_|p.send(Command::Discover))))
                .child(Button::new("catalogue-add","Choisir un dossier…").element().on_click(cx.listener(|p,_,_,cx|p.choose(0,cx)))))
            .children(s.installations.iter().map(|i| {
                let id=i.id.clone();
                Button::new(format!("installation-{}",i.id),format!("{}{} · {}",if s.selected.as_ref()==Some(&i.id){"✓ "}else{""},i.root.display(),i.client.as_ref().map(|c|format!("{} / {}",c.version,c.region)).unwrap_or_else(||"Client à identifier".into())))
                    .selected(s.selected.as_ref()==Some(&i.id)).element().on_click(cx.listener(move |p,_,_,_| p.send(Command::Select(id.clone()))))
            }))
            .when(s.selected.is_some(),|d|d.child(div().flex().flex_wrap().gap_2()
                .child(Button::new("catalogue-profile","Configurer la lecture…").element().on_click(cx.listener(|p,_,_,cx|p.choose(1,cx))))
                .child(Button::new("catalogue-accept","Extraire les données").disabled(s.busy).element().on_click(cx.listener(|p,_,_,_|p.send(Command::Accept))))
                .child(Button::new("catalogue-defer","Plus tard").element().on_click(cx.listener(|p,_,_,_|p.send(Command::Defer))))
                .child(Button::new("catalogue-cancel","Annuler le traitement").disabled(!s.busy).element().on_click(cx.listener(|p,_,_,_|p.send(Command::Cancel))))))
            .child(div().p_4().rounded_md().bg(rgb(PANEL)).border_1().border_color(rgb(BORDER)).flex().flex_col().gap_2()
                .child(s.message.clone())
                .when_some(s.active.as_ref(),|d,c|d.child(div().text_sm().text_color(rgb(if c.stale {WARNING}else{TEXT_MUTED})).child(c.notice())))
                .when_some(s.progress.as_ref(),|d,p| d.child(div().text_sm().child(format!("{} · {} / {}",phase(p.phase),p.completed,p.total))))
                .when_some(s.failure.as_ref(),|d,f|d.child(div().text_sm().text_color(rgb(WARNING)).child(format!("{} {}",f.kind.label(),f.detail)))))
            .child(div().text_sm().text_color(rgb(TEXT_MUTED)).child(if s.network_updates {"Mises à jour des ressources autorisées. Aucun fichier du jeu ni rapport n’est envoyé."}else{"Mode hors ligne. La préparation des ressources est indépendante de l’autorisation d’extraction."}))
            .when(s.selected.is_some(),|d|d.child(div().flex().flex_wrap().gap_2()
                .child(Button::new("catalogue-resources","Autoriser et rechercher les ressources").element().on_click(cx.listener(|p,_,_,_|p.send(Command::Resources))))
                .child(Button::new("catalogue-import","Importer des ressources signées…").element().on_click(cx.listener(|p,_,_,cx|p.choose(2,cx))))
                .child(Button::new("catalogue-offline","Passer hors ligne").element().on_click(cx.listener(|p,_,_,_|p.send(Command::Offline))))))
            .when_some(s.report.as_ref(),|d,path|d.child(div().flex().flex_col().gap_2()
                .child(Button::new("catalogue-report","Lire le rapport local").element().on_click(cx.listener(|p,_,_,_|p.send(Command::Report)))))
                .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(path.display().to_string())))
            .when_some(s.report_text.as_ref(),|d,text|d.child(div().text_xs().child(text.lines().take(120).collect::<Vec<_>>().join("\n"))))
    }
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
        Phase::Download => "Préparation des ressources",
        Phase::Complete => "Terminé",
    }
}
