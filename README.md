# ZugZug

A multiplayer real-time strategy game inspired by the original *Warcraft: Orcs & Humans* (1994):
a top-down tile map with gold mines, forests and fog of war, workers that harvest gold and lumber,
bases to build and armies to train — playable with a mouse and keyboard on a computer or with one
finger on a phone, and built from day one so players on either can share a match.

ZugZug is built on the Exact 3 game engine as a dependency. The
simulation is deterministic: every input (mouse, touch, or a future network relay) becomes the
same stream of commands, so the same commands give the same match on every machine — natively and
as WebAssembly in a browser, bit for bit.

> Fan project. Not affiliated with or endorsed by Blizzard Entertainment. No original Warcraft
> assets are used; all art is drawn from simple shapes.

## Status: Vertical Slice 1

A 32x24 skirmish map (Orcs bottom-left, Humans top-right, a river with a ford between them) with
gold mines, forests that turn to stumps, and fog of war (shroud, dimmed explored tiles). Three
workers per side harvest gold or lumber, carry 100 per trip to the nearest Town Hall, bank it, and
loop. Units path with deterministic A*. The HUD shows gold, lumber and food. You play the Orcs; the
Human side is in the match but idle until multiplayer lands.

Next: building placement, unit training, combat, and a room-code relay for shared matches.

## Controls

| | Desktop | Phone (one finger) |
|---|---|---|
| Select | click a worker | tap a worker |
| Box select | left-drag | drag on the map |
| Smart command (move / harvest / return) | right-click, or click the ground with units selected | tap the ground with units selected |
| Move / Harvest / Return / Stop | `M` / `G` / `R` / `X`, or the buttons | MOVE / HARVEST (then tap a tile), RETURN, STOP buttons |
| Pan the camera | WASD or arrow keys | hold the `<` `^` `v` `>` buttons |

## Playing

Prebuilt web builds run in desktop and mobile browsers; nothing needs to be installed.

## Building from source

The engine lives in `expo/exact3`, a **private** repository. This repository holds only the game's
own code and Exact 3's MIT-licensed game scaffold; it never contains engine source. To build from
source you need local access to an `expo/exact3` checkout at the commit pinned in `Cargo.toml`
(`[package.metadata.exact-game] engine`, currently `c497aaef4`), plus its pinned Rust toolchain and Bun:

```sh
./game engine --at ~/Source/exact3   # creates the gitignored `engine` link
./game test                          # hostless deterministic tests
./game prove                         # the drive's hashes natively and as wasm32 must agree
./game inspect                       # offscreen screenshots in target/inspect/
cargo run                            # the game in a desktop window
bun ~/Source/exact3/game/web/build.mjs --game . --development --serve   # the web page
```

Without that access you can still read the code and play the hosted web build.

## Layout

| Path | What it is |
|---|---|
| `src/lib.rs` | The game: state, tick, what is seen |
| `src/main.rs` | The desktop window |
| `page.mjs`, `web/index.html` | The web page (desktop and mobile browsers) |
| `tests/game.rs` | Hostless scenario tests and the drive `./game prove` runs |

## License

MIT.
