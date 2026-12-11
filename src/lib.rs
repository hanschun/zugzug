//! ZugZug: a Warcraft (1994)-inspired real-time strategy game. `sim` is the match
//! and its rules, fed only commands; `controls` turns each seat's mouse, touch and
//! keys into those commands; `draw` shows the match.
#![forbid(unsafe_code)]

pub mod controls;
pub mod draw;
pub mod sim;

use exact_game_core::*;
use exact_game_web::{Renderer, WebGame};
use sim::{Building, Fog, Order, PlayerId, Players, Terrain, Unit, ORDER_TOPIC};

/// The game's identity, which a save carries and a load checks: change `logic` when
/// a change to the rules makes an older save mean something else.
pub const IDENTITY: Identity = Identity {
    logic: 0x7a75_677a_7567_0001,
    content: 0,
};

/// The seed the page, the window and the tests start a world from.
pub const SEED: u64 = 1;

/// What a host starts the game with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Data)]
pub struct Args {
    /// No tick runs while this is set.
    pub paused: bool,
}

components! {
    saved: [Unit, Building],
    resources: [Terrain, Fog, Players, controls::Controls],
}

pub struct TheGame;

impl Game for TheGame {
    type Args = Args;

    fn registration() -> Registration {
        Registration::new()
            .hz(60)
            .pause("paused")
            .list(list())
            .list(exact_game_2d::list())
            .list(exact_game_render_core::list())
    }

    fn setup(world: &mut World, _: &Args) {
        sim::setup(world);
        controls::setup(world);
    }

    fn tick(world: &mut World, input: &Input, _: &Args) {
        let mut orders = Vec::new();
        for seat in 0..PlayerId::COUNT as u8 {
            let player = PlayerId(seat);
            let commands = controls::read(world, input, player);
            orders.extend(
                commands
                    .into_iter()
                    .map(|command| Order { player, command }),
            );
        }
        orders.extend(
            input
                .messages()
                .iter()
                .filter(|m| m.topic == ORDER_TOPIC)
                .filter_map(|m| m.value::<Order>().ok()),
        );
        for order in orders {
            sim::command(world, order);
        }
        sim::advance(world);
    }

    fn present(read: &Read, present: &mut Present, settings: &Settings) {
        draw::present(read, present, settings);
    }

    fn view(read: &Read, view: &mut ViewTick) {
        draw::view(read, view);
    }
}

impl WebGame for TheGame {
    fn producers(renderer: &mut Renderer) {
        let atlas = exact_game_2d::Atlas::flat(1, 1, &[[255; 4]]);
        renderer.add(exact_game_2d::Sprites::new(atlas).shapes().text());
    }

    fn identity() -> Identity {
        IDENTITY
    }
}

#[cfg(target_arch = "wasm32")]
exact_game_web::export!(TheGame);

/// The window's keys and buttons, as the page binds them in `page.mjs`.
#[cfg(not(target_arch = "wasm32"))]
pub fn bindings() -> exact_game_native::Bindings {
    let mut bindings = exact_game_native::Bindings::new();
    for (action, control) in KEYS.iter().chain(&[("order", "MouseRight")]) {
        let bound = bindings.bind_action(Player(0), action, control);
        bound.expect("the controls are distinct");
    }
    bindings
}

/// Each key and the action it presses: pan with WASD or the arrows; M, G, R and X
/// for move, harvest, return and stop.
pub const KEYS: [(&str, &str); 12] = [
    ("pan_left", "ArrowLeft"),
    ("pan_left", "KeyA"),
    ("pan_right", "ArrowRight"),
    ("pan_right", "KeyD"),
    ("pan_up", "ArrowUp"),
    ("pan_up", "KeyW"),
    ("pan_down", "ArrowDown"),
    ("pan_down", "KeyS"),
    ("move", "KeyM"),
    ("harvest", "KeyG"),
    ("return", "KeyR"),
    ("stop", "KeyX"),
];
