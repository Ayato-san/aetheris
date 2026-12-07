use super::*;

impl DataPage {
    #[cfg(debug_assertions)]
    pub(super) fn coverage(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .p_8()
            .gap_4()
            .child(
                div()
                    .text_2xl()
                    .font_weight(FontWeight::BOLD)
                    .child("Couverture du catalogue"),
            );
        if let Some(index) = self.index.clone() {
            content = content.child(message(&format!("Build {} · {}", index.build, index.locale), "Une famille indisponible diffère d’une famille extraite sans résultat. Les données non interprétées restent dans la vue technique."));
            let table = std::rc::Rc::new(
                Table::new(vec![
                    Column::new("family", "Famille / source", ColumnWidth::Fixed(250.)),
                    Column::new("state", "État", ColumnWidth::Fixed(160.)),
                    Column::new(
                        "diagnostic",
                        "Limites et provenance",
                        ColumnWidth::Flexible { min: 300. },
                    ),
                ])
                .expect("coverage columns")
                .aion2()
                .fit_content(),
            );
            let header = table.header(None, |_, _, _| {});
            self.location
                .coverage_viewport
                .set_count(index.coverage.len(), cx);
            #[cfg(all(test, feature = "ui-tests"))]
            let rendered = self.coverage_rendered.clone();
            let viewport = self
                .location
                .coverage_viewport
                .element("data-coverage-scroll", move |i, _, _| {
                    #[cfg(all(test, feature = "ui-tests"))]
                    rendered.set(rendered.get() + 1);
                    let c = &index.coverage[i];
                    table
                        .row(vec![
                            div().child(c.subject.clone()).into_any_element(),
                            div()
                                .child(coverage_label(&c.state).to_owned())
                                .into_any_element(),
                            div().child(c.diagnostic.clone()).into_any_element(),
                        ])
                        .debug_selector(|| format!("data-coverage-row-{i}"))
                        .bg(rgb(if i % 2 == 0 {
                            theme::PANEL_MUTED
                        } else {
                            theme::PANEL
                        }))
                        .into_any_element()
                })
                .min_h_0()
                .w_full();
            content = content.child(
                div()
                    .id("data-coverage-table")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .border_1()
                    .border_color(rgb(theme::BORDER))
                    .rounded_md()
                    .child(header.flex_shrink_0())
                    .child(viewport),
            );
        }
        content.into_any_element()
    }
    pub(super) fn changes(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().p_8().gap_4().child(
            div()
                .text_2xl()
                .font_weight(FontWeight::BOLD)
                .child("Nouveautés du catalogue"),
        );
        let Some(index) = &self.index else {
            return content.into_any_element();
        };
        content = content.child(message(
            "Comparaison des extractions locales",
            &index.comparison_notice,
        ));
        let mut filters = div().flex().flex_wrap().gap_2();
        for (kind, label) in [
            (None, "Tous les changements"),
            (Some("added"), "Ajouts"),
            (Some("modified"), "Modifications"),
            (Some("deleted"), "Suppressions"),
        ] {
            filters = filters.child(
                Button::new(format!("data-changes-{kind:?}"), label)
                    .selected(self.change_filter.as_deref() == kind)
                    .element()
                    .on_click(cx.listener(move |page, _, _, cx| {
                        page.change_filter = kind.map(str::to_owned);
                        page.change_page = 0;
                        cx.notify();
                    })),
            );
        }
        content = content.child(filters);
        let mut family_filters = div().flex().flex_wrap().gap_2().child(
            Button::new("data-change-all-families", "Toutes les catégories")
                .selected(self.change_family.is_none())
                .element()
                .on_click(cx.listener(|page, _, _, cx| {
                    page.change_family = None;
                    page.change_page = 0;
                    cx.notify();
                })),
        );
        for category in &index.categories {
            let family = category.family;
            if !index.changes.iter().any(|c| c.key.family == family) {
                continue;
            }
            family_filters = family_filters.child(
                Button::new(
                    format!("data-change-family-{}", family_id(family)),
                    explorer::label(family),
                )
                .selected(self.change_family == Some(family))
                .element()
                .on_click(cx.listener(move |page, _, _, cx| {
                    page.change_family = Some(family);
                    page.change_page = 0;
                    cx.notify();
                })),
            );
        }
        content = content.child(family_filters);
        let changes = index
            .changes
            .iter()
            .filter(|change| {
                self.change_filter
                    .as_ref()
                    .is_none_or(|kind| *kind == change.kind)
                    && self.change_family.is_none_or(|f| f == change.key.family)
            })
            .collect::<Vec<_>>();
        if changes.is_empty() {
            content=content.child(message("Aucun changement établi pour ces filtres","Un intervalle non comparable ne prouve pas qu’une entrée est inchangée ou supprimée."));
        }
        let table = Table::new(vec![
            Column::new("name", "Entrée", ColumnWidth::Flexible { min: 240. }),
            Column::new("family", "Famille", ColumnWidth::Fixed(180.)),
            Column::new("change", "Changement", ColumnWidth::Fixed(150.)),
            Column::new(
                "build",
                "Builds et intervalle",
                ColumnWidth::Flexible { min: 260. },
            ),
        ])
        .expect("change columns")
        .aion2()
        .fit_content();
        let rows = changes
            .iter()
            .skip(self.change_page * explorer::PAGE_SIZE)
            .take(explorer::PAGE_SIZE)
            .enumerate()
            .map(|(i, change)| {
                let key = change.key;
                let deleted = change.kind == "deleted";
                let name = index
                    .find(key)
                    .map(|r| r.name.clone())
                    .unwrap_or_else(|| format!("Trace supprimée · #{}", key.id));
                table
                    .row(vec![
                        div()
                            .child(format!("{name} · #{}", key.id))
                            .into_any_element(),
                        div().child(explorer::label(key.family)).into_any_element(),
                        change_badge(Some(&change.kind)),
                        div()
                            .child(format!(
                                "{} → {}{}",
                                change.reference.as_deref().unwrap_or("Référence inconnue"),
                                change.observed,
                                if change.incomplete {
                                    " · intervalle incomplet"
                                } else {
                                    ""
                                }
                            ))
                            .into_any_element(),
                    ])
                    .id(format!("data-change-row-{i}"))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(theme::PANEL_MUTED)))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if deleted {
                            page.location.tab = format!(
                                "Trace supprimée : {} · #{}",
                                explorer::label(key.family),
                                key.id
                            );
                            cx.notify();
                        } else {
                            page.open(key, cx);
                        }
                    }))
                    .into_any_element()
            })
            .collect();
        content = content.child(table.ordinary(
            "data-changes-table",
            Some(table.header(None, |_, _, _| {}).into_any_element()),
            rows,
            None,
        ));
        if self.location.tab.starts_with("Trace supprimée") {
            content=content.child(message(&self.location.tab,"La suppression est établie par le catalogue. Le contenu de l’ancienne fiche n’est pas conservé ; cette trace reste consultable uniquement dans Nouveautés."));
        }
        content
            .child(self.pagination(self.change_page, changes.len(), true, cx))
            .into_any_element()
    }
}
