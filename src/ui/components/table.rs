use super::{Button, ScrollContainer, VirtualRows};
use crate::ui::theme::{self, tokens as t};
use gpui::{
    AnyElement, App, Div, ElementId, SharedString, Stateful, Window, div, prelude::*, px, rgb,
};
use std::{ops::Range, rc::Rc};

#[derive(Clone)]
pub(crate) enum ColumnWidth {
    Fixed(f32),
    Flexible { min: f32 },
}
#[derive(Clone, Copy, Default)]
pub(crate) enum ColumnAlign {
    #[default]
    Left,
    Center,
    Right,
}
#[derive(Clone)]
pub(crate) struct Column {
    pub id: SharedString,
    pub title: SharedString,
    pub width: ColumnWidth,
    pub align: ColumnAlign,
    pub hidden: bool,
    pub sortable: bool,
}
impl Column {
    pub fn new(
        id: impl Into<SharedString>,
        title: impl Into<SharedString>,
        width: ColumnWidth,
    ) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            width,
            align: ColumnAlign::Left,
            hidden: false,
            sortable: false,
        }
    }
    pub fn align(mut self, align: ColumnAlign) -> Self {
        self.align = align;
        self
    }
    pub fn hidden(mut self, hidden: bool) -> Self {
        self.hidden = hidden;
        self
    }
    pub fn sortable(mut self, sortable: bool) -> Self {
        self.sortable = sortable;
        self
    }
}
#[derive(Clone, Copy)]
pub(crate) enum SortDirection {
    Ascending,
    Descending,
}
#[derive(Clone)]
pub(crate) struct SortRequest {
    pub column: SharedString,
    pub direction: SortDirection,
}
pub(crate) struct Table {
    columns: Vec<Column>,
    max_height: Option<f32>,
    player_style: bool,
}
impl Table {
    pub fn new(columns: Vec<Column>) -> super::state::Validation<Self> {
        let mut ids = std::collections::BTreeSet::new();
        for column in &columns {
            let width = match column.width {
                ColumnWidth::Fixed(v) | ColumnWidth::Flexible { min: v } => v,
            };
            if !ids.insert(column.id.clone()) || !width.is_finite() || width <= 0. {
                return Err("Colonnes invalides".into());
            }
        }
        Ok(Self {
            columns,
            max_height: Some(theme::TABLE_BODY_HEIGHT),
            player_style: false,
        })
    }
    /// Native Data tables use the spacing and palette of Penpot boards 03–23.
    pub fn aion2(mut self) -> Self {
        self.player_style = true;
        self
    }
    pub fn max_height(mut self, height: f32) -> super::state::Validation<Self> {
        if !height.is_finite() || height <= 0. {
            return Err("Hauteur invalide".into());
        }
        self.max_height = Some(height);
        Ok(self)
    }
    /// Display every ordinary row at its natural height; the enclosing page scrolls.
    pub fn fit_content(mut self) -> Self {
        self.max_height = None;
        self
    }
    fn minimum_width(&self) -> f32 {
        self.columns
            .iter()
            .filter(|column| !column.hidden)
            .map(|column| match column.width {
                ColumnWidth::Fixed(v) | ColumnWidth::Flexible { min: v } => v,
            })
            .sum()
    }
    /// Page supplies both sorting and current sort; no data is reordered here.
    pub fn header(
        &self,
        sort: Option<SortRequest>,
        on_sort: impl Fn(SortRequest, &mut Window, &mut App) + 'static,
    ) -> Div {
        let callback = Rc::new(on_sort);
        self.styled_row(
            self.columns
                .iter()
                .map(|column| {
                    if !column.sortable {
                        return div()
                            .text_size(px(if self.player_style {
                                t::TOKEN_AION2_FONT_SIZE_13
                            } else {
                                t::TOKEN_XS
                            }))
                            .text_color(rgb(if self.player_style {
                                theme::aion2::TEXT
                            } else {
                                theme::TEXT_MUTED
                            }))
                            .child(column.title.clone())
                            .into_any_element();
                    }
                    let callback = callback.clone();
                    let id = column.id.clone();
                    let current = sort
                        .as_ref()
                        .filter(|s| s.column == id)
                        .map(|s| s.direction);
                    Button::new(
                        column.id.clone(),
                        format!(
                            "{} {}",
                            column.title,
                            match current {
                                Some(SortDirection::Ascending) => "↑",
                                Some(SortDirection::Descending) => "↓",
                                None => "",
                            }
                        ),
                    )
                    .element()
                    .h_auto()
                    .min_w_0()
                    .p_0()
                    .bg(gpui::transparent_black())
                    .border_0()
                    .text_size(px(t::TOKEN_XS))
                    .text_color(rgb(theme::TEXT))
                    .on_click(move |_, window, cx| {
                        callback(
                            SortRequest {
                                column: id.clone(),
                                direction: if matches!(current, Some(SortDirection::Ascending)) {
                                    SortDirection::Descending
                                } else {
                                    SortDirection::Ascending
                                },
                            },
                            window,
                            cx,
                        )
                    })
                    .into_any_element()
                })
                .collect(),
            true,
        )
        .when(self.player_style, |d| d.bg(rgb(theme::aion2::PANEL_MUTED)))
    }
    pub fn row(&self, cells: Vec<AnyElement>) -> Div {
        self.styled_row(cells, false)
    }
    fn styled_row(&self, cells: Vec<AnyElement>, header: bool) -> Div {
        div()
            .flex()
            .flex_shrink_0()
            .border_b_1()
            .border_color(rgb(if self.player_style {
                theme::aion2::BORDER
            } else {
                t::TOKEN_COMPONENTS_TABLE_BORDER
            }))
            .font_family(theme::FONT_FAMILY)
            .text_size(px(if self.player_style {
                t::TOKEN_AION2_FONT_SIZE_13
            } else {
                t::TOKEN_XS
            }))
            .line_height(px(theme::controls::LINE_HEIGHT))
            .font_weight(gpui::FontWeight(t::TOKEN_FONT_MEDIUM))
            .text_color(rgb(if self.player_style {
                theme::aion2::TEXT
            } else {
                theme::TEXT_MUTED
            }))
            .min_h(px(if self.player_style {
                if header { 32. } else { 46. }
            } else {
                t::TOKEN_COMPONENTS_TABLE_ROW_HEIGHT
            }))
            .min_w(px(self.minimum_width()))
            .children(
                self.columns
                    .iter()
                    .zip(cells)
                    .filter(|(column, _)| !column.hidden)
                    .map(|(column, cell)| {
                        div()
                            .px(px(if self.player_style {
                                12.
                            } else {
                                t::TOKEN_COMPONENTS_TABLE_CELL_PADDING * 2.
                            }))
                            .py(px(if self.player_style && !header { 8. } else { 0. }))
                            .when(matches!(column.width, ColumnWidth::Flexible { .. }), |d| {
                                d.flex_1()
                            })
                            .map(|d| match column.width {
                                ColumnWidth::Fixed(v) => d.w(px(v)).flex_shrink_0(),
                                ColumnWidth::Flexible { min } => d.min_w(px(min)),
                            })
                            .flex()
                            .items_center()
                            .map(|d| match column.align {
                                ColumnAlign::Left => d.justify_start(),
                                ColumnAlign::Center => d.justify_center(),
                                ColumnAlign::Right => d.justify_end(),
                            })
                            .child(cell)
                    }),
            )
    }
    pub fn ordinary(
        &self,
        id: impl Into<ElementId>,
        header: Option<AnyElement>,
        rows: Vec<AnyElement>,
        status: Option<AnyElement>,
    ) -> Stateful<Div> {
        let body = div().flex().flex_col().gap(px(if self.player_style {
            0.
        } else {
            t::TOKEN_COMPONENTS_TABLE_BODY_GAP
        }));
        let body = if self.player_style {
            body.children(rows.into_iter().enumerate().map(|(i, row)| {
                div()
                    .flex_shrink_0()
                    .bg(rgb(if i % 2 == 0 {
                        theme::aion2::PANEL_MUTED
                    } else {
                        theme::aion2::PANEL
                    }))
                    .child(row)
            }))
        } else {
            body.children(rows)
        };
        let body = body.when_some(status, |d, s| d.child(s));
        let body = match self.max_height {
            Some(height) => ScrollContainer::new("table-body", body)
                .max_h(px(height))
                .into_any_element(),
            None => body.into_any_element(),
        };
        div()
            .id(id)
            .bg(rgb(if self.player_style {
                theme::aion2::PANEL
            } else {
                t::TOKEN_COMPONENTS_TABLE_BACKGROUND
            }))
            .border_1()
            .border_color(rgb(if self.player_style {
                theme::aion2::BORDER
            } else {
                t::TOKEN_COMPONENTS_TABLE_BORDER
            }))
            .rounded(px(theme::RADIUS))
            .overflow_x_scroll()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(if self.player_style {
                        0.
                    } else {
                        t::TOKEN_COMPONENTS_TABLE_HEADER_GAP
                    }))
                    .min_w(px(self.minimum_width()))
                    .when_some(header, |d, h| d.child(h))
                    .child(body),
            )
    }
    pub fn virtualized(
        &self,
        id: impl Into<ElementId>,
        count: usize,
        row_height: f32,
        scroll: &VirtualRows,
        header: Option<AnyElement>,
        render: impl Fn(Range<usize>, &mut Window, &mut App) -> Vec<AnyElement> + 'static,
    ) -> super::state::Validation<Stateful<Div>> {
        if !row_height.is_finite() || row_height <= 0. {
            return Err("Hauteur de ligne invalide".into());
        }
        let height = self
            .max_height
            .ok_or("Une table virtualisée nécessite une hauteur maximale")?;
        let id = id.into();
        let list = scroll
            .element((id.clone(), "body"), count, row_height, render)
            .h(px(height));
        Ok(div()
            .id(id)
            .bg(rgb(t::TOKEN_COMPONENTS_TABLE_BACKGROUND))
            .border_1()
            .border_color(rgb(t::TOKEN_COMPONENTS_TABLE_BORDER))
            .rounded(px(theme::RADIUS))
            .overflow_x_scroll()
            .child(
                div()
                    .min_w(px(self.minimum_width()))
                    .flex()
                    .flex_col()
                    .when_some(header, |d, h| d.child(h))
                    .child(list),
            ))
    }
}

#[cfg(all(test, feature = "ui-tests"))]
mod interaction_tests {
    use super::super::text_input::TextInput;
    use super::*;
    use gpui::{Context, Entity, Focusable, Render, ScrollStrategy, TestAppContext};
    use std::cell::Cell;

    struct FullHeightHost {
        bounds: Rc<Cell<gpui::Bounds<gpui::Pixels>>>,
    }
    impl Render for FullHeightHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let table = Table::new(vec![Column::new(
                "value",
                "Valeur",
                ColumnWidth::Fixed(200.),
            )])
            .unwrap()
            .fit_content();
            let rows = (0..30)
                .map(|index| {
                    table
                        .row(vec![
                            div().h(px(30.)).child(index.to_string()).into_any_element(),
                        ])
                        .into_any_element()
                })
                .collect();
            let bounds = self.bounds.clone();
            ScrollContainer::new(
                "full-height-page",
                div()
                    .on_children_prepainted(move |children, _, _| bounds.set(children[0]))
                    .child(table.ordinary("full-height-table", None, rows, None)),
            )
            .w(px(400.))
            .h(px(200.))
        }
    }
    #[gpui::test]
    fn fit_content_displays_every_row_and_scrolls_with_the_page(cx: &mut TestAppContext) {
        let (host, cx) = cx.add_window_view(|_, _| FullHeightHost {
            bounds: Rc::new(Cell::new(gpui::Bounds::default())),
        });
        let before = cx.update(|_, cx| host.read(cx).bounds.get());
        assert!(before.size.height >= px(30. * 30.));
        cx.simulate_event(gpui::ScrollWheelEvent {
            position: before.origin + gpui::point(px(50.), px(50.)),
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-90.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let after = host.read(cx).bounds.get();
            assert_eq!(after.size.height, before.size.height);
            assert!(after.top() < before.top());
        });
    }

    struct NestedTableHost {
        page: super::super::scrollbar::ScrollArea,
        visible_row_top: Rc<Cell<gpui::Pixels>>,
    }
    impl Render for NestedTableHost {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let marker = self.visible_row_top.clone();
            let table = Table::new(vec![Column::new(
                "value",
                "Valeur",
                ColumnWidth::Fixed(200.),
            )])
            .unwrap()
            .max_height(150.)
            .unwrap()
            .ordinary(
                "nested-table",
                None,
                (0..50)
                    .map(|index| {
                        let marker = marker.clone();
                        div()
                            .h(px(30.))
                            .flex_shrink_0()
                            .when(index == 3, |d| {
                                d.child(
                                    gpui::canvas(
                                        move |bounds, _, _| marker.set(bounds.top()),
                                        |_, _, _, _| {},
                                    )
                                    .size_full(),
                                )
                            })
                            .into_any_element()
                    })
                    .collect(),
                None,
            );
            self.page
                .wrap(
                    "outer-page",
                    div()
                        .id("page-content")
                        .h_full()
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .child(table.flex_shrink_0())
                        .child(div().h(px(800.)).flex_shrink_0()),
                )
                .w(px(400.))
                .h(px(300.))
        }
    }

    #[gpui::test]
    fn ordinary_table_scroll_does_not_move_enclosing_page(cx: &mut TestAppContext) {
        let (host, cx) = cx.add_window_view(|_, _| NestedTableHost {
            page: super::super::scrollbar::ScrollArea::default(),
            visible_row_top: Rc::new(Cell::new(px(0.))),
        });
        let (position, before) = cx.update(|_, cx| {
            let host = host.read(cx);
            let bounds = host.page.handle.bounds();
            (
                gpui::point(bounds.left() + px(50.), bounds.top() + px(50.)),
                host.visible_row_top.get(),
            )
        });
        cx.simulate_event(gpui::ScrollWheelEvent {
            position,
            delta: gpui::ScrollDelta::Pixels(gpui::point(px(0.), px(-60.))),
            modifiers: gpui::Modifiers::default(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        cx.update(|window, cx| {
            window.draw(cx).clear(cx);
            let host = host.read(cx);
            assert!(host.visible_row_top.get() < before);
            assert_eq!(host.page.handle.offset().y, px(0.));
        });
    }

    struct Host {
        input: Entity<TextInput>,
        scroll: VirtualRows,
        reversed: bool,
        rendered: Rc<Cell<usize>>,
    }
    impl Render for Host {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let input = self.input.clone();
            let reversed = self.reversed;
            let rendered = self.rendered.clone();
            Table::new(vec![Column::new(
                "value",
                "Valeur",
                ColumnWidth::Flexible { min: 600. },
            )])
            .unwrap()
            .virtualized(
                "test-table",
                10_000,
                40.,
                &self.scroll,
                None,
                move |range, _, _| {
                    rendered.set(rendered.get() + range.len());
                    range
                        .map(|index| {
                            let id = if reversed { 9999 - index } else { index };
                            div()
                                .id(("row", id))
                                .child(if id == 0 {
                                    input.clone().into_any_element()
                                } else {
                                    div().child(id.to_string()).into_any_element()
                                })
                                .into_any_element()
                        })
                        .collect()
                },
            )
            .unwrap()
        }
    }
    #[gpui::test]
    fn virtualized_cells_keep_page_owned_state_across_scroll_and_sort(cx: &mut TestAppContext) {
        let (host, cx) = cx.add_window_view(|_, cx| Host {
            input: cx.new(|cx| TextInput::text("Cellule", cx)),
            scroll: VirtualRows::default(),
            reversed: false,
            rendered: Rc::new(Cell::new(0)),
        });
        let input = cx.update(|window, cx| {
            assert!(host.read(cx).rendered.get() < 1000);
            let input = host.read(cx).input.clone();
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            input
        });
        cx.simulate_input("brouillon de cellule");
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.scroll.scroll_to_item(9999, ScrollStrategy::Top);
                cx.notify();
            })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|_, cx| {
            host.update(cx, |host, cx| {
                host.reversed = true;
                cx.notify();
            })
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        cx.update(|_, cx| assert_eq!(input.read(cx).content.as_ref(), "brouillon de cellule"));
    }
}
