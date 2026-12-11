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

## Playing

Prebuilt web builds run in desktop and mobile browsers; nothing needs to be installed.

## Building from source

The engine lives in `expo/exact3`, a **private** repository. This repository holds only the game's
own code and Exact 3's MIT-licensed game scaffold; it never contains engine source. To build from
source you need local access to an `expo/exact3` checkout at the commit pinned in `Cargo.toml`
(`[package.metadata.exact-game] engine`), plus its pinned Rust toolchain and Bun:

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
