//! The game's hostless tests: every rule as a scenario of orders and pointer
//! events, the pathfinder on its own, the computer opponent, a save loaded back,
//! and the drive `game prove` runs natively and as wasm32 (`examples/drive.rs`).
use std::sync::atomic::{AtomicU32, Ordering};

use exact_game_core::{data, Entity, Player, PointerPhase, Read};
use exact_game_scenario::JournalRange;
use exact_game_scenario::{
    Condition, ConditionValue, Expect, Pin, PlayerStart, Scenario, Start, Step, ViewStart,
};
use zugzug::controls::{Controls, Selection, ACTIONS};
use zugzug::sim::path::{Goal, Grid};
use zugzug::sim::{
    ai, Building, BuildingKind, Cargo, Command, FogState, Order, Outcome, PlayerId, Players, Rect,
    Task, Terrain, Tile, TileKind, TilePos, Unit, UnitKind, Upgrade, MAP, ORDER_TOPIC,
    STARTING_GOLD, STARTING_LUMBER,
};
use zugzug::{Args, TheGame, IDENTITY, SEED};

const SEAT: PlayerId = PlayerId(0);
const HUMANS: PlayerId = PlayerId(1);

/// The opening's entities, in spawn order (the map's rows top down): the Tide
/// hall, its porters at (28, 4..=6), the Ember hall, its diggers at (7, 17..=19). What is built next takes 8, 9, ….
const TIDE_HALL: u32 = 0;
const PORTERS: [u32; 3] = [1, 2, 3];
const EMBER_HALL: u32 = 4;
const DIGGERS: [u32; 3] = [5, 6, 7];

fn start() -> Start {
    start_as(Args::default())
}

fn start_as(args: Args) -> Start {
    Start::new(&args, SEED, IDENTITY)
        .player(PlayerStart::new(Player(0), &ACTIONS))
        .view(ViewStart::new(0, 640.0, 360.0, 1.0))
}

fn entity(index: u32) -> Entity {
    Entity {
        index,
        generation: 0,
    }
}

/// An order from seat 0 for the entities named, as the relay delivers it.
fn order(units: &[u32], command: Command) -> Step {
    order_as(SEAT, units, command)
}

/// An order as the relay delivers it, from any seat.
fn order_as(player: PlayerId, units: &[u32], command: Command) -> Step {
    let units = units.iter().map(|&i| entity(i)).collect();
    let payload = data::encode(&Order {
        player,
        units,
        command,
    });
    Step::message(Player(0), ORDER_TOPIC, payload)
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
    read.resource::<Selection>().units.len()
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
fn one_selected(read: &Read) -> ConditionValue {
    count(read, 1)
}
fn three_selected(read: &Read) -> ConditionValue {
    count(read, 3)
}

#[test]
fn the_opening_names_its_units_in_spawn_order() {
    Scenario::new("the opening", start())
        .expect(Expect::world(condition("halls and workers", |read| {
            let at = |i: u32| read.get::<Unit>(entity(i)).map(|u| (u.owner, u.tile()));
            let hall = |i: u32| read.get::<Building>(entity(i)).map(|b| b.owner);
            let ok = hall(EMBER_HALL) == Some(SEAT)
                && hall(TIDE_HALL) == Some(HUMANS)
                && DIGGERS
                    .iter()
                    .zip(17..)
                    .all(|(&i, y)| at(i) == Some((SEAT, TilePos::new(7, y))))
                && PORTERS
                    .iter()
                    .zip(4..)
                    .all(|(&i, y)| at(i) == Some((HUMANS, TilePos::new(28, y))));
            ConditionValue::new(ok, format!("{:?} {:?}", at(DIGGERS[0]), at(PORTERS[0])))
        })))
        .run::<TheGame>()
        .assert();
}

/// Ember workers start at tiles (7, 17..=19) and the camera sits on the hall's
/// centre, so on a 640×360 view (26 points a tile) they are at x = 372.
fn press(phase: PointerPhase, at: [f32; 2]) -> Step {
    Step::pointer(Player(0), 0, phase, at)
}

#[test]
fn a_tap_selects_the_hall_or_one_worker_and_a_drag_selects_three() {
    Scenario::new("selection", start())
        .step(press(PointerPhase::Down, [320.0, 154.0]))
        .step(press(PointerPhase::Up, [320.0, 154.0]))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "a tap on the hall selects it",
            |read| {
                let s = read.resource::<Selection>().units.clone();
                ConditionValue::new(s == vec![entity(EMBER_HALL)], format!("{s:?}"))
            },
        )))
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

/// Online, selecting changes only this machine's view and sends nothing; an
/// order leaves as a `zz.order` naming the selected units and changes nothing
/// until the relay's order comes back.
#[test]
fn selection_stays_local_and_only_orders_leave_for_the_relay() {
    let args = Args {
        online: true,
        ..Args::default()
    };
    Scenario::new("online", start_as(args))
        .step(press(PointerPhase::Down, [372.0, 154.0]))
        .step(press(PointerPhase::Up, [372.0, 154.0]))
        .step(Step::advance(1))
        .expect(Expect::world(condition("selected at once", one_selected)))
        .expect(Expect::message(ORDER_TOPIC, 0, JournalRange::SinceTicks(4)))
        .step(Step::press(Player(0), "stop"))
        .step(Step::press(Player(0), "harvest"))
        .step(press(PointerPhase::Down, [340.0, 196.0]))
        .step(press(PointerPhase::Up, [340.0, 196.0]))
        .step(Step::advance(1))
        .expect(Expect::message(ORDER_TOPIC, 2, JournalRange::SinceTicks(6)))
        .expect(Expect::world(condition("not applied locally", |read| {
            let idle = mine(read).iter().all(|u| u.task == Task::Idle);
            ConditionValue::new(idle, "a unit moved before the relay said so")
        })))
        .step(order(
            &[5],
            Command::Harvest {
                tile: TilePos::new(5, 13),
            },
        ))
        .expect(Expect::world(condition(
            "the relay's order applies",
            |read| {
                let t = read.get::<Unit>(entity(5)).map(|u| u.task);
                let ok = matches!(t, Some(Task::Harvest { .. }));
                ConditionValue::new(ok, format!("{t:?}"))
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// An order names its units: another seat's, or one gone, are skipped.
#[test]
fn an_order_moves_only_its_own_seats_units() {
    Scenario::new("own units only", start())
        .step(order(
            &[5, 1],
            Command::MoveTo {
                tile: TilePos::new(9, 10),
            },
        ))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "the digger goes, the porter stays",
            |read| {
                let digger = read.get::<Unit>(entity(5)).map(|u| u.task);
                let porter = read.get::<Unit>(entity(1)).map(|u| u.task);
                let ok = matches!(digger, Some(Task::Move { .. })) && porter == Some(Task::Idle);
                ConditionValue::new(ok, format!("{digger:?} {porter:?}"))
            },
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
    ConditionValue::new(gold >= STARTING_GOLD + 200, format!("{gold} gold"))
}

fn mine_left(read: &Read) -> u32 {
    [(4, 12), (5, 12), (4, 13), (5, 13)]
        .iter()
        .map(|&(x, y)| u32::from(tile(read, x, y).amount))
        .sum()
}

fn harvest(x: i16, y: i16) -> Step {
    order(
        &DIGGERS,
        Command::Harvest {
            tile: TilePos::new(x, y),
        },
    )
}

/// Workers sent to a mine carry gold to the hall, bank it, and go back for more.
pub fn gold_loop() -> Scenario {
    Scenario::new("the gold loop", start())
        .step(harvest(4, 13))
        .step(Step::wait(
            Condition::new("two trips banked", gold_trips),
            2500,
        ))
        .expect(Expect::world(condition("workers go on working", |read| {
            let busy = mine(read)
                .iter()
                .filter(|u| matches!(u.task, Task::Harvest { .. } | Task::Return { .. }))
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
        .step(harvest(4, 13))
        .step(Step::wait(
            condition("a worker carries gold", |read| {
                let carrying = mine(read).iter().any(|u| u.cargo == Cargo::Gold);
                ConditionValue::new(carrying, "no load yet")
            }),
            600,
        ))
        .expect(Expect::world(condition("nothing banked yet", |read| {
            let gold = seat(read).gold;
            ConditionValue::new(gold == STARTING_GOLD, format!("{gold} gold"))
        })))
        .step(Step::wait(
            condition("the first deposit", |read| {
                let gold = seat(read).gold;
                ConditionValue::new(gold == STARTING_GOLD + 100, format!("{gold} gold"))
            }),
            600,
        ))
        .run::<TheGame>()
        .assert();
}

/// Workers cut a tree until it is a stump (grass), bank two loads, and move on.
pub fn lumber_loop() -> Scenario {
    Scenario::new("the lumber loop", start())
        .step(harvest(10, 18))
        .step(Step::wait(
            condition("the tree is cut and its lumber banked", |read| {
                let (lumber, kind) = (seat(read).lumber, tile(read, 10, 18).kind);
                ConditionValue::new(
                    lumber >= STARTING_LUMBER + 200 && kind == TileKind::Grass,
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
    let at = Rect::tile(TilePos::new(9, 10));
    let all = mine(read).iter().all(|u| {
        let (dx, dy) = at.gap(u.tile());
        u.task == Task::Idle && dx.max(dy) <= 1 && u.at == u.step.centre()
    });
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

fn move_to(x: i16, y: i16) -> Step {
    order(
        &DIGGERS,
        Command::MoveTo {
            tile: TilePos::new(x, y),
        },
    )
}

#[test]
fn fog_lifts_where_workers_walk_and_dims_behind_them() {
    let seen = |want: fn(&Read) -> ConditionValue| condition("fog at (9, 8)", want);
    Scenario::new("fog of war", start())
        .expect(Expect::world(seen(fog_unexplored)))
        .step(move_to(9, 10))
        .step(Step::wait(Condition::new("at the goal", arrived), 600))
        .expect(Expect::world(seen(fog_visible)))
        .step(move_to(7, 18))
        .step(Step::wait(Condition::new("back home", home), 600))
        .step(Step::advance(30))
        .expect(Expect::world(seen(fog_explored)))
        .run::<TheGame>()
        .assert();
}

#[test]
fn a_save_loads_back_to_an_equal_hash_mid_harvest() {
    let report = Scenario::new("save and load mid-harvest", start())
        .step(harvest(4, 13))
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
        .step(harvest(4, 13))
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

fn with_ai(level: u8) -> Args {
    Args {
        ai: level,
        ..Args::default()
    }
}

/// What `game prove` runs: fixed steps and pins, since a drive that runs on another
/// architecture cannot wait on a condition. The computer plays the Tides, so its
/// economy, building, research and first wave are proved bit for bit too.
pub fn drive() -> Scenario {
    Scenario::new(
        "gold, lumber, a scouting walk, a farm, and the computer's build and first wave",
        start_as(with_ai(ai::NORMAL)),
    )
    .step(harvest(4, 13))
    .step(Step::advance(700))
    .expect(pin(0xb27c_28cc_6189_dbe1, 0))
    .step(harvest(10, 18))
    .step(Step::advance(900))
    .expect(pin(0x3c81_8154_52ae_0664, 0))
    .step(move_to(9, 10))
    .step(Step::advance(500))
    .expect(pin(0xb761_ca1a_bce5_05a9, 0))
    .step(order(
        &DIGGERS,
        Command::Build {
            kind: BuildingKind::Farm,
            tile: TilePos::new(8, 12),
        },
    ))
    .step(Step::advance(500))
    .expect(pin(0x0dea_9c58_8ae4_ade4, 0))
    .step(Step::advance(4000))
    .expect(pin(0xcc7f_fde0_2369_0d75, 0))
    .step(Step::advance(5400))
    .expect(pin(0x0963_3414_5b13_9d49, 0))
}

#[test]
fn the_drive_plays_to_its_pins() {
    drive().run::<TheGame>().assert();
}

fn units_of(read: &Read, player: PlayerId, kind: UnitKind) -> Vec<Unit> {
    read.query::<&Unit>()
        .iter()
        .map(|(_, u)| *u)
        .filter(|u| u.owner == player && u.kind == kind)
        .collect()
}

fn building_of(read: &Read, player: PlayerId, kind: BuildingKind) -> Option<Building> {
    read.query::<&Building>()
        .iter()
        .map(|(_, b)| *b)
        .find(|b| b.owner == player && b.kind == kind)
}

fn building(read: &Read, kind: BuildingKind) -> Option<Building> {
    building_of(read, SEAT, kind)
}

fn built(read: &Read, kind: BuildingKind) -> ConditionValue {
    let b = building(read, kind);
    ConditionValue::new(b.is_some_and(|b| b.built()), format!("{b:?}"))
}
fn farm_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::Farm)
}
fn barracks_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::Barracks)
}
fn mill_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::LumberMill)
}
fn smith_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::Blacksmith)
}
fn tower_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::Tower)
}

fn food(read: &Read) -> (u32, u32) {
    let units: Vec<_> = read.query::<&Unit>().iter().map(|(e, u)| (e, *u)).collect();
    let buildings: Vec<_> = read
        .query::<&Building>()
        .iter()
        .map(|(e, b)| (e, *b))
        .collect();
    zugzug::sim::food(&units, &buildings, SEAT)
}

fn lay(worker: u32, kind: BuildingKind, x: i16, y: i16) -> Step {
    order(
        &[worker],
        Command::Build {
            kind,
            tile: TilePos::new(x, y),
        },
    )
}

fn train(building: u32, unit: UnitKind) -> Step {
    order(&[building], Command::Train { unit })
}

/// A worker lays a farm, raises it, and the farm feeds four more.
#[test]
fn a_worker_builds_a_farm_and_food_rises() {
    Scenario::new("build a farm", start())
        .step(lay(6, BuildingKind::Farm, 8, 14))
        .step(Step::advance(1))
        .expect(Expect::world(condition("the farm is paid for", |read| {
            let s = seat(read);
            let paid = s.gold == STARTING_GOLD - 500 && s.lumber == STARTING_LUMBER - 250;
            ConditionValue::new(paid, format!("{} gold {} lumber", s.gold, s.lumber))
        })))
        .expect(Expect::world(condition("not yet standing", |read| {
            let (_, cap) = food(read);
            ConditionValue::new(cap == 4, format!("cap {cap}"))
        })))
        .step(Step::wait(
            Condition::new("the farm stands", farm_built),
            900,
        ))
        .expect(Expect::world(condition("food cap is eight", |read| {
            let (used, cap) = food(read);
            ConditionValue::new(cap == 8 && used == 3, format!("{used}/{cap}"))
        })))
        .expect(Expect::world(condition("at full hit points", |read| {
            let b = building(read, BuildingKind::Farm).unwrap();
            ConditionValue::new(b.hp == b.kind.hp(), format!("{} hp", b.hp))
        })))
        .run::<TheGame>()
        .assert();
}

/// The check is seen to fail: a foundation on the river is refused and costs nothing.
#[test]
fn seeded_a_farm_on_water_is_refused() {
    Scenario::new("farm in the river", start())
        .step(lay(6, BuildingKind::Farm, 15, 17))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "nothing laid, nothing paid",
            |read| {
                let none = building(read, BuildingKind::Farm).is_none();
                ConditionValue::new(
                    none && seat(read).gold == STARTING_GOLD,
                    "a farm stands in water",
                )
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// A barracks trains a brute; the hall trains a digger; at full food the hall refuses.
#[test]
fn halls_and_barracks_train_until_food_runs_out() {
    Scenario::new("train to the food cap", start())
        .step(lay(6, BuildingKind::Barracks, 8, 13))
        .step(Step::wait(
            Condition::new("the barracks stands", barracks_built),
            1200,
        ))
        .step(train(8, UnitKind::Ranged))
        .expect(Expect::world(condition(
            "no archers before a mill",
            |read| {
                let b = building(read, BuildingKind::Barracks).unwrap();
                ConditionValue::new(b.training.is_none(), format!("{:?}", b.training))
            },
        )))
        .step(train(8, UnitKind::Melee))
        .step(Step::wait(
            condition("a brute", |read| {
                let n = units_of(read, SEAT, UnitKind::Melee).len();
                ConditionValue::new(n == 1, format!("{n} brutes"))
            }),
            400,
        ))
        .expect(Expect::world(condition("food is full", |read| {
            let (used, cap) = food(read);
            ConditionValue::new(used == 4 && cap == 4, format!("{used}/{cap}"))
        })))
        .step(train(EMBER_HALL, UnitKind::Worker))
        .step(Step::advance(1))
        .expect(Expect::world(condition("the hall refuses", |read| {
            let hall = building(read, BuildingKind::Hall).unwrap();
            let gold = seat(read).gold;
            ConditionValue::new(
                hall.training.is_none() && gold == STARTING_GOLD - 700 - 600,
                format!("{:?}, {gold} gold", hall.training),
            )
        })))
        .run::<TheGame>()
        .assert();
}

/// A lumber mill takes lumber, and with it a barracks trains ranged units that
/// shoot from range at an enemy who walks into sight.
#[test]
fn a_mill_takes_lumber_and_unlocks_archers_who_shoot_from_range() {
    Scenario::new("mill, spearman, shot", start())
        .step(lay(5, BuildingKind::LumberMill, 8, 17))
        .step(lay(7, BuildingKind::Barracks, 8, 13))
        .step(Step::wait(
            Condition::new("the barracks stands", barracks_built),
            1200,
        ))
        .expect(Expect::world(Condition::new("the mill stands", mill_built)))
        .step(harvest(10, 17))
        .step(Step::wait(
            condition("lumber banked at the mill", |read| {
                let lumber = seat(read).lumber;
                let want = STARTING_LUMBER - 450 - 450 + 100;
                ConditionValue::new(lumber >= want, format!("{lumber} lumber"))
            }),
            600,
        ))
        .step(train(9, UnitKind::Ranged))
        .step(Step::wait(
            condition("a spearman", |read| {
                let n = units_of(read, SEAT, UnitKind::Ranged).len();
                ConditionValue::new(n == 1, format!("{n} spearmen"))
            }),
            400,
        ))
        .step(order_as(
            HUMANS,
            &[1],
            Command::MoveTo {
                tile: TilePos::new(11, 10),
            },
        ))
        .step(Step::wait(
            condition("a shot from range", |read| {
                let shots: Vec<Unit> = units_of(read, SEAT, UnitKind::Ranged)
                    .into_iter()
                    .filter(|u| u.shot > 0)
                    .collect();
                let far = shots.iter().any(|u| {
                    let (dx, dy) = Rect::tile(u.tile()).gap(TilePos::containing(u.aim));
                    dx.max(dy) > 1
                });
                ConditionValue::new(far, format!("{} shooting", shots.len()))
            }),
            900,
        ))
        .run::<TheGame>()
        .assert();
}

/// Seat 1 walks a porter over; seat 0's diggers attack it until it falls.
#[test]
fn workers_ordered_to_attack_kill_an_enemy_from_another_seat() {
    Scenario::new("two seats, one fight", start())
        .step(order_as(
            HUMANS,
            &[2],
            Command::MoveTo {
                tile: TilePos::new(9, 16),
            },
        ))
        .step(Step::wait(
            condition("the porter arrives", |read| {
                let at = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .any(|u| u.tile() == TilePos::new(9, 16));
                ConditionValue::new(at, "walking")
            }),
            1500,
        ))
        .step(order(
            &DIGGERS,
            Command::Attack {
                tile: TilePos::new(9, 16),
            },
        ))
        .step(Step::wait(
            condition("the porter falls", |read| {
                let n = units_of(read, HUMANS, UnitKind::Worker).len();
                ConditionValue::new(n == 2, format!("{n} porters"))
            }),
            600,
        ))
        .step(Step::advance(2))
        .expect(Expect::world(condition(
            "the diggers are unhurt and idle",
            |read| {
                let ok = mine(read)
                    .iter()
                    .all(|u| u.hp == u.kind.hp() && u.task == Task::Idle);
                ConditionValue::new(ok, "hurt or busy")
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// Three workers sent to one tile end on three tiles.
#[test]
fn units_sent_to_one_tile_spread_out() {
    Scenario::new("separation", start())
        .step(move_to(9, 10))
        .step(Step::wait(Condition::new("at the goal", arrived), 800))
        .expect(Expect::world(condition("three tiles", |read| {
            let mut tiles: Vec<TilePos> = mine(read).iter().map(|u| u.step).collect();
            tiles.sort();
            tiles.dedup();
            ConditionValue::new(tiles.len() == 3, format!("{tiles:?}"))
        })))
        .run::<TheGame>()
        .assert();
}

fn outcome(read: &Read) -> Outcome {
    read.resource::<Players>().outcome
}

fn raze() -> Step {
    order(
        &DIGGERS,
        Command::Attack {
            tile: TilePos::new(26, 5),
        },
    )
}

/// The diggers raze the tide hall; with no building left the Tides lose.
#[test]
fn razing_the_last_enemy_building_wins_the_match() {
    Scenario::new("victory", start())
        .expect(Expect::world(condition("in progress", |read| {
            let o = outcome(read);
            ConditionValue::new(o == Outcome::InProgress, format!("{o:?}"))
        })))
        .step(raze())
        .step(Step::wait(
            condition("embers win", |read| {
                let o = outcome(read);
                ConditionValue::new(o == Outcome::Winner { player: SEAT }, format!("{o:?}"))
            }),
            12000,
        ))
        .expect(Expect::world(condition("the hall is gone", |read| {
            let left = read
                .query::<&Building>()
                .iter()
                .filter(|(_, b)| b.owner != SEAT)
                .count();
            ConditionValue::new(left == 0, format!("{left} tide buildings"))
        })))
        .run::<TheGame>()
        .assert();
}

/// The check is seen to fail: the match is not won while the enemy still stands.
#[test]
fn seeded_no_victory_while_the_hall_stands() {
    let report = Scenario::new("too soon to win", start())
        .step(raze())
        .step(Step::wait(
            condition("embers win", |read| {
                let o = outcome(read);
                ConditionValue::new(o != Outcome::InProgress, format!("{o:?}"))
            }),
            1500,
        ))
        .run::<TheGame>();
    assert!(!report.passed(), "won before the hall fell");
}

/// A machine seated at seat 1 views from the Tide hall and its taps select Tides.
#[test]
fn a_machine_seated_at_seat_one_plays_the_tides() {
    let args = Args {
        seat: 1,
        ..Args::default()
    };
    Scenario::new("seat one", start_as(args))
        .expect(Expect::world(condition(
            "local is seat one over its hall",
            |read| {
                let c = *read.resource::<Controls>();
                let ok = c.local == HUMANS && c.view.camera == [1696, 352];
                ConditionValue::new(ok, format!("{:?} {:?}", c.local, c.view.camera))
            },
        )))
        .step(press(PointerPhase::Down, [372.0, 180.0]))
        .step(press(PointerPhase::Up, [372.0, 180.0]))
        .step(Step::advance(1))
        .expect(Expect::world(condition("a porter is selected", |read| {
            let s = read.resource::<Selection>().units.clone();
            ConditionValue::new(s == vec![entity(2)], format!("{s:?}"))
        })))
        .run::<TheGame>()
        .assert();
}

/// The checksum each seat's machine reached, written by its condition.
static PARITY: [AtomicU32; 2] = [AtomicU32::new(0), AtomicU32::new(0)];

fn parity(read: &Read, seat: usize) -> ConditionValue {
    let units: Vec<Unit> = read.query::<&Unit>().iter().map(|(_, u)| *u).collect();
    let buildings: Vec<Building> = read.query::<&Building>().iter().map(|(_, b)| *b).collect();
    let hash = zugzug::sim::checksum_of(&units, &buildings, &read.resource::<Players>());
    PARITY[seat].store(hash, Ordering::SeqCst);
    ConditionValue::new(true, format!("{hash:08x}"))
}

fn rally(seat: u8) -> Scenario {
    let args = Args {
        seat,
        online: true,
        ..Args::default()
    };
    let check: fn(&Read) -> ConditionValue = match seat {
        0 => |read| parity(read, 0),
        _ => |read| parity(read, 1),
    };
    Scenario::new("one relay, two machines", start_as(args))
        .step(press(PointerPhase::Down, [300.0, 100.0]))
        .step(press(PointerPhase::Move, [420.0, 240.0]))
        .step(press(PointerPhase::Up, [420.0, 240.0]))
        .step(harvest(4, 13))
        .step(order_as(
            HUMANS,
            &PORTERS,
            Command::Harvest {
                tile: TilePos::new(26, 9),
            },
        ))
        .step(Step::advance(300))
        .step(order_as(
            HUMANS,
            &[2],
            Command::Attack {
                tile: TilePos::new(7, 18),
            },
        ))
        .step(Step::advance(600))
        .expect(Expect::world(condition("the match's checksum", check)))
}

/// Two machines at different seats, each with its own camera and selection, fed
/// the same relayed orders reach the same match.
#[test]
fn two_seats_fed_one_order_stream_reach_one_match() {
    rally(0).run::<TheGame>().assert();
    rally(1).run::<TheGame>().assert();
    let (a, b) = (
        PARITY[0].load(Ordering::SeqCst),
        PARITY[1].load(Ordering::SeqCst),
    );
    assert!(a != 0 && a == b, "seat 0 reached {a:08x}, seat 1 {b:08x}");
}

/// A blacksmith researches weapons, then armour: a brute's blow grows by two and
/// a porter's on the brute shrinks to one.
#[test]
fn blacksmith_research_strengthens_blows_and_armour() {
    let args = Args::default();
    Scenario::new("weapons and armour", start_as(args))
        .step(lay(5, BuildingKind::Barracks, 8, 13))
        .step(order(
            &[6, 7],
            Command::Harvest {
                tile: TilePos::new(4, 13),
            },
        ))
        .step(Step::wait(
            Condition::new("the barracks stands", barracks_built),
            1200,
        ))
        .step(lay(5, BuildingKind::Blacksmith, 8, 9))
        .step(Step::wait(
            Condition::new("the blacksmith stands", smith_built),
            1200,
        ))
        .step(order(
            &[9],
            Command::Research {
                upgrade: Upgrade::Weapons,
            },
        ))
        .step(order(
            &[9],
            Command::Research {
                upgrade: Upgrade::Weapons,
            },
        ))
        .step(Step::wait(
            condition("weapons one", |read| {
                let s = seat(read);
                ConditionValue::new(s.weapons == 1, format!("weapons {}", s.weapons))
            }),
            700,
        ))
        .step(order(
            &[9],
            Command::Research {
                upgrade: Upgrade::Armor,
            },
        ))
        .step(Step::wait(
            condition("armour one", |read| {
                let s = seat(read);
                ConditionValue::new(
                    s.armor == 1 && s.weapons == 1,
                    format!("weapons {} armour {}", s.weapons, s.armor),
                )
            }),
            700,
        ))
        .step(Step::wait(
            condition("gold for a brute", |read| {
                let gold = seat(read).gold;
                ConditionValue::new(gold >= 600, format!("{gold} gold"))
            }),
            2000,
        ))
        .step(train(8, UnitKind::Melee))
        .step(Step::wait(
            condition("a brute", |read| {
                let n = units_of(read, SEAT, UnitKind::Melee).len();
                ConditionValue::new(n == 1, format!("{n} brutes"))
            }),
            400,
        ))
        .step(order_as(
            HUMANS,
            &[1],
            Command::Attack {
                tile: TilePos::new(11, 13),
            },
        ))
        .step(Step::wait(
            condition("the porter is struck", |read| {
                let hurt = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .any(|u| u.hp < u.kind.hp());
                ConditionValue::new(hurt, "unhurt")
            }),
            2000,
        ))
        .expect(Expect::world(condition("by nine and two", |read| {
            let hp: Vec<u16> = units_of(read, HUMANS, UnitKind::Worker)
                .iter()
                .map(|u| u.hp)
                .filter(|&hp| hp < 30)
                .collect();
            ConditionValue::new(hp == vec![30 - 11], format!("{hp:?}"))
        })))
        .step(Step::wait(
            condition("the porter falls", |read| {
                let n = units_of(read, HUMANS, UnitKind::Worker).len();
                ConditionValue::new(n == 2, format!("{n} porters"))
            }),
            600,
        ))
        .expect(Expect::world(condition("the brute took ones", |read| {
            let hp: Vec<u16> = units_of(read, SEAT, UnitKind::Melee)
                .iter()
                .map(|u| u.hp)
                .collect();
            let ok = hp.len() == 1 && hp[0] >= 57;
            ConditionValue::new(ok, format!("{hp:?}"))
        })))
        .run::<TheGame>()
        .assert();
}

/// A tower behind a mill shoots a porter who walks into reach.
#[test]
fn a_tower_shoots_an_enemy_in_reach() {
    Scenario::new("tower", start())
        .step(lay(5, BuildingKind::LumberMill, 8, 17))
        .step(Step::wait(
            Condition::new("the mill stands", mill_built),
            900,
        ))
        .step(lay(5, BuildingKind::Tower, 10, 12))
        .step(Step::wait(
            Condition::new("the tower stands", tower_built),
            1200,
        ))
        .step(order_as(
            HUMANS,
            &[1],
            Command::MoveTo {
                tile: TilePos::new(13, 11),
            },
        ))
        .step(Step::wait(
            condition("a shot lands", |read| {
                let t = building(read, BuildingKind::Tower).unwrap();
                let hurt = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .any(|u| u.hp == u.kind.hp() - 8);
                ConditionValue::new(hurt && t.shot > 0, format!("shot {}", t.shot))
            }),
            1500,
        ))
        .run::<TheGame>()
        .assert();
}

/// A blacksmith needs a barracks, a tower a mill, and each its price: refused
/// orders lay nothing and cost nothing; only a blacksmith researches.
#[test]
fn buildings_and_research_are_refused_without_prerequisites_or_gold() {
    Scenario::new("refusals", start())
        .step(lay(5, BuildingKind::Blacksmith, 8, 13))
        .step(lay(6, BuildingKind::Tower, 11, 10))
        .step(order(
            &[EMBER_HALL],
            Command::Research {
                upgrade: Upgrade::Weapons,
            },
        ))
        .step(Step::advance(1))
        .expect(Expect::world(condition("nothing laid or paid", |read| {
            let n = read.query::<&Building>().iter().count();
            let s = seat(read);
            let ok = n == 2 && s.gold == STARTING_GOLD && s.lumber == STARTING_LUMBER;
            ConditionValue::new(ok, format!("{n} buildings, {} gold", s.gold))
        })))
        .step(lay(5, BuildingKind::Barracks, 8, 13))
        .step(lay(7, BuildingKind::LumberMill, 8, 17))
        .step(Step::wait(
            Condition::new("the barracks stands", barracks_built),
            1200,
        ))
        .step(Step::wait(
            Condition::new("the mill stands", mill_built),
            600,
        ))
        .step(lay(5, BuildingKind::Blacksmith, 8, 9))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "no gold for a blacksmith",
            |read| {
                let none = building(read, BuildingKind::Blacksmith).is_none();
                let gold = seat(read).gold;
                ConditionValue::new(
                    none && gold == STARTING_GOLD - 700 - 600,
                    format!("{gold} gold"),
                )
            },
        )))
        .step(lay(5, BuildingKind::Tower, 11, 10))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "a tower once a mill stands",
            |read| {
                let t = building(read, BuildingKind::Tower);
                ConditionValue::new(t.is_some(), format!("{t:?}"))
            },
        )))
        .run::<TheGame>()
        .assert();
}

fn tides(read: &Read, kind: UnitKind) -> usize {
    units_of(read, HUMANS, kind).len()
}

/// The computer playing the Tides trains workers, lays a farm and a barracks,
/// and its gold and lumber keep coming in.
#[test]
fn the_computer_grows_its_economy_and_base() {
    Scenario::new("computer economy", start_as(with_ai(ai::NORMAL)))
        .step(Step::wait(
            condition("five workers, a farm and a barracks", |read| {
                let workers = tides(read, UnitKind::Worker);
                let farm = building_of(read, HUMANS, BuildingKind::Farm);
                let barracks = building_of(read, HUMANS, BuildingKind::Barracks);
                let ok = workers >= 5
                    && farm.is_some_and(|b| b.built())
                    && barracks.is_some_and(|b| b.built());
                ConditionValue::new(ok, format!("{workers} workers, {farm:?}, {barracks:?}"))
            }),
            6000,
        ))
        .expect(Expect::world(condition(
            "its workers are gathering",
            |read| {
                let busy = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .filter(|u| matches!(u.task, Task::Harvest { .. } | Task::Return { .. }))
                    .count();
                ConditionValue::new(busy >= 4, format!("{busy} gathering"))
            },
        )))
        .run::<TheGame>()
        .assert();
}

fn wave(read: &Read) -> ConditionValue {
    let out = units_of(read, HUMANS, UnitKind::Melee)
        .into_iter()
        .chain(units_of(read, HUMANS, UnitKind::Ranged))
        .filter(|u| matches!(u.task, Task::AttackMove { .. } | Task::Attack { .. }))
        .filter(|u| u.tile().x < 15)
        .count();
    let ticks = read.resource::<Players>().ticks;
    ConditionValue::new(out >= 3, format!("{out} across the river at tick {ticks}"))
}

/// The computer builds up an army and sends it across the river at the Embers.
#[test]
fn the_computer_launches_an_attack_wave() {
    Scenario::new("computer wave", start_as(with_ai(ai::NORMAL)))
        .step(Step::wait(Condition::new("a wave", wave), 15000))
        .expect(Expect::world(condition("after three minutes", |read| {
            let ticks = read.resource::<Players>().ticks;
            ConditionValue::new(ticks > 3 * 60 * 60, format!("tick {ticks}"))
        })))
        .expect(Expect::world(condition(
            "with its upgrades started",
            |read| {
                let smith = building_of(read, HUMANS, BuildingKind::Blacksmith);
                let s = read.resource::<Players>().seats[HUMANS.index()];
                let ok = smith.is_some()
                    && (s.weapons > 0 || smith.is_some_and(|b| b.training.is_some()));
                ConditionValue::new(ok, format!("{smith:?} weapons {}", s.weapons))
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// The check is seen to fail: no wave crosses before three minutes.
#[test]
fn seeded_no_wave_before_three_minutes() {
    let report = Scenario::new("too early a wave", start_as(with_ai(ai::NORMAL)))
        .step(Step::wait(Condition::new("a wave", wave), 3 * 60 * 60))
        .run::<TheGame>();
    assert!(!report.passed(), "a wave crossed before three minutes");
}

fn workshop_built(read: &Read) -> ConditionValue {
    built(read, BuildingKind::Workshop)
}

/// A stable needs a blacksmith and a workshop a lumber mill: without them the
/// orders lay nothing and cost nothing.
#[test]
fn stables_and_workshops_need_their_prerequisites() {
    Scenario::new("new prerequisites", start())
        .step(lay(5, BuildingKind::Stable, 8, 13))
        .step(lay(6, BuildingKind::Workshop, 11, 10))
        .step(Step::advance(1))
        .expect(Expect::world(condition(
            "nothing laid, nothing paid",
            |read| {
                let none = building(read, BuildingKind::Stable).is_none()
                    && building(read, BuildingKind::Workshop).is_none();
                let seat = read.resource::<Players>().seats[0];
                let paid = (seat.gold, seat.lumber) != (STARTING_GOLD, STARTING_LUMBER);
                ConditionValue::new(none && !paid, format!("{} gold", seat.gold))
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// A workshop behind a mill builds a catapult; its stone strikes a porter and
/// half as hard each porter beside it.
#[test]
fn a_catapult_stone_splashes_onto_neighbours() {
    Scenario::new("catapult", start())
        .step(lay(5, BuildingKind::LumberMill, 8, 17))
        .step(Step::wait(
            Condition::new("the mill stands", mill_built),
            900,
        ))
        .step(lay(5, BuildingKind::Workshop, 10, 12))
        .step(Step::wait(
            Condition::new("the workshop stands", workshop_built),
            1200,
        ))
        .step(order(
            &[9],
            Command::Train {
                unit: UnitKind::Catapult,
            },
        ))
        .step(Step::wait(
            condition("a catapult", |read| {
                let n = units_of(read, SEAT, UnitKind::Catapult).len();
                ConditionValue::new(n == 1, format!("{n} catapults"))
            }),
            700,
        ))
        .step(order(
            &[10],
            Command::Attack {
                tile: TilePos::new(28, 5),
            },
        ))
        .step(Step::wait(
            condition("a stone lands", |read| {
                let hurt = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .any(|u| u.hp < u.kind.hp());
                ConditionValue::new(hurt, "unhurt")
            }),
            3000,
        ))
        .expect(Expect::world(condition(
            "twenty on the mark, ten beside",
            |read| {
                let mut hp: Vec<u16> = units_of(read, HUMANS, UnitKind::Worker)
                    .iter()
                    .map(|u| u.hp)
                    .collect();
                hp.sort_unstable();
                ConditionValue::new(hp == vec![10, 20, 20], format!("{hp:?}"))
            },
        )))
        .run::<TheGame>()
        .assert();
}

/// On Normal the computer goes on to a stable and a workshop and fields riders
/// and catapults.
#[test]
fn the_computer_fields_riders_and_catapults() {
    // Seat 2 is nobody's: both real seats are the computer's, so neither falls early.
    let both = Args {
        seat: 2,
        ..with_ai(ai::NORMAL)
    };
    Scenario::new("computer cavalry", start_as(both))
        .step(Step::wait(
            condition("a rider and a catapult", |read| {
                let riders = units_of(read, HUMANS, UnitKind::Rider).len();
                let siege = units_of(read, HUMANS, UnitKind::Catapult).len();
                let ticks = read.resource::<Players>().ticks;
                ConditionValue::new(
                    riders >= 1 && siege >= 1,
                    format!("{riders} riders, {siege} catapults at tick {ticks}"),
                )
            }),
            16000,
        ))
        .run::<TheGame>()
        .assert();
}
