use super::fiche_layout::Tab;
use super::*;

impl DataPage {
    pub(super) fn detail(&self, key: Key, cx: &mut Context<Self>) -> AnyElement {
        let record = self.index.as_ref().and_then(|i| i.find(key));
        let mut page = div()
            .flex()
            .flex_col()
            .size_full()
            .min_h_0()
            .px_8()
            .py_4()
            .gap_4()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .child(div().text_sm().child(format!(
                        "{} / {} · #{}",
                        explorer::label(key.family),
                        record.map(|r| r.name.as_str()).unwrap_or("Fiche"),
                        key.id
                    )))
                    .child(change_badge(record.and_then(|r| r.change.as_deref()))),
            )
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(
                        Button::new("data-language-local", "Langue du catalogue")
                            .selected(!self.english)
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.english = false;
                                cx.notify();
                            })),
                    )
                    .child(
                        Button::new("data-language-english", "English")
                            .selected(self.english)
                            .element()
                            .on_click(cx.listener(|page, _, _, cx| {
                                page.english = true;
                                cx.notify();
                            })),
                    )
                    .when(record.is_some_and(|r| r.english_fallback), |d| {
                        d.child(
                            div()
                                .text_xs()
                                .text_color(rgb(theme::WARNING))
                                .child("Traduction indisponible : repli anglais."),
                        )
                    }),
            );
        if self.detail_busy {
            return page
                .child(message(
                    "Chargement de la fiche…",
                    "Lecture du catalogue local en arrière-plan.",
                ))
                .into_any_element();
        }
        #[cfg(debug_assertions)]
        if let Some(sprite) = &self.sprite {
            return page
                .child(
                    Button::new("data-sprite-download", "Télécharger")
                        .disabled(self.sprite_download_busy || !sprite.can_download())
                        .element()
                        .on_click(
                            cx.listener(|page, _, window, cx| page.download_sprite(window, cx)),
                        ),
                )
                .child(
                    sprite.render(
                        self.index
                            .as_ref()
                            .map(|i| i.locale.as_str())
                            .unwrap_or("en-US"),
                    ),
                )
                .into_any_element();
        }
        if let Some(detail) = &self.detail {
            page = page.child(div().flex().flex_col().gap_1().text_xs().text_color(rgb(theme::TEXT_MUTED))
                .children(detail.notices.iter().map(|notice| div().child(notice.clone())))
                .child("Définition extraite : aucune possession ni progression du personnage n’est déduite."));
        }
        if key.family == Family::Skills {
            page = page.child(div().text_xs().text_color(rgb(theme::ACCENT)).child(format!("Valeurs de référence · niveau {}. Le choix manuel d’un niveau constitue une simulation.", self.location.level)));
        }
        let left = if let Some(item) = &self.item {
            item.render(self.english, self.slider.clone())
        } else if let Some(definition) = &self.definition {
            definition.render(
                self.english,
                self.slider.clone(),
                self.index
                    .as_ref()
                    .map(|i| i.locale.as_str())
                    .unwrap_or("en-US"),
            )
        } else {
            div().into_any_element()
        };
        let layout = self.fiche_layout(key);
        let mut right = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .gap_4()
            .child(self.fiche_panel("primary", layout.primary, false, cx));
        if !layout.related.is_empty() {
            right = right.child(self.fiche_panel("related", layout.related, true, cx));
        }
        #[cfg(debug_assertions)]
        {
            right = right.child(self.technical_panel(cx));
        }
        page = page.child(
            div()
                .flex()
                .flex_1()
                .min_h_0()
                .gap_4()
                .child(div().w(px(410.)).flex_shrink_0().min_h_0().child(left))
                .child(right),
        );
        page.into_any_element()
    }
    #[cfg(debug_assertions)]
    fn download_sprite(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.sprite_download_busy {
            return;
        }
        let Some((name, bytes)) = self.sprite.as_ref().and_then(|sprite| sprite.download()) else {
            return;
        };
        let directory = self
            .source
            .as_ref()
            .and_then(|s| s.path.parent())
            .unwrap_or_else(|| std::path::Path::new("."));
        let receiver = cx.prompt_for_new_path(directory, Some(&name));
        self.sprite_download_busy = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = match receiver.await {
                Ok(Ok(Some(path))) => {
                    cx.background_spawn(async move { std::fs::write(path, bytes) })
                        .await
                }
                Ok(Ok(None)) => Ok(()),
                _ => Err(std::io::Error::other("Sélecteur de fichiers indisponible.")),
            };
            let _ = this.update(cx, |page, cx| {
                page.sprite_download_busy = false;
                if let Err(error) = result {
                    page.error = Some(format!("Enregistrement du sprite : {error}"));
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn fiche_panel(
        &self,
        id: &'static str,
        tabs: &[Tab],
        related: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let selected = if related {
            &self.location.related_tab
        } else {
            &self.location.tab
        };
        let active = tabs
            .iter()
            .find(|t| t.title == selected)
            .unwrap_or(&tabs[0]);
        let buttons = div()
            .flex()
            .flex_wrap()
            .gap_2()
            .p_2()
            .border_b_1()
            .border_color(rgb(t::TOKEN_AION2_PALETTE_BORDER))
            .children(tabs.iter().map(|tab| {
                let title = tab.title;
                Button::new(format!("data-{id}-tab-{title}"), title)
                    .selected(active.title == title)
                    .element()
                    .debug_selector(|| format!("data-{id}-tab-{title}"))
                    .on_click(cx.listener(move |page, _, _, cx| {
                        if related {
                            page.location.related_tab = title.into();
                        } else {
                            page.location.tab = title.into();
                        }
                        if related {
                            page.location.relation_page = 0;
                        }
                        if matches!(title, "Obtention" | "Utilisations")
                            && matches!(
                                page.location.view,
                                View::Detail(Key {
                                    family: Family::Items,
                                    ..
                                })
                            )
                        {
                            page.load_item_relations(title == "Utilisations", cx);
                        }
                        cx.notify();
                    }))
            }));
        let body = if matches!(
            self.location.view,
            View::Detail(Key {
                family: Family::Items,
                ..
            })
        ) {
            match active.title {
                "Obtention" => self.item_relations(false, cx),
                "Utilisations" => self.item_relations(true, cx),
                "Amélioration" => self.enhancement(),
                "Décomposition" => message(
                    "Décomposition",
                    "Les produits, quantités et coûts non interprétés sont indisponibles.",
                ),
                _ => self.fiche_table(id, active, cx),
            }
        } else {
            self.fiche_table(id, active, cx)
        };
        div()
            .flex()
            .flex_col()
            .w_full()
            .min_h_0()
            .rounded_md()
            .border_1()
            .border_color(rgb(t::TOKEN_AION2_PALETTE_BORDER))
            .bg(rgb(theme::PANEL))
            .child(buttons)
            .child(
                div()
                    .id(format!("data-{id}-scroll"))
                    .max_h(px(if related { 300. } else { 420. }))
                    .overflow_y_scroll()
                    .p_3()
                    .child(body),
            )
            .into_any_element()
    }

    fn fiche_table(&self, id: &str, tab: &Tab, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().gap_3();
        let Some(detail) = &self.detail else {
            return content.into_any_element();
        };
        let mut rows: Vec<Vec<&browser::CardField>> = Vec::new();
        for card in &detail.attributes {
            let whole_source = tab.sources.contains(&card.tag.as_str());
            if let Some(level) = card
                .levels
                .iter()
                .find(|l| l.level == self.location.level)
                .or_else(|| card.levels.first())
            {
                let fields = level
                    .sections
                    .iter()
                    .filter(|s| whole_source || tab.sources.contains(&s.name_en))
                    .flat_map(|s| &s.fields)
                    .collect::<Vec<_>>();
                let belongs = match tab.title {
                    "Effets équipés" => fields
                        .iter()
                        .any(|f| f.name_en == "Role" && f.value == "equipped"),
                    "Effets possédés" => fields
                        .iter()
                        .any(|f| f.name_en == "Role" && f.value == "possession"),
                    _ => true,
                };
                if belongs {
                    append_field_rows(&mut rows, fields);
                }
            }
        }
        if let Some(definition) = &self.definition {
            let data = definition.data();
            if tab.title == "Progression"
                && matches!(
                    self.location.view,
                    View::Detail(Key {
                        family: Family::Skills,
                        ..
                    })
                )
            {
                // Every extracted level stays distinct; no synthetic progression.
                let table = Table::new(vec![
                    Column::new("level", "Niveau de compétence", ColumnWidth::Fixed(160.)),
                    Column::new(
                        "description",
                        "Description",
                        ColumnWidth::Flexible { min: 250. },
                    ),
                ])
                .expect("progression columns")
                .aion2()
                .fit_content();
                let entries = data
                    .levels
                    .iter()
                    .map(|level| {
                        table
                            .row(vec![
                                div().child(level.level.to_string()).into_any_element(),
                                div()
                                    .child(
                                        if self.english {
                                            level.description_en.clone()
                                        } else {
                                            level
                                                .description_localized
                                                .clone()
                                                .or_else(|| level.description_en.clone())
                                        }
                                        .unwrap_or_else(|| "Indisponible".into()),
                                    )
                                    .into_any_element(),
                            ])
                            .into_any_element()
                    })
                    .collect();
                return table
                    .ordinary(
                        "data-skill-progression",
                        Some(table.header(None, |_, _, _| {}).into_any_element()),
                        entries,
                        None,
                    )
                    .into_any_element();
            }
            if let Some(level) = data
                .levels
                .iter()
                .find(|l| l.level == self.location.level)
                .or_else(|| data.levels.first())
            {
                for section in level
                    .sections
                    .iter()
                    .filter(|s| tab.sources.contains(&s.name_en))
                {
                    append_field_rows(&mut rows, section.fields.iter().collect());
                }
            }
        }
        let has_attributes = !rows.is_empty();
        if has_attributes {
            let mut fields = Vec::new();
            for field in rows.iter().flatten() {
                if !fields.contains(&field.name_en) {
                    fields.push(field.name_en);
                }
            }
            let table = Table::new(
                fields
                    .iter()
                    .enumerate()
                    .map(|(i, name)| {
                        let field = rows
                            .iter()
                            .flatten()
                            .find(|f| f.name_en == *name)
                            .expect("field in rows");
                        Column::new(
                            format!("field-{i}"),
                            if self.english {
                                field.name_en
                            } else {
                                field.name_localized
                            },
                            ColumnWidth::Flexible { min: 120. },
                        )
                    })
                    .collect(),
            )
            .expect("fiche attribute columns")
            .aion2()
            .fit_content();
            let entries = rows
                .iter()
                .map(|row| {
                    table
                        .row(
                            fields
                                .iter()
                                .map(|name| {
                                    div()
                                        .child(
                                            row.iter()
                                                .find(|f| f.name_en == *name)
                                                .map(|f| {
                                                    if self.english {
                                                        f.value.clone()
                                                    } else {
                                                        f.value_localized
                                                            .clone()
                                                            .unwrap_or_else(|| f.value.clone())
                                                    }
                                                })
                                                .unwrap_or_else(|| "—".into()),
                                        )
                                        .into_any_element()
                                })
                                .collect(),
                        )
                        .into_any_element()
                })
                .collect();
            content = content.child(
                table
                    .ordinary(
                        format!("data-{id}-attributes"),
                        Some(table.header(None, |_, _, _| {}).into_any_element()),
                        entries,
                        None,
                    )
                    .debug_selector(|| format!("data-{id}-attributes")),
            );
        }
        let relations = detail
            .relations
            .iter()
            .filter(|relation| {
                tab.relations.contains(&relation.section.as_str())
                    || relation
                        .target
                        .is_some_and(|key| tab.targets.contains(&family_id(key.family)))
            })
            .collect::<Vec<_>>();
        if !relations.is_empty() {
            let table = Table::new(vec![
                Column::new("name", "Nom", ColumnWidth::Flexible { min: 200. }),
                Column::new("detail", "Détails", ColumnWidth::Flexible { min: 200. }),
                Column::new("change", "Changement", ColumnWidth::Fixed(120.)),
            ])
            .expect("fiche relation columns")
            .aion2()
            .fit_content();
            let entries = relations
                .iter()
                .enumerate()
                .map(|(i, relation)| {
                    let target = relation.target;
                    let record = target.and_then(|key| self.index.as_ref()?.find(key));
                    let navigable = record.is_some_and(|r| explorer::player_entry(r.key.family));
                    table
                        .row(vec![
                            div()
                                .text_color(rgb(if navigable {
                                    theme::ACCENT
                                } else {
                                    theme::TEXT
                                }))
                                .child(
                                    record
                                        .map(|r| r.name.clone())
                                        .unwrap_or_else(|| relation.name.clone()),
                                )
                                .into_any_element(),
                            div().child(relation.detail.clone()).into_any_element(),
                            change_badge(record.and_then(|r| r.change.as_deref())),
                        ])
                        .id(format!("data-{id}-relation-{i}"))
                        .when(navigable, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(rgb(theme::PANEL_MUTED)))
                                .on_click(cx.listener(move |page, _, _, cx| {
                                    if let Some(key) = target {
                                        page.open(key, cx);
                                    }
                                }))
                        })
                        .into_any_element()
                })
                .collect();
            content = content.child(table.ordinary(
                format!("data-{id}-relations"),
                Some(table.header(None, |_, _, _| {}).into_any_element()),
                entries,
                None,
            ));
        } else if !has_attributes {
            content = content.child(message(
                tab.title,
                "Aucune donnée interprétée disponible dans le catalogue local pour cette section.",
            ));
        }
        if detail.truncated {
            content = content.child(div().text_xs().text_color(rgb(theme::WARNING)).child("Les données liées sont partielles : certaines listes sources atteignent la limite de lecture."));
        }
        content.into_any_element()
    }

    fn enhancement(&self) -> AnyElement {
        let mut content = div().flex().flex_col().gap_3();
        if let Some(item) = &self.item {
            let table = Table::new(vec![
                Column::new("level", "Niveau", ColumnWidth::Fixed(110.)),
                Column::new(
                    "stats",
                    "Bonus extraits",
                    ColumnWidth::Flexible { min: 250. },
                ),
            ])
            .expect("enhancement columns")
            .aion2()
            .fit_content();
            let rows = item
                .data
                .enchantments
                .iter()
                .map(|step| {
                    let stats = step
                        .stats
                        .iter()
                        .filter_map(|(code, value)| {
                            item.data.stats.iter().find(|s| s.code == *code).map(|s| {
                                format!(
                                    "{} {}",
                                    s.name.text(self.english),
                                    s.bonus_text(*value, self.english)
                                )
                            })
                        })
                        .chain(step.amplification_stats.iter().map(|s| {
                            format!("{} {}", s.name.text(self.english), s.text(self.english))
                        }))
                        .collect::<Vec<_>>();
                    table
                        .row(vec![
                            div().child(step.title()).into_any_element(),
                            div()
                                .child(if stats.is_empty() {
                                    "Bonus non interprétés".into()
                                } else {
                                    stats.join(" · ")
                                })
                                .into_any_element(),
                        ])
                        .into_any_element()
                })
                .collect();
            content = content.child(table.ordinary(
                "data-enhancement-table",
                Some(table.header(None, |_, _, _| {}).into_any_element()),
                rows,
                None,
            ));
        }
        content.child(div().text_xs().text_color(rgb(theme::TEXT_MUTED)).child("Les probabilités, coûts et conséquences d’échec non validés restent indisponibles.")).into_any_element()
    }

    #[cfg(debug_assertions)]
    fn technical_panel(&self, cx: &mut Context<Self>) -> AnyElement {
        div()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                Button::new("data-technical-toggle", "Vue technique")
                    .selected(self.location.technical_open)
                    .element()
                    .on_click(cx.listener(|page, _, _, cx| {
                        page.location.technical_open = !page.location.technical_open;
                        cx.notify();
                    })),
            )
            .when(self.location.technical_open, |d| {
                d.child(
                    div()
                        .id("data-technical")
                        .max_h(px(240.))
                        .overflow_y_scroll()
                        .text_xs()
                        .children(
                            self.detail
                                .iter()
                                .flat_map(|d| d.technical.iter())
                                .map(|line| div().child(line.clone())),
                        ),
                )
            })
            .into_any_element()
    }

    pub(super) fn item_relations(&self, uses: bool, cx: &mut Context<Self>) -> AnyElement {
        let mut content = div().flex().flex_col().flex_1().min_h_0().gap_3();
        if self.relation_busy {
            return content
                .child(message(
                    "Chargement…",
                    "Lecture des moyens d’obtention et utilisations connus.",
                ))
                .into_any_element();
        }
        let Some(relations) = self.detail.as_ref().and_then(|d| {
            if uses {
                d.uses.as_ref()
            } else {
                d.obtaining.as_ref()
            }
        }) else {
            return content.into_any_element();
        };
        let locale = if self.english {
            "en-US"
        } else {
            self.index
                .as_ref()
                .map(|i| i.locale.as_str())
                .unwrap_or("en-US")
        };
        let table = Table::new(vec![
            Column::new("name", "Nom", ColumnWidth::Flexible { min: 220. }),
            Column::new("kind", "Relation", ColumnWidth::Fixed(160.)),
            Column::new("quantity", "Quantité", ColumnWidth::Fixed(100.)),
            Column::new(
                "probability",
                "Probabilité / attribution",
                ColumnWidth::Flexible { min: 250. },
            ),
        ])
        .expect("item relation columns")
        .aion2()
        .fit_content();
        let rows = relations
            .entries
            .iter()
            .enumerate()
            .map(|(i, relation)| {
                let target = relation
                    .related_item_id
                    .map(|id| Key {
                        family: Family::Items,
                        id,
                    })
                    .filter(|key| {
                        self.index
                            .as_ref()
                            .is_some_and(|index| index.find(*key).is_some())
                    });
                let probability = if relation.shows_probability() {
                    relation.probability(self.english, locale)
                } else {
                    "Non renseignée pour cette relation".into()
                };
                let allocation = relation.allocation(self.english, locale);
                table
                    .row(vec![
                        div()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(relation.name(self.english).to_owned())
                            .children(relation.loot_changes.iter().map(|change| {
                                let scope =
                                    match (relation.dungeon.is_some(), change.source.as_str()) {
                                        (true, "Dungeon") => "Donjon",
                                    (true, "RewardOdEnergyCube") => "Récompenses de boss",
                                        (true, "RewardPackageItem") => "Pool",
                                        (true, _) => "Attribution",
                                        _ => "Source de butin",
                                    };
                                let builds = match &change.reference {
                                    Some(reference) => format!("{reference} → {}", change.build),
                                    None => format!("Build {}", change.build),
                                };
                                let interval = change.incomplete.then_some("Intervalle incomplet");
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .items_center()
                                    .gap_2()
                                    .text_xs()
                                    .text_color(rgb(theme::TEXT_MUTED))
                                    .child(scope)
                                    .child(change_badge(Some(&change.kind)))
                                    .child(builds)
                                    .when_some(interval, |row, label| row.child(label))
                            }))
                            .into_any_element(),
                        div()
                            .child(relation.kind_label(self.english).to_owned())
                            .into_any_element(),
                        div().child(relation.quantity(locale)).into_any_element(),
                        div()
                            .flex()
                            .flex_col()
                            .child(probability)
                            .when_some(allocation, |d, a| d.child(a))
                            .into_any_element(),
                    ])
                    .id(format!("data-item-relation-{uses}-{i}"))
                    .when_some(target, |d, key| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(rgb(theme::PANEL_MUTED)))
                            .on_click(cx.listener(move |page, _, _, cx| page.open(key, cx)))
                    })
                    .into_any_element()
            })
            .collect();
        content = content.child(
            div()
                .id("data-item-relations-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .child(table.ordinary(
                    "data-item-relations-table",
                    Some(table.header(None, |_, _, _| {}).into_any_element()),
                    rows,
                    None,
                )),
        );
        if relations.total == 0 {
            content=content.child(message("Aucune relation interprétée disponible","Une liste vide ne prouve pas l’absence de moyens d’obtention ou d’utilisations dans le jeu."));
        }
        let page = self.location.relation_page;
        let pages = relations.total.div_ceil(browser::RELATION_PAGE_SIZE).max(1);
        content
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_3()
                    .child(
                        Button::new("data-item-relations-prev", "‹")
                            .disabled(page == 0)
                            .element()
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.location.relation_page =
                                    p.location.relation_page.saturating_sub(1);
                                p.load_item_relations(uses, cx);
                            })),
                    )
                    .child(format!(
                        "{} / {pages} · {} relations",
                        page + 1,
                        relations.total
                    ))
                    .child(
                        Button::new("data-item-relations-next", "›")
                            .disabled(page + 1 >= pages)
                            .element()
                            .on_click(cx.listener(move |p, _, _, cx| {
                                p.location.relation_page += 1;
                                p.load_item_relations(uses, cx);
                            })),
                    ),
            )
            .into_any_element()
    }
}

// Repeated conditions/specializations are distinct rows, not duplicate columns.
fn append_field_rows<'a>(
    rows: &mut Vec<Vec<&'a browser::CardField>>,
    fields: Vec<&'a browser::CardField>,
) {
    if fields.is_empty() {
        return;
    }
    let mut names = std::collections::HashSet::new();
    if fields.iter().all(|f| names.insert(f.name_en)) {
        rows.push(fields);
    } else {
        rows.extend(fields.into_iter().map(|field| vec![field]));
    }
}
