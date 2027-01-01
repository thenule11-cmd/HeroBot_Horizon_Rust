use std::collections::VecDeque;
use std::time::{Duration, Instant};

use mod_api::{EntityRef, PlayerInput, PlayerRef};

use crate::config::HeroBotConfig;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotAction {
    Attack,
    Use,
    Jump,
    Sprint,
    Sneak,
    LookAtYaw(i32),
}

#[derive(Clone, Debug)]
pub struct PendingAction {
    pub execute_at_tick: u64,
    pub action: BotAction,
}

#[derive(Clone, Debug)]
pub struct BotAgent {
    pub id: u32,
    pub name: String,
    pub pos: [f64; 3],
    pub yaw_deg: f32,
    pub health: f32,
    pub ping_ms: u32,
    pub queue: VecDeque<PendingAction>,
    pub executed_actions: u64,
}

impl BotAgent {
    pub fn new(id: u32, name: String, pos: [f64; 3], ping_ms: u32) -> Self {
        Self {
            id,
            name,
            pos,
            yaw_deg: 0.0,
            health: 20.0,
            ping_ms,
            queue: VecDeque::new(),
            executed_actions: 0,
        }
    }

    pub fn enqueue(&mut self, action: BotAction, now_tick: u64, cfg: &HeroBotConfig) {
        let should_delay = match action {
            BotAction::Attack => cfg.bot_lag_attacks,
            BotAction::Use => cfg.bot_lag_uses,
            _ => false,
        };
        let delay = if should_delay {
            cfg.ping_delay_ticks()
        } else {
            0
        };
        self.queue.push_back(PendingAction {
            execute_at_tick: now_tick.saturating_add(delay),
            action,
        });
    }

    pub fn tick(&mut self, now_tick: u64, cfg: &HeroBotConfig) {
        while let Some(front) = self.queue.front() {
            if front.execute_at_tick > now_tick {
                break;
            }
            if let Some(ev) = self.queue.pop_front() {
                if let BotAction::LookAtYaw(deg) = ev.action {
                    self.yaw_deg = deg as f32;
                }
                self.executed_actions += 1;
            }
        }
        if cfg.enabled {
            let phase = (now_tick as f32 * 0.04) + (self.id as f32 * 1.7);
            self.yaw_deg = (phase.sin() * 55.0).round();
        }
    }
}

#[derive(Default, Debug)]
pub struct BotRegistry {
    next_id: u32,
    pub bots: Vec<BotAgent>,
}

impl BotRegistry {
    pub fn spawn_near(&mut self, origin: [f64; 3], cfg: &HeroBotConfig) -> String {
        self.next_id += 1;
        let angle = (self.next_id as f64) * 1.45;
        let pos = [
            origin[0] + angle.cos() * 2.6,
            origin[1],
            origin[2] + angle.sin() * 2.6,
        ];
        let name = format!("HeroBot_{}", self.next_id);
        self.bots.push(BotAgent::new(
            self.next_id,
            name.clone(),
            pos,
            cfg.simulated_ping_ms.round() as u32,
        ));
        name
    }

    pub fn clear(&mut self) {
        self.bots.clear();
    }

    pub fn tick_all(&mut self, now_tick: u64, cfg: &HeroBotConfig) {
        for bot in &mut self.bots {
            bot.tick(now_tick, cfg);
        }
    }
}

// ---------------------------------------------------------------------------
// Server-side real fake player management (Horizon `fake_player` API)
// ---------------------------------------------------------------------------

pub fn valid_bot_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 16
        && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

/// Deterministic offline-style 128-bit UUID derived from bot name (v3/RFC4122 bits).
pub fn bot_uuid_from_name(name: &str) -> u128 {
    let mut h1: u64 = 0xcbf2_9ce4_8422_2325;
    let mut h2: u64 = 0x8422_2325_cbf2_9ce4;
    for b in b"herobot:".iter().chain(name.to_ascii_lowercase().as_bytes()) {
        h1 ^= *b as u64;
        h1 = h1.wrapping_mul(0x0100_0000_01b3);
        h2 ^= (*b as u64).rotate_left(7);
        h2 = h2.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let raw = ((h1 as u128) << 64) | (h2 as u128);
    // Mark UUID version 3 and variant 10
    (raw & !(0xF_u128 << 76) & !(0x3_u128 << 62)) | (0x3_u128 << 76) | (0x2_u128 << 62)
}

#[derive(Clone, Debug)]
pub enum ServerBotCmd {
    Spawn {
        name: String,
        dim_id: String,
        pos: [f64; 3],
        yaw: f32,
        pitch: f32,
        requester: Option<PlayerRef>,
    },
    Remove {
        name: String,
        kick: bool,
        requester: Option<PlayerRef>,
    },
    SetMove {
        name: String,
        forward: f32,
        strafe: f32,
    },
    ToggleFlag {
        name: String,
        flag: BotFlag,
    },
    Stop {
        name: String,
    },
    Look {
        name: String,
        yaw: f32,
        pitch: f32,
    },
    SetPing {
        name: String,
        ping_ms: u32,
    },
    EnqueueAction {
        name: String,
        action: BotAction,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BotFlag {
    Jump,
    Sprint,
    Sneak,
}

#[derive(Clone, Debug)]
pub struct LiveServerBot {
    pub name: String,
    pub uuid: u128,
    pub handle: Option<PlayerRef>,
    pub body: Option<EntityRef>,
    pub needs_presence: bool,
    pub dim_id: String,
    pub pos: [f64; 3],
    pub velocity: Option<[f64; 3]>,
    pub forward: f32,
    pub strafe: f32,
    pub jump: bool,
    pub sprint: bool,
    pub sneak: bool,
    pub yaw: f32,
    pub pitch: f32,
    pub ping_ms: u32,
    pub queue: VecDeque<PendingAction>,
}

impl LiveServerBot {
    pub fn to_input(&self) -> PlayerInput {
        let mut input = PlayerInput::default();
        input.forward = self.forward;
        input.strafe = self.strafe;
        input.jump = self.jump;
        input.sneak = self.sneak;
        input.sprint = self.sprint;
        input.yaw = self.yaw;
        input.pitch = self.pitch;
        input.velocity = self.velocity;
        input
    }
}

pub struct ServerBotManager {
    pub live: Vec<LiveServerBot>,
    pub pending_cmds: VecDeque<ServerBotCmd>,
    pub server_tick_count: u64,
    last_step: Option<Instant>,
}

impl Default for ServerBotManager {
    fn default() -> Self {
        Self {
            live: Vec::new(),
            pending_cmds: VecDeque::new(),
            server_tick_count: 0,
            last_step: None,
        }
    }
}

impl ServerBotManager {
    pub fn should_step_now(&mut self) -> bool {
        let now = Instant::now();
        match self.last_step {
            Some(prev) if now.duration_since(prev) < Duration::from_millis(45) => false,
            _ => {
                self.last_step = Some(now);
                self.server_tick_count = self.server_tick_count.saturating_add(1);
                true
            }
        }
    }

    pub fn find_mut(&mut self, name: &str) -> Option<&mut LiveServerBot> {
        self.live
            .iter_mut()
            .find(|b| b.name.eq_ignore_ascii_case(name))
    }

    pub fn remove_entry(&mut self, name: &str) -> Option<LiveServerBot> {
        let idx = self
            .live
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(name))?;
        Some(self.live.remove(idx))
    }
}
