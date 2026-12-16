//! The match's vocabulary: players, the map's tiles, units, buildings and the
//! commands every input becomes.
use exact_game_core::{Data, Entity};

/// A seat in the match. Seats `0..=3`; seat 0 is the Embers, seat 1 the Tides.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Data)]
pub struct PlayerId(pub u8);

impl PlayerId {
    pub const COUNT: usize = 4;

    pub fn index(self) -> usize {
        usize::from(self.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Faction {
    #[default]
    Ember,
    Tide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum TileKind {
    #[default]
    Grass,
    Forest,
    GoldMine,
    Water,
    Rock,
}

/// One cell of the map. `amount` is what a forest or a mine still holds, in trips.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub struct Tile {
    pub kind: TileKind,
    pub amount: u16,
}

impl Tile {
    pub fn walkable(self) -> bool {
        self.kind == TileKind::Grass
    }

    pub fn harvestable(self) -> bool {
        matches!(self.kind, TileKind::Forest | TileKind::GoldMine) && self.amount > 0
    }
}

/// A tile's column and row; row 0 is the top of the map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Default, Data)]
pub struct TilePos {
    pub x: i16,
    pub y: i16,
}

impl TilePos {
    pub const fn new(x: i16, y: i16) -> TilePos {
        TilePos { x, y }
    }

    /// The tile under a point given in sixty-fourths of a tile.
    pub fn containing(at: [i32; 2]) -> TilePos {
        let clamp = |v: i32| {
            v.div_euclid(SUB)
                .clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
        };
        TilePos::new(clamp(at[0]), clamp(at[1]))
    }

    /// The tile's centre in sixty-fourths of a tile.
    pub fn centre(self) -> [i32; 2] {
        [
            i32::from(self.x) * SUB + SUB / 2,
            i32::from(self.y) * SUB + SUB / 2,
        ]
    }
}

/// Sixty-fourths of a tile: the unit of every position.
pub const SUB: i32 = 64;

/// An axis-aligned block of tiles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub struct Rect {
    pub x: i16,
    pub y: i16,
    pub w: i16,
    pub h: i16,
}

impl Rect {
    pub fn tile(t: TilePos) -> Rect {
        Rect {
            x: t.x,
            y: t.y,
            w: 1,
            h: 1,
        }
    }

    pub fn contains(self, t: TilePos) -> bool {
        t.x >= self.x && t.y >= self.y && t.x < self.x + self.w && t.y < self.y + self.h
    }

    /// Tiles between `t` and the block along each axis (zero inside it).
    pub fn gap(self, t: TilePos) -> (i32, i32) {
        let along = |v: i16, lo: i16, len: i16| {
            let hi = lo + len - 1;
            i32::from((lo - v).max(v - hi).max(0))
        };
        (along(t.x, self.x, self.w), along(t.y, self.y, self.h))
    }

    /// Whether `t` is outside the block and touches it, diagonals included.
    pub fn touches(self, t: TilePos) -> bool {
        let (dx, dy) = self.gap(t);
        dx.max(dy) == 1
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum UnitKind {
    /// A Digger for the Embers, a Porter for the Tides.
    #[default]
    Worker,
    /// A Brute or a Warden.
    Melee,
    /// A Spearman or an Archer.
    Ranged,
    /// A Raider for the Embers, a Lancer for the Tides: fast mounted melee.
    Rider,
    /// A Hurler or a Mangonel: slow siege whose stones splash onto neighbours.
    Catapult,
}

/// A unit kind's numbers: hit points, damage a blow, reach in tiles, ticks between
/// blows, sixty-fourths of a tile a tick (straight, diagonal), sight in tiles, cost
/// in gold and lumber, and ticks to train.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct UnitStats {
    pub hp: u16,
    pub damage: u16,
    pub range: i32,
    pub cooldown: u16,
    pub speed: (i32, i32),
    pub sight: i32,
    pub cost: (u32, u32),
    pub train: u16,
}

impl UnitKind {
    pub const fn stats(self) -> UnitStats {
        match self {
            UnitKind::Worker => UnitStats {
                hp: 30,
                damage: 3,
                range: 1,
                cooldown: 60,
                speed: (3, 2),
                sight: 4,
                cost: (400, 0),
                train: 240,
            },
            UnitKind::Melee => UnitStats {
                hp: 60,
                damage: 9,
                range: 1,
                cooldown: 48,
                speed: (4, 3),
                sight: 4,
                cost: (600, 0),
                train: 300,
            },
            UnitKind::Ranged => UnitStats {
                hp: 40,
                damage: 6,
                range: 4,
                cooldown: 60,
                speed: (3, 2),
                sight: 5,
                cost: (500, 50),
                train: 300,
            },
            UnitKind::Rider => UnitStats {
                hp: 90,
                damage: 11,
                range: 1,
                cooldown: 48,
                speed: (6, 4),
                sight: 5,
                cost: (600, 150),
                train: 420,
            },
            UnitKind::Catapult => UnitStats {
                hp: 100,
                damage: 20,
                range: 6,
                cooldown: 180,
                speed: (2, 1),
                sight: 7,
                cost: (450, 300),
                train: 540,
            },
        }
    }

    pub fn sight(self) -> i32 {
        self.stats().sight
    }

    pub fn hp(self) -> u16 {
        self.stats().hp
    }

    pub fn fights(self) -> bool {
        self != UnitKind::Worker
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum BuildingKind {
    #[default]
    Hall,
    Farm,
    Barracks,
    LumberMill,
    /// Researches weapons and armour for the seat's fighters.
    Blacksmith,
    /// A guard tower: it shoots the nearest enemy unit in reach.
    Tower,
    /// Trains riders; needs a blacksmith.
    Stable,
    /// Builds catapults; needs a lumber mill.
    Workshop,
}

/// A catapult stone's share for each other enemy unit within a tile of its target.
pub const SPLASH_DIVISOR: u16 = 2;

/// A tower's blow, reach in tiles and ticks between shots.
pub const TOWER_DAMAGE: u16 = 8;
pub const TOWER_RANGE: i32 = 5;
pub const TOWER_COOLDOWN: u16 = 60;

impl BuildingKind {
    pub fn size(self) -> i16 {
        match self {
            BuildingKind::Hall | BuildingKind::Barracks => 3,
            _ => 2,
        }
    }

    pub fn sight(self) -> i32 {
        match self {
            BuildingKind::Hall => 5,
            BuildingKind::Tower => TOWER_RANGE + 1,
            _ => 3,
        }
    }

    /// The building that must stand before this one may be laid.
    pub fn needs(self) -> Option<BuildingKind> {
        match self {
            BuildingKind::Blacksmith => Some(BuildingKind::Barracks),
            BuildingKind::Tower | BuildingKind::Workshop => Some(BuildingKind::LumberMill),
            BuildingKind::Stable => Some(BuildingKind::Blacksmith),
            _ => None,
        }
    }

    /// Food this building adds once built.
    pub fn food(self) -> u32 {
        match self {
            BuildingKind::Hall | BuildingKind::Farm => 4,
            _ => 0,
        }
    }

    pub fn hp(self) -> u16 {
        match self {
            BuildingKind::Hall => 1200,
            BuildingKind::Farm => 400,
            BuildingKind::Barracks => 800,
            BuildingKind::LumberMill => 600,
            BuildingKind::Blacksmith => 700,
            BuildingKind::Tower => 500,
            BuildingKind::Stable => 600,
            BuildingKind::Workshop => 650,
        }
    }

    /// Gold and lumber to lay its foundation.
    pub fn cost(self) -> (u32, u32) {
        match self {
            BuildingKind::Hall => (1200, 800),
            BuildingKind::Farm => (500, 250),
            BuildingKind::Barracks => (700, 450),
            BuildingKind::LumberMill => (600, 450),
            BuildingKind::Blacksmith => (800, 450),
            BuildingKind::Tower => (550, 200),
            BuildingKind::Stable => (700, 400),
            BuildingKind::Workshop => (500, 400),
        }
    }

    /// Ticks of one worker's labour to finish it.
    pub fn build_ticks(self) -> u16 {
        match self {
            BuildingKind::Hall => 900,
            BuildingKind::Farm => 360,
            BuildingKind::Barracks => 540,
            BuildingKind::LumberMill => 420,
            BuildingKind::Blacksmith => 480,
            BuildingKind::Tower => 480,
            BuildingKind::Stable | BuildingKind::Workshop => 540,
        }
    }

    /// Whether a worker may bank this cargo here.
    pub fn takes(self, cargo: Cargo) -> bool {
        match self {
            BuildingKind::Hall => cargo != Cargo::Empty,
            BuildingKind::LumberMill => cargo == Cargo::Lumber,
            _ => false,
        }
    }

    pub fn trains(self, unit: UnitKind) -> bool {
        matches!(
            (self, unit),
            (BuildingKind::Hall, UnitKind::Worker)
                | (BuildingKind::Barracks, UnitKind::Melee | UnitKind::Ranged)
                | (BuildingKind::Stable, UnitKind::Rider)
                | (BuildingKind::Workshop, UnitKind::Catapult)
        )
    }
}

/// What a blacksmith researches; each has two levels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Upgrade {
    /// +2 damage a blow for the seat's fighters, a level.
    #[default]
    Weapons,
    /// 2 less damage taken by the seat's fighters, a level.
    Armor,
}

impl Upgrade {
    pub const MAX: u8 = 2;
    /// What each level adds to a blow or takes from one.
    pub const STEP: u16 = 2;

    /// Gold, lumber and ticks to research level `level` (1 or 2).
    pub fn cost(self, level: u8) -> (u32, u32, u16) {
        let n = u32::from(level.max(1));
        let lumber = match self {
            Upgrade::Weapons => 100,
            Upgrade::Armor => 150,
        };
        (300 * n, lumber * n, 480 * level.max(1) as u16)
    }
}

/// What a building is working on: a unit to train or an upgrade to research.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub enum Job {
    Unit { kind: UnitKind },
    Research { upgrade: Upgrade },
}

/// What a player's map knows of a tile.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum FogState {
    #[default]
    Unexplored,
    Explored,
    Visible,
}

/// What a worker carries back to a hall.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Cargo {
    #[default]
    Empty,
    Gold,
    Lumber,
}

/// What a unit is doing; each tick at a tile's centre it takes its next step.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Task {
    #[default]
    Idle,
    Move {
        goal: TilePos,
    },
    /// Harvest the tile, carry it home, and come back to it.
    Harvest {
        target: TilePos,
    },
    /// Carry the cargo to the nearest drop-off, then harvest `resume` again if set.
    Return {
        resume: Option<TilePos>,
    },
    /// Walk to the goal, fighting any enemy seen on the way.
    AttackMove {
        goal: TilePos,
    },
    /// Fight a unit or building until it falls, then attack-move to `then` if set.
    Attack {
        target: Entity,
        then: Option<TilePos>,
    },
    /// Work on a foundation until it stands.
    Build {
        site: Entity,
    },
}

/// How the match stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Outcome {
    #[default]
    InProgress,
    Winner {
        player: PlayerId,
    },
    Draw,
}

/// A player's instruction to the units and buildings an [`Order`] names. Mouse,
/// touch, hotkeys, the AI and a network relay all produce these, so one stream of
/// them gives one match everywhere. Selecting is not one: it is each machine's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub enum Command {
    MoveTo {
        tile: TilePos,
    },
    Harvest {
        tile: TilePos,
    },
    ReturnCargo,
    Stop,
    /// Attack the enemy on the tile, or attack-move there when none stands on it.
    Attack {
        tile: TilePos,
    },
    /// The named workers lay a foundation with its top-left tile at `tile`.
    Build {
        kind: BuildingKind,
        tile: TilePos,
    },
    /// The first named building that can starts training a unit.
    Train {
        unit: UnitKind,
    },
    /// The first named blacksmith that can starts the upgrade's next level.
    Research {
        upgrade: Upgrade,
    },
    /// What a right-click or a tap means at the tile: attack an enemy, help build
    /// an own foundation, harvest a resource, return cargo at a drop-off, or move.
    Smart {
        tile: TilePos,
    },
}

/// A command, the seat that gave it and the units or buildings it acts on (the
/// giver's selection): the message topic [`ORDER_TOPIC`]. Entities not the
/// seat's own, or gone, are skipped.
#[derive(Clone, Debug, PartialEq, Eq, Data)]
pub struct Order {
    pub player: PlayerId,
    #[data(owned)]
    pub units: Vec<Entity>,
    pub command: Command,
}

/// The message topic an [`Order`] arrives on from a host or a relay.
pub const ORDER_TOPIC: &str = "zz.order";
