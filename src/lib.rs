//! ZugZug: an original real-time strategy game. `sim` is the match
//! and its rules, fed only commands; `controls` turns each seat's mouse, touch and
//! keys into those commands; `draw` shows the match.
#![forbid(unsafe_code)]

pub mod controls;
pub mod draw;
pub mod sim;

use exact_game_core::*;
use exact_game_web::{Renderer, WebGame};
use sim::{
    Building, Fog, Order, PlayerId, Players, Terrain, Unit, HASH_EVERY, HASH_TOPIC, ORDER_TOPIC,
    SEAT_TOPIC,
};

/// The game's identity, which a save carries and a load checks: change `logic` when
/// a change to the rules makes an older save mean something else.
pub const IDENTITY: Identity = Identity {
    logic: 0x7a75_677a_7567_0003,
    content: 0,
};

/// The seed the page, the window and the tests start a world from.
pub const SEED: u64 = 1;

/// What a host starts the game with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Data)]
pub struct Args {
    /// No tick runs while this is set.
    pub paused: bool,
    /// The seat this machine plays and shows (`0..=3`); the match itself never reads it.
    pub seat: u8,
    /// In a room: the local seat's orders leave as `zz.order` messages for the relay
    /// and only the relay's orders are applied, the same on every machine.
    pub online: bool,
    /// Solo only: the computer plays every other seat at this difficulty
    /// (`sim::ai::EASY` or `sim::ai::NORMAL`); 0 leaves them idle.
    pub ai: u8,
}

components! {
    saved: [Unit, Building],
    resources: [Terrain, Fog, Players, controls::Controls, controls::Selection, draw::Effects],
}

pub struct TheGame;

/// What an online seat emits every [`HASH_EVERY`] ticks for the relay to compare.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct HashCheck {
    pub tick: u32,
    pub hash: u32,
}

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

    fn setup(world: &mut World, args: &Args) {
        sim::setup(world);
        let local = PlayerId(args.seat.min(PlayerId::COUNT as u8 - 1));
        if !args.online {
            let mut players = world.resource_mut::<Players>();
            for (i, seat) in players.seats.iter_mut().enumerate() {
                if seat.active && i != local.index() {
                    seat.ai = args.ai;
                }
            }
        }
        controls::setup(world, local);
    }

    fn tick(world: &mut World, input: &Input, args: &Args) {
        // A page that loads another machine's save says which seat is its own.
        for m in input.messages().iter().filter(|m| m.topic == SEAT_TOPIC) {
            if let Ok(seat) = m.value::<u8>() {
                controls::setup(world, PlayerId(seat.min(PlayerId::COUNT as u8 - 1)));
            }
        }
        let mut orders = Vec::new();
        for order in controls::read(world, input) {
            if args.online {
                world.emit(ORDER_TOPIC, order);
            } else {
                orders.push(order);
            }
        }
        orders.extend(
            input
                .messages()
                .iter()
                .filter(|m| m.topic == ORDER_TOPIC)
                .filter_map(|m| m.value::<Order>().ok()),
        );
        for player in 0..PlayerId::COUNT as u8 {
            orders.extend(sim::ai::think(world, PlayerId(player)));
        }
        for order in &orders {
            sim::command(world, order);
        }
        sim::advance(world);
        draw::remember(world);
        let ticks = world.resource::<Players>().ticks;
        if args.online && ticks.is_multiple_of(HASH_EVERY) {
            world.emit(
                HASH_TOPIC,
                HashCheck {
                    tick: ticks,
                    hash: sim::checksum(world),
                },
            );
        }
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
// The page's bridge: it sends the relay's `zz.order`s in and hears this seat's out.
#[cfg(target_arch = "wasm32")]
exact_game_web::export_bridge!();
#[cfg(target_arch = "wasm32")]
exact_game_web::export_messages!();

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

/// Each key and the action it presses: pan with WASD or the arrows; M, G, R, X
/// and Q for move, harvest, return, stop and attack; 1 to 6 press the bar's slots.
pub const KEYS: [(&str, &str); 20] = [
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
    ("attack", "KeyQ"),
    ("slot1", "Digit1"),
    ("slot2", "Digit2"),
    ("slot3", "Digit3"),
    ("slot4", "Digit4"),
    ("slot5", "Digit5"),
    ("slot6", "Digit6"),
    ("cancel", "Escape"),
];
