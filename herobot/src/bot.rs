use std::collections::VecDeque;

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
        // Subtle idle patrol look angle for debug vector preview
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
