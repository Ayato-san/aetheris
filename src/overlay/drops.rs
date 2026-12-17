//! Presentation-independent state for the opt-in Drops widget (ADR 0016).
use crate::{
    companion::{Result, error},
    twitch_drops::{Campaign, Snapshot},
};
use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};

#[cfg(windows)]
mod windows;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub struct Config {
    pub enabled: bool,
    /// Position within the available client area, independent of resolution.
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            x: 0.9,
            y: 0.15,
            scale: 1.0,
        }
    }
}
impl Config {
    pub fn validate(&self) -> Result<()> {
        if !self.x.is_finite()
            || !(0.0..=1.0).contains(&self.x)
            || !self.y.is_finite()
            || !(0.0..=1.0).contains(&self.y)
            || !self.scale.is_finite()
            || !(0.5..=2.0).contains(&self.scale)
        {
            return Err(error("Position ou taille du widget Drops invalide."));
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct Widget {
    campaigns: Vec<Campaign>,
    selected: Option<String>,
    popup: bool,
}
impl Widget {
    /// Recompute against the clock even when no new HTTP response is available.
    pub fn update(&mut self, snapshot: &Snapshot, now: i64, enabled: bool) {
        self.campaigns = if enabled {
            snapshot
                .campaigns
                .iter()
                .filter(|c| c.visible_in_widget(snapshot, now))
                .cloned()
                .collect()
        } else {
            Vec::new()
        };
        self.campaigns
            .sort_by(|a, b| a.end_at.cmp(&b.end_at).then_with(|| a.id.cmp(&b.id)));
        if !self
            .campaigns
            .iter()
            .any(|c| Some(&c.id) == self.selected.as_ref())
        {
            self.selected = self.campaigns.first().map(|c| c.id.clone());
        }
        if self.campaigns.is_empty() {
            self.close();
        }
    }
    pub fn campaigns(&self) -> &[Campaign] {
        &self.campaigns
    }
    pub fn selected(&self) -> Option<&Campaign> {
        self.campaigns
            .iter()
            .find(|c| Some(&c.id) == self.selected.as_ref())
    }
    pub fn popup_open(&self) -> bool {
        self.popup
    }
    pub fn toggle(&mut self) {
        if self.popup {
            self.close();
        } else if let Some(first) = self.campaigns.first() {
            self.selected = Some(first.id.clone());
            self.popup = true;
        }
    }
    pub fn select(&mut self, id: &str) {
        if self.popup && self.campaigns.iter().any(|c| c.id == id) {
            self.selected = Some(id.into());
        }
    }
    /// Shared by Escape, an outside click and a loss of game foreground.
    pub fn close(&mut self) {
        self.popup = false;
    }
}

pub struct Runtime {
    config: Arc<Mutex<Config>>,
    #[cfg(windows)]
    window: windows::Window,
}
impl Runtime {
    pub fn start(config: Config) -> Result<Self> {
        config.validate()?;
        let config = Arc::new(Mutex::new(config));
        #[cfg(windows)]
        let window = windows::Window::start(config.clone());
        Ok(Self {
            config,
            #[cfg(windows)]
            window,
        })
    }
    pub fn configure(&self, config: Config) -> Result<()> {
        config.validate()?;
        *self.config.lock().unwrap() = config;
        Ok(())
    }
    /// Ephemeral, explicitly enabled test data; never written to the catalog.
    #[cfg(all(windows, debug_assertions))]
    pub fn set_debug_preview(&self, enabled: bool) {
        self.window.set_debug_preview(enabled);
    }
    pub fn status(&self) -> String {
        if !self.config.lock().unwrap().enabled {
            return "Widget Drops retiré".into();
        }
        #[cfg(windows)]
        {
            self.window.status()
        }
        #[cfg(not(windows))]
        {
            "Overlay Drops en jeu disponible sous Windows".into()
        }
    }
}

/// Clearly fictional, local-only content: never inserted into the real catalog.
pub fn preview() -> Snapshot {
    use crate::twitch_drops::{Region, Reward, UserState};
    Snapshot {
        refreshed_at: Some(0),
        downloaded_at: Some(0),
        campaigns: vec![Campaign {
            id: "preview-only".into(),
            title: Some("Aperçu fictif · Campagne Drops".into()),
            start_at: 0,
            end_at: 3_600_000,
            status: Some("ACTIVE".into()),
            rewards: Some(vec![Reward {
                name: Some("Récompense d’exemple".into()),
                tier_name: Some("Palier d’exemple".into()),
                image_url: None,
                required_minutes: Some(60),
                required_subs: Some(0),
                raw_tier: serde_json::Value::Null,
            }]),
            raw: serde_json::Value::Null,
            game: serde_json::Value::Null,
            source_url: "Aperçu fictif".into(),
            first_observed_at: 0,
            last_observed_at: 0,
            last_source_scan_at: Some(0),
            present: true,
            user: UserState {
                region: Region::Unconfirmed,
                ..Default::default()
            },
        }],
        ..Default::default()
    }
}

#[cfg(test)]
mod tests;
