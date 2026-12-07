use super::*;

impl DataPage {
    pub(super) fn toolbar(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .items_center()
            .gap_2()
            .flex_shrink_0()
            .p_3()
            .border_b_1()
            .border_color(rgb(t::TOKEN_AION2_PALETTE_BORDER))
            .child(
                Button::new("data-back", "‹ Précédent")
                    .disabled(self.back.is_empty())
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| page.history(false, cx))),
            )
            .child(
                Button::new("data-forward", "Suivant ›")
                    .disabled(self.forward.is_empty())
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| page.history(true, cx))),
            )
            .child(
                Button::new("data-home", "Catégories")
                    .selected(self.location.view == View::Home)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| page.visit(View::Home, cx))),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .text_xs()
                    .text_color(rgb(if self.source.as_ref().is_some_and(|s| s.stale) {
                        theme::WARNING
                    } else {
                        theme::TEXT_MUTED
                    }))
                    .child(
                        self.source
                            .as_ref()
                            .map(|s| {
                                format!(
                                    "{}{}",
                                    s.notice(),
                                    self.index
                                        .as_ref()
                                        .map(|i| format!(" · build {} · {}", i.build, i.locale))
                                        .unwrap_or_default()
                                )
                            })
                            .unwrap_or_else(|| "Aucun catalogue local".into()),
                    ),
            )
            .child(
                Button::new("data-recovery", "Gérer les données")
                    .selected(self.location.view == View::Recovery)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| page.visit(View::Recovery, cx))),
            )
            .into_any_element()
    }
    pub(super) fn home(&self, cx: &mut Context<Self>) -> AnyElement {
        let mut cards = vec![self.category_card(
            "changes",
            "NOUVEAUTÉS",
            "Ajouts, modifications, suppressions",
            None,
            Some(View::Changes),
            cx,
        )];
        #[cfg(debug_assertions)]
        cards.push(self.category_card(
            "coverage",
            "COUVERTURE",
            "Fichiers et niveaux d’analyse",
            None,
            Some(View::Coverage),
            cx,
        ));
        for category in explorer::BROWSE_CATEGORIES {
            cards.push(self.category_card(
                category.id,
                category.title,
                "",
                Some(category.representative()),
                None,
                cx,
            ));
        }
        let grid = div().grid().grid_cols(4).gap_4().w_full().children(cards);
        div()
            .flex()
            .flex_col()
            .items_center()
            .w_full()
            .px_8()
            .py_8()
            .gap_6()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child("Explorer les données d’Aion 2"),
                    )
                    .child(div().text_sm().text_color(rgb(theme::TEXT_MUTED)).child(
                        "Saisissez au moins 3 caractères, ou recherchez directement un ID.",
                    )),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_2()
                    .w_full()
                    .max_w(px(934.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_4()
                            .w_full()
                            .child(div().flex_1().min_w_0().child(self.input.clone()))
                            .child(
                                Button::new(
                                    "data-home-manage",
                                    if self.source.as_ref().is_some_and(|s| s.stale) {
                                        "Mettre à jour les données"
                                    } else {
                                        "Gérer les données"
                                    },
                                )
                                .variant(ButtonVariant::Primary)
                                .element()
                                .h(px(52.))
                                .text_color(rgb(t::TOKEN_AION2_PALETTE_BG))
                                .w(px(218.))
                                .on_click(
                                    cx.listener(|page, _, _, cx| page.visit(View::Recovery, cx)),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(rgb(if self.source.as_ref().is_some_and(|s| s.stale) {
                                theme::WARNING
                            } else {
                                theme::TEXT_MUTED
                            }))
                            .child(format!(
                                "{}{}",
                                self.source.as_ref().map(|s| s.notice()).unwrap_or_default(),
                                self.index
                                    .as_ref()
                                    .map(|i| format!(
                                        " · build {} · {}{}",
                                        i.build,
                                        i.locale,
                                        if cfg!(debug_assertions) {
                                            " · voir Couverture pour les limites"
                                        } else {
                                            ""
                                        }
                                    ))
                                    .unwrap_or_default()
                            )),
                    ),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child("OU PARCOURIR PAR CATÉGORIE"),
            )
            .child(div().w_full().max_w(px(1200.)).child(grid))
            .into_any_element()
    }
    pub(super) fn category_card(
        &self,
        id: &str,
        title: &str,
        subtitle: &str,
        family: Option<Family>,
        view: Option<View>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let browse_category = explorer::BROWSE_CATEGORIES
            .iter()
            .find(|c| c.id == id)
            .copied();
        let category = self.index.as_ref().map(|index| {
            let members = index
                .categories
                .iter()
                .filter(|c| {
                    browse_category
                        .map(|b| b.contains(c.family))
                        .unwrap_or(Some(c.family) == family)
                })
                .collect::<Vec<_>>();
            (
                members.iter().any(|c| c.available),
                members.iter().map(|c| c.count).sum::<usize>(),
            )
        });
        let highlighted = view.is_some();
        div()
            .id(format!("data-category-{id}"))
            .debug_selector(|| format!("data-category-{id}"))
            .role(gpui::Role::Button)
            .aria_label(title.to_owned())
            .focusable()
            .cursor_pointer()
            .flex()
            .flex_col()
            .gap_2()
            .p_3()
            .min_w_0()
            .min_h(px(160.))
            .rounded_md()
            .border_1()
            .border_color(rgb(if highlighted {
                theme::ACCENT
            } else {
                t::TOKEN_AION2_PALETTE_BORDER
            }))
            .bg(rgb(theme::PANEL))
            .hover(|s| s.bg(rgb(theme::PANEL_MUTED)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .w_full()
                    .h(px(80.))
                    .rounded_md()
                    .bg(rgb(if highlighted {
                        theme::SELECTION
                    } else {
                        theme::PANEL_MUTED
                    }))
                    .child(category_icon(
                        family,
                        view,
                        54.,
                        if highlighted {
                            theme::ACCENT
                        } else {
                            theme::TEXT_MUTED
                        },
                    )),
            )
            .child(
                div()
                    .text_center()
                    .text_size(px(t::TOKEN_AION2_FONT_SIZE_16))
                    .line_height(px(20.))
                    .font_weight(FontWeight(t::TOKEN_AION2_FONT_WEIGHT_SEMIBOLD))
                    .text_color(rgb(if highlighted {
                        theme::ACCENT
                    } else {
                        theme::TEXT
                    }))
                    .child(title.to_owned()),
            )
            .child(
                div()
                    .text_center()
                    .text_xs()
                    .line_height(px(16.))
                    .text_color(rgb(theme::TEXT_MUTED))
                    .child(if highlighted {
                        subtitle.into()
                    } else if self.index_busy {
                        "Chargement…".into()
                    } else {
                        category
                            .map(|(available, count)| {
                                if available {
                                    format!("{count} entrées")
                                } else {
                                    "Indisponible dans ce catalogue".into()
                                }
                            })
                            .unwrap_or_else(|| "Catalogue requis".into())
                    }),
            )
            .on_click(cx.listener(move |page, _, _, cx| {
                if let Some(family) = family {
                    if let Some(category) = browse_category {
                        page.browse_category(category, cx);
                    } else {
                        page.category(family, cx);
                    }
                } else if let Some(view) = view {
                    page.visit(view, cx);
                }
            }))
            .on_key_down(cx.listener(move |page, event: &gpui::KeyDownEvent, _, cx| {
                if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                    if let Some(family) = family {
                        if let Some(category) = browse_category {
                            page.browse_category(category, cx);
                        } else {
                            page.category(family, cx);
                        }
                    } else if let Some(view) = view {
                        page.visit(view, cx);
                    }
                    cx.stop_propagation();
                }
            }))
            .into_any_element()
    }
}
