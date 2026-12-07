//! Player-facing Data workspace. Catalogue work stays on background executors.
#[cfg(all(test, feature = "ui-tests"))]
#[path = "data_tests.rs"]
mod tests;
use super::{
    game_data::GameDataPage, game_data_definition::DefinitionPresentation,
    game_data_item::ItemPresentation,
};
use crate::ui::{
    components::{
        Button, ButtonVariant, Column, ColumnWidth, Slider, SliderChanged, Table, icons,
        state::SliderState,
        text_input::{ContentChanged, DraftCancelled, Submitted, TextInput},
    },
    theme::{aion2 as theme, tokens as t},
};
use aetheris::game_data::{
    debug_browser::{self as browser, Family},
    explorer::{self, Index, Key, Query, Results, SharedIndex, Sort},
    local::Catalogue,
};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, FontWeight, Render, ScrollHandle, Subscription,
    Task, Window, div, prelude::*, px, rgb,
};
use std::{collections::HashMap, sync::Arc, time::Duration};

mod catalogue_status;
mod components;
mod detail;
mod fiche_layout;
mod home;
mod results;
use components::*;

#[cfg(debug_assertions)]
use crate::ui::components::VirtualList;

#[cfg(debug_assertions)]
use super::game_data_sprite::SpritePresentation;

pub(crate) struct OpenData;
#[derive(Clone, Copy, PartialEq, Eq)]
enum View {
    Home,
    Results,
    Detail(Key),
    Changes,
    #[cfg(debug_assertions)]
    Coverage,
    Recovery,
}
#[derive(Clone)]
struct Location {
    view: View,
    query: Query,
    scroll: ScrollHandle,
    tab: String,
    level: i64,
    results: Results,
    thumbnails: HashMap<Key, Arc<gpui::Image>>,
    generation: u64,
    relation_page: usize,
    related_tab: String,
    #[cfg(debug_assertions)]
    technical_open: bool,
    #[cfg(debug_assertions)]
    coverage_viewport: VirtualList,
}

pub(crate) struct DataPage {
    recovery: Entity<GameDataPage>,
    source: Option<Catalogue>,
    index: Option<SharedIndex>,
    location: Location,
    back: Vec<Location>,
    forward: Vec<Location>,
    input: Entity<TextInput>,
    title_input: Entity<TextInput>,
    _subscriptions: Vec<Subscription>,
    results: Results,
    suggestions: Results,
    pub(crate) suggestions_open: bool,
    title_busy: bool,
    busy: bool,
    index_busy: bool,
    detail_busy: bool,
    error: Option<String>,
    generation: u64,
    search_token: u64,
    title_token: u64,
    detail_token: u64,
    index_task: Option<Task<()>>,
    search_task: Option<Task<()>>,
    title_task: Option<Task<()>>,
    detail_task: Option<Task<()>>,
    relation_task: Option<Task<()>>,
    relation_busy: bool,
    item: Option<ItemPresentation>,
    #[cfg(debug_assertions)]
    sprite: Option<SpritePresentation>,
    #[cfg(debug_assertions)]
    sprite_download_busy: bool,
    definition: Option<DefinitionPresentation>,
    detail: Option<explorer::Detail>,
    slider: Entity<Slider>,
    english: bool,
    change_filter: Option<String>,
    change_family: Option<Family>,
    change_page: usize,
    #[cfg(all(test, feature = "ui-tests", debug_assertions))]
    coverage_rendered: std::rc::Rc<std::cell::Cell<usize>>,
}
impl EventEmitter<OpenData> for DataPage {}
impl DataPage {
    pub(crate) fn new(recovery: Entity<GameDataPage>, cx: &mut Context<Self>) -> Self {
        let input =
            cx.new(|cx| TextInput::search("Rechercher un nom anglais, localisé ou un ID…", cx));
        let title_input = cx.new(|cx| TextInput::text("Rechercher dans Data…", cx).compact());
        let slider = cx.new(|cx| {
            Slider::new("Niveau", slider_state(vec![0., 1.], 0), cx)
                .expect("valid initial levels")
                .compact()
                .hide_value()
        });
        let subscriptions = vec![
            cx.subscribe(&input, |page, input, _: &ContentChanged, cx| {
                page.location.query.text = input.read(cx).content.to_string();
                page.location.query.page = 0;
                if page.location.view != View::Results {
                    page.visit(View::Results, cx);
                } else {
                    page.search(cx);
                }
            }),
            cx.subscribe(&input, |page, _, _: &Submitted, cx| page.search(cx)),
            cx.subscribe(&input, |page, input, _: &DraftCancelled, cx| {
                page.location.query.text = input.read(cx).content.to_string();
                page.location.query.page = 0;
                page.search(cx);
            }),
            cx.subscribe(&title_input, |page, _, _: &ContentChanged, cx| {
                page.suggest(cx)
            }),
            cx.subscribe(&title_input, |page, _, _: &Submitted, cx| {
                page.title_results(cx)
            }),
            cx.subscribe(&title_input, |page, _, _: &DraftCancelled, cx| {
                page.title_token += 1;
                page.title_task = None;
                page.title_busy = false;
                page.suggestions_open = false;
                cx.notify();
            }),
            cx.subscribe(&slider, |page, _, event: &SliderChanged, cx| {
                page.location.level = event.0 as i64;
                if let Some(item) = &mut page.item {
                    item.enchant_level = page.location.level;
                }
                if let Some(definition) = &mut page.definition {
                    definition.level = page.location.level;
                    definition.remeasure();
                }
                cx.notify();
            }),
        ];
        Self {
            recovery,
            source: None,
            index: None,
            location: Location {
                view: View::Home,
                query: Query::default(),
                scroll: ScrollHandle::new(),
                tab: "Relations".into(),
                related_tab: String::new(),
                #[cfg(debug_assertions)]
                technical_open: false,
                #[cfg(debug_assertions)]
                coverage_viewport: VirtualList::with_estimated_height(0, 46., cx).gap(0.),
                level: 0,
                results: Results::default(),
                thumbnails: HashMap::new(),
                generation: 0,
                relation_page: 0,
            },
            back: vec![],
            forward: vec![],
            input,
            title_input,
            _subscriptions: subscriptions,
            results: Results::default(),
            suggestions: Results::default(),
            suggestions_open: false,
            title_busy: false,
            busy: false,
            index_busy: false,
            detail_busy: false,
            error: None,
            generation: 0,
            search_token: 0,
            title_token: 0,
            detail_token: 0,
            index_task: None,
            search_task: None,
            title_task: None,
            detail_task: None,
            relation_task: None,
            relation_busy: false,
            item: None,
            #[cfg(debug_assertions)]
            sprite: None,
            #[cfg(debug_assertions)]
            sprite_download_busy: false,
            definition: None,
            detail: None,
            slider,
            english: false,
            change_filter: None,
            change_family: None,
            change_page: 0,
            #[cfg(all(test, feature = "ui-tests", debug_assertions))]
            coverage_rendered: Default::default(),
        }
    }
    pub(crate) fn title_input(&self) -> Entity<TextInput> {
        self.title_input.clone()
    }
    pub(crate) fn dismiss_suggestions(&mut self, cx: &mut Context<Self>) {
        self.suggestions_open = false;
        cx.notify();
    }
    pub(crate) fn set_source(&mut self, source: Option<Catalogue>, cx: &mut Context<Self>) {
        if self.source == source {
            return;
        }
        let same_bytes = self
            .source
            .as_ref()
            .zip(source.as_ref())
            .is_some_and(|(a, b)| a.path == b.path && a.sha256 == b.sha256);
        let first_catalogue = self.source.is_none() && source.is_some();
        self.source = source;
        if first_catalogue && self.location.view == View::Recovery {
            self.location.view = View::Home;
        }
        if same_bytes {
            cx.notify();
            return;
        }
        self.generation += 1;
        self.search_token += 1;
        self.detail_token += 1;
        self.title_token += 1;
        self.index = None;
        #[cfg(debug_assertions)]
        self.location.coverage_viewport.set_count(0, cx);
        self.location.thumbnails.clear();
        self.results = Results::default();
        self.location.results = Results::default();
        self.location.generation = u64::MAX;
        self.suggestions = Results::default();
        self.item = None;
        #[cfg(debug_assertions)]
        {
            self.sprite = None;
        }
        self.definition = None;
        self.detail = None;
        self.search_task = None;
        self.detail_task = None;
        self.relation_task = None;
        self.relation_busy = false;
        self.title_task = None;
        self.index_task = None;
        self.busy = false;
        self.detail_busy = false;
        self.title_busy = false;
        self.suggestions_open = false;
        self.error = None;
        let Some(source) = &self.source else {
            self.index_busy = false;
            cx.notify();
            return;
        };
        let path = source.path.clone();
        let generation = self.generation;
        self.index_busy = true;
        self.index_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    Index::load(&path).map(Arc::new).map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.generation != generation {
                    return;
                }
                page.index_busy = false;
                match result {
                    Ok(index) => {
                        page.index = Some(index);
                        if matches!(page.location.view, View::Detail(_)) {
                            page.load_detail(cx);
                        } else if page.location.view == View::Results {
                            page.search(cx);
                        }
                    }
                    Err(error) => {
                        page.error = Some(format!("Lecture du catalogue impossible : {error}"))
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn visit(&mut self, view: View, cx: &mut Context<Self>) {
        if self.location.view != view {
            self.back.push(self.location.clone());
            self.forward.clear();
            self.location.view = view;
            #[cfg(debug_assertions)]
            {
                self.location.technical_open = false;
                if view == View::Coverage {
                    self.location.coverage_viewport =
                        VirtualList::with_estimated_height(0, 46., cx).gap(0.);
                }
            }
            self.location.scroll = ScrollHandle::new();
            self.location.tab = match view {
                View::Detail(key) => self.fiche_layout(key).primary[0].title.into(),
                _ => "Relations".into(),
            };
            self.location.related_tab = match view {
                View::Detail(key) => self
                    .fiche_layout(key)
                    .related
                    .first()
                    .map(|t| t.title)
                    .unwrap_or("")
                    .into(),
                _ => String::new(),
            };
            self.location.level = 0;
            self.location.relation_page = 0;
        }
        if self.index.is_some() {
            self.error = None;
        }
        self.detail_token += 1;
        self.detail_task = None;
        if matches!(view, View::Detail(_)) {
            self.load_detail(cx);
        } else if view == View::Results {
            self.search(cx);
        }
        cx.notify();
    }
    fn history(&mut self, forward: bool, cx: &mut Context<Self>) {
        let target = if forward {
            self.forward.pop()
        } else {
            self.back.pop()
        };
        if let Some(target) = target {
            if forward {
                self.back.push(self.location.clone());
            } else {
                self.forward.push(self.location.clone());
            }
            self.location = target;
            self.error = None;
            self.detail_token += 1;
            self.search_token += 1;
            let value = self.location.query.text.clone();
            self.input
                .update(cx, |input, cx| input.reset(value, cx).expect("free text"));
            if matches!(self.location.view, View::Detail(_)) {
                self.load_detail(cx);
            } else if self.location.view == View::Results {
                if self.location.generation == self.generation {
                    self.results = self.location.results.clone();
                    self.busy = false;
                } else {
                    self.search(cx);
                }
            }
        }
        cx.notify();
    }
    fn fiche_layout(&self, key: Key) -> fiche_layout::Layout {
        if key.family == Family::Items
            && self
                .index
                .as_ref()
                .and_then(|i| i.find(key))
                .and_then(|r| r.kind.as_deref())
                .is_some_and(|kind| matches!(kind, "RewardBox" | "KinaBox"))
        {
            fiche_layout::chest()
        } else {
            fiche_layout::layout(key.family)
        }
    }
    fn category(&mut self, family: Family, cx: &mut Context<Self>) {
        self.visit(View::Results, cx);
        self.location.query = Query {
            family: Some(family),
            ..Query::default()
        };
        self.input.update(cx, |input, cx| {
            input.reset(String::new(), cx).expect("free text")
        });
        self.search(cx);
    }
    fn browse_category(&mut self, category: explorer::BrowseCategory, cx: &mut Context<Self>) {
        self.visit(View::Results, cx);
        self.location.query = Query {
            category: Some(category),
            ..Query::default()
        };
        self.input.update(cx, |input, cx| {
            input.reset(String::new(), cx).expect("free text")
        });
        self.search(cx);
    }
    fn search(&mut self, cx: &mut Context<Self>) {
        self.search_token += 1;
        let token = self.search_token;
        let generation = self.generation;
        self.search_task = None;
        self.results = Results::default();
        self.location.results = Results::default();
        self.location.thumbnails.clear();
        self.location.generation = u64::MAX;
        self.busy = false;
        let Some(index) = self.index.clone() else {
            cx.notify();
            return;
        };
        let mut query = self.location.query.clone();
        query.player_only = true;
        if !query.text.trim().is_empty() && !explorer::valid_query(&query.text) {
            cx.notify();
            return;
        }
        self.busy = true;
        self.error = None;
        let path = self.source.as_ref().map(|s| s.path.clone());
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let result = cx
                .background_spawn(async move {
                    let results = index.search(&query, explorer::PAGE_SIZE);
                    let keys = results
                        .entries
                        .iter()
                        .map(|&i| index.records[i].key)
                        .collect::<Vec<_>>();
                    let thumbnails = path
                        .as_deref()
                        .and_then(|path| explorer::thumbnails(path, &keys).ok())
                        .unwrap_or_default();
                    (results, thumbnails)
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.search_token == token && page.generation == generation {
                    let (results, thumbnails) = result;
                    page.results = results;
                    page.location.thumbnails = thumbnails
                        .into_iter()
                        .map(|t| {
                            (
                                t.key,
                                Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::Png, t.png)),
                            )
                        })
                        .collect();
                    page.location.results = page.results.clone();
                    page.location.generation = generation;
                    page.busy = false;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
    fn suggest(&mut self, cx: &mut Context<Self>) {
        self.title_token += 1;
        let token = self.title_token;
        let generation = self.generation;
        self.title_task = None;
        self.suggestions = Results::default();
        self.title_busy = false;
        let text = self.title_input.read(cx).content.to_string();
        self.suggestions_open = !text.trim().is_empty();
        let Some(index) = self.index.clone() else {
            cx.notify();
            return;
        };
        if !explorer::valid_query(&text) {
            cx.notify();
            return;
        }
        self.title_busy = true;
        self.title_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(120))
                .await;
            let result = cx
                .background_spawn(async move {
                    index.search(
                        &Query {
                            text,
                            player_only: true,
                            ..Query::default()
                        },
                        6,
                    )
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.title_token == token && page.generation == generation {
                    page.suggestions = result;
                    page.title_busy = false;
                    cx.notify();
                }
            });
        }));
        cx.notify();
    }
    fn title_results(&mut self, cx: &mut Context<Self>) {
        let text = self.title_input.read(cx).content.to_string();
        self.visit(View::Results, cx);
        self.location.query = Query {
            text: text.clone(),
            ..Query::default()
        };
        self.input
            .update(cx, |input, cx| input.reset(text, cx).expect("free text"));
        self.suggestions_open = false;
        self.search(cx);
        cx.emit(OpenData);
    }
    fn open(&mut self, key: Key, cx: &mut Context<Self>) {
        if self.index.as_ref().is_none_or(|i| i.find(key).is_none()) {
            self.error = Some("Cette référence n’est pas résolue dans le catalogue actif.".into());
            cx.notify();
            return;
        }
        self.suggestions_open = false;
        self.visit(View::Detail(key), cx);
    }
    fn load_detail(&mut self, cx: &mut Context<Self>) {
        self.detail_token += 1;
        let token = self.detail_token;
        let generation = self.generation;
        self.detail = None;
        self.relation_task = None;
        self.relation_busy = false;
        self.item = None;
        #[cfg(debug_assertions)]
        {
            self.sprite = None;
        }
        self.definition = None;
        self.detail_busy = false;
        let View::Detail(key) = self.location.view else {
            return;
        };
        let Some(source) = &self.source else {
            return;
        };
        let path = source.path.clone();
        self.detail_busy = true;
        self.detail_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(
                    async move { explorer::detail(&path, key).map_err(|e| e.to_string()) },
                )
                .await;
            let _ = this.update(cx, |page, cx| {
                if token != page.detail_token || generation != page.generation {
                    return;
                }
                page.detail_busy = false;
                match result {
                    Err(error) => {
                        page.error = Some(format!("Lecture de la fiche impossible : {error}"))
                    }
                    Ok(mut detail) => {
                        let mut levels = detail
                            .item
                            .as_ref()
                            .map(|i| {
                                std::iter::once(0.)
                                    .chain(i.enchantments.iter().map(|e| e.level as f64))
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_else(|| {
                                detail
                                    .definition
                                    .as_ref()
                                    .map(|d| d.levels.iter().map(|l| l.level as f64).collect())
                                    .unwrap_or_default()
                            });
                        levels.sort_by(f64::total_cmp);
                        levels.dedup();
                        let enabled = levels.len() > 1;
                        let state = slider_state(levels, page.location.level);
                        page.location.level = state.value as i64;
                        page.slider.update(cx, |slider, cx| {
                            slider
                                .configure(state, cx)
                                .expect("validated catalogue levels");
                            slider.set_disabled(!enabled, cx);
                        });
                        page.item = detail.item.take().map(|data| {
                            let mut item = ItemPresentation::new(data);
                            item.enchant_level = page.location.level;
                            item
                        });
                        page.definition = detail.definition.take().map(|data| {
                            let mut definition = DefinitionPresentation::new(data, cx);
                            definition.level = page.location.level;
                            definition
                        });
                        #[cfg(debug_assertions)]
                        {
                            page.sprite = detail
                                .sprite
                                .take()
                                .map(|data| SpritePresentation::new(data, cx));
                        }
                        page.detail = Some(detail);
                        if page.location.relation_page > 0
                            && matches!(
                                page.location.related_tab.as_str(),
                                "Obtention" | "Utilisations"
                            )
                        {
                            page.load_item_relations(
                                page.location.related_tab == "Utilisations",
                                cx,
                            );
                        }
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    fn load_item_relations(&mut self, uses: bool, cx: &mut Context<Self>) {
        let View::Detail(key) = self.location.view else {
            return;
        };
        if key.family != Family::Items {
            return;
        }
        let Some(source) = &self.source else {
            return;
        };
        let path = source.path.clone();
        let token = self.detail_token;
        let generation = self.generation;
        let page_index = self.location.relation_page;
        self.relation_busy = true;
        self.relation_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    browser::item_relations(
                        &path,
                        key.id,
                        uses,
                        page_index * browser::RELATION_PAGE_SIZE,
                    )
                    .map_err(|e| e.to_string())
                })
                .await;
            let _ = this.update(cx, |page, cx| {
                if page.detail_token != token
                    || page.generation != generation
                    || page.location.relation_page != page_index
                {
                    return;
                }
                page.relation_busy = false;
                match result {
                    Ok(result) => {
                        if let Some(detail) = &mut page.detail {
                            if uses {
                                detail.uses = Some(result);
                            } else {
                                detail.obtaining = Some(result);
                            }
                        }
                    }
                    Err(error) => {
                        page.error = Some(format!("Lecture des relations impossible : {error}"))
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }
    pub(crate) fn suggestions(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_1();
        if self.source.is_none() {
            content = content.child("Aucun catalogue local disponible.");
        } else if self.index_busy || self.title_busy {
            content = content.child("Recherche en cours…");
        } else if !explorer::valid_query(&self.title_input.read(cx).content) {
            content = content.child("Saisissez trois caractères ou un ID exact.");
        } else if self.suggestions.total == 0 {
            content = content.child("Aucun résultat.");
        }
        if let Some(index) = &self.index {
            for &i in &self.suggestions.entries {
                let record = &index.records[i];
                let key = record.key;
                content = content.child(
                    Button::new(
                        format!("data-suggestion-{i}"),
                        format!(
                            "{} · {} · #{}",
                            record.name,
                            explorer::label(key.family),
                            key.id
                        ),
                    )
                    .element()
                    .justify_start()
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.open(key, cx);
                        cx.emit(OpenData);
                    })),
                );
            }
        }
        content
            .child(
                Button::new(
                    "data-all-results",
                    format!("Voir tous les résultats ({})", self.suggestions.total),
                )
                .element()
                .on_click(cx.listener(|page, _, _, cx| page.title_results(cx))),
            )
            .id("data-title-suggestions")
            .absolute()
            .top(px(t::TOKEN_COMPONENTS_LAYOUT_TITLE_BAR_HEIGHT))
            .right(px(220.))
            .w(px(520.))
            .max_w_full()
            .p_3()
            .bg(rgb(theme::PANEL))
            .border_1()
            .border_color(rgb(theme::BORDER))
            .rounded_md()
            .shadow_lg()
            .occlude()
            .on_mouse_down_out(cx.listener(|page, _, _, cx| page.dismiss_suggestions(cx)))
            .into_any_element()
    }
}

impl Render for DataPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let mut root = div().flex().flex_col().size_full().min_h_0();
        if self.location.view != View::Home && self.source.is_some() {
            root = root.child(self.toolbar(cx));
        }
        if self.location.view == View::Recovery {
            return root.child(self.recovery.clone()).into_any_element();
        }
        if let Some(error) = &self.error {
            root = root.child(message("Erreur", error)).child(
                Button::new("data-retry", "Réessayer")
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| {
                        let source = page.source.take();
                        page.set_source(source, cx);
                    })),
            );
        }
        if self.source.is_none() {
            return root.child(self.recovery.clone()).into_any_element();
        }
        if self.index_busy {
            root = root.child(message(
                "Chargement du catalogue…",
                "Préparation de la recherche locale en arrière-plan.",
            ));
        }
        if self.location.view != View::Home
            && self.index.as_ref().is_some_and(|index| {
                index
                    .coverage
                    .iter()
                    .any(|c| matches!(c.state.as_str(), "partial" | "failed" | "uninterpreted"))
            })
        {
            let notice = div()
                .flex()
                .items_center()
                .gap_3()
                .px_4()
                .py_2()
                .text_xs()
                .text_color(rgb(theme::WARNING))
                .child("Certaines données sont partielles ou non interprétées.");
            #[cfg(debug_assertions)]
            let notice = notice.child(
                Button::new("data-show-coverage", "Voir la couverture")
                    .size(theme::ControlSize::Small)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| page.visit(View::Coverage, cx))),
            );
            root = root.child(notice);
        }
        let body = match self.location.view {
            View::Home => self.home(cx),
            View::Results => self.results(cx),
            View::Detail(key) => self.detail(key, cx),
            View::Changes => self.changes(cx),
            #[cfg(debug_assertions)]
            View::Coverage => self.coverage(cx),
            View::Recovery => unreachable!(),
        };
        let manages_scroll = matches!(self.location.view, View::Detail(_));
        #[cfg(debug_assertions)]
        let manages_scroll = manages_scroll || self.location.view == View::Coverage;
        if manages_scroll {
            root.child(body).into_any_element()
        } else {
            root.child(
                div()
                    .id("data-page-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.location.scroll)
                    .child(body),
            )
            .into_any_element()
        }
    }
}
