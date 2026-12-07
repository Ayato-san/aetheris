use super::*;

impl DataPage {
    pub(super) fn results(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut filters = div().flex().flex_wrap().gap_2().child(
            Button::new("data-family-all", "Toutes les catégories")
                .selected(
                    self.location.query.family.is_none() && self.location.query.category.is_none(),
                )
                .element()
                .on_click(cx.listener(|page, _, _, cx| {
                    page.location.query.family = None;
                    page.location.query.category = None;
                    page.clear_facets();
                    page.search(cx);
                })),
        );
        for category in explorer::BROWSE_CATEGORIES {
            let count = self
                .results
                .families
                .iter()
                .filter(|(f, _)| category.contains(*f))
                .map(|(_, n)| n)
                .sum::<usize>();
            if count == 0 && self.location.query.category != Some(*category) {
                continue;
            }
            let category = *category;
            filters = filters.child(
                Button::new(
                    format!("data-filter-{}", category.id),
                    format!("{} ({count})", category.title),
                )
                .selected(self.location.query.category == Some(category))
                .element()
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.location.query.family = None;
                    page.location.query.category = Some(category);
                    page.clear_facets();
                    page.search(cx);
                })),
            );
        }
        for family in [Family::Skills, Family::Abnormals] {
            let count = self
                .results
                .families
                .iter()
                .find(|(f, _)| *f == family)
                .map(|(_, n)| *n)
                .unwrap_or(0);
            if count == 0 {
                continue;
            }
            filters = filters.child(
                Button::new(
                    format!("data-filter-{}", family_id(family)),
                    format!("{} ({count})", explorer::label(family)),
                )
                .selected(self.location.query.family == Some(family))
                .element()
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.location.query.category = None;
                    page.location.query.family = Some(family);
                    page.clear_facets();
                    page.search(cx);
                })),
            );
        }
        let mut content = div()
            .flex()
            .flex_col()
            .w_full()
            .max_w(px(1200.))
            .gap_5()
            .child(
                div()
                    .text_size(px(28.))
                    .font_weight(FontWeight::BOLD)
                    .child("Explorer les données d’Aion 2"),
            )
            .child(div().text_sm().text_color(rgb(theme::TEXT_MUTED)).child(
                if self.busy || self.index_busy {
                    "Recherche en cours…".into()
                } else {
                    format!("{} résultats", self.results.total)
                },
            ))
            .child(div().w_full().max_w(px(700.)).child(self.input.clone()))
            .child(filters)
            .child(self.facets(cx));
        let too_short = !self.location.query.text.trim().is_empty()
            && !explorer::valid_query(&self.location.query.text);
        if too_short {
            content = content.child(message(
                "Recherche",
                "Saisissez au moins trois caractères ou un ID exact, même court.",
            ));
        } else if let Some(category) = self.index.as_ref().and_then(|i| {
            i.categories
                .iter()
                .find(|c| Some(c.family) == self.location.query.family)
        }) && !category.available
        {
            content = content.child(message("Famille indisponible", &category.diagnostic));
        } else if !self.busy && !self.index_busy && self.index.is_some() && self.results.total == 0
        {
            content = content.child(message(
                "Aucun résultat",
                "Essayez un autre nom anglais ou localisé, un ID ou une autre catégorie.",
            ));
        }
        if let Some(index) = &self.index {
            let table = results_table();
            let rows = self
                .results
                .entries
                .iter()
                .enumerate()
                .map(|(position, &i)| {
                    let record = &index.records[i];
                    let key = record.key;
                    table
                        .row(vec![
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    self.location
                                        .thumbnails
                                        .get(&key)
                                        .map(|image| {
                                            gpui::img(image.clone())
                                                .size(px(32.))
                                                .into_any_element()
                                        })
                                        .unwrap_or_else(|| {
                                            category_icon(
                                                Some(key.family),
                                                None,
                                                28.,
                                                theme::TEXT_MUTED,
                                            )
                                        }),
                                )
                                .child(div().flex().flex_col().child(record.name.clone()).when(
                                    record.english_fallback,
                                    |d| {
                                        d.child(
                                            div()
                                                .text_xs()
                                                .text_color(rgb(theme::TEXT_MUTED))
                                                .child("Repli anglais"),
                                        )
                                    },
                                ))
                                .into_any_element(),
                            div().child(explorer::label(key.family)).into_any_element(),
                            div().child(key.id.to_string()).into_any_element(),
                            change_badge(record.change.as_deref()),
                        ])
                        .id(format!("data-result-{i}"))
                        .debug_selector(|| format!("data-result-row-{position}"))
                        .cursor_pointer()
                        .bg(rgb(if position % 2 == 0 {
                            theme::PANEL_MUTED
                        } else {
                            theme::PANEL
                        }))
                        .hover(|s| s.bg(rgb(theme::SELECTION)))
                        .on_click(cx.listener(move |page, _, _, cx| page.open(key, cx)))
                        .into_any_element()
                })
                .collect();
            content = content.child(table.ordinary(
                "data-results-table",
                Some(table.header(None, |_, _, _| {}).into_any_element()),
                rows,
                None,
            ));
        }
        content =
            content.child(self.pagination(self.location.query.page, self.results.total, false, cx));
        div()
            .flex()
            .justify_center()
            .px_8()
            .py_8()
            .child(content)
            .into_any_element()
    }
    pub(super) fn clear_facets(&mut self) {
        self.location.query.rarity = None;
        self.location.query.kind = None;
        self.location.query.class = None;
        self.location.query.page = 0;
        self.location.scroll.set_offset(gpui::point(px(0.), px(0.)));
    }
    pub(super) fn facets(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_2();
        if let Some(family) = self.location.query.family.or_else(|| {
            self.location
                .query
                .category
                .filter(|c| c.families.len() == 1)
                .map(|c| c.representative())
        }) && let Some(index) = &self.index
        {
            for (facet, title) in [("rarity", "Rareté"), ("kind", "Type"), ("class", "Classe")] {
                let values = index.facet_values(family, facet);
                if values.is_empty() {
                    continue;
                }
                let selected = match facet {
                    "rarity" => &self.location.query.rarity,
                    "class" => &self.location.query.class,
                    _ => &self.location.query.kind,
                };
                let mut row = div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap_2()
                    .child(div().text_xs().child(title));
                for value in std::iter::once(None).chain(values.into_iter().map(Some)) {
                    let label = value.clone().unwrap_or_else(|| "Tous".into());
                    row = row.child(
                        Button::new(format!("data-{facet}-{label}"), label)
                            .size(theme::ControlSize::Small)
                            .selected(*selected == value)
                            .element()
                            .on_click(cx.listener(move |page, _, _, cx| {
                                match facet {
                                    "rarity" => page.location.query.rarity = value.clone(),
                                    "class" => page.location.query.class = value.clone(),
                                    _ => page.location.query.kind = value.clone(),
                                };
                                page.location.query.page = 0;
                                page.search(cx);
                            })),
                    );
                }
                content = content.child(row);
            }
        }
        content
            .child(
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(div().text_xs().child("Trier par"))
                    .children(
                        [
                            (Sort::Relevance, "Pertinence"),
                            (Sort::Name, "Nom"),
                            (Sort::Id, "ID"),
                            (Sort::Level, "Niveau"),
                        ]
                        .into_iter()
                        .filter(|(sort, _)| {
                            *sort != Sort::Level
                                || self.location.query.family == Some(Family::Items)
                                || self
                                    .location
                                    .query
                                    .category
                                    .is_some_and(|c| c.contains(Family::Items))
                        })
                        .map(|(sort, title)| {
                            Button::new(format!("data-sort-{sort:?}"), title)
                                .size(theme::ControlSize::Small)
                                .selected(self.location.query.sort == sort)
                                .element()
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    page.location.query.sort = sort;
                                    page.location.query.page = 0;
                                    page.search(cx);
                                }))
                        }),
                    ),
            )
            .into_any_element()
    }
    pub(super) fn pagination(
        &self,
        page: usize,
        total: usize,
        changes: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let pages = total.div_ceil(explorer::PAGE_SIZE).max(1);
        div()
            .flex()
            .justify_center()
            .items_center()
            .gap_3()
            .child(
                Button::new(
                    if changes {
                        "changes-prev"
                    } else {
                        "results-prev"
                    },
                    "‹",
                )
                .disabled(page == 0)
                .element()
                .on_click(cx.listener(move |p, _, _, cx| {
                    if changes {
                        p.change_page = p.change_page.saturating_sub(1);
                    } else {
                        p.location.query.page = p.location.query.page.saturating_sub(1);
                        p.search(cx);
                    }
                    p.location.scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                })),
            )
            .child(format!("{} / {pages}", page + 1))
            .child(
                Button::new(
                    if changes {
                        "changes-next"
                    } else {
                        "results-next"
                    },
                    "›",
                )
                .disabled(page + 1 >= pages)
                .element()
                .on_click(cx.listener(move |p, _, _, cx| {
                    if changes {
                        p.change_page += 1;
                    } else {
                        p.location.query.page += 1;
                        p.search(cx);
                    }
                    p.location.scroll.set_offset(gpui::point(px(0.), px(0.)));
                    cx.notify();
                })),
            )
            .into_any_element()
    }
}
