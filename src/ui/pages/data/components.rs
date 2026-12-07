//! Shared pieces of the player Data views.
use super::*;

pub(super) fn slider_state(mut levels: Vec<f64>, selected: i64) -> SliderState {
    if levels.is_empty() {
        levels.push(0.);
    }
    let min = levels[0];
    let value = levels
        .iter()
        .find(|&&n| n == selected as f64)
        .copied()
        .unwrap_or(min);
    if levels.len() == 1 {
        levels.push(min + 1.);
    }
    SliderState {
        min,
        max: *levels.last().expect("nonempty levels"),
        value,
        steps: levels,
        snap: true,
        keyboard_increment: 1.,
    }
}
pub(super) fn message(title: &str, detail: &str) -> AnyElement {
    div()
        .flex()
        .flex_col()
        .gap_2()
        .p_4()
        .bg(rgb(theme::PANEL))
        .border_1()
        .border_color(rgb(t::TOKEN_AION2_PALETTE_BORDER))
        .rounded_md()
        .child(div().font_weight(FontWeight::BOLD).child(title.to_owned()))
        .child(
            div()
                .text_sm()
                .text_color(rgb(theme::TEXT_MUTED))
                .child(detail.to_owned()),
        )
        .into_any_element()
}
pub(super) fn family_id(family: Family) -> &'static str {
    match family {
        Family::Items => "items",
        Family::Skills => "skills",
        Family::Abnormals => "abnormals",
        Family::Sprites => "sprites",
        Family::Resources(f) => f.key(),
    }
}
pub(super) fn results_table() -> Table {
    Table::new(vec![
        Column::new("name", "Nom", ColumnWidth::Flexible { min: 250. }),
        Column::new("family", "Famille", ColumnWidth::Fixed(180.)),
        Column::new("id", "ID source", ColumnWidth::Fixed(110.)),
        Column::new("change", "Changement", ColumnWidth::Fixed(140.)),
    ])
    .expect("result columns")
    .aion2()
    .fit_content()
}
pub(super) fn change_badge(kind: Option<&str>) -> AnyElement {
    let (label, color) = match kind {
        Some("added") => ("NOUVEAU", theme::SUCCESS),
        Some("modified") => ("MODIFIÉ", theme::WARNING),
        Some("deleted") => ("SUPPRIMÉ", theme::DANGER),
        _ => ("", theme::TEXT_MUTED),
    };
    div()
        .text_xs()
        .text_color(rgb(color))
        .when(!label.is_empty(), |d| {
            d.border_1()
                .border_color(rgb(color))
                .rounded_sm()
                .px_3()
                .py_1()
        })
        .child(label)
        .into_any_element()
}
#[cfg(debug_assertions)]
pub(super) fn coverage_label(state: &str) -> &str {
    match state {
        "verified" => "Vérifié",
        "partial" => "Partiel",
        "uninterpreted" => "Non interprété",
        "not_found" => "Non trouvé",
        "not_researched" => "Non recherché",
        "failed" => "Échec",
        _ => state,
    }
}
pub(super) fn category_icon(
    family: Option<Family>,
    view: Option<View>,
    size: f32,
    color: u32,
) -> AnyElement {
    let (w, h, c) = (px(size), px(size), rgb(color));
    match (family, view) {
        (_, Some(View::Changes)) => icons::ClockRotateLeftIcon::new(w, h, c).into_any_element(),
        #[cfg(debug_assertions)]
        (_, Some(View::Coverage)) => icons::TablesIcon::new(w, h, c).into_any_element(),
        (Some(Family::Items), _) => icons::EquipmentsIcon::new(w, h, c).into_any_element(),
        (Some(Family::Skills), _) => icons::SkillsIcon::new(w, h, c).into_any_element(),
        (Some(Family::Abnormals), _) => icons::StatusEffectIcon::new(w, h, c).into_any_element(),
        (Some(Family::Resources(f)), _) => match f.key() {
            "item_sets" => icons::ArmorIcon::new(w, h, c).into_any_element(),
            "craft_recipes" | "conversion_recipes" => {
                icons::RecipesIcon::new(w, h, c).into_any_element()
            }
            "quests" => icons::QuestsIcon::new(w, h, c).into_any_element(),
            "achievements" | "achievement_groups" => {
                icons::AchievementsIcon::new(w, h, c).into_any_element()
            }
            "world_maps" | "world_subzones" => icons::RegionsIcon::new(w, h, c).into_any_element(),
            "world_dungeons" | "world_dungeon_groups" => {
                icons::DungeonsIcon::new(w, h, c).into_any_element()
            }
            "supply_requests" | "supply_request_groups" => {
                icons::AbyssesSupplyRequestsIcon::new(w, h, c).into_any_element()
            }
            "titles" => icons::TitlesIcon::new(w, h, c).into_any_element(),
            "battle_passes" | "battle_pass_groups" => {
                icons::DaevaPassIcon::new(w, h, c).into_any_element()
            }
            "world_npcs" => icons::NpcsIcon::new(w, h, c).into_any_element(),
            "wings" => icons::WingsIcon::new(w, h, c).into_any_element(),
            "pets" | "pet_collections" => icons::PetsIcon::new(w, h, c).into_any_element(),
            "daevanion_boards" | "daevanion_nodes" => {
                icons::DaevanionNodesIcon::new(w, h, c).into_any_element()
            }
            _ => icons::LayerGroupIcon::new(w, h, c).into_any_element(),
        },
        _ => icons::LayerGroupIcon::new(w, h, c).into_any_element(),
    }
}
