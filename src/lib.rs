use mod_api::{
    self, ClientHost, ClientTickPostEvent, Command, CommandArgumentValue, CommandSource,
    DrawContext, EntityRef, FakePlayerPresence, Flow, GuiVertex, Hooks, KeyRegistration,
    RegisterCommandsEvent, Registrar, RegistrationContext, RenderGuiPostEvent,
    RunModCommandEvent, ScreenKeyPressedPreEvent, ScreenMouseButtonPressedPreEvent,
    ScreenMouseButtonReleasedPreEvent, ScreenRenderPostEvent, ScreenRenderPreEvent, ServerHost,
    ServerTickEvent, SpawnReason, SubmitCustomGeometryEvent, Text, WorldDepth, WorldLine,
};
use std::f32::consts::FRAC_PI_2;
use std::sync::{Mutex, MutexGuard};

mod bot;
mod config;

const ID: &str = "herobot";

// HeRoBot palette inspired by the cyborg penguin logo (gold/red/violet)
const ACCENT: u32 = 0xFFFA_CC15; // gold yellow
const ACCENT_DIM: u32 = 0xFF3E_3410;
const CYBORG_RED: u32 = 0xFFEF_4444;
const PANEL_BG: u32 = 0xE614_1316;
const CARD_BG: u32 = 0x16FF_FFFF;
const BORDER: u32 = 0x2BFF_FFFF;
const WHITE: u32 = 0xFFF7_F5EE;
const MUTED: u32 = 0xFF9E_9AA6;
const DARK: u32 = 0xFF1A_1506;

struct State {
    cfg: config::HeroBotConfig,
    roster: bot::BotRegistry,
    server: bot::ServerBotManager,
    tick_counter: u64,
    loaded: bool,
    dirty: bool,
    pending_close: bool,
    binding_menu: bool,
    new_menu_key: Option<String>,
    dragging: Option<usize>, // 0 = ping-to-ticks, 1 = simulated ping ms
    status_note: String,
    last_player_pos: [f64; 3],
}

impl Default for State {
    fn default() -> Self {
        Self {
            cfg: config::HeroBotConfig::default(),
            roster: bot::BotRegistry::default(),
            server: bot::ServerBotManager::default(),
            tick_counter: 0,
            loaded: false,
            dirty: false,
            pending_close: false,
            binding_menu: false,
            new_menu_key: None,
            dragging: None,
            status_note: "Commands ready: /playerspawn <name> | /player <name> <action>".to_string(),
            last_player_pos: [0.0, 64.0, 0.0],
        }
    }
}

#[derive(Clone, Copy)]
enum Hit {
    Close,
    Toggle(&'static str),
    Slider(usize),
    SpawnBot,
    ClearBots,
    RebindMenu,
}

const TOGGLES: [(&str, &str); 8] = [
    ("enabled", "HeRoBot Enabled"),
    ("allowSpawningOfflinePlayers", "Allow Offline Players"),
    ("allowListingBotPlayers", "List Bots in Tab"),
    ("botLagAttacks", "Lag Bot Attacks"),
    ("botLagUses", "Lag Bot Uses"),
    ("autoJumpParity", "Auto-Jump Parity"),
    ("spearParity", "Spear Parity"),
    ("debugBotVectors", "Bot Debug Vectors"),
];

fn toggle_value(cfg: &config::HeroBotConfig, key: &str) -> bool {
    match key {
        "enabled" => cfg.enabled,
        "allowSpawningOfflinePlayers" => cfg.allow_spawning_offline_players,
        "allowListingBotPlayers" => cfg.allow_listing_bot_players,
        "botLagAttacks" => cfg.bot_lag_attacks,
        "botLagUses" => cfg.bot_lag_uses,
        "autoJumpParity" => cfg.auto_jump_parity,
        "spearParity" => cfg.spear_parity,
        _ => cfg.debug_bot_vectors,
    }
}

fn flip_toggle(cfg: &mut config::HeroBotConfig, key: &str) {
    match key {
        "enabled" => cfg.enabled = !cfg.enabled,
        "allowSpawningOfflinePlayers" => {
            cfg.allow_spawning_offline_players = !cfg.allow_spawning_offline_players;
        }
        "allowListingBotPlayers" => {
            cfg.allow_listing_bot_players = !cfg.allow_listing_bot_players;
        }
        "botLagAttacks" => cfg.bot_lag_attacks = !cfg.bot_lag_attacks,
        "botLagUses" => cfg.bot_lag_uses = !cfg.bot_lag_uses,
        "autoJumpParity" => cfg.auto_jump_parity = !cfg.auto_jump_parity,
        "spearParity" => cfg.spear_parity = !cfg.spear_parity,
        _ => cfg.debug_bot_vectors = !cfg.debug_bot_vectors,
    }
}

fn panel_rect(w: f32, h: f32) -> [f32; 4] {
    let pw = 560.0_f32.min(w - 32.0);
    let ph = 390.0_f32.min(h - 32.0);
    [((w - pw) * 0.5).floor(), ((h - ph) * 0.5).floor(), pw, ph]
}

fn layout(w: f32, h: f32) -> Vec<([f32; 4], Hit)> {
    let [px, py, pw, _ph] = panel_rect(w, h);
    let mut out = Vec::new();
    out.push(([px + pw - 36.0, py + 12.0, 24.0, 24.0], Hit::Close));

    let gx = px + 18.0;
    let gw = pw - 36.0;
    let bw = (gw - 10.0) * 0.5;
    for (idx, &(k, _)) in TOGGLES.iter().enumerate() {
        let r = idx / 2;
        let c = idx % 2;
        out.push(([gx + c as f32 * (bw + 10.0), py + 66.0 + r as f32 * 36.0, bw, 30.0], Hit::Toggle(k)));
    }
    out.push(([gx, py + 220.0, bw, 34.0], Hit::Slider(0)));
    out.push(([gx + bw + 10.0, py + 220.0, bw, 34.0], Hit::Slider(1)));
    let tw = (gw - 16.0) / 3.0;
    out.push(([gx, py + 274.0, tw, 32.0], Hit::SpawnBot));
    out.push(([gx + tw + 8.0, py + 274.0, tw, 32.0], Hit::ClearBots));
    out.push(([gx + (tw + 8.0) * 2.0, py + 274.0, tw, 32.0], Hit::RebindMenu));
    out
}

fn inside([x, y, w, h]: [f32; 4], [mx, my]: [f32; 2]) -> bool {
    mx >= x && mx < x + w && my >= y && my < y + h
}

fn rounded_outline([x, y, w, h]: [f32; 4], r: f32) -> Vec<[f32; 2]> {
    const STEPS: usize = 6;
    let r = r.min(w * 0.5).min(h * 0.5).max(0.0);
    let corners = [
        (x + w - r, y + h - r),
        (x + r, y + h - r),
        (x + r, y + r),
        (x + w - r, y + r),
    ];
    let mut pts = Vec::with_capacity(4 * (STEPS + 1));
    for (q, (cx, cy)) in corners.into_iter().enumerate() {
        for s in 0..=STEPS {
            let a = (q as f32 + s as f32 / STEPS as f32) * FRAC_PI_2;
            pts.push([cx + r * a.cos(), cy + r * a.sin()]);
        }
    }
    pts
}

fn draw_rect(draw: &mut dyn DrawContext, rect: [f32; 4], r: f32, color: u32) {
    let [x, y, w, h] = rect;
    let pts = rounded_outline(rect, r);
    let center = GuiVertex { pos: [x + w * 0.5, y + h * 0.5], argb: color };
    let mut mesh = Vec::with_capacity(pts.len());
    for i in 0..pts.len() {
        let j = (i + 1) % pts.len();
        mesh.push([
            center,
            GuiVertex { pos: pts[i], argb: color },
            GuiVertex { pos: pts[j], argb: color },
        ]);
    }
    draw.triangles(&mesh);
}

fn draw_outline(draw: &mut dyn DrawContext, rect: [f32; 4], r: f32, color: u32) {
    let outer = rounded_outline(rect, r);
    let inner = rounded_outline([rect[0] + 1.0, rect[1] + 1.0, rect[2] - 2.0, rect[3] - 2.0], (r - 1.0).max(0.0));
    let mut mesh = Vec::new();
    for i in 0..outer.len() {
        let j = (i + 1) % outer.len();
        let a = GuiVertex { pos: outer[i], argb: color };
        let b = GuiVertex { pos: outer[j], argb: color };
        let c = GuiVertex { pos: inner[j], argb: color };
        let d = GuiVertex { pos: inner[i], argb: color };
        mesh.extend([[a, b, c], [a, c, d]]);
    }
    draw.triangles(&mesh);
}

fn pretty_key(key: &str) -> String {
    key.trim_start_matches("key.keyboard.")
        .trim_start_matches("key.")
        .replace('.', " ")
        .to_uppercase()
}

pub struct Mod {
    state: Mutex<State>,
}

impl Default for Mod {
    fn default() -> Self {
        Self { state: Mutex::new(State::default()) }
    }
}

impl Mod {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

#[mod_api::horizon_mod]
impl Hooks for Mod {
    fn register(&self, registrar: &mut dyn Registrar, _: &RegistrationContext) {
        registrar.register_key_mapping(
            KeyRegistration::new("herobot_menu", "key.keyboard.f9").label("HeRoBot Settings"),
        );
    }

    fn register_commands(
        &self,
        _: &mut dyn ServerHost,
        event: &mut RegisterCommandsEvent<'_>,
    ) {
        event.commands.extend([
            Command::new("playerspawn <name:word>"),
            Command::new("playerspawn <name:word> at <pos:vec3>"),
            Command::new("player list"),
            Command::new("player <name:word> stop"),
            Command::new("player <name:word> attack"),
            Command::new("player <name:word> use"),
            Command::new("player <name:word> jump"),
            Command::new("player <name:word> sprint"),
            Command::new("player <name:word> sneak"),
            Command::new("player <name:word> move forward"),
            Command::new("player <name:word> move backward"),
            Command::new("player <name:word> move left"),
            Command::new("player <name:word> move right"),
            Command::new("player <name:word> look <rot:rotation>"),
            Command::new("player <name:word> ping <ms:integer(0,1000)>"),
            Command::new("player <name:word> kill"),
            Command::new("player <name:word> disconnect"),
        ]);
    }

    fn run_mod_command(
        &self,
        host: &mut dyn ServerHost,
        event: &mut RunModCommandEvent<'_>,
    ) -> Flow {
        let root = event.command.literals.first().map(String::as_str);
        if !matches!(root, Some("playerspawn" | "player")) {
            return Flow::Continue;
        }

        let requester = match event.source {
            CommandSource::Player { player, .. } => Some(*player),
            _ => None,
        };
        let dim_id = match requester {
            Some(p) => p
                .dimension(host)
                .map(|id| id.to_string())
                .unwrap_or_else(|| "minecraft:overworld".to_string()),
            None => "minecraft:overworld".to_string(),
        };

        if root == Some("playerspawn") {
            let Some(CommandArgumentValue::String(name)) = event.command.argument("name") else {
                let _ = host.mod_command_fail(Text::literal("Usage: /playerspawn <name> [at <x y z>]"));
                return Flow::Cancel;
            };
            if !bot::valid_bot_name(name) {
                let _ = host.mod_command_fail(Text::literal("Bot name must be 1-16 chars (letters, digits, _)."));
                return Flow::Cancel;
            }
            let pos = match event.command.argument("pos") {
                Some(CommandArgumentValue::Vec3(v)) => *v,
                _ => event.command.position,
            };
            let [yaw, pitch] = event.command.rotation;
            let mut s = self.state();
            if !s.cfg.allow_spawning_offline_players {
                drop(s);
                let _ = host.mod_command_fail(Text::literal("HeRoBot: Offline player spawning is disabled (toggle in F9)."));
                return Flow::Cancel;
            }
            let ping_ms = s.cfg.simulated_ping_ms.round() as u32;
            // Remove any previous bot with the same name so we never leak duplicate bodies
            let old = s.server.remove_entry(&name);
            drop(s);
            if let Some(prev) = old {
                if let Some(h) = prev.handle {
                    let _ = h.remove_fake(host);
                }
                if let Some(body) = prev.body {
                    let _ = body.discard(host);
                }
            }

            let Some(level) = host.level(&dim_id) else {
                let _ = host.mod_command_fail(Text::literal(format!(
                    "HeRoBot: dimension '{}' is not loaded.",
                    dim_id
                )));
                return Flow::Cancel;
            };

            let uuid = bot::bot_uuid_from_name(&name);
            let handle = host.fake_player(level, uuid, &name);
            if let Some(h) = handle {
                let _ = h.entity().teleport_to(host, pos, Some([yaw, pitch]));
            }

            // Horizon fake players are intentionally bodyless server handles ("has no body in the level"),
            // so spawn a synced visible companion entity so the bot can be seen and tracked in-world.
            let body = spawn_visible_body(host, level, &name, pos, yaw, pitch);

            if handle.is_none() && body.is_none() {
                let msg = "HeRoBot: spawn failed. Make sure the chunk is loaded and Open to LAN (or use a server).";
                self.state().status_note = msg.to_string();
                let _ = host.mod_command_fail(Text::literal(msg));
                return Flow::Cancel;
            }

            let mut s = self.state();
            s.server.live.push(bot::LiveServerBot {
                name: name.clone(),
                uuid,
                handle,
                body,
                needs_presence: handle.is_some(),
                dim_id,
                pos,
                velocity: None,
                forward: 0.0,
                strafe: 0.0,
                jump: false,
                sprint: false,
                sneak: false,
                yaw,
                pitch,
                ping_ms,
                queue: std::collections::VecDeque::new(),
            });
            let active = s.server.live.len();
            let feedback = match (handle.is_some(), body.is_some()) {
                (true, true) => format!(
                    "HeRoBot: spawned '{}' at ({:.1}, {:.1}, {:.1}) [live fake_player + visible body, {} active].",
                    name, pos[0], pos[1], pos[2], active
                ),
                (true, false) => format!(
                    "HeRoBot: spawned headless '{}' at ({:.1}, {:.1}, {:.1}) [fake_player active; chunk blocked body entity].",
                    name, pos[0], pos[1], pos[2]
                ),
                (false, true) => format!(
                    "HeRoBot: placed visible body '{}' at ({:.1}, {:.1}, {:.1}). Open to LAN or use a server for full fake_player physics & chunk loading.",
                    name, pos[0], pos[1], pos[2]
                ),
                (false, false) => unreachable!(),
            };
            s.status_note = feedback.clone();
            drop(s);
            let _ = host.commands().feedback(Text::literal(feedback));
            return Flow::Cancel;
        }

        // /player ...
        let sub = event.command.literals.get(1).map(String::as_str);
        if sub == Some("list") {
            let s = self.state();
            let msg = if s.server.live.is_empty() {
                "HeRoBot: no active server bots.".to_string()
            } else {
                let names: Vec<String> = s
                    .server
                    .live
                    .iter()
                    .map(|b| format!("{} ({}ms)", b.name, b.ping_ms))
                    .collect();
                format!("HeRoBot active bots ({}): {}", names.len(), names.join(", "))
            };
            drop(s);
            let _ = host.commands().feedback(Text::literal(msg));
            return Flow::Cancel;
        }

        let Some(CommandArgumentValue::String(name)) = event.command.argument("name") else {
            let _ = host.mod_command_fail(Text::literal("Usage: /player <name> <action>"));
            return Flow::Cancel;
        };

        let mut s = self.state();
        let reply = match sub {
            Some("stop") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::Stop { name: name.clone() });
                format!("HeRoBot: stopped '{}'.", name)
            }
            Some("attack") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::EnqueueAction {
                    name: name.clone(),
                    action: bot::BotAction::Attack,
                });
                format!("HeRoBot: queued attack for '{}'.", name)
            }
            Some("use") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::EnqueueAction {
                    name: name.clone(),
                    action: bot::BotAction::Use,
                });
                format!("HeRoBot: queued use for '{}'.", name)
            }
            Some("jump") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bot::BotFlag::Jump,
                });
                format!("HeRoBot: toggled jump for '{}'.", name)
            }
            Some("sprint") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bot::BotFlag::Sprint,
                });
                format!("HeRoBot: toggled sprint for '{}'.", name)
            }
            Some("sneak") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::ToggleFlag {
                    name: name.clone(),
                    flag: bot::BotFlag::Sneak,
                });
                format!("HeRoBot: toggled sneak for '{}'.", name)
            }
            Some("move") => {
                let dir = event.command.literals.get(2).map(String::as_str);
                let (fwd, strf) = match dir {
                    Some("forward") => (1.0, 0.0),
                    Some("backward") => (-1.0, 0.0),
                    Some("left") => (0.0, 1.0),
                    Some("right") => (0.0, -1.0),
                    _ => (0.0, 0.0),
                };
                s.server.pending_cmds.push_back(bot::ServerBotCmd::SetMove {
                    name: name.clone(),
                    forward: fwd,
                    strafe: strf,
                });
                format!("HeRoBot: '{}' moving {}.", name, dir.unwrap_or("stop"))
            }
            Some("look") => {
                let Some(CommandArgumentValue::Rotation(rot)) = event.command.argument("rot") else {
                    drop(s);
                    let _ = host.mod_command_fail(Text::literal("Usage: /player <name> look <yaw> <pitch>"));
                    return Flow::Cancel;
                };
                s.server.pending_cmds.push_back(bot::ServerBotCmd::Look {
                    name: name.clone(),
                    yaw: rot[0],
                    pitch: rot[1],
                });
                format!("HeRoBot: '{}' facing yaw={:.1}, pitch={:.1}.", name, rot[0], rot[1])
            }
            Some("ping") => {
                let Some(CommandArgumentValue::Integer(ms)) = event.command.argument("ms") else {
                    drop(s);
                    let _ = host.mod_command_fail(Text::literal("Usage: /player <name> ping <0-1000>"));
                    return Flow::Cancel;
                };
                let clamped = (*ms).clamp(0, 1000) as u32;
                s.server.pending_cmds.push_back(bot::ServerBotCmd::SetPing {
                    name: name.clone(),
                    ping_ms: clamped,
                });
                format!("HeRoBot: set '{}' ping to {} ms.", name, clamped)
            }
            Some("kill") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::Remove {
                    name: name.clone(),
                    kick: false,
                    requester,
                });
                format!("HeRoBot: removing '{}'.", name)
            }
            Some("disconnect") => {
                s.server.pending_cmds.push_back(bot::ServerBotCmd::Remove {
                    name: name.clone(),
                    kick: true,
                    requester,
                });
                format!("HeRoBot: disconnecting '{}'.", name)
            }
            _ => {
                drop(s);
                let _ = host.mod_command_fail(Text::literal("Unknown /player action."));
                return Flow::Cancel;
            }
        };
        drop(s);
        let _ = host.commands().feedback(Text::literal(reply));
        Flow::Cancel
    }

    fn server_tick(&self, host: &mut dyn ServerHost, _: &mut ServerTickEvent<'_>) {
        // Drain queued command mutations safely outside run_mod_command
        let (cmds, step_now, now_tick, cfg_snap) = {
            let mut s = self.state();
            let cmds: Vec<bot::ServerBotCmd> = s.server.pending_cmds.drain(..).collect();
            let step_now = s.server.should_step_now();
            (cmds, step_now, s.server.server_tick_count, s.cfg.clone())
        };

        for cmd in cmds {
            match cmd {
                bot::ServerBotCmd::Spawn {
                    name,
                    dim_id,
                    pos,
                    yaw,
                    pitch,
                    requester,
                } => {
                    let Some(level) = host.level(&dim_id) else {
                        let msg = format!("HeRoBot: dimension '{}' is not loaded.", dim_id);
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg.clone()));
                        }
                        self.state().status_note = msg;
                        continue;
                    };
                    let uuid = bot::bot_uuid_from_name(&name);
                    let handle = host.fake_player(level, uuid, &name);
                    if let Some(h) = handle {
                        let _ = h.entity().teleport_to(host, pos, Some([yaw, pitch]));
                    }
                    let body = spawn_visible_body(host, level, &name, pos, yaw, pitch);
                    if handle.is_none() && body.is_none() {
                        let msg = "HeRoBot: Open to LAN or use a server to spawn live fake players.".to_string();
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg.clone()));
                        }
                        self.state().status_note = msg;
                        continue;
                    }

                    let mut s = self.state();
                    let old = s.server.remove_entry(&name);
                    s.server.live.push(bot::LiveServerBot {
                        name: name.clone(),
                        uuid,
                        handle,
                        body,
                        needs_presence: handle.is_some(),
                        dim_id,
                        pos,
                        velocity: None,
                        forward: 0.0,
                        strafe: 0.0,
                        jump: false,
                        sprint: false,
                        sneak: false,
                        yaw,
                        pitch,
                        ping_ms: cfg_snap.simulated_ping_ms.round() as u32,
                        queue: std::collections::VecDeque::new(),
                    });
                    s.status_note = format!("Spawned '{}' ({} active)", name, s.server.live.len());
                    drop(s);
                    if let Some(prev) = old {
                        if let Some(h) = prev.handle {
                            let _ = h.remove_fake(host);
                        }
                        if let Some(b_ent) = prev.body {
                            let _ = b_ent.discard(host);
                        }
                    }
                    if let Some(p) = requester {
                        let _ = p.tell(
                            host,
                            Text::literal(format!("HeRoBot: '{}' spawned at ({:.1}, {:.1}, {:.1}).", name, pos[0], pos[1], pos[2])),
                        );
                    }
                }
                bot::ServerBotCmd::Remove { name, kick, requester } => {
                    let removed = self.state().server.remove_entry(&name);
                    if let Some(b) = removed {
                        if let Some(h) = b.handle {
                            if kick {
                                let _ = h.disconnect(host, Text::literal("Disconnected by HeRoBot"));
                            } else {
                                let _ = h.remove_fake(host);
                            }
                        }
                        if let Some(body) = b.body {
                            let _ = body.discard(host);
                        }
                        let msg = format!("HeRoBot: '{}' removed.", name);
                        self.state().status_note = msg.clone();
                        if let Some(p) = requester {
                            let _ = p.tell(host, Text::literal(msg));
                        }
                    } else if let Some(p) = requester {
                        let _ = p.tell(host, Text::literal(format!("HeRoBot: bot '{}' not found.", name)));
                    }
                }
                bot::ServerBotCmd::SetMove { name, forward, strafe } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        b.forward = forward;
                        b.strafe = strafe;
                    }
                }
                bot::ServerBotCmd::ToggleFlag { name, flag } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        match flag {
                            bot::BotFlag::Jump => b.jump = !b.jump,
                            bot::BotFlag::Sprint => b.sprint = !b.sprint,
                            bot::BotFlag::Sneak => b.sneak = !b.sneak,
                        }
                    }
                }
                bot::ServerBotCmd::Stop { name } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        b.forward = 0.0;
                        b.strafe = 0.0;
                        b.jump = false;
                        b.sprint = false;
                        b.sneak = false;
                        b.queue.clear();
                    }
                }
                bot::ServerBotCmd::Look { name, yaw, pitch } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        b.yaw = yaw;
                        b.pitch = pitch;
                    }
                }
                bot::ServerBotCmd::SetPing { name, ping_ms } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        b.ping_ms = ping_ms;
                    }
                }
                bot::ServerBotCmd::EnqueueAction { name, action } => {
                    if let Some(b) = self.state().server.find_mut(&name) {
                        let delayed = match action {
                            bot::BotAction::Attack => cfg_snap.bot_lag_attacks,
                            bot::BotAction::Use => cfg_snap.bot_lag_uses,
                            _ => false,
                        };
                        let delay_ticks = if delayed {
                            (b.ping_ms as f64 / cfg_snap.bot_ping_to_ticks.max(1.0)).round() as u64
                        } else {
                            0
                        };
                        b.queue.push_back(bot::PendingAction {
                            execute_at_tick: now_tick.saturating_add(delay_ticks),
                            action,
                        });
                    }
                }
            }
        }

        if !step_now {
            return;
        }

        // Advance live bots at ~20 Hz using Horizon's real `apply_move` & sync visible body entity
        let snapshots: Vec<(String, Option<mod_api::PlayerRef>, Option<EntityRef>, bool, mod_api::PlayerInput, [f64; 3])> = {
            let mut s = self.state();
            for b in &mut s.server.live {
                while let Some(front) = b.queue.front() {
                    if front.execute_at_tick > now_tick {
                        break;
                    }
                    b.queue.pop_front();
                }
            }
            s.server
                .live
                .iter()
                .map(|b| (b.name.clone(), b.handle, b.body, b.needs_presence, b.to_input(), b.pos))
                .collect()
        };

        let mut results = Vec::with_capacity(snapshots.len());
        for (name, handle, body, needs_presence, input, cur_pos) in snapshots {
            let mut presence_applied = false;
            let mut next_pos = cur_pos;
            let mut mv = None;
            if let Some(h) = handle {
                if needs_presence {
                    let mut presence = FakePlayerPresence::default();
                    presence.chunk_tickets = true;
                    presence.natural_spawning = true;
                    presence.despawn_protection = true;
                    presence.spawners = true;
                    presence_applied = h.set_fake_presence(host, presence).is_ok();
                }
                mv = h.apply_move(host, input);
                if let Some(sim) = &mv {
                    next_pos = sim.position;
                }
            } else if input.forward.abs() > 0.01 || input.strafe.abs() > 0.01 {
                // Body-only preview movement when no LAN/server fake_player hub is active
                let rad = (input.yaw as f64).to_radians();
                let speed = if input.sprint { 0.28 } else { 0.21 };
                let dx = (-rad.sin() * input.forward as f64 + rad.cos() * input.strafe as f64) * speed;
                let dz = (rad.cos() * input.forward as f64 + rad.sin() * input.strafe as f64) * speed;
                next_pos[0] += dx;
                next_pos[2] += dz;
            }
            if let Some(ent) = body {
                let _ = ent.teleport_to(host, next_pos, Some([input.yaw, input.pitch]));
            }
            results.push((name, presence_applied, mv, next_pos));
        }

        let mut s = self.state();
        for (name, presence_applied, mv, next_pos) in results {
            if let Some(b) = s.server.find_mut(&name) {
                if presence_applied {
                    b.needs_presence = false;
                }
                b.pos = next_pos;
                if let Some(sim) = mv {
                    b.velocity = Some(sim.velocity);
                    b.sprint = sim.sprinting;
                }
            }
        }
    }

    fn client_tick_post(&self, host: &mut dyn ClientHost, _: &mut ClientTickPostEvent) {
        let instance_dir = host.instance_dir().to_path_buf();
        let cfg_path = instance_dir.join("config").join("herobot.txt");
        if let Some(player) = host.local_player() {
            if let Some(pos) = player.entity().position(host) {
                self.state().last_player_pos = pos;
            }
        }
        let mut s = self.state();
        s.tick_counter = s.tick_counter.saturating_add(1);
        let now_tick = s.tick_counter;
        if !s.loaded {
            s.cfg.load(&cfg_path);
            s.new_menu_key = Some(s.cfg.menu_key.clone());
            s.loaded = true;
        }
        let cfg_snap = s.cfg.clone();
        s.roster.tick_all(now_tick, &cfg_snap);
        if s.dirty && s.dragging.is_none() {
            s.cfg.save(&cfg_path);
            s.dirty = false;
        }
        let rebind = s.new_menu_key.take();
        let close_now = s.pending_close;
        s.pending_close = false;
        drop(s);

        if close_now {
            host.mod_screen_close(ID);
        }
        if let Some(key) = rebind {
            host.set_keybind(ID, "herobot_menu", &key, 0);
        }
        if host.consume_click(ID, "herobot_menu") {
            host.mod_screen_open(ID);
        }
    }

    fn render_gui_post(&self, host: &dyn ClientHost, event: &mut RenderGuiPostEvent<'_>) {
        let s = self.state();
        if !s.cfg.enabled || !s.cfg.show_hud_badge || host.mod_screen() == Some(ID) {
            return;
        }
        let total = s.server.live.len() + s.roster.bots.len();
        let label = format!(
            "HeRoBot · {} bots · {}t delay",
            total,
            s.cfg.ping_delay_ticks()
        );
        drop(s);
        let tw = event.draw.text_width(&label) as f32;
        event.draw.blur_region([12.0, 68.0, tw + 20.0, 22.0], 6.0, Some(10.0));
        draw_rect(&mut *event.draw, [12.0, 68.0, tw + 20.0, 22.0], 6.0, 0xB814_1316);
        draw_outline(&mut *event.draw, [12.0, 68.0, tw + 20.0, 22.0], 6.0, ACCENT);
        event.draw.text(&label, [22.0, 75.0], WHITE, false);
    }

    fn screen_render_pre(&self, host: &dyn ClientHost, _: &mut ScreenRenderPreEvent<'_>) -> Flow {
        if host.mod_screen() == Some(ID) { Flow::Cancel } else { Flow::Continue }
    }

    fn screen_render_post(&self, host: &dyn ClientHost, event: &mut ScreenRenderPostEvent) {
        if host.mod_screen() != Some(ID) {
            return;
        }
        let [_, _, sw, sh] = event.screen.rect;
        let mouse = event.screen.mouse;
        let mut s = self.state();
        let hits = layout(sw, sh);

        if let Some(idx) = s.dragging {
            for &(rect, hit) in &hits {
                if matches!(hit, Hit::Slider(j) if j == idx) {
                    let t = ((mouse[0] - rect[0] - 4.0) / (rect[2] - 8.0)).clamp(0.0, 1.0) as f64;
                    if idx == 0 {
                        s.cfg.bot_ping_to_ticks = (5.0 + t * 95.0).round();
                    } else {
                        s.cfg.simulated_ping_ms = (t * 500.0).round();
                    }
                    s.dirty = true;
                }
            }
        }

        let [px, py, pw, ph] = panel_rect(sw, sh);
        event.draw.blur_region([px, py, pw, ph], 12.0, Some(18.0));
        draw_rect(&mut *event.draw, [px, py, pw, ph], 12.0, PANEL_BG);
        draw_outline(&mut *event.draw, [px, py, pw, ph], 12.0, ACCENT);
        event.draw.text("HeRoBot", [px + 18.0, py + 18.0], WHITE, false);
        event.draw.text(
            "Real /playerspawn & /player commands · Ping Queue · Horizon 26.4.1",
            [px + 18.0, py + 34.0],
            MUTED,
            false,
        );
        draw_rect(&mut *event.draw, [px + 18.0, py + 52.0, pw - 36.0, 1.0], 0.0, BORDER);

        for (rect, hit) in hits {
            let [x, y, w, h] = rect;
            match hit {
                Hit::Close => {
                    draw_rect(&mut *event.draw, rect, 6.0, CARD_BG);
                    event.draw.text("X", [x + 8.0, y + 7.0], WHITE, false);
                }
                Hit::Toggle(k) => {
                    let on = toggle_value(&s.cfg, k);
                    let label = TOGGLES.iter().find(|t| t.0 == k).map(|t| t.1).unwrap_or(k);
                    draw_rect(&mut *event.draw, rect, 7.0, if on { ACCENT_DIM } else { CARD_BG });
                    draw_outline(&mut *event.draw, rect, 7.0, if on { ACCENT } else { BORDER });
                    event.draw.text(label, [x + 10.0, y + 10.0], if on { WHITE } else { MUTED }, false);
                    draw_rect(&mut *event.draw, [x + w - 28.0, y + 10.0, 18.0, 10.0], 5.0, if on { CYBORG_RED } else { 0xFF36_333B });
                }
                Hit::Slider(i) => {
                    let (label, val, t) = if i == 0 {
                        ("Ping to Ticks", format!("{:.0} ms/t", s.cfg.bot_ping_to_ticks), (s.cfg.bot_ping_to_ticks - 5.0) / 95.0)
                    } else {
                        ("Bot Ping", format!("{:.0} ms", s.cfg.simulated_ping_ms), s.cfg.simulated_ping_ms / 500.0)
                    };
                    event.draw.text(label, [x + 2.0, y + 2.0], WHITE, false);
                    let vw = event.draw.text_width(&val) as f32;
                    event.draw.text(&val, [x + w - vw - 2.0, y + 2.0], CYBORG_RED, false);
                    draw_rect(&mut *event.draw, [x + 2.0, y + 20.0, w - 4.0, 6.0], 3.0, 0xFF28_252C);
                    draw_rect(&mut *event.draw, [x + 2.0, y + 20.0, (w - 4.0) * t.clamp(0.0, 1.0) as f32, 6.0], 3.0, ACCENT);
                }
                Hit::SpawnBot => {
                    draw_rect(&mut *event.draw, rect, 7.0, ACCENT);
                    let t = "Spawn Ghost Bot";
                    let tw = event.draw.text_width(t) as f32;
                    event.draw.text(t, [x + (w - tw) * 0.5, y + 10.0], DARK, false);
                }
                Hit::ClearBots => {
                    draw_rect(&mut *event.draw, rect, 7.0, CARD_BG);
                    draw_outline(&mut *event.draw, rect, 7.0, CYBORG_RED);
                    let t = "Clear Bots";
                    let tw = event.draw.text_width(t) as f32;
                    event.draw.text(t, [x + (w - tw) * 0.5, y + 10.0], WHITE, false);
                }
                Hit::RebindMenu => {
                    let t = if s.binding_menu {
                        "Press key...".to_string()
                    } else {
                        format!("Key: {}", pretty_key(&s.cfg.menu_key))
                    };
                    draw_rect(&mut *event.draw, rect, 7.0, CARD_BG);
                    draw_outline(&mut *event.draw, rect, 7.0, if s.binding_menu { ACCENT } else { BORDER });
                    let tw = event.draw.text_width(&t) as f32;
                    event.draw.text(&t, [x + (w - tw) * 0.5, y + 10.0], WHITE, false);
                }
            }
        }

        draw_rect(&mut *event.draw, [px + 18.0, py + ph - 52.0, pw - 36.0, 34.0], 7.0, 0x2200_0000);
        event.draw.text(&s.status_note, [px + 28.0, py + ph - 40.0], ACCENT, false);
    }

    fn screen_mouse_button_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenMouseButtonPressedPreEvent,
    ) -> Flow {
        if host.mod_screen() != Some(ID) || event.button != 0 {
            return Flow::Continue;
        }
        let [_, _, sw, sh] = event.screen.rect;
        let mouse = event.screen.mouse;
        let hits = layout(sw, sh);
        let mut close_now = false;
        {
            let mut s = self.state();
            for (rect, hit) in hits {
                if !inside(rect, mouse) {
                    continue;
                }
                match hit {
                    Hit::Close => close_now = true,
                    Hit::Toggle(k) => {
                        flip_toggle(&mut s.cfg, k);
                        s.dirty = true;
                    }
                    Hit::Slider(i) => s.dragging = Some(i),
                    Hit::SpawnBot => {
                        let origin = s.last_player_pos;
                        let cfg_snap = s.cfg.clone();
                        let name = s.roster.spawn_near(origin, &cfg_snap);
                        let now_t = s.tick_counter;
                        if let Some(last) = s.roster.bots.last_mut() {
                            last.enqueue(bot::BotAction::Attack, now_t, &cfg_snap);
                        }
                        s.status_note = format!("Spawned preview {} ({} active)", name, s.roster.bots.len());
                    }
                    Hit::ClearBots => {
                        s.roster.clear();
                        let live_names: Vec<String> =
                            s.server.live.iter().map(|b| b.name.clone()).collect();
                        for name in live_names {
                            s.server.pending_cmds.push_back(bot::ServerBotCmd::Remove {
                                name,
                                kick: false,
                                requester: None,
                            });
                        }
                        s.status_note = "Cleared all preview & queued server bots.".to_string();
                    }
                    Hit::RebindMenu => s.binding_menu = !s.binding_menu,
                }
                event.cancelled = true;
                break;
            }
        }
        if close_now {
            let mut s = self.state();
            s.dragging = None;
            s.binding_menu = false;
            s.pending_close = true;
        }
        Flow::Continue
    }

    fn screen_mouse_button_released_pre(
        &self,
        _: &dyn ClientHost,
        _: &mut ScreenMouseButtonReleasedPreEvent,
    ) -> Flow {
        self.state().dragging = None;
        Flow::Continue
    }

    fn screen_key_pressed_pre(
        &self,
        host: &dyn ClientHost,
        event: &mut ScreenKeyPressedPreEvent,
    ) -> Flow {
        if host.mod_screen() != Some(ID) {
            return Flow::Continue;
        }
        let mut close_now = false;
        {
            let mut s = self.state();
            if s.binding_menu {
                s.binding_menu = false;
                if event.key != "key.keyboard.escape" {
                    s.cfg.menu_key = event.key.to_string();
                    s.new_menu_key = Some(s.cfg.menu_key.clone());
                    s.dirty = true;
                }
                event.cancelled = true;
                return Flow::Continue;
            }
            if event.key == "key.keyboard.escape" || event.key == s.cfg.menu_key {
                close_now = true;
                event.cancelled = true;
            }
        }
        if close_now {
            self.state().pending_close = true;
        }
        Flow::Continue
    }

    fn submit_custom_geometry(&self, _host: &dyn ClientHost, event: &mut SubmitCustomGeometryEvent<'_>) {
        let s = self.state();
        if !s.cfg.enabled || !s.cfg.debug_bot_vectors {
            return;
        }
        let mut lines = Vec::new();
        let d = WorldDepth::Tested;
        let mut draw_box = |bx: f64, by: f64, bz: f64, yaw_deg: f32| {
            let (r, h) = (0.3, 1.8);
            let p = |x: f64, y: f64, z: f64| [bx + x, by + y, bz + z];
            for (a, b_pt) in [
                (p(-r, 0.0, -r), p(r, 0.0, -r)),
                (p(r, 0.0, -r), p(r, 0.0, r)),
                (p(r, 0.0, r), p(-r, 0.0, r)),
                (p(-r, 0.0, r), p(-r, 0.0, -r)),
                (p(-r, h, -r), p(r, h, -r)),
                (p(r, h, -r), p(r, h, r)),
                (p(r, h, r), p(-r, h, r)),
                (p(-r, h, r), p(-r, h, -r)),
                (p(-r, 0.0, -r), p(-r, h, -r)),
                (p(r, 0.0, -r), p(r, h, -r)),
                (p(r, 0.0, r), p(r, h, r)),
                (p(-r, 0.0, r), p(-r, h, r)),
            ] {
                lines.push(WorldLine::new(a, b_pt, ACCENT, 1.6, d));
            }
            let rad = (yaw_deg as f64).to_radians();
            let eye = p(0.0, 1.62, 0.0);
            let look = p(rad.sin() * 1.1, 1.62, rad.cos() * 1.1);
            lines.push(WorldLine::new(eye, look, CYBORG_RED, 2.2, d));
        };
        for b in &s.roster.bots {
            draw_box(b.pos[0], b.pos[1], b.pos[2], b.yaw_deg);
        }
        for b in &s.server.live {
            draw_box(b.pos[0], b.pos[1], b.pos[2], b.yaw);
        }
        if lines.is_empty() {
            return;
        }
        let usage = event.draw.usage();
        lines.truncate(usage.line_capacity.saturating_sub(usage.lines) as usize);
        if !lines.is_empty() {
            let _ = event.draw.lines(&lines);
        }
    }
}

fn spawn_visible_body(
    host: &mut dyn ServerHost,
    level: mod_api::LevelRef,
    name: &str,
    pos: [f64; 3],
    yaw: f32,
    pitch: f32,
) -> Option<EntityRef> {
    // Horizon's `fake_player` is intentionally bodyless ("has no body in the level").
    // Try `armor_stand` first, falling back to passive/humanoid mobs if `level_spawn_mob` only accepts `Mob`.
    let candidates = [
        "minecraft:armor_stand",
        "minecraft:villager",
        "minecraft:wandering_trader",
    ];
    for kind in candidates {
        if let Some(ent) = level.spawn_mob(host, kind, pos, SpawnReason::Command) {
            let _ = ent.set_custom_name(host, Some(Text::literal(name)));
            let _ = ent.set_custom_name_visible(host, true);
            let _ = ent.set_invulnerable(host, true);
            let _ = ent.set_silent(host, true);
            let _ = ent.set_no_gravity(host, true);
            let _ = ent.teleport_to(host, pos, Some([yaw, pitch]));
            return Some(ent);
        }
    }
    None
}
