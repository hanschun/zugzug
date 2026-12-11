//! The skirmish map and the match's opening: two bases across a river.
use super::*;

pub const MAP_WIDTH: i16 = 32;
pub const MAP_HEIGHT: i16 = 24;

/// `.` grass, `T` forest, `G` gold mine, `~` water, `^` rock; `1` and `2` are the
/// top-left tiles of seat 0's and seat 1's town halls, on grass.
pub const MAP: [&str; MAP_HEIGHT as usize] = [
    "TTTTTTTTTTTTTTT~~TTTTTTTTTTTTTTT",
    "TTTTTTT........~~..TTTT........T",
    "TTTTTTT........~~..TTTT........T",
    "TTT............~~..TTTT........T",
    "TTT...........~~~..TTTT..2.....T",
    "TTT...........~~~...TT.........T",
    "TTT...........~~~...TT.........T",
    "TTT....^^......~~..............T",
    "TTT....^^......~~..............T",
    "T..............~~.^^......GG...T",
    "T.........................GG...T",
    "T..............................T",
    "T...GG.........................T",
    "T...GG......^^.~~..............T",
    "T..............~~..............T",
    "T..............~~......^^....TTT",
    "T..............~~~.....^^....TTT",
    "T...1.....TT...~~~...........TTT",
    "T.........TT...~~~..GG.......TTT",
    "T........TTTT..~~~..GG.......TTT",
    "T........TTTT..~~............TTT",
    "T........TTTT..~~........TTTTTTT",
    "T........TTTT..~~........TTTTTTT",
    "TTTTTTTTTTTTTTT~~TTTTTTTTTTTTTTT",
];

pub const STARTING_GOLD: u32 = 2000;
pub const STARTING_LUMBER: u32 = 1200;

fn tile(c: char) -> Tile {
    match c {
        'T' => Tile {
            kind: TileKind::Forest,
            amount: FOREST_TRIPS,
        },
        'G' => Tile {
            kind: TileKind::GoldMine,
            amount: MINE_TRIPS,
        },
        '~' => Tile {
            kind: TileKind::Water,
            amount: 0,
        },
        '^' => Tile {
            kind: TileKind::Rock,
            amount: 0,
        },
        _ => Tile::default(),
    }
}

/// Writes the opening: the map, each seat's hall and three workers beside it, and
/// what each seat sees.
pub fn setup(world: &mut World) {
    let mut tiles = Vec::with_capacity(MAP_WIDTH as usize * MAP_HEIGHT as usize);
    let mut halls = Vec::new();
    for (y, row) in MAP.iter().enumerate() {
        assert_eq!(
            row.len(),
            MAP_WIDTH as usize,
            "map row {y} has the wrong width"
        );
        for (x, c) in row.chars().enumerate() {
            tiles.push(tile(c));
            if let Some(seat) = c.to_digit(10) {
                halls.push((PlayerId(seat as u8 - 1), TilePos::new(x as i16, y as i16)));
            }
        }
    }
    world.insert_resource(Terrain {
        width: MAP_WIDTH,
        height: MAP_HEIGHT,
        tiles,
    });
    let mut players = Players::default();
    for (player, origin) in halls {
        let faction = if player.0 == 0 {
            Faction::Orc
        } else {
            Faction::Human
        };
        players.seats[player.index()] = Seat {
            active: true,
            faction,
            gold: STARTING_GOLD,
            lumber: STARTING_LUMBER,
        };
        players.outcome = Outcome::InProgress;
        let kind = BuildingKind::TownHall;
        world.spawn((Building {
            owner: player,
            kind,
            origin,
            hp: kind.hp(),
            progress: kind.build_ticks(),
            training: None,
            selected: false,
        },));
        let size = kind.size();
        for dy in 0..3 {
            let tile = TilePos::new(origin.x + size, origin.y + dy);
            world.spawn((Unit::new(player, UnitKind::Worker, tile),));
        }
    }
    world.insert_resource(players);
    world.insert_resource(Fog::default());
    update_fog(world);
}
