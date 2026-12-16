# ZugZug

An original multiplayer real-time strategy game with its own name, factions and art:
a top-down tile map with gold mines, forests and fog of war, workers that harvest gold and lumber,
bases to build and armies to train — playable with a mouse and keyboard on a computer or with one
finger on a phone, and built from day one so players on either can share a match.

ZugZug is built on the Exact game engine (`game/` in `expo/exact`) as a dependency. The
simulation is deterministic: every input (mouse, touch, or a future network relay) becomes the
same stream of commands, so the same commands give the same match on every machine — natively and
as WebAssembly in a browser, bit for bit.

> All art is drawn from simple shapes in code; no third-party game assets are used.

## Status: Vertical Slice 5

A 32x24 skirmish map (Embers bottom-left, Tides top-right, a river with a ford between them) with
gold mines, forests that turn to stumps, and fog of war. Each side starts with a Hall, three
workers, 2000 gold and 1200 lumber.

- **Looks**: everything is drawn in code from simple shapes. Grass varies tile by tile with tufts,
  forests are clusters of trunks and canopies, water has sandy shorelines and ripples, rocks sit on
  dry ground, and gold mines glint. Units have shadows, heads, faction skin and headgear, and a tool
  per kind (pick, sword and shield, bow). They face where they walk, bob as they go, and carry
  gold or logs on their backs. Buildings cast shadows and have shaded roofs, doors and a mark per
  kind. A site rises as it is built, smoulders when badly damaged, and tower and archer shots fly
  in arcs. Unexplored fog has rounded edges, and the HUD has edged panels and rounded buttons.
  All of it is drawn from saved match state, so none of it touches the simulation or its checksum.
- **Riders and catapults**: a Stable (700g/400l, needs a Blacksmith) trains Raiders (Embers) or Lancers
  (Tides): fast mounted melee with 90 hit points. A Workshop (500g/400l, needs a Lumber Mill) builds
  Hurlers or Mangonels: slow siege with a reach of 6 tiles whose stone also hits every other enemy unit
  within a tile of its target for half damage. Blacksmith upgrades apply to both. The build menu has a
  second page (MORE) for the Tower, Stable and Workshop.
- **Computer opponent**: in solo play the computer runs the Tides (Normal by default; the
  `ai` start option takes 1 for Easy, 2 for Normal, 0 for an idle opponent). It keeps its workers
  on gold and lumber, trains workers, lays farms before it runs out of food, builds barracks,
  lumber mill, blacksmith, tower, stable and workshop (Normal), trains wardens, archers, riders and up to two catapults, moves workers between gold and lumber by what it is short of, researches upgrades,
  and sends its idle army at your base in waves: the first after about three minutes on Normal
  (six fighters), four minutes on Easy (four). It gives the same orders a player does, inside the
  deterministic tick, so it is tested and proved like everything else.
- **Base building**: workers lay a Farm (500g/250l, 2x2, +4 food), Barracks (700g/450l, 3x3),
  Lumber Mill (600g/450l, 2x2, a lumber drop-off that unlocks ranged units), Blacksmith
  (800g/450l, 2x2, needs a Barracks) or Guard Tower (550g/200l, 2x2, needs a Lumber Mill; shoots
  the nearest enemy unit within 5 tiles for 8 damage a second).
- **Upgrades**: the Blacksmith researches Weapons and Armor, two levels each (300g plus 100l or
  150l, times the level; 8 or 16 seconds). Each Weapons level adds 2 to your fighters' blows;
  each Armor level takes 2 from blows they take (never below 1). A green/red ghost
  shows the footprint; foundations rise (hit points ramp up) while workers labour beside them.
- **Training**: the Hall trains Diggers/Porters, the Barracks Brutes/Footmen and (with a
  mill) spear throwers and bow archers, each held to the food cap.
- **Combat**: melee and ranged units with their own hit points, damage, reach, cooldown, speed
  and sight; attack, attack-move, smart right-click/tap on enemies, and idle fighters that engage
  the nearest enemy in sight. Ranged shots draw a tracer. The fallen are removed and free their food.
- **Separation**: units sent to one tile spread to free neighbours instead of stacking.
- **Win/loss**: a seat with no building left is out; the last seat standing wins
  (VICTORY / DEFEAT banner).
- **Seats and rooms**: each machine plays and shows its own seat (`seat` start option); online,
  its orders go to a room-code relay and come back as numbered lockstep turns every machine
  applies in one order, with periodic hash checks for desync.
- **Instant selection**: selecting, box-dragging and the camera are each machine's own view and
  never cross the network; only orders do, each naming the units it commands.

## Known gaps

- Online play draws every tick of a turn spread over its 100 ms, but this is only verified in the room test under software rendering; real-device smoothness is unmeasured.
- There are no computer seats in rooms: the computer opponent plays solo only, and online seats are people.
- The x86_64 proof is unverified: ./game prove ran on arm64, wasm32 and wasm32-optimized, and x86_64 cannot run on Apple Silicon.
- The web build is 218,449 B under brotli against a tier limit of 219,648 B (a 54 KiB allowance): about 1.2 KB of headroom, so the next feature needs a trim or another recorded allowance.
- The computer rarely shows a catapult in its first waves (it keeps at most two and spends gold on riders and archers too), so siege art is the least seen in screenshots.

## Controls

| | Desktop | Phone (one finger) |
|---|---|---|
| Select | click a unit or own building | tap it |
| Box select | left-drag | drag on the map |
| Smart command (attack / build / harvest / return / move) | right-click | tap the ground with units selected |
| Move / Harvest / Return / Stop / Attack | `M` / `G` / `R` / `X` / `Q`, or the bar | MOVE / HARVEST / RETURN / STOP / ATTACK (then tap a tile) |
| Build | BUILD (`4`), then FARM / BARRACKS / MILL / SMITH / TOWER (`1`-`5`), then click a tile | BUILD, then a building, then tap (drag to aim the ghost) |
| Train | select the hall or barracks, then its button (`1`, `2`) | same buttons |
| Research | select the blacksmith, then WEAPON / ARMOR (`1`, `2`) | same buttons |
| Command bar slots | `1`-`6`; `Escape` cancels; each button shows its gold/lumber cost | tap |
| Pan the camera | WASD or arrow keys | hold the `<` `^` `v` `>` buttons |

## Multiplayer

```sh
bun relay/server.mjs          # ws://localhost:8787 (PORT=… to change)
bun test relay/               # the relay's automated test
```

Open the web page, press **Host room** and **Copy link** (`?room=ABCD`); the other player opens
the link (or types the code and presses **Join**) on desktop or phone. 2 seats per room by default,
up to 4. The relay assigns seats, broadcasts every seat's `zz.order`s as turns of 6 ticks each
100 ms, and compares `hash_check`s and reports a `desync`. Every 50 turns each page sends the relay
a save; a late joiner or a reconnect loads the newest one and replays only the turns after it
(`?relay=wss://…` points the page at another relay).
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
./game inspect --shot raid:11150     # the computer's first wave reaching your hall
cargo run                            # the game in a desktop window
bun ~/Source/exact/game/web/build.mjs --game . --development --serve   # the web page
```

Without that access you can still read the code and play the hosted web build.

```sh
# the live room test: relay, built page, a desktop and a phone client, reload and rejoin
PLAYWRIGHT=<path to playwright-core/index.mjs> bun relay/room.mjs
```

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
