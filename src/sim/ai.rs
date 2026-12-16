//! The computer opponent: an order producer. Every [AI_EVERY] ticks it reads the
//! match and returns the same [Order]s a person's clicks would, so it runs inside
//! the tick on every machine alike and a test drives it like any other seat.
//!
//! It keeps its workers gathering (a third on lumber), trains workers to a cap,
//! lays a farm before food runs out, builds barracks, lumber mill, blacksmith and
//! a tower in that order, trains a mixed army, researches at the blacksmith, and
//! sends its idle army at the nearest enemy building in waves.
use super::*;

/// The computer's difficulties, as Seat::ai holds them.
pub const EASY: u8 = 1;
pub const NORMAL: u8 = 2;
/// Ticks between the computer's looks at the match.
pub const AI_EVERY: u32 = 30;

/// What a difficulty aims for: workers kept, fighters a wave, the earliest
/// tick a wave leaves, and whether it researches.
struct Plan {
    build: &'static [BuildingKind],
    workers: usize,
    wave: usize,
    first_wave: u32,
    research: bool,
}

fn plan(level: u8) -> Plan {
    match level {
        EASY => Plan {
            build: &BUILD_ORDER[..4],
            workers: 5,
            wave: 4,
            first_wave: 4 * 60 * 60,
            research: false,
        },
        _ => Plan {
            build: &BUILD_ORDER,
            workers: 7,
            wave: 6,
            first_wave: 3 * 60 * 60,
            research: true,
        },
    }
}

/// What the computer builds once it has food, in order; Easy stops at the tower.
const BUILD_ORDER: [BuildingKind; 6] = [
    BuildingKind::Barracks,
    BuildingKind::LumberMill,
    BuildingKind::Blacksmith,
    BuildingKind::Tower,
    BuildingKind::Stable,
    BuildingKind::Workshop,
];
/// Catapults the computer keeps at most.
const SIEGE: usize = 2;

/// Takes the cost from the budget if it covers it all.
fn take(budget: &mut (u32, u32), cost: (u32, u32)) -> bool {
    let ok = budget.0 >= cost.0 && budget.1 >= cost.1;
    if ok {
        budget.0 -= cost.0;
        budget.1 -= cost.1;
    }
    ok
}

/// This tick's orders for a seat the computer plays; none on other ticks.
pub fn think(world: &World, player: PlayerId) -> Vec<Order> {
    let players = *world.resource::<Players>();
    let seat = players.seats[player.index()];
    let due = players.ticks % AI_EVERY == AI_EVERY / 2;
    if seat.ai == 0 || !due || players.outcome != Outcome::InProgress {
        return Vec::new();
    }
    let plan = plan(seat.ai);
    let all_units = units(world);
    let all_buildings = buildings(world);
    let ours = || all_buildings.iter().filter(|(_, b)| b.owner == player);
    let workers = || {
        all_units
            .iter()
            .filter(|(_, u)| u.owner == player && u.kind == UnitKind::Worker)
    };
    let Some(&(hall_entity, hall)) =
        ours().find(|(_, b)| b.kind == BuildingKind::Hall && b.built())
    else {
        return Vec::new();
    };
    let grid = grid(world);
    let mut budget = (seat.gold, seat.lumber);
    let (mut used, cap) = food(&all_units, &all_buildings, player);
    let mut orders = Vec::new();
    let mut order = |units: Vec<Entity>, command| {
        orders.push(Order {
            player,
            units,
            command,
        })
    };

    // Build: a farm when food is short, else the next of the build order.
    let pending = ours().any(|(_, b)| !b.built());
    let want = if cap.saturating_sub(used) <= 1 {
        Some(BuildingKind::Farm)
    } else {
        plan.build
            .iter()
            .copied()
            .find(|&k| !ours().any(|(_, b)| b.kind == k))
    };
    let mut saving = false;
    let mut builder = None;
    if let (Some(kind), false) = (want, pending) {
        let ready = kind
            .needs()
            .is_none_or(|n| has_built(&all_buildings, player, n));
        let cost = kind.cost();
        if ready && budget.0 >= cost.0 && budget.1 >= cost.1 {
            let free = workers()
                .find(|(_, u)| matches!(u.task, Task::Harvest { .. }) && u.cargo == Cargo::Empty)
                .or_else(|| workers().find(|(_, u)| !matches!(u.task, Task::Build { .. })));
            if let Some(&(worker, _)) = free {
                let terrain = world.resource::<Terrain>();
                if let Some(tile) = spot(&terrain, &all_buildings, &all_units, worker, kind, &hall)
                {
                    take(&mut budget, cost);
                    builder = Some(worker);
                    order(vec![worker], Command::Build { kind, tile });
                }
            }
        } else {
            saving = ready;
        }
    }

    // Workers: train to the cap at the hall.
    let in_training = ours()
        .filter(|(_, b)| b.training.and_then(|t| t.unit()) == Some(UnitKind::Worker))
        .count();
    let count = workers().count();
    if count + in_training < plan.workers
        && hall.training.is_none()
        && used < cap
        && take(&mut budget, UnitKind::Worker.stats().cost)
    {
        used += 1;
        order(
            vec![hall_entity],
            Command::Train {
                unit: UnitKind::Worker,
            },
        );
    }

    // Gathering: idle workers bank what they carry, else harvest, a third on lumber.
    let terrain = world.resource::<Terrain>();
    let on_lumber = workers()
        .filter(|(_, u)| match u.task {
            Task::Harvest { target }
            | Task::Return {
                resume: Some(target),
            } => terrain
                .get(target)
                .is_some_and(|t| matches!(t.kind, TileKind::Forest | TileKind::Grass)),
            _ => false,
        })
        .count();
    // A third of the workers cut lumber, none while lumber stands over twice the
    // gold (plus a little): gold is what trains and builds most of what it wants.
    // When saving for a building, the short resource decides: lumber short with gold
    // in hand sends two thirds to the trees.
    let short = want.filter(|_| saving).map(BuildingKind::cost);
    let share = if short.is_some_and(|c| seat.lumber < c.1 && seat.gold >= c.0) {
        (count * 2).div_ceil(3)
    } else if seat.lumber > 2 * seat.gold + 300 {
        0
    } else {
        count.div_ceil(3)
    };
    let mut lumber_left = share.saturating_sub(on_lumber);
    let (mut to_gold, mut to_lumber, mut to_bank) = (Vec::new(), Vec::new(), Vec::new());
    // Too many on lumber: the surplus that carry nothing walk to the gold.
    let mut surplus = on_lumber.saturating_sub(share);
    for &(e, u) in workers() {
        let cutting = matches!(u.task, Task::Harvest { .. }) && u.cargo == Cargo::Empty;
        // Too few on lumber: miners that carry nothing walk to the trees.
        let mining = cutting
            && matches!(u.task, Task::Harvest { target } if terrain
                .get(target)
                .is_some_and(|t| t.kind == TileKind::GoldMine));
        if lumber_left > 0 && mining && Some(e) != builder {
            lumber_left -= 1;
            to_lumber.push(e);
            continue;
        }
        if surplus > 0 && cutting && Some(e) != builder {
            let on_trees = match u.task {
                Task::Harvest { target } => terrain
                    .get(target)
                    .is_some_and(|t| matches!(t.kind, TileKind::Forest | TileKind::Grass)),
                _ => false,
            };
            if on_trees {
                surplus -= 1;
                to_gold.push(e);
                continue;
            }
        }
        if u.task != Task::Idle || Some(e) == builder {
            continue;
        }
        if u.cargo != Cargo::Empty {
            to_bank.push(e);
        } else if lumber_left > 0 {
            lumber_left -= 1;
            to_lumber.push(e);
        } else {
            to_gold.push(e);
        }
    }
    let centre = TilePos::containing(hall.centre());
    let gold_at = nearest_tile(&terrain, &grid, centre, TileKind::GoldMine);
    let lumber_at = nearest_tile(&terrain, &grid, centre, TileKind::Forest);
    drop(terrain);
    if !to_bank.is_empty() {
        order(to_bank, Command::ReturnCargo);
    }
    for (group, target) in [(to_gold, gold_at), (to_lumber, lumber_at)] {
        if let (false, Some(tile)) = (group.is_empty(), target) {
            order(group, Command::Harvest { tile });
        }
    }

    // The army: barracks, stables and workshops train while nothing is being saved for.
    let mill = has_built(&all_buildings, player, BuildingKind::LumberMill);
    let mut siege = all_units
        .iter()
        .filter(|(_, u)| u.owner == player && u.kind == UnitKind::Catapult)
        .count()
        + ours()
            .filter(|(_, b)| b.training.and_then(|t| t.unit()) == Some(UnitKind::Catapult))
            .count();
    // Newest kinds first, so the gold reaches riders and catapults once they come.
    let army = [
        BuildingKind::Workshop,
        BuildingKind::Stable,
        BuildingKind::Barracks,
    ];
    for &(e, b) in army
        .iter()
        .flat_map(|&k| ours().filter(move |(_, b)| b.kind == k))
    {
        let idle = b.built() && b.training.is_none();
        if !idle || saving || used >= cap {
            continue;
        }
        let unit = match b.kind {
            BuildingKind::Barracks if mill && world.roll(e, "zz.ai.unit") % 5 < 2 => {
                UnitKind::Ranged
            }
            BuildingKind::Barracks => UnitKind::Melee,
            BuildingKind::Stable => UnitKind::Rider,
            BuildingKind::Workshop if siege < SIEGE => {
                siege += 1;
                UnitKind::Catapult
            }
            _ => continue,
        };
        if take(&mut budget, unit.stats().cost) {
            used += 1;
            order(vec![e], Command::Train { unit });
        }
    }

    // Research: weapons and armour in turn.
    if plan.research && !saving {
        let upgrade = if seat.weapons <= seat.armor {
            Upgrade::Weapons
        } else {
            Upgrade::Armor
        };
        let smith = ours()
            .find(|(_, b)| b.kind == BuildingKind::Blacksmith && b.built() && b.training.is_none());
        if let (Some(&(e, _)), Some(level)) = (smith, next_level(world, player, upgrade)) {
            let (gold, lumber, _) = upgrade.cost(level);
            if take(&mut budget, (gold, lumber)) {
                order(vec![e], Command::Research { upgrade });
            }
        }
    }

    // A wave: the idle army attack-moves to the nearest enemy building.
    let home: Vec<Entity> = all_units
        .iter()
        .filter(|(_, u)| u.owner == player && u.kind.fights() && u.task == Task::Idle)
        .map(|(e, _)| *e)
        .collect();
    if players.ticks >= plan.first_wave && home.len() >= plan.wave {
        let target = all_buildings
            .iter()
            .filter(|(_, b)| b.owner != player && b.hp > 0)
            .min_by_key(|(e, b)| (distance2(b.centre(), hall.centre()), *e));
        if let Some((_, b)) = target {
            if let Some(tile) = beside(&grid, b.rect(), hall.centre()) {
                order(home, Command::Attack { tile });
            }
        }
    }
    orders
}

/// The nearest tile of a resource to a tile that still holds some and has open
/// ground beside it, nearest first and then in tile order.
fn nearest_tile(terrain: &Terrain, grid: &Grid, from: TilePos, kind: TileKind) -> Option<TilePos> {
    let w = terrain.width as usize;
    let mut best: Option<(i32, TilePos)> = None;
    for (i, t) in terrain.tiles.iter().enumerate() {
        if t.kind != kind || !t.harvestable() {
            continue;
        }
        let at = TilePos::new((i % w) as i16, (i / w) as i16);
        let (dx, dy) = (i32::from(at.x - from.x), i32::from(at.y - from.y));
        let d = dx * dx + dy * dy;
        if best.is_some_and(|(b, _)| b <= d) {
            continue;
        }
        let open = (-1..=1)
            .flat_map(|y| (-1..=1).map(move |x| TilePos::new(at.x + x, at.y + y)))
            .any(|n| grid.open(n));
        if open {
            best = Some((d, at));
        }
    }
    best.map(|(_, t)| t)
}

/// An open tile touching the block, nearest to a point.
fn beside(grid: &Grid, rect: Rect, near: [i32; 2]) -> Option<TilePos> {
    (rect.y - 1..=rect.y + rect.h)
        .flat_map(|y| (rect.x - 1..=rect.x + rect.w).map(move |x| TilePos::new(x, y)))
        .filter(|&t| rect.touches(t) && grid.open(t))
        .min_by_key(|&t| (distance2(t.centre(), near), t))
}

/// Where the computer lays a building: the nearest origin to its hall where it
/// may stand with a ring of open grass all round, so no path is closed.
fn spot(
    terrain: &Terrain,
    buildings: &[(Entity, Building)],
    units: &[(Entity, Unit)],
    builder: Entity,
    kind: BuildingKind,
    hall: &Building,
) -> Option<TilePos> {
    let size = kind.size();
    let centre = TilePos::containing(hall.centre());
    let mut best: Option<(i32, TilePos)> = None;
    for dy in -13..=13_i16 {
        for dx in -13..=13_i16 {
            let d = i32::from(dx) * i32::from(dx) + i32::from(dy) * i32::from(dy);
            if best.is_some_and(|(b, _)| b <= d) {
                continue;
            }
            let origin = TilePos::new(centre.x + dx - size / 2, centre.y + dy - size / 2);
            if !can_place(terrain, buildings, units, &[builder], kind, origin) {
                continue;
            }
            let ring = Rect {
                x: origin.x - 1,
                y: origin.y - 1,
                w: size + 2,
                h: size + 2,
            };
            let clear = (ring.y..ring.y + ring.h)
                .flat_map(|y| (ring.x..ring.x + ring.w).map(move |x| TilePos::new(x, y)))
                .all(|t| {
                    terrain.get(t).is_some_and(Tile::walkable)
                        && buildings.iter().all(|(_, b)| !b.rect().contains(t))
                });
            if clear {
                best = Some((d, origin));
            }
        }
    }
    best.map(|(_, t)| t)
}
