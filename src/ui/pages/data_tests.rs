use super::*;
use aetheris::game_data::{ClientIdentity, local::Origin};
use gpui::{AppContext, Focusable, TestAppContext};
use std::{cell::Cell, path::PathBuf, rc::Rc};

#[path = "../../../tests/fixtures/explorer.rs"]
mod fixture;

struct CatalogueFixture {
    path: PathBuf,
    index: SharedIndex,
}
impl CatalogueFixture {
    fn new() -> Self {
        let db = fixture::database();
        db.execute_batch("PRAGMA application_id=1095059796; PRAGMA user_version=18;")
            .unwrap();
        for id in 100..200 {
            db.execute("INSERT INTO items(id,client_version_id,category_id,rarity_id,sell_currency_id,name_en,name_localized,item_level,sell_price) VALUES(?1,2,1,1,1,'Sword','Épée',50,0)",[id]).unwrap();
        }
        let mut random = [0; 16];
        getrandom::fill(&mut random).unwrap();
        let path = std::env::temp_dir().join(format!(
            "aetheris-explorer-ui-{}.sqlite",
            hex::encode(random)
        ));
        db.backup("main", &path, None::<fn(rusqlite::backup::Progress)>)
            .unwrap();
        let index = Arc::new(Index::load(&path).unwrap());
        Self { path, index }
    }
    fn source(&self) -> Catalogue {
        Catalogue {
            path: self.path.clone(),
            sha256: "fixture".into(),
            client: ClientIdentity {
                version: "200".into(),
                region: "global".into(),
            },
            origin: Origin::Local,
            stale: false,
            installation: "fixture".into(),
            stamp: "fixture".into(),
            source_fingerprint: None,
        }
    }
}
impl Drop for CatalogueFixture {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).unwrap();
    }
}

struct Host {
    page: Entity<DataPage>,
    _observer: Subscription,
    width: Option<f32>,
}
impl Host {
    fn new(fixture: &CatalogueFixture, cx: &mut Context<Self>) -> Self {
        let recovery = cx.new(|_| GameDataPage::idle());
        let page = cx.new(|cx| {
            let mut page = DataPage::new(recovery, cx);
            page.source = Some(fixture.source());
            page.index = Some(fixture.index.clone());
            page.generation = 1;
            page
        });
        let observer = cx.observe(&page, |_, _, cx| cx.notify());
        Self {
            page,
            _observer: observer,
            width: None,
        }
    }
}
impl Render for Host {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let title = self.page.read(cx).title_input();
        div()
            .relative()
            .flex()
            .flex_col()
            .size_full()
            .when_some(self.width, |d, width| d.w(px(width)))
            .child(title)
            .child(self.page.clone())
            .when(self.page.read(cx).suggestions_open, |d| {
                d.child(self.page.update(cx, |page, cx| page.suggestions(cx)))
            })
    }
}
fn register(cx: &mut TestAppContext) {
    cx.update(|cx| {
        crate::ui::theme::register_fonts(cx);
        TextInput::register(cx);
    });
}

#[gpui::test]
fn title_search_is_live_rejects_old_queries_and_submits_only_on_enter(cx: &mut TestAppContext) {
    register(cx);
    let fixture = CatalogueFixture::new();
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    let page = cx.update(|_, cx| host.read(cx).page.clone());
    let opened = Rc::new(Cell::new(0));
    let events = opened.clone();
    let _subscription = cx.update(|_, cx| {
        cx.subscribe(&page, move |_, _: &OpenData, _| {
            events.set(events.get() + 1)
        })
    });
    cx.update(|window, cx| {
        let input = page.read(cx).title_input();
        window.focus(&input.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_input("ep");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|_, cx| assert_eq!(page.read(cx).suggestions.total, 0));
    cx.simulate_input("ee");
    cx.simulate_keystrokes("ctrl-a");
    cx.simulate_input("conversion");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(page.read(cx).suggestions.total, 1);
        let input = page.read(cx).input.clone();
        window.focus(&input.read(cx).focus_handle(cx), cx);
    });
    cx.run_until_parked();
    assert_eq!(
        opened.get(),
        0,
        "blurring the title field must not open the results"
    );
    cx.update(|window, cx| {
        let input = page.read(cx).title_input();
        window.focus(&input.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_keystrokes("enter");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(opened.get(), 1);
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(page.location.view == View::Results);
        assert_eq!(page.location.query.text, "conversion");
        assert_eq!(page.results.total, 1);
        assert!(!page.suggestions_open);
    });
}

#[gpui::test]
fn relation_navigation_restores_result_filters_page_and_scroll_and_source_changes_clear_results(
    cx: &mut TestAppContext,
) {
    register(cx);
    let fixture = CatalogueFixture::new();
    let before = std::fs::read(&fixture.path).unwrap();
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    let page = cx.update(|_, cx| host.read(cx).page.clone());
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.location.view = View::Results;
            page.location.query = Query {
                text: "epee".into(),
                family: Some(Family::Items),
                rarity: Some("Unique".into()),
                sort: Sort::Id,
                page: 1,
                ..Query::default()
            };
            page.search(cx);
        })
    });
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|window, cx| {
        page.read(cx)
            .location
            .scroll
            .set_offset(gpui::point(px(0.), px(-120.)));
        window.draw(cx).clear(cx);
        page.update(cx, |page, cx| {
            page.open(
                Key {
                    family: Family::Items,
                    id: 1,
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(page.read(cx).error.is_none(), "{:?}", page.read(cx).error);
        assert!(page.read(cx).item.is_some());
    });
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            let family = explorer::families()
                .into_iter()
                .find(|f| family_id(*f) == "craft_recipes")
                .unwrap();
            page.open(Key { family, id: 1 }, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert!(page.read(cx).error.is_none(), "{:?}", page.read(cx).error);
        assert!(page.read(cx).definition.is_some());
    });
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.history(false, cx);
            page.history(false, cx);
        })
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let p = page.read(cx);
        assert!(p.location.view == View::Results);
        assert_eq!(p.location.query.page, 1);
        assert_eq!(p.location.query.rarity.as_deref(), Some("Unique"));
        assert_eq!(p.results.total, 101);
        assert_eq!(p.results.entries.len(), 40);
        assert_eq!(p.location.scroll.offset().y, px(-120.));
    });
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.search(cx);
            page.set_source(None, cx);
        })
    });
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(page.index.is_none());
        assert_eq!(page.results.total, 0);
        assert!(!page.busy);
    });
    assert_eq!(
        std::fs::read(&fixture.path).unwrap(),
        before,
        "consultation must not mutate the catalogue"
    );
}

#[gpui::test]
fn home_uses_mockup_categories_and_recipe_fiche_has_independent_panels(cx: &mut TestAppContext) {
    register(cx);
    let fixture = CatalogueFixture::new();
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    let page = cx.update(|_, cx| host.read(cx).page.clone());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    for id in [
        "data-category-recipes",
        "data-category-regions",
        "data-category-npcs",
    ] {
        assert!(
            cx.debug_bounds(id).is_some(),
            "missing mockup category {id}"
        );
    }
    for id in [
        "data-category-conversion_recipes",
        "data-category-battle_pass_groups",
        "data-category-world_subzones",
        "data-category-world_map_textures",
        "data-category-skills",
        "data-category-abnormals",
    ] {
        assert!(
            cx.debug_bounds(id).is_none(),
            "unexpected home category {id}"
        );
    }
    let category = cx.debug_bounds("data-category-recipes").unwrap().center();
    cx.simulate_click(category, gpui::Modifiers::default());
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|_, cx| {
        assert_eq!(
            page.read(cx).results.total,
            2,
            "both recipe sources belong to one category"
        );
        page.update(cx, |page, cx| {
            let family = explorer::families()
                .into_iter()
                .find(|f| family_id(*f) == "craft_recipes")
                .unwrap();
            page.open(Key { family, id: 1 }, cx);
        });
    });
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.location.tab, "Ingrédients");
        assert_eq!(page.location.related_tab, "Produits");
        let definition = page.definition.as_ref().unwrap().data();
        assert!(definition.related.is_empty());
        assert!(
            page.detail
                .as_ref()
                .unwrap()
                .attributes
                .iter()
                .any(|a| a.tag == "recipe_components")
        );
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("data-primary-attributes").is_some());
    let outcomes = cx
        .debug_bounds("data-primary-tab-Résultats")
        .unwrap()
        .center();
    cx.simulate_click(outcomes, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let sources = cx
        .debug_bounds("data-related-tab-Sources")
        .unwrap()
        .center();
    cx.simulate_click(sources, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert_eq!(page.location.tab, "Résultats");
        assert_eq!(page.location.related_tab, "Sources");
    });
}

#[gpui::test]
fn reward_box_opens_the_chest_fiche_instead_of_equipment_controls(cx: &mut TestAppContext) {
    register(cx);
    let mut fixture = CatalogueFixture::new();
    let db = rusqlite::Connection::open(&fixture.path).unwrap();
    db.execute_batch("INSERT INTO item_categories VALUES(2,1,'RewardBox');
        INSERT INTO items(id,client_version_id,category_id,rarity_id,sell_currency_id,name_en,item_level,sell_price) VALUES(301,2,2,1,1,'Reward chest',1,0);
        INSERT INTO item_rewards(source_name,source_row,source_path,container_item_id,group_reference,mode,result_kind,result_reference,result_item_id,quantity_min,quantity_max) VALUES('CraftRecipe',0,'contents',301,'contents','reward','item','sword',1,1,1);").unwrap();
    let rows = serde_json::json!([{"ID":{"Value":1},"$variant":{}},{"ID":{"Value":2},"$variant":{}},{"ID":{"Value":301},"$variant":{}}]);
    let payload = lz4_flex::compress_prepend_size(&serde_json::to_vec(&rows).unwrap());
    db.execute(
        "UPDATE catalogue_sources SET row_count=3,decoded_lz4=?1 WHERE name='Item'",
        [payload],
    )
    .unwrap();
    drop(db);
    fixture.index = Arc::new(Index::load(&fixture.path).unwrap());
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    cx.update(|_, cx| {
        let page = host.read(cx).page.clone();
        page.update(cx, |page, cx| {
            page.open(
                Key {
                    family: Family::Items,
                    id: 301,
                },
                cx,
            )
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| {
        let page = host.read(cx).page.read(cx);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.location.tab, "Contenu");
        assert_eq!(page.location.related_tab, "Obtention");
        assert!(
            page.detail
                .as_ref()
                .unwrap()
                .relations
                .iter()
                .any(|r| r.section == "Contenu"
                    && r.target
                        == Some(Key {
                            family: Family::Items,
                            id: 1
                        }))
        );
        window.draw(cx).clear(cx);
    });
    assert!(
        cx.debug_bounds("data-primary-tab-Récompenses au choix")
            .is_some()
    );
    assert!(cx.debug_bounds("data-primary-tab-Pools de butin").is_some());
    assert!(cx.debug_bounds("data-primary-tab-Amélioration").is_none());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn coverage_renders_only_visible_rows_and_its_scrollbar_reaches_the_end(cx: &mut TestAppContext) {
    register(cx);
    let mut fixture = CatalogueFixture::new();
    Arc::get_mut(&mut fixture.index).unwrap().coverage = (0..2000)
        .map(|i| explorer::Coverage {
            subject: format!("Source {i}"),
            state: "partial".into(),
            diagnostic: if i % 17 == 0 {
                "Un diagnostic long reste lisible sur plusieurs lignes. ".repeat(12)
            } else {
                "Données partiellement interprétées".into()
            },
        })
        .collect();
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    let page = cx.update(|_, cx| host.read(cx).page.clone());
    cx.update(|_, cx| page.update(cx, |page, cx| page.visit(View::Coverage, cx)));
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let bounds = cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(
            page.coverage_rendered.get() < 100,
            "opening coverage built {} rows",
            page.coverage_rendered.get()
        );
        let state = page.location.coverage_viewport.state();
        assert!(state.max_offset_for_scrollbar().y > px(0.));
        state.viewport_bounds()
    });
    assert!(cx.debug_bounds("data-coverage-row-0").is_some());
    assert!(cx.debug_bounds("data-coverage-row-1999").is_none());
    cx.update(|_, cx| page.read(cx).coverage_rendered.set(0));
    let track = gpui::point(bounds.right() + px(10.), bounds.top() + px(16.));
    let end = gpui::point(track.x, bounds.bottom() + px(100.));
    cx.simulate_mouse_move(track, None, gpui::Modifiers::default());
    cx.simulate_mouse_down(track, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.simulate_mouse_move(
        end,
        Some(gpui::MouseButton::Left),
        gpui::Modifiers::default(),
    );
    cx.simulate_mouse_up(end, gpui::MouseButton::Left, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(
        cx.debug_bounds("data-coverage-row-1999").is_some(),
        "scrollbar must reach the last source"
    );
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(
            page.coverage_rendered.get() < 150,
            "dragging the scrollbar built {} rows",
            page.coverage_rendered.get()
        );
        assert!(
            !page
                .location
                .coverage_viewport
                .state()
                .is_scrollbar_dragging()
        );
    });
    cx.update(|_, cx| {
        page.read(cx).coverage_rendered.set(0);
        host.update(cx, |host, cx| {
            host.width = Some(1000.);
            cx.notify();
        });
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.update(|window, cx| {
        let page = page.read(cx);
        let state = page.location.coverage_viewport.state();
        assert!(state.viewport_bounds().size.width < bounds.size.width);
        assert!(
            state.max_offset_for_scrollbar().y > px(80_000.),
            "resize must preserve estimates for unseen rows"
        );
        assert!(
            page.coverage_rendered.get() < 150,
            "resize built {} rows",
            page.coverage_rendered.get()
        );
        state.scroll_to_end();
        window.refresh();
    });
    cx.run_until_parked();
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert!(cx.debug_bounds("data-coverage-row-1999").is_some());
}

#[cfg(debug_assertions)]
#[gpui::test]
fn debug_sprites_category_searches_aliases_and_opens_selected_preview(cx: &mut TestAppContext) {
    register(cx);
    let mut fixture = CatalogueFixture::new();
    let db = rusqlite::Connection::open(&fixture.path).unwrap();
    let png = include_bytes!("../../../resources/item-card/can-storage.png");
    db.execute("INSERT INTO catalogue_icons(id,reference,image,mime_type,image_state) VALUES(1,'Sprite_Storage',?1,'image/png','available')", [png.as_slice()]).unwrap();
    db.execute_batch("INSERT INTO ui_sprites VALUES(1,'/Game/UI/Storage.Storage',1,32,64); INSERT INTO ui_sprite_aliases VALUES('UI_ImageTable','Storage_Button',1),('UI_ImageTable_Composite','Shared_Storage',1);").unwrap();
    drop(db);
    fixture.index = Arc::new(Index::load(&fixture.path).unwrap());
    let before = std::fs::read(&fixture.path).unwrap();
    let (host, cx) = cx.add_window_view(|_, cx| Host::new(&fixture, cx));
    let page = cx.update(|_, cx| host.read(cx).page.clone());
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let category = cx.debug_bounds("data-category-sprites").unwrap().center();
    cx.simulate_click(category, gpui::Modifiers::default());
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(page.read(cx).results.total, 1);
        let input = page.read(cx).input.clone();
        window.focus(&input.read(cx).focus_handle(cx), cx);
    });
    cx.simulate_input("Shared_Storage");
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    cx.update(|window, cx| {
        assert_eq!(
            page.read(cx).results.total,
            1,
            "sprite aliases must be searchable"
        );
        window.draw(cx).clear(cx);
    });
    let result = cx.debug_bounds("data-result-row-0").unwrap().center();
    cx.simulate_click(result, gpui::Modifiers::default());
    cx.run_until_parked();
    cx.update(|_, cx| {
        let page = page.read(cx);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert!(
            page.location.view
                == View::Detail(Key {
                    family: Family::Sprites,
                    id: 1
                })
        );
        assert!(page.sprite.as_ref().unwrap().can_download());
        assert!(page.item.is_none());
        assert!(page.definition.is_none());
    });
    assert_eq!(std::fs::read(&fixture.path).unwrap(), before);
}
