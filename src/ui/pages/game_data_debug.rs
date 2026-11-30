//! Development-only, read-only view of the generated game catalogue.
use crate::ui::{
    components::{
        Button, SelectionChanged, Selector, SelectorKind, Slider, SliderChanged, VirtualList,
        VirtualRows,
        state::{OptionItem, Selection, SliderState},
        text_input::{TextInput, ValueChanged},
    },
    theme::{ACCENT, DANGER, PANEL, PANEL_MUTED, TEXT_MUTED},
};
use aetheris::game_data::debug_browser::display_numbers::{Presentation, number};
use aetheris::game_data::{
    self,
    debug_browser::{
        self, Entry, Family, ItemRelation, PAGE_SIZE, RELATION_PAGE_SIZE, ResourceFamily,
    },
};
use gpui::{
    AnyElement, ClipboardItem, Context, Entity, PathPromptOptions, Render, ScrollStrategy,
    Subscription, Task, Window, div, prelude::*, px, rgb,
};
use std::{collections::BTreeSet, path::PathBuf, sync::Arc};

pub(crate) struct GameDataDebugPage {
    item: Option<super::game_data_item::ItemPresentation>,
    sprite: Option<super::game_data_sprite::SpritePresentation>,
    sprite_download_busy: bool,
    sprite_download_status: Option<String>,
    definition: Option<super::game_data_definition::DefinitionPresentation>,
    english: bool,
    relation_uses: bool,
    relation_offset: usize,
    relations: Arc<Vec<ItemRelation>>,
    relation_total: usize,
    relation_counts: [Option<usize>; 2],
    relation_busy: bool,
    relation_error: Option<String>,
    relation_token: u64,
    relation_viewport: VirtualList,
    relation_task: Option<Task<()>>,
    search_task: Option<Task<()>>,
    list_task: Option<Task<()>>,
    detail_task: Option<Task<()>>,
    item_slider: Entity<Slider>,
    _slider_subscription: Subscription,
    path: Option<PathBuf>,
    source_notice: Option<String>,
    family: Family,
    resource_family: ResourceFamily,
    resource_selector: Entity<Selector>,
    _resource_subscription: Subscription,
    search: Entity<TextInput>,
    _search_subscription: Subscription,
    query: String,
    offset: usize,
    total: usize,
    entries: Arc<Vec<Entry>>,
    selected: Option<i64>,
    summary: String,
    summary_en: String,
    locale: String,
    coverage: Vec<String>,
    details: Arc<Vec<String>>,
    detail_rows: Arc<Vec<String>>,
    sections: Vec<(String, usize)>,
    list_viewport: VirtualRows,
    detail_viewport: VirtualRows,
    show_coverage: bool,
    sources: bool,
    busy: bool,
    detail_busy: bool,
    error: Option<String>,
    load_token: u64,
    detail_token: u64,
}
impl GameDataDebugPage {
    pub(crate) fn new(cx: &mut Context<Self>) -> Self {
        let path = game_data::database_path();
        let error = path.as_ref().err().map(ToString::to_string);
        let search = cx.new(|cx| TextInput::text("Nom anglais, nom localisé ou ID", cx));
        let subscription = cx.subscribe(&search, |page, _, _: &ValueChanged, cx| {
            page.apply_search(cx);
        });
        let item_slider = cx.new(|cx| {
            Slider::new(
                "Niveau",
                SliderState {
                    min: 0.,
                    max: 1.,
                    value: 0.,
                    steps: vec![0., 1.],
                    snap: true,
                    keyboard_increment: 1.,
                },
                cx,
            )
            .expect("valid default item slider")
            .compact()
            .hide_value()
        });
        let slider_subscription =
            cx.subscribe(&item_slider, |page, _, change: &SliderChanged, cx| {
                if let Some(item) = page.item.as_mut() {
                    item.enchant_level = change.0 as i64;
                    cx.notify();
                }
                if let Some(definition) = page.definition.as_mut() {
                    definition.level = change.0 as i64;
                    definition.remeasure();
                    cx.notify();
                }
            });
        let resource_family = ResourceFamily::ALL[0];
        let resource_selector = cx.new(|cx| {
            Selector::new(
                SelectorKind::Select,
                "Famille de ressources",
                Selection::new(
                    ResourceFamily::ALL
                        .iter()
                        .map(|f| OptionItem::new(f.key(), f.label()))
                        .collect(),
                    BTreeSet::from([resource_family.key().into()]),
                    1,
                    1,
                )
                .expect("valid resource families"),
                cx,
            )
            .expect("valid resource selector")
        });
        let resource_subscription = cx.subscribe(
            &resource_selector,
            |page, _, change: &SelectionChanged, cx| {
                if let Some(family) = ResourceFamily::ALL
                    .iter()
                    .find(|f| change.0.contains(f.key()))
                    .copied()
                {
                    if page.family == Family::Resources(family) && !page.show_coverage {
                        return;
                    }
                    page.resource_family = family;
                    page.family = Family::Resources(family);
                    page.offset = 0;
                    page.show_coverage = false;
                    page.reload(cx);
                }
            },
        );
        Self {
            resource_family,
            resource_selector,
            _resource_subscription: resource_subscription,
            path: path.ok(),
            source_notice: None,
            item: None,
            sprite: None,
            sprite_download_busy: false,
            sprite_download_status: None,
            definition: None,
            english: false,
            relation_uses: false,
            relation_offset: 0,
            relations: Arc::new(vec![]),
            relation_total: 0,
            relation_counts: [None, None],
            relation_busy: false,
            relation_error: None,
            relation_token: 0,
            relation_viewport: VirtualList::new(0, cx).gap(8.),
            relation_task: None,
            search_task: None,
            list_task: None,
            detail_task: None,
            item_slider,
            _slider_subscription: slider_subscription,
            error,
            family: Family::Items,
            search,
            _search_subscription: subscription,
            query: String::new(),
            offset: 0,
            total: 0,
            entries: Arc::new(vec![]),
            selected: None,
            summary: String::new(),
            summary_en: String::new(),
            locale: "fr-FR".into(),
            coverage: vec![],
            details: Arc::new(vec![]),
            detail_rows: Arc::new(vec![]),
            sections: vec![],
            list_viewport: VirtualRows::default(),
            detail_viewport: VirtualRows::default(),
            show_coverage: false,
            sources: false,
            busy: false,
            detail_busy: false,
            load_token: 0,
            detail_token: 0,
        }
    }
    fn clear_relations(&mut self, cx: &mut Context<Self>) {
        self.relation_token += 1;
        self.relation_task = None;
        self.relations = Arc::new(vec![]);
        self.relation_total = 0;
        self.relation_counts = [None, None];
        self.relation_busy = false;
        self.relation_error = None;
        self.relation_offset = 0;
        self.relation_viewport.set_count(0, cx);
    }
    fn reload_relations(&mut self, cx: &mut Context<Self>) {
        let (Some(path), Some(id)) = (self.path.clone(), self.selected) else {
            return;
        };
        self.relation_token += 1;
        let token = self.relation_token;
        let uses = self.relation_uses;
        let offset = self.relation_offset;
        self.relation_busy = true;
        self.relation_error = None;
        self.relations = Arc::new(vec![]);
        self.relation_viewport.set_count(0, cx);
        cx.notify();
        self.relation_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(
                    async move { debug_browser::item_relations(&path, id, uses, offset) },
                )
                .await;
            this.update(cx, |page, cx| {
                if token != page.relation_token || page.selected != Some(id) {
                    return;
                }
                page.relation_busy = false;
                match result {
                    Ok(result) => {
                        page.relation_total = result.total;
                        page.relation_counts[usize::from(uses)] = Some(result.total);
                        if result.entries.is_empty() && offset > 0 && result.total > 0 {
                            page.relation_offset =
                                (result.total - 1) / RELATION_PAGE_SIZE * RELATION_PAGE_SIZE;
                            page.reload_relations(cx);
                            return;
                        }
                        page.relations = Arc::new(result.entries);
                        page.relation_viewport.set_count(page.relations.len(), cx);
                        page.relation_viewport.remeasure();
                    }
                    Err(error) => page.relation_error = Some(error.to_string()),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    fn relations_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        let entries = self.relations.clone();
        let total = self.relation_total;
        let start = self.relation_offset;
        let end = start + entries.len();
        let english = self.english;
        let locale = if english { "en-US" } else { &self.locale };
        let row_locale = locale.to_owned();
        let uses = self.relation_uses;
        let weak = cx.entity().downgrade();
        let selected = self.selected;
        let title = |uses: bool| {
            let name = match (uses, english) {
                (false, false) => "Obtention",
                (false, true) => "Sources",
                (true, false) => "Utilisations",
                (true, true) => "Uses",
            };
            self.relation_counts[usize::from(uses)]
                .map(|n| format!("{name} ({})", number(locale, n, Presentation::Integer)))
                .unwrap_or_else(|| name.into())
        };
        let tabs = div()
            .flex()
            .gap_2()
            .child(
                Button::new("item-obtaining-tab", title(false))
                    .selected(!uses)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| {
                        if page.relation_uses {
                            page.relation_uses = false;
                            page.relation_offset = 0;
                            page.reload_relations(cx);
                        }
                    })),
            )
            .child(
                Button::new("item-uses-tab", title(true))
                    .selected(uses)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| {
                        if !page.relation_uses {
                            page.relation_uses = true;
                            page.relation_offset = 0;
                            page.reload_relations(cx);
                        }
                    })),
            );
        let count = entries.len();
        let rows = self
            .relation_viewport
            .element("item-relations", move |index, _, _| {
                let r = &entries[index];
                let name = if r.name(english).is_empty() {
                    r.kind_label(english)
                } else {
                    r.name(english)
                };
                let target = r.related_item_id.filter(|id| Some(*id) != selected);
                let weak = weak.clone();
                div()
                    .flex()
                    .flex_col()
                    .p_3()
                    .gap_1()
                    .rounded_md()
                    .bg(rgb(PANEL))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(rgb(TEXT_MUTED))
                                    .child(r.kind_label(english).to_owned()),
                            )
                            .child(div().text_xs().child(r.quantity(&row_locale))),
                    )
                    .when_some(target, |el, id| {
                        el.child(
                            Button::new(("item-related", index), name.to_owned())
                                .element()
                                .on_click(move |_, _, cx| {
                                    weak.update(cx, |page, cx| page.select(id, cx)).ok();
                                }),
                        )
                    })
                    .when(target.is_none(), |el| {
                        el.child(div().text_sm().child(name.to_owned()))
                    })
                    .when_some(r.pool_label(english, &row_locale), |el, label| {
                        el.child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(label))
                    })
                    .when_some(r.allocation(english, &row_locale), |el, label| {
                        el.child(div().text_xs().child(label))
                    })
                    .when(r.shows_probability(), |el| {
                        el.child(
                            div()
                                .text_xs()
                                .text_color(rgb(TEXT_MUTED))
                                .child(r.probability(english, &row_locale)),
                        )
                    })
                    .into_any_element()
            });
        div().flex().flex_col().flex_1().min_w_0().min_h_0().gap_2().p_3()
            .child(tabs)
            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(if english {"Client indications and explicit definitions; availability depends on conditions."}else{"Indications du client et définitions explicites ; disponibilité soumise aux conditions."}))
            .when(self.relation_busy,|el|el.child(if english {"Loading…"}else{"Chargement…"}))
            .when_some(self.relation_error.as_ref(),|el,error|el.child(div().text_xs().text_color(rgb(DANGER)).child(error.clone())))
            .when(count==0 && !self.relation_busy && self.relation_error.is_none(),|el|el.child(if uses {if english {"No recorded use"}else{"Aucune utilisation répertoriée"}}else if english {"No recorded source"}else{"Aucune source répertoriée"}))
            .child(rows.min_h_0())
            .child(div().flex().items_center().justify_between().gap_2()
                .child(Button::new("item-relations-previous","←").disabled(start==0 || self.relation_busy).element().on_click(cx.listener(|page,_,_,cx|{page.relation_offset=page.relation_offset.saturating_sub(RELATION_PAGE_SIZE);page.reload_relations(cx);})))
                .child(div().text_xs().child(if count==0 {format!("0 / {}",number(locale,total,Presentation::Integer))}else{format!("{}–{} / {}",number(locale,start+1,Presentation::Integer),number(locale,end,Presentation::Integer),number(locale,total,Presentation::Integer))}))
                .child(Button::new("item-relations-next","→").disabled(end>=total || self.relation_busy).element().on_click(cx.listener(|page,_,_,cx|{page.relation_offset+=RELATION_PAGE_SIZE;page.reload_relations(cx);}))))
            .into_any_element()
    }
    pub(crate) fn set_source(
        &mut self,
        path: Option<PathBuf>,
        notice: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.source_notice = notice;
        if self.path != path {
            self.path = path;
            self.load_token += 1;
            self.detail_token += 1;
            self.entries = Arc::new(vec![]);
            self.selected = None;
            self.item = None;
            self.definition = None;
            self.sprite = None;
            self.clear_relations(cx);
            if self.path.is_some() {
                self.reload(cx);
            }
        }
        cx.notify();
    }
    pub(crate) fn activate(&mut self, cx: &mut Context<Self>) {
        // Returning to this page must preserve the selected record and its level.
        // The refresh button explicitly reloads the catalogue when needed.
        if self.load_token == 0 {
            self.reload(cx);
        }
    }
    fn apply_search(&mut self, cx: &mut Context<Self>) {
        let query = self.search.read(cx).content.to_string();
        if query == self.query {
            return;
        }
        self.query = query;
        self.offset = 0;
        // Invalidate the preceding query immediately, including during debounce.
        // Its first result must not select an unrelated record while typing.
        self.load_token += 1;
        self.detail_token += 1;
        self.list_task = None;
        self.detail_task = None;
        let token = self.load_token;
        self.search_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(180))
                .await;
            this.update(cx, |page, cx| {
                if token == page.load_token {
                    page.reload(cx);
                }
            })
            .ok();
        }));
    }
    fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.load_token += 1;
        self.detail_token += 1;
        self.detail_task = None;
        self.clear_relations(cx);
        let token = self.load_token;
        let (family, query, offset) = (self.family, self.query.clone(), self.offset);
        self.busy = true;
        self.detail_busy = false;
        self.error = None;
        self.selected = None;
        self.item = None;
        self.sprite = None;
        self.sprite_download_status = None;
        self.relation_offset = 0;
        self.definition = None;
        self.entries = Arc::new(vec![]);
        self.total = 0;
        self.summary.clear();
        self.coverage.clear();
        self.details = Arc::new(vec![]);
        self.detail_rows = Arc::new(vec![]);
        self.sections.clear();
        cx.notify();
        self.list_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move { debug_browser::list(&path, family, &query, offset) })
                .await;
            this.update(cx, |page, cx| {
                if token != page.load_token {
                    return;
                }
                page.busy = false;
                match result {
                    Ok(list) => {
                        page.summary = list.summary;
                        page.summary_en = list.summary_en;
                        page.locale = list.locale;
                        page.total = list.total;
                        page.coverage = list.coverage;
                        page.entries = Arc::new(list.entries);
                        page.list_viewport.scroll_to_item(0, ScrollStrategy::Top);
                        if page.show_coverage {
                            page.coverage_details();
                        } else if let Some(id) = page.entries.first().map(|entry| entry.id) {
                            page.select(id, cx);
                        }
                    }
                    Err(e) => page.error = Some(format!("Lecture du catalogue : {e}")),
                }
                cx.notify();
            })
            .ok();
        }));
    }
    fn open(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let receiver = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choisir data.sqlite (lecture seule)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver.await;
            this.update(cx, |page, cx| {
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            page.path = Some(path.clone());
                            page.offset = 0;
                            page.reload(cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => page.error = Some("Sélecteur de fichiers indisponible.".into()),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn download_sprite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sprite_download_busy {
            return;
        }
        let Some((name, bytes)) = self.sprite.as_ref().and_then(|sprite| sprite.download()) else {
            return;
        };
        let directory = self
            .path
            .as_deref()
            .and_then(|path| path.parent())
            .unwrap_or_else(|| std::path::Path::new("."));
        let receiver = cx.prompt_for_new_path(directory, Some(&name));
        self.sprite_download_busy = true;
        self.sprite_download_status = None;
        self.error = None;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move {
                        std::fs::write(&path, bytes)?;
                        Ok::<_, std::io::Error>(Some(path))
                    })
                    .await
                }
                Ok(Ok(None)) => Ok(None),
                _ => Err(std::io::Error::other("Sélecteur de fichiers indisponible.")),
            };
            this.update(cx, |page, cx| {
                page.sprite_download_busy = false;
                match result {
                    Ok(Some(path)) => {
                        page.sprite_download_status =
                            Some(format!("Sprite enregistré : {}", path.display()))
                    }
                    Ok(None) => {}
                    Err(error) => page.error = Some(format!("Enregistrement du sprite : {error}")),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }
    fn select(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(path) = self.path.clone() else {
            return;
        };
        self.selected = Some(id);
        self.show_coverage = false;
        self.detail_token += 1;
        let token = self.detail_token;
        let family = self.family;
        let sources = self.sources;
        self.detail_busy = true;
        self.clear_relations(cx);
        self.item_slider
            .update(cx, |slider, cx| slider.set_disabled(true, cx));
        self.item = None;
        self.sprite = None;
        self.sprite_download_status = None;
        self.relation_offset = 0;
        self.definition = None;
        self.details = Arc::new(vec![]);
        self.detail_rows = Arc::new(vec![]);
        self.sections.clear();
        self.error = None;
        cx.notify();
        self.detail_task = Some(cx.spawn(async move |this, cx| {
            let result = cx
                .background_spawn(async move {
                    if family == Family::Items {
                        debug_browser::item(&path, id).map(|item| (vec![], Some(item), None, None))
                    } else if family == Family::Sprites {
                        debug_browser::sprite(&path, id)
                            .map(|sprite| (vec![], None, None, Some(sprite)))
                    } else if sources {
                        debug_browser::detail(&path, family, id, true)
                            .map(|lines| (lines, None, None, None))
                    } else {
                        debug_browser::definition(&path, family, id)
                            .map(|card| (vec![], None, Some(card), None))
                    }
                })
                .await;
            this.update(cx, |page, cx| {
                if token != page.detail_token {
                    return;
                }
                page.detail_busy = false;
                match result {
                    Ok((lines, item, definition, sprite)) => {
                        let levels = item
                            .as_ref()
                            .map(|item| {
                                item.enchantments
                                    .iter()
                                    .map(|step| step.level as f64)
                                    .collect::<Vec<_>>()
                            })
                            .unwrap_or_else(|| {
                                definition
                                    .as_ref()
                                    .map(|d| d.levels.iter().map(|s| s.level as f64).collect())
                                    .unwrap_or_default()
                            });
                        page.item_slider.update(cx, |slider, cx| {
                            let mut steps = if item.is_some() { vec![0.] } else { vec![] };
                            steps.extend(levels.iter().copied());
                            if steps.is_empty() {
                                steps.push(0.);
                            }
                            let min = steps[0];
                            let max = steps.last().copied().unwrap_or(0.).max(min + 1.);
                            if steps.len() == 1 {
                                steps.push(max);
                            }
                            slider
                                .configure(
                                    SliderState {
                                        min,
                                        max,
                                        value: min,
                                        steps,
                                        snap: true,
                                        keyboard_increment: 1.,
                                    },
                                    cx,
                                )
                                .expect("source levels are sorted positive integers");
                            slider.set_disabled(
                                levels.is_empty() || (item.is_none() && levels.len() < 2),
                                cx,
                            );
                        });
                        page.item = item.map(super::game_data_item::ItemPresentation::new);
                        if page.item.is_some() {
                            page.reload_relations(cx);
                        }
                        page.definition = definition.map(|data| {
                            super::game_data_definition::DefinitionPresentation::new(data, cx)
                        });
                        page.sprite = sprite
                            .map(|data| super::game_data_sprite::SpritePresentation::new(data, cx));
                        page.set_details(lines);
                    }
                    Err(e) => page.error = Some(e.to_string()),
                }
                page.detail_viewport.scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            })
            .ok();
        }));
    }
    fn coverage_details(&mut self) {
        self.detail_token += 1;
        self.detail_task = None;
        self.relation_token += 1;
        self.relation_task = None;
        self.selected = None;
        self.item = None;
        self.sprite = None;
        self.sprite_download_status = None;
        self.relation_offset = 0;
        self.definition = None;
        self.detail_busy = false;
        self.set_details(
            self.coverage
                .iter()
                .flat_map(|s| s.lines().map(str::to_owned).chain([String::new()]))
                .collect(),
        );
        self.detail_viewport.scroll_to_item(0, ScrollStrategy::Top);
    }
    fn set_details(&mut self, lines: Vec<String>) {
        // Preserve the original for copying; wrap the visual rows so long
        // descriptions and source values remain readable in a virtual list.
        self.detail_rows = Arc::new(
            lines
                .iter()
                .flat_map(|line| {
                    line.split('\n').flat_map(|line| {
                        let chars: Vec<_> = line.chars().collect();
                        if chars.is_empty() {
                            vec![String::new()]
                        } else {
                            chars
                                .chunks(160)
                                .map(|c| c.iter().collect::<String>())
                                .collect()
                        }
                    })
                })
                .collect(),
        );
        self.details = Arc::new(lines);
        self.sections = vec![("Fiche".into(), 0)];
        for (index, line) in self.detail_rows.iter().enumerate() {
            if line.starts_with("━━ ") {
                let label = line.trim_matches('━').trim().to_owned();
                if !self.sections.iter().any(|(old, _)| old == &label) {
                    self.sections.push((label, index));
                }
            }
        }
    }
}
impl Render for GameDataDebugPage {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let entries = self.entries.clone();
        let details = self.detail_rows.clone();
        let selected = self.selected;
        let weak = cx.entity().downgrade();
        let locale = if self.english { "en-US" } else { &self.locale };
        let range = format!(
            "{}–{} / {}",
            number(
                locale,
                if self.total == 0 { 0 } else { self.offset + 1 },
                Presentation::Integer
            ),
            number(
                locale,
                (self.offset + self.entries.len()).min(self.total),
                Presentation::Integer
            ),
            number(locale, self.total, Presentation::Integer)
        );
        div()
            .flex()
            .flex_col()
            .size_full()
            .min_w_0()
            .min_h_0()
            .p_8()
            .gap_3()
            .when_some(self.source_notice.as_ref(), |d, notice| {
                d.child(
                    div()
                        .text_xs()
                        .text_color(rgb(TEXT_MUTED))
                        .child(notice.clone()),
                )
            })
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(
                        Button::new("catalogue-open", "Ouvrir une base…")
                            .element()
                            .on_click(cx.listener(|page, _, window, cx| page.open(window, cx))),
                    )
                    .child(
                        Button::new("catalogue-reload", "Actualiser")
                            .disabled(self.busy)
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| page.reload(cx))),
                    )
                    .child(
                        div().flex_1().min_w_0().text_xs().overflow_hidden().child(
                            self.path
                                .as_ref()
                                .map(|p| p.display().to_string())
                                .unwrap_or_else(|| "Aucun fichier sélectionné".into()),
                        ),
                    ),
            )
            .when_some(self.error.as_ref(), |el, error| {
                el.child(div().text_sm().text_color(rgb(DANGER)).child(error.clone()))
            })
            .child(div().text_sm().text_color(rgb(ACCENT)).child(if self.busy {
                "Chargement…".into()
            } else {
                if self.english {
                    self.summary_en.clone()
                } else {
                    self.summary.clone()
                }
            }))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .children(Family::ALL.into_iter().enumerate().map(|(index, family)| {
                        Button::new(("catalogue-family", index), family.label())
                            .selected(self.family == family)
                            .element()
                            .on_click(cx.listener(move |page, _, _, cx| {
                                if page.family == family && !page.show_coverage {
                                    return;
                                }
                                page.family = family;
                                page.offset = 0;
                                page.show_coverage = false;
                                page.reload(cx);
                            }))
                    }))
                    .child(
                        Button::new("catalogue-resources", "Ressources")
                            .selected(matches!(self.family, Family::Resources(_)))
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| {
                                if matches!(page.family, Family::Resources(_))
                                    && !page.show_coverage
                                {
                                    return;
                                }
                                page.family = Family::Resources(page.resource_family);
                                page.offset = 0;
                                page.show_coverage = false;
                                page.reload(cx);
                            })),
                    )
                    .child(
                        Button::new("catalogue-coverage", "Couverture / limites")
                            .selected(self.show_coverage)
                            .disabled(self.busy)
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.show_coverage = true;
                                page.coverage_details();
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .when(matches!(self.family, Family::Resources(_)), |el| {
                        el.child(
                            div()
                                .w(px(290.))
                                .flex_shrink_0()
                                .child(self.resource_selector.clone()),
                        )
                    })
                    .child(div().flex_1().min_w_0().child(self.search.clone()))
                    .child(
                        Button::new("catalogue-search", "Rechercher")
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.apply_search(cx);
                            })),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_h_0()
                    .min_w_0()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .w(px(290.))
                            .flex_shrink_0()
                            .min_h_0()
                            .gap_2()
                            .child(div().text_xs().text_color(rgb(TEXT_MUTED)).child(
                                if self.family == Family::Sprites {
                                    "ID · nom / chemin de l’asset"
                                } else {
                                    "ID · nom localisé / nom anglais"
                                },
                            ))
                            .when(!self.busy && entries.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .items_center()
                                        .gap_2()
                                        .py_4()
                                        .child(crate::ui::components::icons::PackageX::new(
                                            px(32.),
                                            px(32.),
                                            rgb(TEXT_MUTED),
                                        ))
                                        .child(div().text_sm().child("Aucun résultat")),
                                )
                            })
                            .child(
                                self.list_viewport
                                    .element(
                                        "catalogue-list",
                                        entries.len(),
                                        58.,
                                        move |range, _, _| {
                                            range
                                                .map(|index| {
                                                    let entry = &entries[index];
                                                    let id = entry.id;
                                                    let weak = weak.clone();
                                                    div()
                                                        .id(("catalogue-entry", id as u64))
                                                        .h(px(58.))
                                                        .px_2()
                                                        .py_1()
                                                        .cursor_pointer()
                                                        .overflow_hidden()
                                                        .bg(rgb(if selected == Some(id) {
                                                            PANEL_MUTED
                                                        } else {
                                                            PANEL
                                                        }))
                                                        .hover(|s| s.bg(rgb(PANEL_MUTED)))
                                                        .child(
                                                            div()
                                                                .text_sm()
                                                                .overflow_hidden()
                                                                .child(format!(
                                                                    "#{id} · {}",
                                                                    entry.name
                                                                )),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_xs()
                                                                .text_color(rgb(TEXT_MUTED))
                                                                .overflow_hidden()
                                                                .child(entry.name_en.clone()),
                                                        )
                                                        .on_click(move |_, _, cx| {
                                                            weak.update(cx, |page, cx| {
                                                                page.select(id, cx)
                                                            })
                                                            .ok();
                                                        })
                                                        .into_any_element()
                                                })
                                                .collect()
                                        },
                                    )
                                    .flex_1()
                                    .min_h_0(),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .child(
                                        Button::new("catalogue-previous", "←")
                                            .disabled(self.busy || self.offset == 0)
                                            .element()
                                            .on_click(cx.listener(|page, _, _, cx| {
                                                page.offset = page.offset.saturating_sub(PAGE_SIZE);
                                                page.reload(cx);
                                            })),
                                    )
                                    .child(div().text_xs().child(range))
                                    .child(
                                        Button::new("catalogue-next", "→")
                                            .disabled(
                                                self.busy || self.offset + PAGE_SIZE >= self.total,
                                            )
                                            .element()
                                            .on_click(cx.listener(|page, _, _, cx| {
                                                if page.offset + PAGE_SIZE < page.total {
                                                    page.offset += PAGE_SIZE;
                                                    page.reload(cx);
                                                }
                                            })),
                                    ),
                            ),
                    )
                    .when(
                        !self.show_coverage
                            && (matches!(self.family, Family::Items | Family::Sprites)
                                || !self.sources),
                        |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .px_4()
                                            .child(
                                                div().text_xs().text_color(rgb(TEXT_MUTED)).child(
                                                    self.selected
                                                        .map(|id| format!("#{id}"))
                                                        .unwrap_or_else(|| {
                                                            "Sélectionnez une entrée".into()
                                                        }),
                                                ),
                                            )
                                            .child(
                                                Button::new(
                                                    "item-language",
                                                    if self.english {
                                                        "EN ✓"
                                                    } else {
                                                        "Localisé ✓"
                                                    },
                                                )
                                                .element()
                                                .on_click(cx.listener(|page, _, _, cx| {
                                                    page.english = !page.english;
                                                    page.relation_viewport.remeasure();
                                                    if let Some(definition) =
                                                        page.definition.as_ref()
                                                    {
                                                        definition.remeasure();
                                                    }
                                                    cx.notify();
                                                })),
                                            ),
                                    )
                                    .when(
                                        matches!(
                                            self.family,
                                            Family::Skills
                                                | Family::Abnormals
                                                | Family::Resources(_)
                                        ),
                                        |el| {
                                            el.child(
                                                Button::new(
                                                    "catalogue-card-source",
                                                    "Source complète",
                                                )
                                                .disabled(self.selected.is_none())
                                                .element()
                                                .on_click(cx.listener(|page, _, _, cx| {
                                                    page.sources = true;
                                                    if let Some(id) = page.selected {
                                                        page.select(id, cx);
                                                    }
                                                })),
                                            )
                                        },
                                    )
                                    .when_some(self.item.as_ref(), |el, item| {
                                        el.child(
                                            div()
                                                .flex()
                                                .flex_1()
                                                .min_w_0()
                                                .min_h_0()
                                                .child(
                                                    item.render(
                                                        self.english,
                                                        self.item_slider.clone(),
                                                    ),
                                                )
                                                .child(self.relations_panel(cx)),
                                        )
                                    })
                                    .when_some(self.definition.as_ref(), |el, definition| {
                                        el.child(definition.render(
                                            self.english,
                                            self.item_slider.clone(),
                                            &self.locale,
                                        ))
                                    })
                                    .when_some(self.sprite.as_ref(), |el, sprite| {
                                        el.child(
                                            Button::new("sprite-download", "Télécharger")
                                                .disabled(
                                                    self.sprite_download_busy
                                                        || !sprite.can_download(),
                                                )
                                                .element()
                                                .on_click(cx.listener(|page, _, window, cx| {
                                                    page.download_sprite(window, cx)
                                                })),
                                        )
                                        .when_some(
                                            self.sprite_download_status.as_ref(),
                                            |el, status| {
                                                el.child(div().text_xs().child(status.clone()))
                                            },
                                        )
                                        .child(sprite.render(locale))
                                    })
                                    .when(self.detail_busy, |el| el.child("Chargement…")),
                            )
                        },
                    )
                    .when(
                        self.show_coverage
                            || (matches!(
                                self.family,
                                Family::Skills | Family::Abnormals | Family::Resources(_)
                            ) && self.sources),
                        |el| {
                            el.child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .flex_1()
                                    .min_w_0()
                                    .min_h_0()
                                    .gap_2()
                                    .child(
                                        div()
                                            .flex()
                                            .gap_2()
                                            .items_center()
                                            .child(div().flex_1().text_sm().child(
                                                if self.show_coverage {
                                                    "Couverture de l’extraction".into()
                                                } else {
                                                    selected
                                                        .map(|id| format!("Fiche #{id}"))
                                                        .unwrap_or_else(|| {
                                                            "Sélectionnez une entrée".into()
                                                        })
                                                },
                                            ))
                                            .child(
                                                Button::new(
                                                    "catalogue-sources",
                                                    if self.sources {
                                                        "Source complète ✓"
                                                    } else {
                                                        "Source complète"
                                                    },
                                                )
                                                .selected(self.sources)
                                                .disabled(selected.is_none() || self.detail_busy)
                                                .element()
                                                .on_click(cx.listener(|page, _, _, cx| {
                                                    page.sources = !page.sources;
                                                    if let Some(id) = page.selected {
                                                        page.select(id, cx);
                                                    }
                                                })),
                                            )
                                            .child(
                                                Button::new("catalogue-copy", "Copier")
                                                    .disabled(self.details.is_empty())
                                                    .element()
                                                    .on_click(cx.listener(|page, _, _, cx| {
                                                        cx.write_to_clipboard(
                                                            ClipboardItem::new_string(
                                                                page.details.join("\n"),
                                                            ),
                                                        );
                                                    })),
                                            ),
                                    )
                                    .when(self.detail_busy, |el| {
                                        el.child(div().text_sm().child("Lecture de la fiche…"))
                                    })
                                    .child(
                                        div()
                                            .id("catalogue-section-navigation")
                                            .flex()
                                            .gap_2()
                                            .overflow_x_scroll()
                                            .flex_shrink_0()
                                            .children(self.sections.iter().enumerate().map(
                                                |(number, (label, index))| {
                                                    let index = *index;
                                                    Button::new(
                                                        ("catalogue-section", number),
                                                        label.clone(),
                                                    )
                                                    .element()
                                                    .on_click(cx.listener(move |page, _, _, cx| {
                                                        page.detail_viewport.scroll_to_item(
                                                            index,
                                                            ScrollStrategy::Top,
                                                        );
                                                        cx.notify();
                                                    }))
                                                },
                                            )),
                                    )
                                    .child(
                                        div()
                                            .id("catalogue-detail-horizontal")
                                            .flex()
                                            .flex_1()
                                            .min_h_0()
                                            .min_w_0()
                                            .overflow_x_scroll()
                                            .bg(rgb(PANEL))
                                            .child(
                                                self.detail_viewport
                                                    .element(
                                                        "catalogue-details",
                                                        details.len(),
                                                        22.,
                                                        move |range, _, _| {
                                                            range
                                                                .map(|index| {
                                                                    div()
                                                                        .h(px(22.))
                                                                        .px_2()
                                                                        .text_xs()
                                                                        .whitespace_nowrap()
                                                                        .font_family("monospace")
                                                                        .child(
                                                                            details[index].replace(
                                                                                '\n', " ↵ ",
                                                                            ),
                                                                        )
                                                                        .into_any_element()
                                                                })
                                                                .collect()
                                                        },
                                                    )
                                                    .w(px(1600.))
                                                    .flex_shrink_0()
                                                    .h_full(),
                                            ),
                                    ),
                            )
                        },
                    ),
            )
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod interaction_tests {
    use super::*;
    use gpui::{Focusable, TestAppContext};
    use std::{cell::Cell, rc::Rc};

    #[gpui::test]
    fn typing_debounces_queries_and_invalidates_the_previous_selection(cx: &mut TestAppContext) {
        use std::time::Duration;
        let page = cx.new(GameDataDebugPage::new);
        page.update(cx, |page, _| {
            page.path = Some(PathBuf::from("/nonexistent/aetheris-search-test.sqlite"));
            page.load_token = 7;
            page.detail_token = 9;
        });
        for query in ["l", "lu", "ludra"] {
            page.update(cx, |page, cx| {
                page.search.update(cx, |search, cx| {
                    search.set_content(query.into(), cx).unwrap();
                });
                page.apply_search(cx);
            });
            cx.run_until_parked();
            cx.executor().advance_clock(Duration::from_millis(50));
        }
        page.update(cx, |page, _| {
            assert_eq!(page.query, "ludra");
            assert_eq!(page.load_token, 10);
            assert_eq!(page.detail_token, 12);
            assert!(!page.busy);
        });
        cx.executor().advance_clock(Duration::from_millis(180));
        cx.run_until_parked();
        page.update(cx, |page, _| {
            // Three edits invalidate old workers, but only the last starts a read.
            assert_eq!(page.load_token, 11);
            assert_eq!(page.detail_token, 13);
        });
    }

    struct SearchAndSlider {
        page: Entity<GameDataDebugPage>,
    }
    impl Render for SearchAndSlider {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let page = self.page.read(cx);
            div()
                .flex()
                .flex_col()
                .size_full()
                .child(page.search.clone())
                .child(page.item_slider.clone())
        }
    }
    #[gpui::test]
    fn unchanged_search_focus_then_slider_preserves_the_selected_record(cx: &mut TestAppContext) {
        cx.update(TextInput::register);
        let other_window = cx.add_window(|_, _| gpui::Empty);
        let (view, cx) = cx.add_window_view(|window, cx| {
            let page = cx.new(GameDataDebugPage::new);
            let search = page.read(cx).search.clone();
            window.focus(&search.read(cx).focus_handle(cx), cx);
            SearchAndSlider { page }
        });
        let page = view.update(cx, |view, _| view.page.clone());
        let slider = page.update(cx, |page, _| {
            // A reload would increment these tokens and clear the selection.
            page.selected = Some(42);
            page.load_token = 7;
            page.detail_token = 9;
            page.item_slider.clone()
        });
        let changed = Rc::new(Cell::new(0.));
        let events = changed.clone();
        let _subscription = cx.update(|_, cx| {
            cx.subscribe(&slider, move |_, change: &SliderChanged, _| {
                events.set(change.0)
            })
        });
        cx.simulate_keystrokes("enter");
        cx.update(|window, cx| window.focus(&slider.read(cx).focus_handle(cx), cx));
        cx.run_until_parked();
        cx.simulate_keystrokes("right");
        cx.run_until_parked();
        other_window
            .update(cx, |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        cx.update(|window, _| window.activate_window());
        cx.run_until_parked();
        cx.update(|window, cx| window.blur(cx));
        cx.run_until_parked();
        page.update(cx, |page, cx| {
            // The search button must also ignore an already applied query.
            page.apply_search(cx);
            // Re-entering the catalogue must not reload it either.
            page.activate(cx);
            assert_eq!(page.selected, Some(42));
            assert_eq!(page.load_token, 7);
            assert_eq!(page.detail_token, 9);
        });
        assert_eq!(changed.get(), 1.);
    }
}
