//! The game's hostless tests: every rule as a scenario of orders and pointer
//! events, the pathfinder on its own, a save loaded back, and the drive
//! `game prove` runs natively and as wasm32 (`examples/drive.rs`).
use exact_game_core::{data, Player, PointerPhase, Read};
use exact_game_scenario::{
    Condition, ConditionValue, Expect, Pin, PlayerStart, Scenario, Start, Step, ViewStart,
};
use zugzug::controls::ACTIONS;
use zugzug::sim::path::{Goal, Grid};
use zugzug::sim::{
    Cargo, Command, FogState, Order, PlayerId, Players, Rect, Terrain, Tile, TileKind, TilePos,
    Unit, MAP, ORDER_TOPIC,
};
use zugzug::{Args, TheGame, IDENTITY, SEED};

const SEAT: PlayerId = PlayerId(0);

fn start() -> Start {
    Start::new(&Args::default(), SEED, IDENTITY)
        .player(PlayerStart::new(Player(0), &ACTIONS))
        .view(ViewStart::new(0, 640.0, 360.0, 1.0))
}

fn order(command: Command) -> Step {
    let payload = data::encode(&Order {
        player: SEAT,
        command,
    });
    Step::message(Player(0), ORDER_TOPIC, payload)
}

/// Sixty-fourths of a tile at a tile's centre.
fn centre(x: i16, y: i16) -> [i32; 2] {
    TilePos::new(x, y).centre()
}

fn select_all() -> Step {
    order(Command::Select {
        from: centre(0, 12),
        to: centre(10, 22),
    })
}

fn pin(world: u64, emitted: u64) -> Expect {
    Expect::pin(Pin {
        world: Some(world),
        emitted: Some(emitted),
        state: None,
    })
}

fn mine(read: &Read) -> Vec<Unit> {
    read.query::<&Unit>()
        .iter()
        .map(|(_, u)| *u)
        .filter(|u| u.owner == SEAT)
        .collect()
}

fn selected(read: &Read) -> usize {
    mine(read).iter().filter(|u| u.selected).count()
}

fn seat(read: &Read) -> zugzug::sim::Seat {
    read.resource::<Players>().seats[SEAT.index()]
}

fn tile(read: &Read, x: i16, y: i16) -> Tile {
    read.resource::<Terrain>().get(TilePos::new(x, y)).unwrap()
}

fn fog(read: &Read, x: i16, y: i16) -> FogState {
    let terrain = read.resource::<Terrain>();
    read.resource::<zugzug::sim::Fog>()
        .get(&terrain, SEAT, TilePos::new(x, y))
}

fn condition(name: &str, f: fn(&Read) -> ConditionValue) -> Condition {
    Condition::new(name, f)
}

fn count(read: &Read, want: usize) -> ConditionValue {
    let n = selected(read);
    ConditionValue::new(n == want, format!("{n} selected"))
}
fn none_selected(read: &Read) -> ConditionValue {
    count(read, 0)
}
fn one_selected(read: &Read) -> ConditionValue {
    count(read, 1)
}
fn three_selected(read: &Read) -> ConditionValue {
    count(read, 3)
}

#[test]
fn a_click_selects_one_worker_and_a_box_selects_all_three() {
    let pick = order(Command::Select {
        from: centre(7, 18),
        to: centre(7, 18),
    });
    Scenario::new("selection", start())
        .step(pick)
        .step(Step::advance(1))
        .expect(Expect::world(condition("one selected", one_selected)))
        .step(select_all())
        .step(Step::advance(1))
        .expect(Expect::world(condition("three selected", three_selected)))
        .step(order(Command::Select {
            from: centre(20, 2),
            to: centre(20, 2),
        }))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "empty click clears",
            none_selected,
        )))
        .run::<TheGame>()
        .assert();
}

/// Orc workers start at tiles (7, 17..=19) and the camera sits on the hall's
/// centre, so on a 640×360 view (26 points a tile) they are at x = 372.
fn press(phase: PointerPhase, at: [f32; 2]) -> Step {
    Step::pointer(Player(0), 0, phase, at)
}

#[test]
fn a_finger_taps_to_select_and_drags_a_box() {
    Scenario::new("touch selection", start())
        .step(press(PointerPhase::Down, [372.0, 154.0]))
        .step(press(PointerPhase::Up, [372.0, 154.0]))
        .step(Step::advance(1))
        .expect(Expect::world(condition("tap selects one", one_selected)))
        .step(press(PointerPhase::Down, [340.0, 130.0]))
        .step(press(PointerPhase::Move, [400.0, 222.0]))
        .step(press(PointerPhase::Up, [400.0, 222.0]))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "drag selects three",
            three_selected,
        )))
        .run::<TheGame>()
        .assert();
}

fn wall_grid() -> Grid {
    let rows = ["........", "...#....", "...#....", "...#....", "........"];
    let blocked = rows
        .iter()
        .flat_map(|r| r.chars().map(|c| c == '#'))
        .collect();
    Grid {
        width: 8,
        height: 5,
        blocked,
    }
}

#[test]
fn a_path_goes_around_a_wall_and_never_through_it() {
    let grid = wall_grid();
    let goal = Goal {
        rect: Rect::tile(TilePos::new(6, 2)),
        beside: false,
    };
    let path = grid.path(TilePos::new(0, 2), goal);
    assert_eq!(path.last(), Some(&TilePos::new(6, 2)));
    assert!(path.iter().all(|&t| grid.open(t)), "stepped on a wall");
    assert!(
        path.iter().any(|t| t.x == 3 && (t.y == 0 || t.y == 4)),
        "did not use the gap: {path:?}"
    );
    assert_eq!(path, grid.path(TilePos::new(0, 2), goal), "not repeatable");
}

#[test]
fn a_path_with_no_way_through_is_none() {
    let mut grid = wall_grid();
    for y in 0..5 {
        grid.blocked[y * 8 + 3] = true;
    }
    let goal = Goal {
        rect: Rect::tile(TilePos::new(6, 2)),
        beside: false,
    };
    assert!(grid.first_step(TilePos::new(0, 2), goal).is_none());
}

#[test]
fn a_path_across_the_real_map_uses_the_ford() {
    let blocked = MAP
        .iter()
        .flat_map(|row| row.chars().map(|c| !matches!(c, '.' | '1' | '2')))
        .collect();
    let grid = Grid {
        width: 32,
        height: 24,
        blocked,
    };
    let goal = Goal {
        rect: Rect::tile(TilePos::new(20, 10)),
        beside: false,
    };
    let path = grid.path(TilePos::new(7, 17), goal);
    assert_eq!(path.last(), Some(&TilePos::new(20, 10)));
    assert!(
        path.iter().any(|t| t.x == 15 && (10..=12).contains(&t.y)),
        "did not cross at the ford: {path:?}"
    );
    assert!(path.iter().all(|&t| grid.open(t)));
}

fn gold_trips(read: &Read) -> ConditionValue {
    let gold = seat(read).gold;
    ConditionValue::new(gold >= 600, format!("{gold} gold"))
}

fn mine_left(read: &Read) -> u32 {
    [(4, 12), (5, 12), (4, 13), (5, 13)]
        .iter()
        .map(|&(x, y)| u32::from(tile(read, x, y).amount))
        .sum()
}

/// Workers sent to a mine carry gold to the hall, bank it, and go back for more.
pub fn gold_loop() -> Scenario {
    Scenario::new("the gold loop", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(4, 13),
        }))
        .step(Step::wait(
            Condition::new("two trips banked", gold_trips),
            2500,
        ))
        .expect(Expect::world(condition("workers go on working", |read| {
            let busy = mine(read)
                .iter()
                .filter(|u| {
                    matches!(
                        u.task,
                        zugzug::sim::Task::Harvest { .. } | zugzug::sim::Task::Return { .. }
                    )
                })
                .count();
            ConditionValue::new(busy == 3, format!("{busy} busy"))
        })))
        .expect(Expect::world(condition("the mine gave it up", |read| {
            let left = mine_left(read);
            ConditionValue::new(
                left < 100 && left > 0,
                format!("{left} trips left in the near mine"),
            )
        })))
}

#[test]
fn workers_mine_gold_and_loop_back_to_the_hall() {
    gold_loop().run::<TheGame>().assert();
}

/// A load is carried, not banked, until the worker stands beside the hall.
#[test]
fn gold_is_banked_only_at_the_hall() {
    Scenario::new("carry then bank", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(4, 13),
        }))
        .step(Step::wait(
            condition("a worker carries gold", |read| {
                let carrying = mine(read).iter().any(|u| u.cargo == Cargo::Gold);
                ConditionValue::new(carrying, "no load yet")
            }),
            600,
        ))
        .expect(Expect::world(condition("nothing banked yet", |read| {
            let gold = seat(read).gold;
            ConditionValue::new(gold == 400, format!("{gold} gold"))
        })))
        .step(Step::wait(
            condition("the first deposit", |read| {
                let gold = seat(read).gold;
                ConditionValue::new(gold == 500, format!("{gold} gold"))
            }),
            600,
        ))
        .run::<TheGame>()
        .assert();
}

/// Workers cut a tree until it is a stump (grass), bank two loads, and move on.
pub fn lumber_loop() -> Scenario {
    Scenario::new("the lumber loop", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(10, 18),
        }))
        .step(Step::wait(
            condition("the tree is cut and its lumber banked", |read| {
                let (lumber, kind) = (seat(read).lumber, tile(read, 10, 18).kind);
                ConditionValue::new(
                    lumber >= 400 && kind == TileKind::Grass,
                    format!("{lumber} lumber, tile is {kind:?}"),
                )
            }),
            3000,
        ))
}

#[test]
fn workers_cut_lumber_and_the_tree_becomes_grass() {
    lumber_loop().run::<TheGame>().assert();
}

fn arrived(read: &Read) -> ConditionValue {
    let at = TilePos::new(9, 10);
    let all = mine(read)
        .iter()
        .all(|u| u.tile() == at && u.at == at.centre());
    ConditionValue::new(all, "still walking")
}

fn home(read: &Read) -> ConditionValue {
    let all = mine(read).iter().all(|u| u.tile().x == 7);
    ConditionValue::new(all, "still walking")
}

fn fog_is(read: &Read, want: FogState) -> ConditionValue {
    let now = fog(read, 9, 8);
    ConditionValue::new(now == want, format!("{now:?}"))
}
fn fog_unexplored(read: &Read) -> ConditionValue {
    fog_is(read, FogState::Unexplored)
}
fn fog_visible(read: &Read) -> ConditionValue {
    fog_is(read, FogState::Visible)
}
fn fog_explored(read: &Read) -> ConditionValue {
    fog_is(read, FogState::Explored)
}

#[test]
fn fog_lifts_where_workers_walk_and_dims_behind_them() {
    let seen = |want: fn(&Read) -> ConditionValue| condition("fog at (9, 8)", want);
    Scenario::new("fog of war", start())
        .expect(Expect::world(seen(fog_unexplored)))
        .step(select_all())
        .step(order(Command::MoveTo {
            tile: TilePos::new(9, 10),
        }))
        .step(Step::wait(Condition::new("at the goal", arrived), 600))
        .expect(Expect::world(seen(fog_visible)))
        .step(order(Command::MoveTo {
            tile: TilePos::new(7, 18),
        }))
        .step(Step::wait(Condition::new("back home", home), 600))
        .step(Step::advance(30))
        .expect(Expect::world(seen(fog_explored)))
        .run::<TheGame>()
        .assert();
}

#[test]
fn a_save_loads_back_to_an_equal_hash_mid_harvest() {
    let report = Scenario::new("save and load mid-harvest", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(4, 13),
        }))
        .step(Step::advance(400))
        .step(Step::save_load())
        .step(Step::advance(400))
        .run::<TheGame>();
    report.assert();
}

/// The check is seen to fail: a wait that is too short is refused, not passed.
#[test]
fn seeded_gold_does_not_arrive_before_a_trip_is_made() {
    let report = Scenario::new("too soon", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(4, 13),
        }))
        .step(Step::wait(
            Condition::new("two trips banked", gold_trips),
            30,
        ))
        .run::<TheGame>();
    assert!(!report.passed(), "gold arrived in thirty ticks");
}

/// The check is seen to fail: a pin one bit off is refused on its own line.
#[test]
fn seeded_moved_pin_is_refused() {
    let moved = gold_loop().expect(pin(0xbee6_1c87_bbb4_77fa, 0xe78f_fa6b_c917_e2cd));
    assert!(!moved.run::<TheGame>().passed(), "a moved pin passed");
}

/// What `game prove` runs: fixed steps and pins, since a drive that runs on another
/// architecture cannot wait on a condition.
pub fn drive() -> Scenario {
    Scenario::new("a gold run, a lumber run and a scouting walk", start())
        .step(select_all())
        .step(order(Command::Harvest {
            tile: TilePos::new(4, 13),
        }))
        .step(Step::advance(700))
        .expect(pin(0x6133_74ad_cf84_0caa, 0))
        .step(order(Command::Harvest {
            tile: TilePos::new(10, 18),
        }))
        .step(Step::advance(900))
        .expect(pin(0x9f8e_ce0c_9620_ca27, 0))
        .step(order(Command::MoveTo {
            tile: TilePos::new(9, 10),
        }))
        .step(Step::advance(500))
        .expect(pin(0xa547_73f3_d066_0549, 0))
}

#[test]
fn the_drive_plays_to_its_pins() {
    drive().run::<TheGame>().assert();
}
