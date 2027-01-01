# HeRoBot — Horizon Native Mod
A clean-room Horizon Rust (`native-mod`) port inspired by [HerobaneNair/HeRoBot](https://github.com/HerobaneNair/HeRoBot), bundled with the official 399×399 PNG logo (`icon.png`).
## What's Included
- **`src/bot.rs`** — Bot agent roster, ping-delayed `Attack`/`Use` action queue (`botPingToTicks`), and idle look-vector simulation.
- **`src/config.rs`** — Persistent config at `config/herobot.txt` (`allowSpawningOfflinePlayers`, `allowListingBotPlayers`, `botPingToTicks`, `botLagAttacks`, `botLagUses`, `autoJumpParity`, `spearParity`).
- **`src/lib.rs`** — Settings GUI (`F9`, rebindable), HUD badge, preview ghost-bot spawner, and 3D bot bounding-box + look-vector overlays.
- **`icon.png`** — Official 399×399 PNG logo from `HerobaneNair/HeRoBot` (≤ 256 KiB).
## Build & Check Locally
```sh
cargo horizon-mod build
cargo horizon-mod check target/horizon-mod/herobot-0.1.0.hmod
```
## Horizon SDK Scope Note
Full server-side fake player spawning, auto-jump, and spear combat parity require Horizon exposing server entity/player injection hooks. This package provides the client-side settings GUI, ping-delay queue engine, preview ghost-bot spawner, and 3D debug vectors ready to wire into those hooks.
