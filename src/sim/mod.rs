//! The simulation: the match's saved state and the rules that advance it. It
//! reads only [`Order`]s, never raw input, and draws nothing.
mod map;
pub mod path;
mod types;

pub use map::{setup, MAP, MAP_HEIGHT, MAP_WIDTH};
pub use types::*;

use exact_game_core::{Data, Entity, Read, World};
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
/// How far a unit goes in a tick, in sixty-fourths of a tile, straight and on a diagonal.
pub const SPEED: i32 = 3;
pub const DIAGONAL_SPEED: i32 = 2;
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
            selected: false,
        }
    }

    pub fn tile(&self) -> TilePos {
        TilePos::containing(self.at)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Building {
    pub owner: PlayerId,
    pub kind: BuildingKind,
    pub origin: TilePos,
    pub hp: u16,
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

/// Food in use and food available for a seat.
pub fn food(read: &Read, player: PlayerId) -> (u32, u32) {
    let used = read
        .query::<&Unit>()
        .iter()
        .filter(|(_, u)| u.owner == player)
        .count() as u32;
    let cap = read
        .query::<&Building>()
        .iter()
        .filter(|(_, b)| b.owner == player)
        .map(|(_, b)| b.kind.food())
        .sum();
    (used, cap)
}

/// Where units can stand: grass not under a building.
pub fn grid(world: &World) -> Grid {
    let terrain = world.resource::<Terrain>();
    let mut blocked: Vec<bool> = terrain.tiles.iter().map(|t| !t.walkable()).collect();
    let (width, height) = (terrain.width, terrain.height);
    drop(terrain);
    let footprints: Vec<Rect> = world
        .query::<&Building>()
        .iter()
        .map(|(_, b)| b.rect())
        .collect();
    let mut grid = Grid {
        width,
        height,
        blocked: Vec::new(),
    };
    for rect in footprints {
        for y in rect.y..rect.y + rect.h {
            for x in rect.x..rect.x + rect.w {
                if let Some(i) = grid.index(TilePos::new(x, y)) {
                    blocked[i] = true;
                }
            }
        }
    }
    grid.blocked = blocked;
    grid
}

/// Units of `player`, in entity order.
fn units_of(world: &World, player: PlayerId) -> Vec<(Entity, Unit)> {
    world
        .query::<&Unit>()
        .iter()
        .filter(|(_, u)| u.owner == player)
        .map(|(e, u)| (e, *u))
        .collect()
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

/// Applies one order to its seat's selected units.
pub fn command(world: &mut World, order: Order) {
    let player = order.player;
    if player.index() >= PlayerId::COUNT {
        return;
    }
    if let Command::Select { from, to } = order.command {
        select(world, player, from, to);
        return;
    }
    let task = match order.command {
        Command::Select { .. } => unreachable!("handled above"),
        Command::Stop => Some(Task::Idle),
        Command::MoveTo { tile } => Some(Task::Move { goal: tile }),
        Command::ReturnCargo => None,
        Command::Harvest { tile } | Command::Smart { tile } => {
            let terrain = world.resource::<Terrain>();
            let resource = terrain.get(tile).is_some_and(Tile::harvestable);
            drop(terrain);
            let hall = matches!(order.command, Command::Smart { .. })
                && world
                    .query::<&Building>()
                    .iter()
                    .any(|(_, b)| b.owner == player && b.rect().contains(tile));
            if resource {
                Some(Task::Harvest { target: tile })
            } else if hall {
                None
            } else {
                Some(Task::Move { goal: tile })
            }
        }
    };
    for (entity, unit) in units_of(world, player) {
        if !unit.selected {
            continue;
        }
        let task = match task {
            Some(task) => task,
            None if unit.cargo != Cargo::Empty => Task::Return {
                resume: match unit.task {
                    Task::Harvest { target }
                    | Task::Return {
                        resume: Some(target),
                    } => Some(target),
                    _ => None,
                },
            },
            None => continue,
        };
        let mut u = world.require_mut::<Unit>(entity);
        u.task = task;
        u.work = 0;
    }
}

fn select(world: &mut World, player: PlayerId, from: [i32; 2], to: [i32; 2]) {
    let point = from == to;
    let picked = point.then(|| unit_at(world, player, from)).flatten();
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
}

/// One tick of every unit, in entity order, then every seat's fog.
pub fn advance(world: &mut World) {
    let grid = grid(world);
    let halls: Vec<Building> = world
        .query::<&Building>()
        .iter()
        .filter(|(_, b)| b.kind == BuildingKind::TownHall)
        .map(|(_, b)| *b)
        .collect();
    let units: Vec<(Entity, Unit)> = world
        .query::<&Unit>()
        .iter()
        .map(|(e, u)| (e, *u))
        .collect();
    for (entity, was) in units {
        let mut unit = was;
        step_unit(world, &grid, &halls, &mut unit);
        if unit != was {
            *world.require_mut::<Unit>(entity) = unit;
        }
    }
    update_fog(world);
}

fn step_unit(world: &mut World, grid: &Grid, halls: &[Building], unit: &mut Unit) {
    let centre = unit.step.centre();
    if unit.at != centre {
        let diagonal = unit.at[0] != centre[0] && unit.at[1] != centre[1];
        let speed = if diagonal { DIAGONAL_SPEED } else { SPEED };
        for axis in 0..2 {
            unit.at[axis] += (centre[axis] - unit.at[axis]).clamp(-speed, speed);
        }
        return;
    }
    let here = unit.step;
    match unit.task {
        Task::Idle => {}
        Task::Move { goal } => {
            let beside = !grid.open(goal);
            walk(
                grid,
                unit,
                Goal {
                    rect: Rect::tile(goal),
                    beside,
                },
            );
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
            let Some(hall) = nearest_hall(halls, unit) else {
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

/// Sets the unit's next tile toward the goal, or idles it when there or stuck.
fn walk(grid: &Grid, unit: &mut Unit, goal: Goal) {
    match grid.first_step(unit.step, goal) {
        Some(next) => unit.step = next,
        None => unit.task = Task::Idle,
    }
}

fn nearest_hall(halls: &[Building], unit: &Unit) -> Option<Building> {
    halls
        .iter()
        .filter(|b| b.owner == unit.owner)
        .min_by_key(|b| distance2(b.centre(), unit.at))
        .copied()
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
