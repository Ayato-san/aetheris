pub(crate) mod engine_ini;
pub(crate) mod game_data;
pub(crate) mod home;

#[cfg(debug_assertions)]
pub(crate) mod combat_debug;

#[cfg(debug_assertions)]
pub(crate) mod game_data_debug;
#[cfg(debug_assertions)]
mod game_data_item;
#[cfg(debug_assertions)]
mod game_data_sprite;

#[cfg(debug_assertions)]
pub(crate) mod gallery;

pub(crate) mod combat_history;

// The orientation overlay is temporarily withdrawn until passive tracking is
// validated. Keep overlay_editor.rs unregistered so saved activation cannot
// start its capture or native window during application startup.

#[cfg(debug_assertions)]
mod catalogue_card;
#[cfg(debug_assertions)]
mod game_data_definition;
