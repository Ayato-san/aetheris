//! The two independent tab groups in Penpot boards 03 and 09–19.
//! SQL grouping records belong inside these panels, never in the home grid.
use super::*;

pub(super) struct Tab {
    pub title: &'static str,
    pub sources: &'static [&'static str],
    pub relations: &'static [&'static str],
    pub targets: &'static [&'static str],
}
macro_rules! tab {
    ($title:expr, $sources:expr, $relations:expr, $targets:expr $(,)?) => {
        Tab {
            title: $title,
            sources: $sources,
            relations: $relations,
            targets: $targets,
        }
    };
}
pub(super) struct Layout {
    pub primary: &'static [Tab],
    pub related: &'static [Tab],
}
pub(super) fn layout(family: Family) -> Layout {
    match family {
        Family::Items => Layout {
            primary: &[
                tab!("Amélioration", &[], &[], &[]),
                tab!("Décomposition", &[], &[], &[]),
            ],
            related: &[
                tab!("Obtention", &[], &[], &[]),
                tab!("Utilisations", &[], &[], &[]),
                tab!("Bonus d’ensemble", &[], &["Ensemble"], &["item_sets"]),
            ],
        },
        Family::Skills => Layout {
            primary: &[
                tab!("Progression", &["PROGRESSION"], &[], &[]),
                tab!(
                    "Effets",
                    &["EFFECT", "PARAMETERS"],
                    &["Compétences et états"],
                    &["abnormals"],
                ),
                tab!("Acquisition", &["ACTIVATION"], &[], &[]),
                tab!(
                    "Spécialisations",
                    &["SPECIALIZATIONS"],
                    &["Effets et spécialisations"],
                    &[],
                ),
            ],
            related: &[
                tab!(
                    "Effets",
                    &["EFFECT", "PARAMETERS"],
                    &["Compétences et états"],
                    &["abnormals"],
                ),
                tab!("Compétences liées", &[], &[], &["skills"]),
                tab!("Acquisition", &["catalogue_conditions"], &[], &[]),
            ],
        },
        Family::Abnormals => Layout {
            primary: &[
                tab!("Effets", &["EFFECT"], &[], &[]),
                tab!("Paramètres par niveau", &["PARAMETERS"], &[], &[]),
                tab!("Cumul", &["STACKING"], &[], &[]),
            ],
            related: &[
                tab!(
                    "Compétences liées",
                    &[],
                    &["Compétences et états"],
                    &["skills"],
                ),
                tab!("Sources", &[], &[], &["items"]),
            ],
        },
        _ => match family_id(family) {
            "craft_recipes" | "conversion_recipes" => Layout {
                primary: &[
                    tab!(
                        "Ingrédients",
                        &["recipe_components", "recipe_component_options"],
                        &[],
                        &[],
                    ),
                    tab!("Résultats", &["recipe_results", "recipe_rates"], &[], &[]),
                    tab!(
                        "Conditions",
                        &["catalogue_conditions", "recipe_costs"],
                        &[],
                        &[],
                    ),
                ],
                related: &[
                    tab!("Produits", &[], &["Produits"], &[]),
                    tab!(
                        "Utilisations",
                        &[],
                        &[],
                        &["craft_recipes", "conversion_recipes"],
                    ),
                    tab!("Sources", &[], &[], &["items", "world_npcs"]),
                ],
            },
            "quests" => Layout {
                primary: &[
                    tab!("Objectifs", &["quest_steps", "quest_objectives"], &[], &[]),
                    tab!(
                        "Récompenses",
                        &["quest_reward_groups", "quest_rewards"],
                        &[],
                        &[],
                    ),
                    tab!("Chaîne de quêtes", &[], &[], &["quests"]),
                    tab!("Carte", &[], &[], &["world_maps", "world_subzones"]),
                ],
                related: &[
                    tab!("PNJ", &[], &[], &["world_npcs"]),
                    tab!("Récompenses", &[], &["Récompenses de quête"], &[]),
                    tab!("Prérequis", &["catalogue_conditions"], &[], &[]),
                    tab!("Quête suivante", &[], &["Quête suivante"], &[]),
                ],
            },
            "world_dungeons" => Layout {
                primary: &[
                    tab!(
                        "Pools de butin",
                        &["dungeon_reward_rolls"],
                        &["Butin de donjon"],
                        &["loot_tables"],
                    ),
                    tab!(
                        "Conditions d’entrée",
                        &[
                            "world_dungeon_levels",
                            "catalogue_conditions",
                            "catalogue_costs",
                        ],
                        &[],
                        &[],
                    ),
                    tab!("Carte", &[], &[], &["world_maps"]),
                ],
                related: &[
                    tab!("Récompenses", &[], &["Butin de donjon"], &["items"]),
                    tab!("Boss", &[], &[], &["world_npcs"]),
                    tab!("Quêtes liées", &[], &[], &["quests"]),
                ],
            },
            "loot_tables" => Layout {
                primary: &[
                    tab!("Contenu", &["item_rewards"], &["Contenu"], &[]),
                    tab!(
                        "Récompenses au choix",
                        &["reward_pool_entries"],
                        &["Contenu du pool"],
                        &[],
                    ),
                    tab!(
                        "Pools de butin",
                        &["dungeon_reward_rolls"],
                        &["Butin de donjon"],
                        &[],
                    ),
                ],
                related: &[
                    tab!(
                        "Obtention",
                        &[],
                        &[],
                        &["world_dungeons", "quests", "world_npcs"],
                    ),
                    tab!("Utilisations", &[], &[], &["items"]),
                ],
            },
            "world_npcs" => Layout {
                primary: &[
                    tab!("Quêtes", &[], &[], &["quests"]),
                    tab!("Butin", &["world_npc_loot"], &["Butin et obtention"], &[]),
                    tab!("Compétences", &["world_npc_skills"], &["Compétences"], &[]),
                    tab!(
                        "Apparitions",
                        &["world_spawners", "world_periodic_spawns"],
                        &[],
                        &[],
                    ),
                ],
                related: &[
                    tab!(
                        "Apparitions",
                        &[],
                        &[],
                        &["world_spawners", "world_periodic_spawns"],
                    ),
                    tab!("Trajets", &["world_routes"], &[], &[]),
                    tab!("Ressources", &[], &[], &["world_map_assets"]),
                ],
            },
            "achievements" => Layout {
                primary: &[
                    tab!(
                        "Objectifs",
                        &["achievement_steps", "achievement_objectives"],
                        &[],
                        &[],
                    ),
                    tab!("Paliers", &["achievement_rewards"], &[], &[]),
                    tab!("Récompenses", &["catalogue_item_links"], &[], &[]),
                    tab!("Prérequis", &["catalogue_conditions"], &[], &[]),
                ],
                related: &[
                    tab!(
                        "Récompenses de palier",
                        &["achievement_rewards"],
                        &[],
                        &["items"],
                    ),
                    tab!(
                        "Récompenses de groupe",
                        &["achievement_groups", "achievement_group_rewards"],
                        &[],
                        &["achievement_groups"],
                    ),
                ],
            },
            "titles" => Layout {
                primary: &[
                    tab!(
                        "Effets équipés",
                        &["title_stats"],
                        &["Effets du titre"],
                        &[],
                    ),
                    tab!(
                        "Effets possédés",
                        &["title_stats"],
                        &["Effets du titre"],
                        &[],
                    ),
                    tab!("Acquisition", &["catalogue_conditions"], &[], &[]),
                ],
                related: &[
                    tab!("Obtention", &[], &[], &["items"]),
                    tab!("Exploits liés", &[], &[], &["achievements"]),
                ],
            },
            "battle_passes" => Layout {
                primary: &[
                    tab!(
                        "Paliers de récompenses",
                        &[
                            "battle_pass_rewards",
                            "battle_pass_levels",
                            "catalogue_item_links",
                        ],
                        &[],
                        &[],
                    ),
                    tab!(
                        "Missions",
                        &["event_missions", "mission_group_sets"],
                        &[],
                        &["event_missions"],
                    ),
                    tab!(
                        "Conditions",
                        &["catalogue_conditions", "catalogue_costs"],
                        &[],
                        &[],
                    ),
                ],
                related: &[
                    tab!(
                        "Saison",
                        &["seasons", "battle_pass_groups", "catalogue_periods"],
                        &[],
                        &["seasons", "battle_pass_groups"],
                    ),
                    tab!("Progression", &[], &[], &["achievements"]),
                ],
            },
            "world_maps" => Layout {
                primary: &[
                    tab!("Carte", &["world_map_assets"], &[], &[]),
                    tab!("Zones", &["world_subzones"], &[], &["world_subzones"]),
                ],
                related: &[
                    tab!("PNJ", &[], &[], &["world_npcs"]),
                    tab!("Donjons", &[], &[], &["world_dungeons"]),
                    tab!("Quêtes", &[], &[], &["quests"]),
                ],
            },
            "item_sets" => Layout {
                primary: &[
                    tab!("Pièces", &["item_set_members"], &["Ensemble"], &["items"]),
                    tab!("Bonus d’ensemble", &["item_set_bonuses"], &[], &[]),
                ],
                related: &[tab!("Objets", &[], &["Ensemble"], &["items"])],
            },
            "supply_requests" => Layout {
                primary: &[
                    tab!(
                        "Objectifs",
                        &["supply_request_groups", "catalogue_item_links"],
                        &[],
                        &[],
                    ),
                    tab!("Récompenses", &["supply_request_rewards"], &[], &[]),
                    tab!(
                        "Conditions",
                        &["catalogue_conditions", "catalogue_periods"],
                        &[],
                        &[],
                    ),
                ],
                related: &[
                    tab!("Objets", &[], &[], &["items"]),
                    tab!(
                        "Variantes",
                        &["supply_request_groups"],
                        &[],
                        &["supply_request_groups"],
                    ),
                ],
            },
            "wings" => Layout {
                primary: &[
                    tab!("Effets", &["wing_effect_stats"], &[], &[]),
                    tab!(
                        "Amélioration",
                        &["wing_enchant_levels", "wing_enchant_costs"],
                        &[],
                        &[],
                    ),
                ],
                related: &[tab!("Obtention", &[], &[], &["items"])],
            },
            _ => Layout {
                primary: &[tab!("Informations", &[], &[], &[])],
                related: &[],
            },
        },
    }
}

pub(super) fn chest() -> Layout {
    Layout {
        primary: &[
            tab!("Contenu", &[], &["Contenu"], &[]),
            tab!("Récompenses au choix", &[], &["Récompenses au choix"], &[]),
            tab!("Pools de butin", &[], &["Pools de butin"], &[]),
        ],
        related: &[
            tab!("Obtention", &[], &[], &[]),
            tab!("Utilisations", &[], &[], &[]),
        ],
    }
}
