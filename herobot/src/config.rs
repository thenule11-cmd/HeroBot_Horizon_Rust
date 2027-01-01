use std::fs;
use std::path::Path;

#[derive(Clone, Debug)]
pub struct HeroBotConfig {
    pub enabled: bool,
    pub allow_spawning_offline_players: bool,
    pub allow_listing_bot_players: bool,
    pub bot_lag_attacks: bool,
    pub bot_lag_uses: bool,
    pub auto_jump_parity: bool,
    pub spear_parity: bool,
    pub debug_bot_vectors: bool,
    pub show_hud_badge: bool,
    pub bot_ping_to_ticks: f64,
    pub simulated_ping_ms: f64,
    pub menu_key: String,
}

impl Default for HeroBotConfig {
    fn default() -> Self {
        Self {
            enabled: true,
            allow_spawning_offline_players: true,
            allow_listing_bot_players: true,
            bot_lag_attacks: false,
            bot_lag_uses: false,
            auto_jump_parity: true,
            spear_parity: true,
            debug_bot_vectors: true,
            show_hud_badge: true,
            bot_ping_to_ticks: 25.0,
            simulated_ping_ms: 50.0,
            menu_key: "key.keyboard.f9".to_string(),
        }
    }
}

impl HeroBotConfig {
    pub fn load(&mut self, path: &Path) {
        let Ok(text) = fs::read_to_string(path) else {
            return;
        };
        for raw in text.lines() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((k, v)) = line.split_once('=') else {
                continue;
            };
            let key = k.trim();
            let val = v.trim();
            match key {
                "enabled" => self.enabled = parse_bool(val, self.enabled),
                "allowSpawningOfflinePlayers" => {
                    self.allow_spawning_offline_players =
                        parse_bool(val, self.allow_spawning_offline_players);
                }
                "allowListingBotPlayers" => {
                    self.allow_listing_bot_players =
                        parse_bool(val, self.allow_listing_bot_players);
                }
                "botLagAttacks" => self.bot_lag_attacks = parse_bool(val, self.bot_lag_attacks),
                "botLagUses" => self.bot_lag_uses = parse_bool(val, self.bot_lag_uses),
                "autoJumpParity" => self.auto_jump_parity = parse_bool(val, self.auto_jump_parity),
                "spearParity" => self.spear_parity = parse_bool(val, self.spear_parity),
                "debugBotVectors" => {
                    self.debug_bot_vectors = parse_bool(val, self.debug_bot_vectors);
                }
                "showHudBadge" => self.show_hud_badge = parse_bool(val, self.show_hud_badge),
                "botPingToTicks" => {
                    if let Ok(n) = val.parse::<f64>() {
                        self.bot_ping_to_ticks = n.clamp(5.0, 100.0);
                    }
                }
                "simulatedPingMs" => {
                    if let Ok(n) = val.parse::<f64>() {
                        self.simulated_ping_ms = n.clamp(0.0, 500.0);
                    }
                }
                "menuKey" => {
                    if !val.is_empty() {
                        self.menu_key = val.to_string();
                    }
                }
                _ => {}
            }
        }
    }

    pub fn save(&self, path: &Path) {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        let body = format!(
            "# HeRoBot (Horizon) config\n\
             enabled={}\n\
             allowSpawningOfflinePlayers={}\n\
             allowListingBotPlayers={}\n\
             botLagAttacks={}\n\
             botLagUses={}\n\
             autoJumpParity={}\n\
             spearParity={}\n\
             debugBotVectors={}\n\
             showHudBadge={}\n\
             botPingToTicks={:.0}\n\
             simulatedPingMs={:.0}\n\
             menuKey={}\n",
            self.enabled,
            self.allow_spawning_offline_players,
            self.allow_listing_bot_players,
            self.bot_lag_attacks,
            self.bot_lag_uses,
            self.auto_jump_parity,
            self.spear_parity,
            self.debug_bot_vectors,
            self.show_hud_badge,
            self.bot_ping_to_ticks,
            self.simulated_ping_ms,
            self.menu_key,
        );
        let _ = fs::write(path, body);
    }

    pub fn ping_delay_ticks(&self) -> u64 {
        let rate = self.bot_ping_to_ticks.max(1.0);
        (self.simulated_ping_ms / rate).round().max(0.0) as u64
    }
}

fn parse_bool(s: &str, fallback: bool) -> bool {
    match s.to_ascii_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => true,
        "false" | "0" | "no" | "off" => false,
        _ => fallback,
    }
}
