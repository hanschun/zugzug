# ZugZug

A multiplayer real-time strategy game inspired by the original *Warcraft: Orcs & Humans* (1994):
a top-down tile map with gold mines, forests and fog of war, workers that harvest gold and lumber,
bases to build and armies to train — playable with a mouse and keyboard on a computer or with one
finger on a phone, and built from day one so players on either can share a match.

ZugZug is built on the Exact game engine (`game/` in `expo/exact`) as a dependency. The
simulation is deterministic: every input (mouse, touch, or a future network relay) becomes the
same stream of commands, so the same commands give the same match on every machine — natively and
as WebAssembly in a browser, bit for bit.

> Fan project. Not affiliated with or endorsed by Blizzard Entertainment. No original Warcraft
> assets are used; all art is drawn from simple shapes.

## Status: Vertical Slice 2

A 32x24 skirmish map (Orcs bottom-left, Humans top-right, a river with a ford between them) with
gold mines, forests that turn to stumps, and fog of war. Each side starts with a Town Hall, three
workers, 2000 gold and 1200 lumber.

- **Base building**: workers lay a Farm (500g/250l, 2x2, +4 food), Barracks (700g/450l, 3x3) or
  Lumber Mill (600g/450l, 2x2, a lumber drop-off that unlocks ranged units). A green/red ghost
  shows the footprint; foundations rise (hit points ramp up) while workers labour beside them.
- **Training**: the Town Hall trains Peons/Peasants, the Barracks Grunts/Footmen and (with a
  mill) Spearmen/Archers, each held to the food cap.
- **Combat**: melee and ranged units with their own hit points, damage, reach, cooldown, speed
  and sight; attack, attack-move, smart right-click/tap on enemies, and idle fighters that engage
  the nearest enemy in sight. Ranged shots draw a tracer. The fallen are removed and free their food.
- **Separation**: units sent to one tile spread to free neighbours instead of stacking.
- **Win/loss**: a seat with no building left is out; the last seat standing wins
  (VICTORY / DEFEAT banner).
- **Seats and rooms**: each machine plays and shows its own seat (`seat` start option); online,
  its orders go to a room-code relay and come back as numbered lockstep turns every machine
  applies in one order, with periodic hash checks for desync.

## Controls

| | Desktop | Phone (one finger) |
|---|---|---|
| Select | click a unit or own building | tap it |
| Box select | left-drag | drag on the map |
| Smart command (attack / build / harvest / return / move) | right-click | tap the ground with units selected |
| Move / Harvest / Return / Stop / Attack | `M` / `G` / `R` / `X` / `Q`, or the bar | MOVE / HARVEST / RETURN / STOP / ATTACK (then tap a tile) |
| Build | BUILD (`4`), then FARM / BARRACKS / MILL (`1`-`3`), then click a tile | BUILD, then a building, then tap (drag to aim the ghost) |
| Train | select the hall or barracks, then its button (`1`, `2`) | same buttons |
| Command bar slots | `1`-`5`; `Escape` cancels | tap |
| Pan the camera | WASD or arrow keys | hold the `<` `^` `v` `>` buttons |

## Multiplayer

```sh
bun relay/server.mjs          # ws://localhost:8787 (PORT=… to change)
bun test relay/               # the relay's automated test
```

Open the web page, press **Host room** and **Copy link** (`?room=ABCD`); the other player opens
the link (or types the code and presses **Join**) on desktop or phone. 2 seats per room by default,
up to 4. The relay assigns seats, broadcasts every seat's `zz.order`s as turns of 6 ticks each
100 ms, compares `hash_check`s and reports a `desync`, and replays the turn log (plus the latest
snapshot) to a late joiner or a reconnect (`?relay=wss://…` points the page at another relay).
Without a relay the page plays solo. Every machine runs the whole match, so fog of war is a view,
not a secret.

## Playing

Prebuilt web builds run in desktop and mobile browsers; nothing needs to be installed.

## Building from source

The engine lives in `expo/exact`, a **private** repository. This repository holds only the game's
own code and Exact's MIT-licensed game scaffold; it never contains engine source. To build from
source you need local access to an `expo/exact` checkout at the commit pinned in `Cargo.toml`
(`[package.metadata.exact-game] engine`, currently `dd2ecfa89`), plus its pinned Rust toolchain and Bun:

```sh
./game engine --at ~/Source/exact    # creates the gitignored `engine` link
./game test                          # hostless deterministic tests
./game prove                         # the drive's hashes natively and as wasm32 must agree
./game inspect                       # offscreen screenshots in target/inspect/
cargo run                            # the game in a desktop window
bun ~/Source/exact/game/web/build.mjs --game . --development --serve   # the web page
```

Without that access you can still read the code and play the hosted web build.

## Layout

| Path | What it is |
|---|---|
| `src/lib.rs` | The game: state, tick, what is seen |
| `src/main.rs` | The desktop window |
| `page.mjs`, `web/index.html` | The web page (desktop and mobile browsers) |
| `tests/game.rs` | Hostless scenario tests and the drive `./game prove` runs |
| `relay/` | The room-code lockstep relay (Bun, no dependencies) and its test |

## License

MIT.
