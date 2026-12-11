//! The simulation: the match's saved state and the rules that advance it. It
//! reads only [`Order`]s, never raw input, and draws nothing.
mod map;
pub mod path;
mod types;

pub use map::{setup, MAP, MAP_HEIGHT, MAP_WIDTH, STARTING_GOLD, STARTING_LUMBER};
pub use types::*;

use exact_game_core::{Data, Entity, World};
use path::{Goal, Grid};

/// Trips a forest tile holds before it is cut to a stump.
pub const FOREST_TRIPS: u16 = 2;
/// Trips a gold mine tile holds before it collapses.
pub const MINE_TRIPS: u16 = 25;
/// What one trip carries.
pub const TRIP: u32 = 100;
/// Ticks of work for a load of gold, and of lumber.
pub const GOLD_TICKS: u16 = 60;
pub const LUMBER_TICKS: u16 = 90;
/// Ticks a shot's tracer is drawn after it is fired.
pub const SHOT_TICKS: u8 = 10;
/// Ticks between the hash checks an online seat emits.
pub const HASH_EVERY: u32 = 60;
/// The message topic of an online seat's hash check.
pub const HASH_TOPIC: &str = "zz.hash";
/// How far a selection reaches from a unit's centre.
pub const PICK: i32 = 22;
/// How far a worker looks for more trees when its own is cut.
pub const FOREST_SEARCH: i32 = 6;

/// A unit on the map. `at` is in sixty-fourths of a tile; `step` is the tile it
/// is walking to, or stands on once `at` is that tile's centre.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Unit {
    pub owner: PlayerId,
    pub kind: UnitKind,
    pub at: [i32; 2],
    pub step: TilePos,
    pub task: Task,
    pub cargo: Cargo,
    /// Ticks spent on the current load.
    pub work: u16,
    pub hp: u16,
    /// Ticks until the next blow.
    pub cooldown: u16,
    /// Where the last blow landed, and ticks its tracer still shows.
    pub aim: [i32; 2],
    pub shot: u8,
    pub selected: bool,
}

impl Unit {
    pub fn new(owner: PlayerId, kind: UnitKind, tile: TilePos) -> Unit {
        Unit {
            owner,
            kind,
            at: tile.centre(),
            step: tile,
            task: Task::Idle,
            cargo: Cargo::Empty,
            work: 0,
            hp: kind.hp(),
            cooldown: 0,
            aim: tile.centre(),
            shot: 0,
            selected: false,
        }
    }

    pub fn tile(&self) -> TilePos {
        TilePos::containing(self.at)
    }
}

/// A unit in training: what it is and ticks left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Training {
    pub unit: UnitKind,
    pub left: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Building {
    pub owner: PlayerId,
    pub kind: BuildingKind,
    pub origin: TilePos,
    pub hp: u16,
    /// Ticks of labour done; it stands once this reaches `kind.build_ticks()`.
    pub progress: u16,
    pub training: Option<Training>,
    pub selected: bool,
}

impl Building {
    pub fn rect(&self) -> Rect {
        let size = self.kind.size();
        Rect {
            x: self.origin.x,
            y: self.origin.y,
            w: size,
            h: size,
        }
    }

    pub fn built(&self) -> bool {
        self.progress >= self.kind.build_ticks()
    }

    pub fn centre(&self) -> [i32; 2] {
        let r = self.rect();
        [
            (i32::from(r.x) * 2 + i32::from(r.w)) * SUB / 2,
            (i32::from(r.y) * 2 + i32::from(r.h)) * SUB / 2,
        ]
    }
}

/// The map's tiles, row by row.
#[derive(Clone, Debug, Default, PartialEq, Data)]
pub struct Terrain {
    pub width: i16,
    pub height: i16,
    #[data(owned)]
    pub tiles: Vec<Tile>,
}

impl Terrain {
    pub fn index(&self, t: TilePos) -> Option<usize> {
        let inside = t.x >= 0 && t.y >= 0 && t.x < self.width && t.y < self.height;
        inside.then(|| t.y as usize * self.width as usize + t.x as usize)
    }

    pub fn get(&self, t: TilePos) -> Option<Tile> {
        self.index(t).map(|i| self.tiles[i])
    }
}

/// One seat's side of the match.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Data)]
pub struct Seat {
    pub active: bool,
    pub faction: Faction,
    pub gold: u32,
    pub lumber: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Data)]
pub struct Players {
    pub seats: [Seat; PlayerId::COUNT],
    pub outcome: Outcome,
    /// Ticks the match has run.
    pub ticks: u32,
}

/// What each seat knows of each tile: seat `p`'s map is `cells[p * w * h..]`.
#[derive(Clone, Debug, Default, PartialEq, Data)]
pub struct Fog {
    #[data(owned)]
    pub cells: Vec<FogState>,
}

impl Fog {
    pub fn get(&self, terrain: &Terrain, player: PlayerId, t: TilePos) -> FogState {
        let per = terrain.tiles.len();
        terrain.index(t).map_or(FogState::Unexplored, |i| {
            self.cells[player.index() * per + i]
        })
    }
}

/// Food in use (units and units in training) and food available for a seat.
pub fn food(units: &[Unit], buildings: &[Building], player: PlayerId) -> (u32, u32) {
    let mut used = units.iter().filter(|u| u.owner == player).count() as u32;
    let mut cap = 0;
    for b in buildings.iter().filter(|b| b.owner == player) {
        used += u32::from(b.training.is_some());
        if b.built() {
            cap += b.kind.food();
        }
    }
    (used, cap)
}

/// Whether a building of `kind` may stand with its top-left tile at `origin`:
/// all grass, on the map, under no building and no unit but `builders`.
pub fn can_place(
    terrain: &Terrain,
    buildings: &[Building],
    units: &[Unit],
    kind: BuildingKind,
    origin: TilePos,
) -> bool {
    let size = kind.size();
    let rect = Rect {
        x: origin.x,
        y: origin.y,
        w: size,
        h: size,
    };
    let ground = (rect.y..rect.y + size)
        .flat_map(|y| (rect.x..rect.x + size).map(move |x| TilePos::new(x, y)))
        .all(|t| terrain.get(t).is_some_and(Tile::walkable));
    let clear_of = |r: Rect| {
        r.x >= rect.x + rect.w
            || rect.x >= r.x + r.w
            || r.y >= rect.y + rect.h
            || rect.y >= r.y + r.h
    };
    ground
        && buildings.iter().all(|b| clear_of(b.rect()))
        && units
            .iter()
            .all(|u| u.selected && u.kind == UnitKind::Worker || !rect.contains(u.step))
}

/// The top-left tile of a building of `kind` centred on the tile tapped.
pub fn origin_at(kind: BuildingKind, tile: TilePos) -> TilePos {
    let back = (kind.size() - 1) / 2;
    TilePos::new(tile.x - back, tile.y - back)
}

/// Every unit and building, in entity order.
pub fn units(world: &World) -> Vec<(Entity, Unit)> {
    world
        .query::<&Unit>()
        .iter()
        .map(|(e, u)| (e, *u))
        .collect()
}

pub fn buildings(world: &World) -> Vec<(Entity, Building)> {
    world
        .query::<&Building>()
        .iter()
        .map(|(e, b)| (e, *b))
        .collect()
}

/// Where units can stand: grass not under a building.
pub fn grid(world: &World) -> Grid {
    let terrain = world.resource::<Terrain>();
    let mut grid = Grid {
        width: terrain.width,
        height: terrain.height,
        blocked: terrain.tiles.iter().map(|t| !t.walkable()).collect(),
    };
    drop(terrain);
    for (_, b) in buildings(world) {
        let rect = b.rect();
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                if let Some(i) = grid.index(TilePos::new(x, y)) {
                    grid.blocked[i] = true;
                }
            }
        }
    }
    grid
}

/// Units of `player`, in entity order.
fn units_of(world: &World, player: PlayerId) -> Vec<(Entity, Unit)> {
    let mut all = units(world);
    all.retain(|(_, u)| u.owner == player);
    all
}

/// The player's unit nearest a point, within reach of its centre.
pub fn unit_at(world: &World, player: PlayerId, at: [i32; 2]) -> Option<Entity> {
    units_of(world, player)
        .into_iter()
        .map(|(e, u)| (distance2(u.at, at), e))
        .filter(|&(d, _)| d <= i64::from(PICK * PICK))
        .min()
        .map(|(_, e)| e)
}

pub fn has_selection(world: &World, player: PlayerId) -> bool {
    units_of(world, player).iter().any(|(_, u)| u.selected)
}

fn distance2(a: [i32; 2], b: [i32; 2]) -> i64 {
    let dx = i64::from(a[0] - b[0]);
    let dy = i64::from(a[1] - b[1]);
    dx * dx + dy * dy
}

/// An enemy standing on the tile, else an enemy building over it.
fn enemy_at(world: &World, player: PlayerId, tile: TilePos) -> Option<Entity> {
    let unit = units(world)
        .into_iter()
        .find(|(_, u)| u.owner != player && u.hp > 0 && (u.tile() == tile || u.step == tile));
    unit.map(|(e, _)| e).or_else(|| {
        buildings(world)
            .into_iter()
            .find(|(_, b)| b.owner != player && b.hp > 0 && b.rect().contains(tile))
            .map(|(e, _)| e)
    })
}

/// Applies one order to its seat's selection.
pub fn command(world: &mut World, order: Order) {
    let player = order.player;
    if player.index() >= PlayerId::COUNT {
        return;
    }
    let base = match order.command {
        Command::Select {
            start: from,
            end: to,
        } => return select(world, player, from, to),
        Command::Build { kind, tile } => return build(world, player, kind, tile),
        Command::Train { unit } => return train(world, player, unit),
        Command::Stop => Task::Idle,
        Command::MoveTo { tile } => Task::Move { goal: tile },
        Command::ReturnCargo => Task::Return { resume: None },
        Command::Harvest { tile } => Task::Harvest { target: tile },
        Command::Attack { tile } => match enemy_at(world, player, tile) {
            Some(target) => Task::Attack { target, then: None },
            None => Task::AttackMove { goal: tile },
        },
        Command::Smart { tile } => smart(world, player, tile),
    };
    for (entity, unit) in units_of(world, player) {
        if !unit.selected {
            continue;
        }
        let worker = unit.kind == UnitKind::Worker;
        let task = match base {
            Task::Harvest { .. } | Task::Build { .. } if !worker => Task::Move {
                goal: match order.command {
                    Command::Smart { tile } | Command::Harvest { tile } => tile,
                    _ => unit.step,
                },
            },
            Task::Return { .. } if unit.cargo == Cargo::Empty => continue,
            Task::Return { .. } => Task::Return {
                resume: match unit.task {
                    Task::Harvest { target }
                    | Task::Return {
                        resume: Some(target),
                    } => Some(target),
                    _ => None,
                },
            },
            task => task,
        };
        let mut u = world.require_mut::<Unit>(entity);
        u.task = task;
        u.work = 0;
    }
}

fn smart(world: &World, player: PlayerId, tile: TilePos) -> Task {
    if let Some(target) = enemy_at(world, player, tile) {
        return Task::Attack { target, then: None };
    }
    let own = buildings(world)
        .into_iter()
        .find(|(_, b)| b.owner == player && b.rect().contains(tile));
    if let Some((site, b)) = own {
        return if b.built() {
            Task::Return { resume: None }
        } else {
            Task::Build { site }
        };
    }
    let resource = world
        .resource::<Terrain>()
        .get(tile)
        .is_some_and(Tile::harvestable);
    if resource {
        Task::Harvest { target: tile }
    } else {
        Task::Move { goal: tile }
    }
}

fn select(world: &mut World, player: PlayerId, from: [i32; 2], to: [i32; 2]) {
    let point = from == to;
    let picked = point.then(|| unit_at(world, player, from)).flatten();
    let tile = TilePos::containing(from);
    let building = (point && picked.is_none())
        .then(|| {
            buildings(world)
                .into_iter()
                .find(|(_, b)| b.owner == player && b.rect().contains(tile))
                .map(|(e, _)| e)
        })
        .flatten();
    let (lo, hi) = (
        [from[0].min(to[0]) - PICK, from[1].min(to[1]) - PICK],
        [from[0].max(to[0]) + PICK, from[1].max(to[1]) + PICK],
    );
    for (entity, unit) in units_of(world, player) {
        let inside = if point {
            picked == Some(entity)
        } else {
            (lo[0]..=hi[0]).contains(&unit.at[0]) && (lo[1]..=hi[1]).contains(&unit.at[1])
        };
        if unit.selected != inside {
            world.require_mut::<Unit>(entity).selected = inside;
        }
    }
    for (entity, b) in buildings(world) {
        let inside = b.owner == player && building == Some(entity);
        if b.selected != inside {
            world.require_mut::<Building>(entity).selected = inside;
        }
    }
}

/// Lays a foundation where it may stand and the seat can pay, and sends the
/// selected workers to raise it.
fn build(world: &mut World, player: PlayerId, kind: BuildingKind, origin: TilePos) {
    if kind == BuildingKind::TownHall {
        return;
    }
    let all_units: Vec<Unit> = units(world).into_iter().map(|(_, u)| u).collect();
    let all_buildings: Vec<Building> = buildings(world).into_iter().map(|(_, b)| b).collect();
    let workers: Vec<Entity> = units_of(world, player)
        .into_iter()
        .filter(|(_, u)| u.selected && u.kind == UnitKind::Worker)
        .map(|(e, _)| e)
        .collect();
    let placed = can_place(
        &world.resource::<Terrain>(),
        &all_buildings,
        &all_units,
        kind,
        origin,
    );
    if workers.is_empty() || !placed || !pay(world, player, kind.cost()) {
        return;
    }
    let site = world.spawn((Building {
        owner: player,
        kind,
        origin,
        hp: 1,
        progress: 0,
        training: None,
        selected: false,
    },));
    for worker in workers {
        let mut u = world.require_mut::<Unit>(worker);
        u.task = Task::Build { site };
        u.work = 0;
    }
}

/// Takes the cost from the seat if it has it all.
fn pay(world: &World, player: PlayerId, (gold, lumber): (u32, u32)) -> bool {
    let mut players = world.resource_mut::<Players>();
    let seat = &mut players.seats[player.index()];
    if seat.gold < gold || seat.lumber < lumber {
        return false;
    }
    seat.gold -= gold;
    seat.lumber -= lumber;
    true
}

/// The seat's selected building starts a unit if it trains that kind, is idle,
/// the seat has food for it (and a lumber mill for ranged units) and can pay.
fn train(world: &mut World, player: PlayerId, unit: UnitKind) {
    let all_units: Vec<Unit> = units(world).into_iter().map(|(_, u)| u).collect();
    let all: Vec<(Entity, Building)> = buildings(world);
    let plain: Vec<Building> = all.iter().map(|(_, b)| *b).collect();
    let Some(&(entity, b)) = all.iter().find(|(_, b)| b.owner == player && b.selected) else {
        return;
    };
    let (used, cap) = food(&all_units, &plain, player);
    let mill = plain
        .iter()
        .any(|m| m.owner == player && m.kind == BuildingKind::LumberMill && m.built());
    let ready = b.built() && b.training.is_none() && b.kind.trains(unit);
    if !ready || used >= cap || (unit == UnitKind::Ranged && !mill) {
        return;
    }
    if pay(world, player, unit.stats().cost) {
        world.require_mut::<Building>(entity).training = Some(Training {
            unit,
            left: unit.stats().train,
        });
    }
}

/// One tick: buildings train, every unit acts in entity order, the fallen are
/// removed, the match is judged, then every seat's fog.
pub fn advance(world: &mut World) {
    let grid = grid(world);
    let mut occupied = vec![0u8; grid.blocked.len()];
    for (_, u) in units(world) {
        if let Some(i) = grid.index(u.step) {
            occupied[i] = occupied[i].saturating_add(1);
        }
    }
    for (entity, b) in buildings(world) {
        let Some(t) = b.training else { continue };
        if t.left > 1 {
            world.require_mut::<Building>(entity).training = Some(Training {
                left: t.left - 1,
                ..t
            });
            continue;
        }
        if let Some(tile) = free_beside(&grid, &occupied, b.rect()) {
            let i = grid.index(tile).expect("a free tile is on the map");
            occupied[i] += 1;
            world.spawn((Unit::new(b.owner, t.unit, tile),));
            world.require_mut::<Building>(entity).training = None;
        }
    }
    let drops: Vec<Building> = buildings(world)
        .into_iter()
        .map(|(_, b)| b)
        .filter(|b| b.built() && b.kind.takes(Cargo::Lumber))
        .collect();
    let order: Vec<Entity> = units(world).into_iter().map(|(e, _)| e).collect();
    for entity in order {
        let Some(was) = world.get::<Unit>(entity).map(|u| *u) else {
            continue;
        };
        if was.hp == 0 {
            continue;
        }
        let mut unit = was;
        unit.cooldown = unit.cooldown.saturating_sub(1);
        unit.shot = unit.shot.saturating_sub(1);
        step_unit(world, &grid, &drops, &occupied, &mut unit);
        if unit.step != was.step {
            if let Some(i) = grid.index(was.step) {
                occupied[i] = occupied[i].saturating_sub(1);
            }
            if let Some(i) = grid.index(unit.step) {
                occupied[i] = occupied[i].saturating_add(1);
            }
        }
        if unit != was {
            *world.require_mut::<Unit>(entity) = unit;
        }
    }
    for (entity, u) in units(world) {
        if u.hp == 0 {
            world.despawn(entity);
        }
    }
    for (entity, b) in buildings(world) {
        if b.hp == 0 {
            world.despawn(entity);
        }
    }
    judge(world);
    world.resource_mut::<Players>().ticks += 1;
    update_fog(world);
}

/// A seat with no building left is out; the last seat standing wins.
fn judge(world: &mut World) {
    let players = *world.resource::<Players>();
    if players.outcome != Outcome::InProgress {
        return;
    }
    let mut standing = [false; PlayerId::COUNT];
    for (_, b) in buildings(world) {
        standing[b.owner.index()] = true;
    }
    let active: Vec<usize> = (0..PlayerId::COUNT)
        .filter(|&i| players.seats[i].active)
        .collect();
    let left: Vec<usize> = active.iter().copied().filter(|&i| standing[i]).collect();
    let outcome = match left.as_slice() {
        _ if active.len() < 2 => return,
        [] => Outcome::Draw,
        [one] => Outcome::Winner {
            player: PlayerId(*one as u8),
        },
        _ => return,
    };
    world.resource_mut::<Players>().outcome = outcome;
}

/// The first open, unoccupied tile around a block, top row first.
fn free_beside(grid: &Grid, occupied: &[u8], rect: Rect) -> Option<TilePos> {
    (rect.y - 1..=rect.y + rect.h)
        .flat_map(|y| (rect.x - 1..=rect.x + rect.w).map(move |x| TilePos::new(x, y)))
        .filter(|&t| rect.touches(t) && grid.open(t))
        .find(|&t| grid.index(t).is_some_and(|i| occupied[i] == 0))
}

/// What a unit can strike: where it is, how big, and whose.
#[derive(Clone, Copy)]
struct Mark {
    entity: Entity,
    rect: Rect,
    at: [i32; 2],
    owner: PlayerId,
}

fn mark(world: &World, entity: Entity) -> Option<Mark> {
    if let Some(u) = world.get::<Unit>(entity).map(|u| *u) {
        return (u.hp > 0).then(|| Mark {
            entity,
            rect: Rect::tile(u.tile()),
            at: u.at,
            owner: u.owner,
        });
    }
    let b = world.get::<Building>(entity).map(|b| *b)?;
    (b.hp > 0).then(|| Mark {
        entity,
        rect: b.rect(),
        at: b.centre(),
        owner: b.owner,
    })
}

/// The nearest enemy within sight: a unit first, else a building; ties by entity.
fn nearest_enemy(world: &World, unit: &Unit) -> Option<Entity> {
    let sight = unit.kind.sight();
    let here = unit.step;
    let within = |r: Rect| {
        let (dx, dy) = r.gap(here);
        dx.max(dy) <= sight
    };
    let foe = units(world)
        .into_iter()
        .filter(|(_, u)| u.owner != unit.owner && u.hp > 0 && within(Rect::tile(u.tile())))
        .min_by_key(|(e, u)| (distance2(u.at, unit.at), *e))
        .map(|(e, _)| e);
    foe.or_else(|| {
        buildings(world)
            .into_iter()
            .filter(|(_, b)| b.owner != unit.owner && b.hp > 0 && within(b.rect()))
            .min_by_key(|(e, b)| (distance2(b.centre(), unit.at), *e))
            .map(|(e, _)| e)
    })
}

/// One blow on a unit or building, at most its hit points.
fn strike(world: &World, target: Entity, damage: u16) {
    if let Some(mut u) = world.get_mut::<Unit>(target) {
        u.hp = u.hp.saturating_sub(damage);
        return;
    }
    if let Some(mut b) = world.get_mut::<Building>(target) {
        b.hp = b.hp.saturating_sub(damage);
    }
}

fn step_unit(world: &mut World, grid: &Grid, drops: &[Building], occupied: &[u8], unit: &mut Unit) {
    let centre = unit.step.centre();
    if unit.at != centre {
        let diagonal = unit.at[0] != centre[0] && unit.at[1] != centre[1];
        let (straight, slant) = unit.kind.stats().speed;
        let speed = if diagonal { slant } else { straight };
        for axis in 0..2 {
            unit.at[axis] += (centre[axis] - unit.at[axis]).clamp(-speed, speed);
        }
        return;
    }
    let here = unit.step;
    match unit.task {
        Task::Idle => {
            if unit.kind.fights() {
                if let Some(target) = nearest_enemy(world, unit) {
                    unit.task = Task::Attack { target, then: None };
                    return;
                }
            }
            separate(grid, occupied, unit);
        }
        Task::Move { goal } => {
            if here == goal || (Rect::tile(goal).touches(here) && !grid.open(goal)) {
                unit.task = Task::Idle;
                return;
            }
            walk(
                grid,
                unit,
                Goal {
                    rect: Rect::tile(goal),
                    beside: !grid.open(goal),
                },
            );
        }
        Task::AttackMove { goal } => {
            if let Some(target) = nearest_enemy(world, unit) {
                unit.task = Task::Attack {
                    target,
                    then: Some(goal),
                };
                return;
            }
            if here == goal {
                unit.task = Task::Idle;
                return;
            }
            walk(
                grid,
                unit,
                Goal {
                    rect: Rect::tile(goal),
                    beside: !grid.open(goal),
                },
            );
        }
        Task::Attack { target, then } => {
            let Some(m) = mark(world, target).filter(|m| m.owner != unit.owner) else {
                unit.task = then.map_or(Task::Idle, |goal| Task::AttackMove { goal });
                return;
            };
            let stats = unit.kind.stats();
            let (dx, dy) = m.rect.gap(here);
            if dx.max(dy) > stats.range {
                walk(
                    grid,
                    unit,
                    Goal {
                        rect: m.rect,
                        beside: true,
                    },
                );
                if matches!(unit.task, Task::Idle) {
                    unit.task = then.map_or(Task::Idle, |goal| Task::AttackMove { goal });
                }
                return;
            }
            if unit.cooldown == 0 {
                strike(world, m.entity, stats.damage);
                unit.cooldown = stats.cooldown;
                unit.aim = m.at;
                unit.shot = SHOT_TICKS;
            }
        }
        Task::Build { site } => {
            let Some(b) = world.get::<Building>(site).map(|b| *b) else {
                unit.task = Task::Idle;
                return;
            };
            if b.built() || b.owner != unit.owner {
                unit.task = Task::Idle;
                return;
            }
            if !b.rect().touches(here) {
                walk(
                    grid,
                    unit,
                    Goal {
                        rect: b.rect(),
                        beside: true,
                    },
                );
                return;
            }
            let total = u32::from(b.kind.build_ticks());
            let max = u32::from(b.kind.hp());
            let progress = b.progress + 1;
            let gain = max * u32::from(progress) / total - max * u32::from(b.progress) / total;
            let mut site = world.require_mut::<Building>(site);
            site.progress = progress;
            site.hp = (u32::from(site.hp) + gain).min(max) as u16;
            if site.built() {
                unit.task = Task::Idle;
            }
        }
        Task::Harvest { target } => {
            if unit.cargo != Cargo::Empty {
                unit.task = Task::Return {
                    resume: Some(target),
                };
                return;
            }
            let Some(target) = live_resource(world, grid, target) else {
                unit.task = Task::Idle;
                return;
            };
            unit.task = Task::Harvest { target };
            if !Rect::tile(target).touches(here) {
                unit.work = 0;
                walk(
                    grid,
                    unit,
                    Goal {
                        rect: Rect::tile(target),
                        beside: true,
                    },
                );
                return;
            }
            let mut terrain = world.resource_mut::<Terrain>();
            let index = terrain
                .index(target)
                .expect("a live resource is on the map");
            let tile = terrain.tiles[index];
            let (needed, cargo) = match tile.kind {
                TileKind::GoldMine => (GOLD_TICKS, Cargo::Gold),
                _ => (LUMBER_TICKS, Cargo::Lumber),
            };
            unit.work += 1;
            if unit.work < needed {
                return;
            }
            let amount = tile.amount - 1;
            terrain.tiles[index] = match (amount, tile.kind) {
                (0, TileKind::GoldMine) => Tile {
                    kind: TileKind::Rock,
                    amount: 0,
                },
                (0, _) => Tile {
                    kind: TileKind::Grass,
                    amount: 0,
                },
                (amount, kind) => Tile { kind, amount },
            };
            unit.work = 0;
            unit.cargo = cargo;
            unit.task = Task::Return {
                resume: Some(target),
            };
        }
        Task::Return { resume } => {
            if unit.cargo == Cargo::Empty {
                unit.task = resume.map_or(Task::Idle, |target| Task::Harvest { target });
                return;
            }
            let halls: Vec<Building> = buildings(world)
                .into_iter()
                .map(|(_, b)| b)
                .filter(|b| b.kind == BuildingKind::TownHall)
                .chain(drops.iter().copied())
                .collect();
            let Some(hall) = nearest_drop(&halls, unit) else {
                unit.task = Task::Idle;
                return;
            };
            if hall.rect().touches(here) {
                let mut players = world.resource_mut::<Players>();
                let seat = &mut players.seats[unit.owner.index()];
                match unit.cargo {
                    Cargo::Gold => seat.gold = seat.gold.saturating_add(TRIP),
                    Cargo::Lumber => seat.lumber = seat.lumber.saturating_add(TRIP),
                    Cargo::Empty => {}
                }
                unit.cargo = Cargo::Empty;
                unit.task = resume.map_or(Task::Idle, |target| Task::Harvest { target });
                return;
            }
            walk(
                grid,
                unit,
                Goal {
                    rect: hall.rect(),
                    beside: true,
                },
            );
        }
    }
}

/// An idle unit sharing its tile steps to the first free neighbour, so units
/// sent to one tile spread out; the last to arrive in entity order stays.
fn separate(grid: &Grid, occupied: &[u8], unit: &mut Unit) {
    let here = unit.step;
    if grid.index(here).is_none_or(|i| occupied[i] <= 1) {
        return;
    }
    const AROUND: [(i16, i16); 8] = [
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, 0),
        (1, -1),
        (1, 1),
        (-1, 1),
        (-1, -1),
    ];
    for (dx, dy) in AROUND {
        let t = TilePos::new(here.x + dx, here.y + dy);
        if grid.open(t) && grid.index(t).is_some_and(|i| occupied[i] == 0) {
            unit.step = t;
            return;
        }
    }
}

/// Sets the unit's next tile toward the goal, or idles it when there or stuck.
fn walk(grid: &Grid, unit: &mut Unit, goal: Goal) {
    match grid.first_step(unit.step, goal) {
        Some(next) => unit.step = next,
        None => unit.task = Task::Idle,
    }
}

/// The nearest built drop-off of the unit's seat that takes its cargo.
fn nearest_drop(halls: &[Building], unit: &Unit) -> Option<Building> {
    halls
        .iter()
        .filter(|b| b.owner == unit.owner && b.built() && b.kind.takes(unit.cargo))
        .min_by_key(|b| distance2(b.centre(), unit.at))
        .copied()
}

/// A checksum of the shared match (units, buildings, seats), for the hash check
/// online seats compare: FNV-1a over their encodings.
pub fn checksum(world: &World) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    let mut feed = |bytes: Vec<u8>| {
        for b in bytes {
            hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
    };
    for (_, u) in units(world) {
        feed(exact_game_core::data::encode(&u));
    }
    for (_, b) in buildings(world) {
        feed(exact_game_core::data::encode(&b));
    }
    feed(exact_game_core::data::encode(&*world.resource::<Players>()));
    hash
}

/// The target if it still holds something, else the nearest tile of its kind a
/// worker can stand beside, nearest first and then in tile order.
fn live_resource(world: &World, grid: &Grid, target: TilePos) -> Option<TilePos> {
    let terrain = world.resource::<Terrain>();
    let tile = terrain.get(target)?;
    if tile.harvestable() {
        return Some(target);
    }
    let kind = match tile.kind {
        TileKind::Rock => TileKind::GoldMine,
        _ => TileKind::Forest,
    };
    let r = FOREST_SEARCH as i16;
    let mut best: Option<(i32, TilePos)> = None;
    for y in target.y - r..=target.y + r {
        for x in target.x - r..=target.x + r {
            let t = TilePos::new(x, y);
            let Some(found) = terrain.get(t) else {
                continue;
            };
            if found.kind != kind || !found.harvestable() {
                continue;
            }
            let reachable = (-1..=1)
                .flat_map(|dy| (-1..=1).map(move |dx| TilePos::new(x + dx, y + dy)))
                .any(|n| grid.open(n));
            if !reachable {
                continue;
            }
            let dx = i32::from(x - target.x);
            let dy = i32::from(y - target.y);
            let d = dx * dx + dy * dy;
            if best.is_none_or(|(b, _)| d < b) {
                best = Some((d, t));
            }
        }
    }
    best.map(|(_, t)| t)
}

/// Recomputes what each active seat sees; writes only when something changed.
pub fn update_fog(world: &mut World) {
    let terrain = world.resource::<Terrain>();
    let (w, h) = (i32::from(terrain.width), i32::from(terrain.height));
    drop(terrain);
    let per = (w * h) as usize;
    let mut eyes: Vec<(PlayerId, [i32; 2], i32)> = world
        .query::<&Unit>()
        .iter()
        .map(|(_, u)| (u.owner, u.at, u.kind.sight()))
        .collect();
    eyes.extend(
        world
            .query::<&Building>()
            .iter()
            .map(|(_, b)| (b.owner, b.centre(), b.kind.sight())),
    );
    let fog = world.resource::<Fog>();
    let mut cells = fog.cells.clone();
    drop(fog);
    cells.resize(per * PlayerId::COUNT, FogState::Unexplored);
    for cell in cells.iter_mut() {
        if *cell == FogState::Visible {
            *cell = FogState::Explored;
        }
    }
    for (player, at, sight) in eyes {
        let base = player.index() * per;
        let reach = sight * SUB;
        let centre = TilePos::containing(at);
        for ty in i32::from(centre.y) - sight - 1..=i32::from(centre.y) + sight + 1 {
            for tx in i32::from(centre.x) - sight - 1..=i32::from(centre.x) + sight + 1 {
                if tx < 0 || ty < 0 || tx >= w || ty >= h {
                    continue;
                }
                let c = [tx * SUB + SUB / 2, ty * SUB + SUB / 2];
                if distance2(c, at) <= i64::from(reach) * i64::from(reach) {
                    cells[base + (ty * w + tx) as usize] = FogState::Visible;
                }
            }
        }
    }
    if world.resource::<Fog>().cells != cells {
        world.resource_mut::<Fog>().cells = cells;
    }
}
