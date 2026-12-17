pub(crate) mod engine_ini;
pub(crate) mod home;

#[cfg(debug_assertions)]
pub(crate) mod combat_debug;

#[cfg(debug_assertions)]
pub(crate) mod gallery;

pub(crate) mod combat_history;

// Only the Drops widget is registered. Saved compass activation stays ignored.
pub(crate) mod overlay_editor;
