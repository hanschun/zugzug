//! The simulation: the match's saved state and the rules that advance it. It
//! reads only [`Order`]s, never raw input, and draws nothing.
pub mod ai;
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
/// The message topic (a `u8`) a page sends after loading another machine's save:
/// the seat this machine plays.
pub const SEAT_TOPIC: &str = "zz.seat";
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
        }
    }

    pub fn tile(&self) -> TilePos {
        TilePos::containing(self.at)
    }
}

/// A building's work in hand: what it makes and ticks left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Training {
    pub job: Job,
    pub left: u16,
}

impl Training {
    /// The unit it trains, if it trains one.
    pub fn unit(self) -> Option<UnitKind> {
        match self.job {
            Job::Unit { kind } => Some(kind),
            Job::Research { .. } => None,
        }
    }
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
    /// A tower's ticks until its next shot, where it last landed, and ticks its
    /// tracer still shows.
    pub cooldown: u16,
    pub aim: [i32; 2],
    pub shot: u8,
}

impl Building {
    /// A foundation (`progress` 0, one hit point) or, with `progress` at its
    /// build ticks, a standing building at full hit points.
    pub fn new(owner: PlayerId, kind: BuildingKind, origin: TilePos, built: bool) -> Building {
        let mut b = Building {
            owner,
            kind,
            origin,
            hp: 1,
            progress: 0,
            training: None,
            cooldown: 0,
            aim: [0, 0],
            shot: 0,
        };
        if built {
            b.hp = kind.hp();
            b.progress = kind.build_ticks();
        }
        b.aim = b.centre();
        b
    }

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
    /// Levels researched: weapons and armour for the seat's fighters.
    pub weapons: u8,
    pub armor: u8,
    /// The computer plays this seat at this difficulty (`ai::EASY`, `ai::NORMAL`); 0 is a person.
    pub ai: u8,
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
pub fn food(
    units: &[(Entity, Unit)],
    buildings: &[(Entity, Building)],
    player: PlayerId,
) -> (u32, u32) {
    let mut used = units.iter().filter(|(_, u)| u.owner == player).count() as u32;
    let mut cap = 0;
    for (_, b) in buildings.iter().filter(|(_, b)| b.owner == player) {
        used += u32::from(b.training.is_some_and(|t| t.unit().is_some()));
        if b.built() {
            cap += b.kind.food();
        }
    }
    (used, cap)
}

/// Whether a building of `kind` may stand with its top-left tile at `origin`:
/// all grass, on the map, under no building and no unit but the `builders`.
pub fn can_place(
    terrain: &Terrain,
    buildings: &[(Entity, Building)],
    units: &[(Entity, Unit)],
    builders: &[Entity],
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
        && buildings.iter().all(|(_, b)| clear_of(b.rect()))
        && units
            .iter()
            .all(|(e, u)| builders.contains(e) || !rect.contains(u.step))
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

/// What a selection box picks (corners in sixty-fourths of a tile): the player's
/// units inside it; a box of one point picks the unit (else the own building)
/// under it; nothing there picks nothing. Selecting is each machine's own view,
/// never an order.
pub fn pick(world: &World, player: PlayerId, from: [i32; 2], to: [i32; 2]) -> Vec<Entity> {
    if from == to {
        if let Some(unit) = unit_at(world, player, from) {
            return vec![unit];
        }
        let tile = TilePos::containing(from);
        return buildings(world)
            .into_iter()
            .filter(|(_, b)| b.owner == player && b.rect().contains(tile))
            .map(|(e, _)| e)
            .collect();
    }
    let (lo, hi) = (
        [from[0].min(to[0]) - PICK, from[1].min(to[1]) - PICK],
        [from[0].max(to[0]) + PICK, from[1].max(to[1]) + PICK],
    );
    units_of(world, player)
        .into_iter()
        .filter(|(_, u)| (lo[0]..=hi[0]).contains(&u.at[0]) && (lo[1]..=hi[1]).contains(&u.at[1]))
        .map(|(e, _)| e)
        .collect()
}

/// Whether the entity is a live unit or building of the player.
pub fn owns(world: &World, player: PlayerId, entity: Entity) -> bool {
    if let Some(u) = world.get::<Unit>(entity) {
        return u.owner == player && u.hp > 0;
    }
    world
        .get::<Building>(entity)
        .is_some_and(|b| b.owner == player && b.hp > 0)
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

/// The order's units that are its seat's own and standing, in the order named.
fn actors(world: &World, order: &Order) -> Vec<(Entity, Unit)> {
    let mut out: Vec<(Entity, Unit)> = Vec::new();
    for &e in &order.units {
        let Some(u) = world.get::<Unit>(e).map(|u| *u) else {
            continue;
        };
        if u.owner == order.player && u.hp > 0 && !out.iter().any(|(o, _)| *o == e) {
            out.push((e, u));
        }
    }
    out
}

/// The order's buildings that are its seat's own and finished, in the order named.
fn sites(world: &World, order: &Order) -> Vec<(Entity, Building)> {
    order
        .units
        .iter()
        .filter_map(|&e| world.get::<Building>(e).map(|b| (e, *b)))
        .filter(|(_, b)| b.owner == order.player && b.built())
        .collect()
}

/// Applies one order to the units and buildings it names.
pub fn command(world: &mut World, order: &Order) {
    let player = order.player;
    if player.index() >= PlayerId::COUNT {
        return;
    }
    let base = match order.command {
        Command::Build { kind, tile } => return build(world, order, kind, tile),
        Command::Train { unit } => return train(world, order, unit),
        Command::Research { upgrade } => return research(world, order, upgrade),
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
    for (entity, unit) in actors(world, order) {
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

/// Whether the seat has a finished building of the kind.
pub fn has_built(buildings: &[(Entity, Building)], player: PlayerId, kind: BuildingKind) -> bool {
    buildings
        .iter()
        .any(|(_, b)| b.owner == player && b.kind == kind && b.built())
}

/// Lays a foundation where it may stand, its prerequisite stands and the seat
/// can pay, and sends the order's workers to raise it.
fn build(world: &mut World, order: &Order, kind: BuildingKind, origin: TilePos) {
    let player = order.player;
    let all_units = units(world);
    let all_buildings = buildings(world);
    let workers: Vec<Entity> = actors(world, order)
        .into_iter()
        .filter(|(_, u)| u.kind == UnitKind::Worker)
        .map(|(e, _)| e)
        .collect();
    let allowed = kind != BuildingKind::Hall
        && kind
            .needs()
            .is_none_or(|need| has_built(&all_buildings, player, need));
    let placed = can_place(
        &world.resource::<Terrain>(),
        &all_buildings,
        &all_units,
        &workers,
        kind,
        origin,
    );
    if workers.is_empty() || !allowed || !placed || !pay(world, player, kind.cost()) {
        return;
    }
    let site = world.spawn((Building::new(player, kind, origin, false),));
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

/// The first named building that trains the kind and is idle starts a unit, if
/// the seat has food for it (and a lumber mill for ranged units) and can pay.
fn train(world: &mut World, order: &Order, unit: UnitKind) {
    let player = order.player;
    let all_units = units(world);
    let plain = buildings(world);
    let Some((entity, _)) = sites(world, order)
        .into_iter()
        .find(|(_, b)| b.training.is_none() && b.kind.trains(unit))
    else {
        return;
    };
    let (used, cap) = food(&all_units, &plain, player);
    let mill = has_built(&plain, player, BuildingKind::LumberMill);
    if used >= cap || (unit == UnitKind::Ranged && !mill) {
        return;
    }
    if pay(world, player, unit.stats().cost) {
        world.require_mut::<Building>(entity).training = Some(Training {
            job: Job::Unit { kind: unit },
            left: unit.stats().train,
        });
    }
}

/// The level of an upgrade the seat would research next, if it may: below the
/// top and not already under way at one of its blacksmiths.
pub fn next_level(world: &World, player: PlayerId, upgrade: Upgrade) -> Option<u8> {
    let seat = world.resource::<Players>().seats[player.index()];
    let have = match upgrade {
        Upgrade::Weapons => seat.weapons,
        Upgrade::Armor => seat.armor,
    };
    let busy = buildings(world).iter().any(|(_, b)| {
        b.owner == player
            && b.training
                .is_some_and(|t| t.job == Job::Research { upgrade })
    });
    (have < Upgrade::MAX && !busy).then_some(have + 1)
}

/// The first named idle blacksmith starts the upgrade's next level, if the seat can pay.
fn research(world: &mut World, order: &Order, upgrade: Upgrade) {
    let Some((entity, _)) = sites(world, order)
        .into_iter()
        .find(|(_, b)| b.kind == BuildingKind::Blacksmith && b.training.is_none())
    else {
        return;
    };
    let Some(level) = next_level(world, order.player, upgrade) else {
        return;
    };
    let (gold, lumber, ticks) = upgrade.cost(level);
    if pay(world, order.player, (gold, lumber)) {
        world.require_mut::<Building>(entity).training = Some(Training {
            job: Job::Research { upgrade },
            left: ticks,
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
        if b.kind == BuildingKind::Tower && b.built() {
            tower(world, entity, b);
        }
        let Some(t) = b.training else { continue };
        if t.left > 1 {
            world.require_mut::<Building>(entity).training = Some(Training {
                left: t.left - 1,
                ..t
            });
            continue;
        }
        match t.job {
            Job::Research { upgrade } => {
                let mut players = world.resource_mut::<Players>();
                let seat = &mut players.seats[b.owner.index()];
                let level = match upgrade {
                    Upgrade::Weapons => &mut seat.weapons,
                    Upgrade::Armor => &mut seat.armor,
                };
                *level = (*level + 1).min(Upgrade::MAX);
                drop(players);
                world.require_mut::<Building>(entity).training = None;
            }
            Job::Unit { kind } => {
                if let Some(tile) = free_beside(&grid, &occupied, b.rect()) {
                    let i = grid.index(tile).expect("a free tile is on the map");
                    occupied[i] += 1;
                    world.spawn((Unit::new(b.owner, kind, tile),));
                    world.require_mut::<Building>(entity).training = None;
                }
            }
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

/// A tower shoots the nearest enemy unit in reach when its cooldown is spent;
/// ties go to the lower entity.
fn tower(world: &World, entity: Entity, b: Building) {
    let mut t = b;
    t.cooldown = t.cooldown.saturating_sub(1);
    t.shot = t.shot.saturating_sub(1);
    if t.cooldown == 0 {
        let rect = b.rect();
        let target = units(world)
            .into_iter()
            .filter(|(_, u)| u.owner != b.owner && u.hp > 0)
            .filter(|(_, u)| {
                let (dx, dy) = rect.gap(u.tile());
                dx.max(dy) <= TOWER_RANGE
            })
            .min_by_key(|(e, u)| (distance2(u.at, b.centre()), *e));
        if let Some((target, u)) = target {
            strike(world, target, TOWER_DAMAGE);
            t.cooldown = TOWER_COOLDOWN;
            t.aim = u.at;
            t.shot = SHOT_TICKS;
        }
    }
    if t != b {
        *world.require_mut::<Building>(entity) = t;
    }
}

/// A catapult stone also strikes every other enemy unit within a tile of its
/// target, in entity order.
fn splash(world: &World, owner: PlayerId, m: Mark, damage: u16) {
    for (e, u) in units(world) {
        let (dx, dy) = m.rect.gap(u.tile());
        if e != m.entity && u.owner != owner && u.hp > 0 && dx.max(dy) <= 1 {
            strike(world, e, damage);
        }
    }
}

/// A fighter's blow with its seat's weapons, before the target's armour.
fn blow(world: &World, unit: &Unit) -> u16 {
    let base = unit.kind.stats().damage;
    if !unit.kind.fights() {
        return base;
    }
    let weapons = world.resource::<Players>().seats[unit.owner.index()].weapons;
    base + Upgrade::STEP * u16::from(weapons)
}

/// One blow on a unit or building, at most its hit points; a fighter's armour
/// takes from it, down to one.
fn strike(world: &World, target: Entity, damage: u16) {
    let armor = world
        .get::<Unit>(target)
        .map(|u| *u)
        .filter(|u| u.kind.fights())
        .map_or(0, |u| {
            world.resource::<Players>().seats[u.owner.index()].armor
        });
    let damage = damage
        .saturating_sub(Upgrade::STEP * u16::from(armor))
        .max(1);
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
                let damage = blow(world, unit);
                strike(world, m.entity, damage);
                if unit.kind == UnitKind::Catapult {
                    splash(world, unit.owner, m, damage / SPLASH_DIVISOR);
                }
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
                .filter(|b| b.kind == BuildingKind::Hall)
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
    let units: Vec<Unit> = units(world).into_iter().map(|(_, u)| u).collect();
    let buildings: Vec<Building> = buildings(world).into_iter().map(|(_, b)| b).collect();
    checksum_of(&units, &buildings, &world.resource::<Players>())
}

/// The checksum of units and buildings in entity order and the seats.
pub fn checksum_of(units: &[Unit], buildings: &[Building], players: &Players) -> u32 {
    let mut hash: u32 = 0x811c_9dc5;
    let mut feed = |bytes: Vec<u8>| {
        for b in bytes {
            hash = (hash ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
    };
    for u in units {
        feed(exact_game_core::data::encode(u));
    }
    for b in buildings {
        feed(exact_game_core::data::encode(b));
    }
    feed(exact_game_core::data::encode(players));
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
