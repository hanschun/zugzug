//! The match's vocabulary: players, the map's tiles, units, buildings and the
//! commands every input becomes.
use exact_game_core::Data;

/// A seat in the match. Seats `0..=3`; seat 0 is the Orcs, seat 1 the Humans.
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
    Orc,
    Human,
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
    /// A Peon for the Orcs, a Peasant for the Humans.
    #[default]
    Worker,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum BuildingKind {
    #[default]
    TownHall,
}

impl BuildingKind {
    pub fn size(self) -> i16 {
        match self {
            BuildingKind::TownHall => 3,
        }
    }

    pub fn sight(self) -> i32 {
        match self {
            BuildingKind::TownHall => 5,
        }
    }

    pub fn food(self) -> u32 {
        match self {
            BuildingKind::TownHall => 5,
        }
    }

    pub fn hp(self) -> u16 {
        match self {
            BuildingKind::TownHall => 1200,
        }
    }
}

impl UnitKind {
    pub fn sight(self) -> i32 {
        match self {
            UnitKind::Worker => 4,
        }
    }

    pub fn hp(self) -> u16 {
        match self {
            UnitKind::Worker => 30,
        }
    }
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
    /// Carry the cargo to the nearest hall, then harvest `resume` again if set.
    Return {
        resume: Option<TilePos>,
    },
}

/// A player's instruction. Mouse, touch, hotkeys and a network relay all produce
/// these, so one stream of them gives one match everywhere.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub enum Command {
    /// Select the player's units inside the box (corners in sixty-fourths of a
    /// tile); a box of one point selects the unit under it, an empty one clears.
    Select {
        from: [i32; 2],
        to: [i32; 2],
    },
    MoveTo {
        tile: TilePos,
    },
    Harvest {
        tile: TilePos,
    },
    ReturnCargo,
    Stop,
    /// What a right-click or a tap means at the tile: harvest a resource, return
    /// cargo at an own hall, or move.
    Smart {
        tile: TilePos,
    },
}

/// A command and the seat that gave it: the message topic [`ORDER_TOPIC`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Order {
    pub player: PlayerId,
    pub command: Command,
}

/// The message topic an [`Order`] arrives on from a host or a relay.
pub const ORDER_TOPIC: &str = "zz.order";
