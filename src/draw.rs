//! What is seen, from saved state only: the map, units and buildings in
//! `present`, and each view's camera, fog of war and HUD in `view`.
use crate::controls::{Armed, ButtonId, Context, Control, Controls, Layout, Selection};
use crate::sim::{
    self, Building, BuildingKind, Cargo, Faction, Fog, FogState, Job, Outcome, PlayerId, Players,
    Rect, Seat, Task, Terrain, TileKind, TilePos, Training, Unit, UnitKind, Upgrade, SHOT_TICKS,
    SUB,
};
use exact_game_2d::{Alignment, Blend, Shape, Text};
use exact_game_core::math::{Pose, Vec2, Vec3};
use exact_game_core::*;
use exact_game_render_core::Place;

const GRASS: [u8; 4] = [62, 112, 48, 255];
const FOREST: [u8; 4] = [30, 74, 36, 255];
const CANOPY: [u8; 4] = [20, 56, 26, 255];
const WATER: [u8; 4] = [38, 84, 150, 255];
const ROCK: [u8; 4] = [104, 100, 96, 255];
const MINE: [u8; 4] = [96, 72, 44, 255];
const GOLD: [u8; 4] = [242, 196, 52, 255];
const LUMBER: [u8; 4] = [150, 96, 44, 255];
const SELECTED: [u8; 4] = [96, 240, 96, 255];
const PANEL: [u8; 4] = [34, 26, 18, 255];
const BUTTON: [u8; 4] = [78, 60, 38, 255];
const ARMED: [u8; 4] = [150, 110, 40, 255];
const INK: [u8; 4] = [240, 226, 190, 255];

/// Layers, back to front.
const L_GROUND: i16 = -20;
const L_TERRAIN: i16 = -10;
const L_DETAIL: i16 = -8;
const L_BUILDING: i16 = 0;
const L_UNIT: i16 = 10;
const L_MARK: i16 = 20;
const L_FOG: i16 = 40;
const L_HUD: i16 = 100;

fn place(x: f32, y: f32) -> Place {
    Place(Pose {
        translation: Vec3::new(x, y, 0.0),
        ..Pose::IDENTITY
    })
}

/// A point in sixty-fourths of a tile, in the world's drawing units: one tile is
/// one unit and the map's rows run down.
fn world(at: [i32; 2]) -> (f32, f32) {
    (at[0] as f32 / SUB as f32, -(at[1] as f32 / SUB as f32))
}

fn tile_centre(t: TilePos) -> (f32, f32) {
    world(t.centre())
}

fn faction_colour(faction: Faction) -> ([u8; 4], [u8; 4]) {
    match faction {
        Faction::Ember => ([96, 150, 64, 255], [40, 60, 24, 255]),
        Faction::Tide => ([70, 120, 214, 255], [24, 40, 90, 255]),
    }
}

/// One look at a point: every shape below goes through here.
fn put(out: &mut Out<'_>, key: u32, shape: Shape, x: f32, y: f32) {
    out.instance(&key).look(shape).look(place(x, y));
}

fn putg(out: &mut GlobalOut<'_>, key: u32, shape: Shape, x: f32, y: f32) {
    out.instance(&key).look(shape).look(place(x, y));
}

fn shade(c: [u8; 4], d: i16) -> [u8; 4] {
    let f = |v: u8| (i16::from(v) + d).clamp(0, 255) as u8;
    [f(c[0]), f(c[1]), f(c[2]), c[3]]
}

/// A tile's fixed look variation, from its index alone.
fn vary(i: usize) -> u32 {
    (i as u32).wrapping_mul(2_654_435_761) >> 24
}

/// What the drawing remembers between ticks, on this machine only and outside the
/// match checksum: each unit's last hit points and place (for a hit flash, and a
/// puff where it fell), the puffs still fading, and a frame count for the water.
#[derive(Clone, Debug, PartialEq, Eq, Default, Data)]
pub struct Effects {
    #[data(owned)]
    hits: Vec<Hit>,
    #[data(owned)]
    puffs: Vec<Puff>,
    frame: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
struct Hit {
    entity: Entity,
    hp: u16,
    at: [i32; 2],
    flash: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
struct Puff {
    at: [i32; 2],
    age: u8,
}

const FLASH: u8 = 8;
/// How much larger units draw than their footprint math, for reading at a glance.
const UNIT_SCALE: f32 = 1.35;
const PUFF: u8 = 30;

/// After each tick: flashes for units that lost hit points, puffs for units gone.
pub fn remember(world: &mut World) {
    let units = sim::units(world);
    let was = world.resource::<Effects>().clone();
    let mut fx = Effects {
        hits: Vec::with_capacity(units.len()),
        puffs: was
            .puffs
            .iter()
            .filter(|p| p.age + 1 < PUFF)
            .map(|p| Puff {
                age: p.age + 1,
                ..*p
            })
            .collect(),
        frame: was.frame.wrapping_add(1),
    };
    for h in &was.hits {
        if !units.iter().any(|(e, _)| *e == h.entity) {
            fx.puffs.push(Puff { at: h.at, age: 0 });
        }
    }
    for &(entity, u) in &units {
        let flash = match was.hits.iter().find(|h| h.entity == entity) {
            Some(h) if u.hp < h.hp => FLASH,
            Some(h) => h.flash.saturating_sub(1),
            None => 0,
        };
        fx.hits.push(Hit {
            entity,
            hp: u.hp,
            at: u.at,
            flash,
        });
    }
    world.insert_resource(fx);
}

const SHADOW: [u8; 4] = [0, 0, 0, 70];
const SAND: [u8; 4] = [190, 170, 110, 255];
const WOOD: [u8; 4] = [110, 72, 38, 255];
const STEEL: [u8; 4] = [200, 206, 214, 255];

pub fn present(read: &Read, present: &mut Present, _: &Settings) {
    let local = read.resource::<Controls>().local;
    present.global(|out| {
        let terrain = out.resource::<Terrain>(read);
        let (w, h) = (f32::from(terrain.width), f32::from(terrain.height));
        putg(
            out,
            0,
            Shape::rounded_box(Vec2::new(w / 2.0, h / 2.0), 0.0, GRASS).layer(L_GROUND),
            w / 2.0,
            -h / 2.0,
        );
        let tw = terrain.width as usize;
        let kind_at = |x: i16, y: i16| terrain.get(TilePos::new(x, y)).map(|t| t.kind);
        for (i, tile) in terrain.tiles.iter().enumerate() {
            let t = TilePos::new((i % tw) as i16, (i / tw) as i16);
            let (x, y) = tile_centre(t);
            let v = vary(i);
            let o = (v % 7) as f32 * 0.03 - 0.09;
            let key = 8 + i as u32 * 8;
            let square = |c| Shape::rounded_box(Vec2::splat(0.5), 0.0, c).layer(L_TERRAIN);
            match tile.kind {
                TileKind::Grass => {
                    if !v.is_multiple_of(3) {
                        putg(out, key, square(shade(GRASS, (v % 3) as i16 * 2 - 2)), x, y);
                    }
                    if v.is_multiple_of(4) {
                        let tuft = Shape::line(Vec2::new(0.05, 0.14), 0.035, shade(GRASS, 30));
                        putg(out, key + 1, tuft.layer(L_DETAIL), x + o, y - 0.1);
                        let tuft = Shape::line(Vec2::new(-0.05, 0.12), 0.035, shade(GRASS, 22));
                        putg(out, key + 2, tuft.layer(L_DETAIL), x + o + 0.08, y - 0.12);
                    }
                }
                TileKind::Forest => {
                    putg(out, key, square(FOREST), x, y);
                    let trunk = Shape::rounded_box(Vec2::new(0.05, 0.12), 0.02, WOOD);
                    putg(out, key + 1, trunk.layer(L_DETAIL), x + o, y - 0.18);
                    putg(
                        out,
                        key + 2,
                        Shape::circle(0.3, CANOPY).layer(L_DETAIL + 1),
                        x + o,
                        y + 0.04,
                    );
                    let leaf = Shape::circle(0.2, shade(FOREST, 18)).layer(L_DETAIL + 2);
                    putg(out, key + 3, leaf, x + o - 0.08, y + 0.12);
                    let light = Shape::circle(0.09, shade(FOREST, 40)).layer(L_DETAIL + 3);
                    putg(out, key + 4, light, x + o - 0.12, y + 0.18);
                }
                TileKind::GoldMine => {
                    putg(out, key, square(GRASS), x, y);
                    // One mound per mine, drawn from its top-left tile over all it covers.
                    let mine = |dx, dy| kind_at(t.x + dx, t.y + dy) == Some(TileKind::GoldMine);
                    if mine(-1, 0) || mine(0, -1) {
                        continue;
                    }
                    let (sw, sh) = (
                        if mine(1, 0) { 1.0 } else { 0.5 },
                        if mine(0, 1) { 1.0 } else { 0.5 },
                    );
                    let (cx, cy) = (x + sw - 0.5, y - sh + 0.5);
                    let mound = Shape::rounded_box(
                        Vec2::new(sw - 0.06, sh - 0.1),
                        (sw.min(sh) * 0.6).min(0.4),
                        MINE,
                    )
                    .outline(0.05, shade(MINE, -40));
                    putg(out, key + 1, mound.layer(L_DETAIL), cx, cy);
                    let top = Shape::rounded_box(
                        Vec2::new(sw * 0.7, sh * 0.35),
                        (sh * 0.3).min(sw * 0.7),
                        shade(MINE, 22),
                    );
                    putg(out, key + 2, top.layer(L_DETAIL), cx, cy + sh * 0.35);
                    let door =
                        Shape::rounded_box(Vec2::new(0.22 * sw, 0.26 * sh), 0.1, [30, 20, 12, 255])
                            .outline(0.05, WOOD);
                    putg(out, key + 3, door.layer(L_DETAIL + 1), cx, cy - sh * 0.3);
                    for (k, (dx, dy, r)) in [
                        (-0.55, 0.3, 0.13),
                        (0.5, 0.4, 0.11),
                        (0.1, 0.62, 0.09),
                        (-0.2, 0.05, 0.07),
                    ]
                    .into_iter()
                    .enumerate()
                    {
                        let nugget =
                            Shape::circle(r * sh * 1.4, GOLD).outline(0.025, [160, 110, 20, 255]);
                        putg(
                            out,
                            key + 4 + k as u32,
                            nugget.layer(L_DETAIL + 2),
                            cx + dx * sw,
                            cy + dy * sh,
                        );
                    }
                }
                TileKind::Water => {
                    putg(out, key, square(shade(WATER, (v % 3) as i16 * 4)), x, y);
                    let wave =
                        Shape::arc(0.12, 0.03, 0.4, 2.7, shade(WATER, 50)).blend(Blend::Alpha);
                    putg(out, key + 1, wave.layer(L_DETAIL), x + o, y + o);
                    for (k, (dx, dy)) in [(1, 0), (-1, 0), (0, 1), (0, -1)].into_iter().enumerate()
                    {
                        let land =
                            kind_at(t.x + dx, t.y + dy).is_some_and(|k| k != TileKind::Water);
                        if land {
                            let half = if dx == 0 {
                                Vec2::new(0.5, 0.06)
                            } else {
                                Vec2::new(0.06, 0.5)
                            };
                            let edge = Shape::rounded_box(half, 0.03, SAND).layer(L_DETAIL + 1);
                            putg(
                                out,
                                key + 2 + k as u32,
                                edge,
                                x + f32::from(dx) * 0.44,
                                y - f32::from(dy) * 0.44,
                            );
                        }
                    }
                }
                TileKind::Rock => {
                    putg(out, key, square(SAND), x, y);
                    let stone = Shape::rounded_box(Vec2::new(0.3, 0.22), 0.15, ROCK)
                        .outline(0.03, shade(ROCK, -40));
                    putg(out, key + 1, stone.layer(L_DETAIL), x + o, y);
                    let pebble = Shape::circle(0.1, shade(ROCK, 20)).layer(L_DETAIL);
                    putg(out, key + 2, pebble, x - o + 0.2, y - 0.25);
                }
            }
        }
    });
    present.each::<Building>(read, |entity, building, out| {
        let terrain = out.resource::<Terrain>(read);
        let fog = out.resource::<Fog>(read);
        let players = out.resource::<Players>(read);
        let selected = out.resource::<Selection>(read).units.contains(&entity);
        let rect = building.rect();
        let seen = (rect.y..rect.y + rect.h)
            .flat_map(|y| (rect.x..rect.x + rect.w).map(move |x| TilePos::new(x, y)))
            .any(|t| fog.get(&terrain, local, t) != FogState::Unexplored);
        if !seen {
            return;
        }
        let (body, trim) = faction_colour(players.seats[building.owner.index()].faction);
        let (x, y) = world(building.centre());
        let half = f32::from(rect.w) / 2.0 - 0.08;
        let built = building.built();
        let boxed = |hx: f32, hy: f32, r: f32, c| Shape::rounded_box(Vec2::new(hx, hy), r, c);
        put(
            out,
            0,
            boxed(half, half, 0.12, SHADOW)
                .blend(Blend::Alpha)
                .layer(L_BUILDING - 1),
            x + 0.08,
            y - 0.1,
        );
        if built {
            put(
                out,
                1,
                boxed(half, half, 0.12, trim).layer(L_BUILDING),
                x,
                y,
            );
            let roof = half - 0.18;
            put(
                out,
                2,
                boxed(roof, roof, 0.16, body).layer(L_BUILDING + 1),
                x,
                y + 0.06,
            );
            put(
                out,
                3,
                boxed(roof, roof * 0.45, 0.14, shade(body, 28)).layer(L_BUILDING + 1),
                x,
                y + 0.06 + roof * 0.5,
            );
            put(
                out,
                4,
                boxed(0.14, 0.17, 0.08, shade(trim, -30)).layer(L_BUILDING + 2),
                x,
                y - half + 0.17,
            );
            let accent = match building.kind {
                BuildingKind::Hall => Shape::line(Vec2::new(0.0, 0.5), 0.05, WOOD),
                BuildingKind::Farm => boxed(half * 0.7, 0.05, 0.02, [200, 180, 80, 255]),
                BuildingKind::Barracks => Shape::line(Vec2::new(0.5, 0.5), 0.07, STEEL),
                BuildingKind::LumberMill => Shape::ring(0.22, 0.06, STEEL),
                BuildingKind::Blacksmith => boxed(0.12, 0.25, 0.03, [70, 64, 60, 255]),
                BuildingKind::Tower => Shape::ring(half * 0.55, 0.09, shade(trim, 40)),
                BuildingKind::Stable => Shape::arc(0.24, 0.08, 3.6, 5.8, STEEL),
                BuildingKind::Workshop => Shape::ring(0.2, 0.09, WOOD),
            };
            let (ax, ay) = match building.kind {
                BuildingKind::Hall => (x + half * 0.6, y + half * 0.3),
                BuildingKind::Barracks => (x - 0.25, y - 0.25),
                BuildingKind::Blacksmith => (x + half * 0.6, y + half * 0.5),
                _ => (x, y + 0.06),
            };
            put(out, 5, accent.layer(L_BUILDING + 2), ax, ay);
            if building.kind == BuildingKind::Hall {
                put(
                    out,
                    6,
                    boxed(0.16, 0.1, 0.02, body)
                        .outline(0.03, INK)
                        .layer(L_BUILDING + 2),
                    x + half * 0.6 + 0.16,
                    y + half * 0.3 + 0.42,
                );
            }
        } else {
            let done = f32::from(building.progress) / f32::from(building.kind.build_ticks());
            put(
                out,
                1,
                boxed(half, half, 0.05, [150, 120, 80, 150])
                    .outline(0.05, WOOD)
                    .blend(Blend::Alpha)
                    .layer(L_BUILDING),
                x,
                y,
            );
            let up = half * done.clamp(0.05, 1.0);
            put(
                out,
                2,
                boxed(half - 0.1, up, 0.04, [170, 140, 96, 255]).layer(L_BUILDING + 1),
                x,
                y - half + up,
            );
            for k in 0..3 {
                let post =
                    Shape::line(Vec2::new(0.0, half * 2.0), 0.05, WOOD).layer(L_BUILDING + 2);
                put(
                    out,
                    3 + k,
                    post,
                    x - half + f32::from(k as u8) * half,
                    y - half,
                );
            }
        }
        let hp = f32::from(building.hp) / f32::from(building.kind.hp());
        if built && hp < 0.5 {
            put(
                out,
                7,
                Shape::circle(0.18, [30, 24, 20, 200])
                    .blend(Blend::Alpha)
                    .layer(L_BUILDING + 2),
                x - half * 0.4,
                y + half * 0.3,
            );
            let flame = if hp < 0.25 {
                [255, 140, 40, 230]
            } else {
                [60, 50, 44, 180]
            };
            put(
                out,
                8,
                Shape::circle(0.12, flame)
                    .blend(Blend::Alpha)
                    .layer(L_BUILDING + 3),
                x + half * 0.35,
                y - half * 0.2,
            );
        }
        let name = building_name(building.kind, false);
        let size = (0.32_f32).min(f32::from(rect.w) * 1.4 / name.len() as f32);
        out.instance(&9u32)
            .look(
                Text::new(name, size, INK)
                    .alignment(Alignment::Center)
                    .layer(L_BUILDING + 4),
            )
            .look(place(x, y - half + 0.5));
        if building.shot > 0 {
            let (tx, ty) = world(building.aim);
            let done = 1.0 - f32::from(building.shot) / f32::from(SHOT_TICKS);
            let lift = 2.4 * done * (1.0 - done);
            put(
                out,
                10,
                Shape::circle(0.1, [255, 200, 120, 255])
                    .blend(Blend::Alpha)
                    .layer(L_MARK + 2),
                x + (tx - x) * done,
                y + half + (ty - y - half) * done + lift,
            );
        }
        if selected {
            let ring = boxed(half + 0.06, half + 0.06, 0.12, [0, 0, 0, 0]).outline(0.06, SELECTED);
            put(out, 11, ring.blend(Blend::Alpha).layer(L_MARK), x, y);
        }
        let bars = [
            (hp < 1.0 || selected).then_some((hp, SELECTED)),
            (!built).then(|| {
                let total = f32::from(building.kind.build_ticks());
                (f32::from(building.progress) / total, GOLD)
            }),
            building.training.map(|t| {
                let total = f32::from(job_ticks(t, &players.seats[building.owner.index()]));
                (1.0 - f32::from(t.left) / total, [120, 200, 255, 255])
            }),
        ];
        for (i, bar) in bars.into_iter().enumerate() {
            let Some((done, colour)) = bar else { continue };
            let by = y - half + 0.15 + i as f32 * 0.16;
            meter(out, i as u32, x, by, half * 1.6, done, colour);
        }
    });
    present.each::<Unit>(read, |entity, unit, out| {
        let terrain = out.resource::<Terrain>(read);
        let fog = out.resource::<Fog>(read);
        let players = out.resource::<Players>(read);
        let selected = out.resource::<Selection>(read).units.contains(&entity);
        if unit.owner != local && fog.get(&terrain, local, unit.tile()) != FogState::Visible {
            return;
        }
        let faction = players.seats[unit.owner.index()].faction;
        let (fill, edge) = faction_colour(faction);
        let (x, y) = world(unit.at);
        let centre = unit.step.centre();
        let moving = unit.at != centre;
        let face =
            if centre[0] < unit.at[0] || (!moving && unit.aim[0] < unit.at[0] && unit.shot > 0) {
                -1.0
            } else {
                1.0
            };
        let bob = if moving && (unit.at[0] + unit.at[1]).rem_euclid(16) < 8 {
            0.05
        } else {
            0.0
        };
        let y = y + bob;
        // A unit is drawn larger than its tile math, scaled about its feet' centre.
        let big = |out: &mut Out<'_>, key: u32, shape: Shape, px: f32, py: f32| {
            let pose = Pose {
                translation: Vec3::new(x + (px - x) * UNIT_SCALE, y + (py - y) * UNIT_SCALE, 0.0),
                scale: Vec3::new(UNIT_SCALE, UNIT_SCALE, 1.0),
                ..Pose::IDENTITY
            };
            out.instance(&key).look(shape).look(Place(pose));
        };
        big(
            out,
            0,
            Shape::rounded_box(Vec2::new(0.24, 0.08), 0.08, SHADOW)
                .blend(Blend::Alpha)
                .layer(L_UNIT - 1),
            x,
            y - 0.28 - bob,
        );
        // A rider sits on a mount; a catapult is a wheeled frame with no crew drawn.
        let siege = unit.kind == UnitKind::Catapult;
        let lift = if unit.kind == UnitKind::Rider {
            0.14
        } else {
            0.0
        };
        if lift > 0.0 {
            let mount =
                Shape::capsule(Vec2::new(0.42, 0.0), 0.13, shade(edge, 40)).outline(0.04, edge);
            big(out, 11, mount.layer(L_UNIT - 1), x - 0.21, y - 0.14);
            let snout = Shape::circle(0.09, shade(edge, 40)).outline(0.03, edge);
            big(out, 12, snout.layer(L_UNIT - 1), x + face * 0.3, y - 0.04);
        }
        let body = match unit.kind {
            UnitKind::Melee => Shape::rounded_box(Vec2::new(0.24, 0.22), 0.08, fill),
            UnitKind::Catapult => Shape::rounded_box(Vec2::new(0.32, 0.14), 0.04, WOOD),
            UnitKind::Rider => Shape::circle(0.18, fill),
            _ => Shape::circle(0.22, fill),
        };
        big(
            out,
            1,
            body.outline(0.05, edge).layer(L_UNIT),
            x,
            y - 0.04 + lift,
        );
        if siege {
            for (k, dx) in [(13, -0.2), (14, 0.2)] {
                let wheel = Shape::circle(0.1, [60, 40, 24, 255]).outline(0.035, edge);
                big(out, k, wheel.layer(L_UNIT + 1), x + dx, y - 0.18);
            }
            let bowl = if unit.cooldown > 150 { 0.18 } else { -0.18 };
            big(
                out,
                15,
                Shape::circle(0.08, fill)
                    .outline(0.03, edge)
                    .layer(L_UNIT + 2),
                x + face * bowl,
                y + 0.3,
            );
        }
        let flash = out
            .resource::<Effects>(read)
            .hits
            .iter()
            .find(|h| h.entity == entity)
            .map_or(0, |h| h.flash);
        if flash > 0 {
            let a = 20 + flash * 14;
            big(
                out,
                10,
                Shape::circle(0.3, [255, 255, 255, a])
                    .blend(Blend::Alpha)
                    .layer(L_UNIT + 4),
                x,
                y + 0.04,
            );
        }
        let y = y + lift;
        let skin = match faction {
            Faction::Ember => [140, 176, 96, 255],
            Faction::Tide => [236, 204, 166, 255],
        };
        if !siege {
            let head = Shape::circle(0.12, skin)
                .outline(0.03, edge)
                .layer(L_UNIT + 1);
            big(out, 2, head, x, y + 0.2);
        }
        let cap = match faction {
            Faction::Ember => Shape::rounded_box(Vec2::new(0.13, 0.03), 0.03, INK),
            Faction::Tide => Shape::arc(0.12, 0.06, 0.2, 2.94, STEEL),
        };
        if !siege {
            big(out, 3, cap.layer(L_UNIT + 2), x, y + 0.24);
        }
        let (tool, tx, ty) = match unit.kind {
            UnitKind::Worker => (
                Shape::line(Vec2::new(face * 0.12, 0.26), 0.05, WOOD),
                x + face * 0.16,
                y - 0.12,
            ),
            UnitKind::Melee => (
                Shape::line(Vec2::new(face * 0.1, 0.36), 0.06, STEEL),
                x + face * 0.22,
                y - 0.14,
            ),
            UnitKind::Rider => (
                Shape::line(Vec2::new(face * 0.5, 0.12), 0.05, STEEL),
                x + face * 0.1,
                y - 0.02,
            ),
            UnitKind::Catapult => {
                let up = if unit.cooldown > 150 { 0.0 } else { 0.4 };
                (
                    Shape::line(
                        Vec2::new(face * (0.4 - up * 0.5), 0.1 + up * 0.5),
                        0.06,
                        WOOD,
                    ),
                    x - face * 0.2,
                    y - 0.05,
                )
            }
            UnitKind::Ranged => {
                let (a, b) = if face > 0.0 {
                    (-1.2, 1.2)
                } else {
                    (1.94, 4.34)
                };
                (Shape::arc(0.24, 0.045, a, b, WOOD), x + face * 0.06, y)
            }
        };
        big(out, 4, tool.layer(L_UNIT + 2), tx, ty);
        if unit.kind == UnitKind::Melee {
            big(
                out,
                5,
                Shape::circle(0.12, edge)
                    .outline(0.035, STEEL)
                    .layer(L_UNIT + 2),
                x - face * 0.2,
                y - 0.06,
            );
        }
        let carried = match unit.cargo {
            Cargo::Empty => None,
            Cargo::Gold => Some(Shape::circle(0.1, GOLD).outline(0.025, [150, 100, 20, 255])),
            Cargo::Lumber => {
                Some(Shape::capsule(Vec2::new(0.22, 0.0), 0.06, LUMBER).outline(0.02, WOOD))
            }
        };
        if let Some(c) = carried {
            big(out, 6, c.layer(L_UNIT + 3), x - face * 0.24, y + 0.06);
        }
        if unit.shot > 0 {
            let (tx, ty) = world(unit.aim);
            let done = 1.0 - f32::from(unit.shot) / f32::from(SHOT_TICKS);
            let shot = if matches!(unit.kind, UnitKind::Ranged | UnitKind::Catapult) {
                let (r, height) = if siege { (0.14, 4.0) } else { (0.07, 1.6) };
                let lift = height * done * (1.0 - done);
                (
                    Shape::circle(
                        r,
                        if siege {
                            [90, 84, 76, 255]
                        } else {
                            [255, 236, 160, 255]
                        },
                    ),
                    x + (tx - x) * done,
                    y + (ty - y) * done + lift,
                )
            } else {
                let r = 0.3 * (1.0 - done) + 0.08;
                (Shape::arc(r, 0.06, 0.3, 2.8, [255, 120, 80, 220]), tx, ty)
            };
            put(
                out,
                7,
                shot.0.blend(Blend::Alpha).layer(L_MARK + 2),
                shot.1,
                shot.2,
            );
        }
        let hurt = unit.hp < unit.kind.hp();
        if hurt || selected {
            let done = f32::from(unit.hp) / f32::from(unit.kind.hp().max(1));
            meter(out, 0, x, y + 0.48, 0.6, done, SELECTED);
        }
        if !selected {
            return;
        }
        big(
            out,
            8,
            Shape::ring(0.36, 0.05, SELECTED)
                .blend(Blend::Alpha)
                .layer(L_UNIT - 1),
            x,
            y - 0.12 - bob,
        );
        let target = match unit.task {
            Task::Move { goal } | Task::AttackMove { goal } => Some(goal),
            Task::Harvest { target } => Some(target),
            _ => None,
        };
        if let Some(t) = target {
            let (tx, ty) = tile_centre(t);
            put(
                out,
                9,
                Shape::ring(0.3, 0.04, [255, 255, 255, 170])
                    .blend(Blend::Alpha)
                    .layer(L_MARK),
                tx,
                ty,
            );
        }
    });
}

/// Ticks a building's job takes in all, for its progress bar.
fn job_ticks(t: Training, seat: &Seat) -> u16 {
    let ticks = match t.job {
        Job::Unit { kind } => kind.stats().train,
        Job::Research { upgrade } => upgrade.cost(level(seat, upgrade) + 1).2,
    };
    ticks.max(1)
}

fn level(seat: &Seat, upgrade: Upgrade) -> u8 {
    match upgrade {
        Upgrade::Weapons => seat.weapons,
        Upgrade::Armor => seat.armor,
    }
}

/// A thin bar of how much is done, centred on (x, y) in world units.
fn meter(out: &mut Out<'_>, key: u32, x: f32, y: f32, full: f32, done: f32, colour: [u8; 4]) {
    let left = full * done.clamp(0.0, 1.0);
    if left < 0.02 {
        return;
    }
    out.instance(&(100 + key * 2))
        .look(Shape::rounded_box(Vec2::new(full / 2.0, 0.05), 0.0, [60, 14, 14, 255]).layer(L_MARK))
        .look(place(x, y));
    out.instance(&(101 + key * 2))
        .look(Shape::rounded_box(Vec2::new(left / 2.0, 0.05), 0.0, colour).layer(L_MARK + 1))
        .look(place(x - (full - left) / 2.0, y));
}

/// The camera over the local seat's view, then the fog and HUD over it.
pub fn view(read: &Read, view: &mut ViewTick) {
    let size = view.size_points();
    let layout = Layout::new(size.width.round() as i32, size.height.round() as i32);
    let controls = *read.resource::<Controls>();
    let local = controls.local;
    let control = controls.view;
    let s = layout.scale as f32;
    let (cx, cy) = world(control.camera);
    view.camera(Camera::new(
        Pose {
            translation: Vec3::new(cx, cy, 0.0),
            ..Pose::IDENTITY
        },
        Lens::orthographic(layout.height as f32 / s),
    ));
    view.cut_camera();
    // A point on screen, in points, to the world.
    let at = |px: f32, py: f32| {
        (
            cx + (px - layout.width as f32 / 2.0) / s,
            cy - (py - layout.height as f32 / 2.0) / s,
        )
    };
    ghost(read, view, control);
    fog(read, view, &layout, local, at);
    hud(read, view, &layout, local, control, at);
}

/// The footprint a building would take under the pointer: green where it may stand.
fn ghost(read: &Read, view: &mut ViewTick, control: Control) {
    let Armed::Place { kind } = control.armed else {
        return;
    };
    let origin = sim::origin_at(kind, TilePos::containing(control.hover));
    let units: Vec<_> = read.query::<&Unit>().iter().map(|(e, u)| (e, *u)).collect();
    let buildings: Vec<_> = read
        .query::<&Building>()
        .iter()
        .map(|(e, b)| (e, *b))
        .collect();
    let terrain = read.resource::<Terrain>();
    let selected = &read.resource::<Selection>().units;
    let ok = sim::can_place(&terrain, &buildings, &units, selected, kind, origin);
    let size = kind.size();
    let rect = Rect {
        x: origin.x,
        y: origin.y,
        w: size,
        h: size,
    };
    let centre = [
        (i32::from(rect.x) * 2 + i32::from(rect.w)) * SUB / 2,
        (i32::from(rect.y) * 2 + i32::from(rect.h)) * SUB / 2,
    ];
    let (x, y) = world(centre);
    let colour = if ok {
        [96, 240, 96, 90]
    } else {
        [240, 70, 60, 110]
    };
    view.instance("ghost")
        .look(
            Shape::rounded_box(Vec2::splat(f32::from(size) / 2.0), 0.05, colour)
                .blend(Blend::Alpha)
                .layer(L_MARK + 4),
        )
        .look(place(x, y));
}

fn fog(
    read: &Read,
    view: &mut ViewTick,
    layout: &Layout,
    local: PlayerId,
    at: impl Fn(f32, f32) -> (f32, f32),
) {
    let terrain = read.resource::<Terrain>();
    let fog = read.resource::<Fog>();
    // Only the tiles on screen, a tile of margin around them.
    let (x0, y0) = at(0.0, 0.0);
    let (x1, y1) = at(layout.width as f32, layout.height as f32);
    let cols =
        (x0.floor() as i32 - 1).max(0)..=(x1.ceil() as i32).min(i32::from(terrain.width) - 1);
    let rows = ((-y0).floor() as i32 - 1).max(0)
        ..=((-y1).ceil() as i32).min(i32::from(terrain.height) - 1);
    let fx = read.resource::<Effects>();
    for (i, p) in fx.puffs.iter().enumerate() {
        if fog.get(&terrain, local, TilePos::containing(p.at)) != FogState::Visible {
            continue;
        }
        let (x, y) = world(p.at);
        let grow = f32::from(p.age) / f32::from(PUFF);
        let a = (180.0 * (1.0 - grow)) as u8;
        view.instance(&(900_000 + i as u32))
            .look(
                Shape::circle(0.2 + 0.35 * grow, [200, 196, 186, a])
                    .blend(Blend::Alpha)
                    .layer(L_MARK + 3),
            )
            .look(place(x, y + 0.4 * grow));
    }
    for ty in rows.clone() {
        for tx in cols.clone() {
            let t = TilePos::new(tx as i16, ty as i16);
            if terrain.get(t).is_some_and(|k| k.kind == TileKind::Water) {
                // A glint drifts over each water tile, out of step with its neighbours.
                let phase = (fx.frame + (tx * 13 + ty * 7) as u32) % 90;
                let a = if phase < 45 { phase } else { 90 - phase } as u8 * 2;
                let (x, y) = tile_centre(t);
                view.instance(&(800_000 + ty as u32 * 1024 + tx as u32))
                    .look(
                        Shape::arc(0.2, 0.03, 0.6, 2.5, [220, 240, 255, a])
                            .blend(Blend::Alpha)
                            .layer(L_DETAIL + 4),
                    )
                    .look(place(x - 0.1 + f32::from(phase as u8) * 0.003, y - 0.15));
            }
        }
    }
    for ty in rows {
        for tx in cols.clone() {
            let t = TilePos::new(tx as i16, ty as i16);
            // Unexplored tiles overlap as rounded blobs, so the dark has soft corners.
            let (shade, half, corner) = match fog.get(&terrain, local, t) {
                FogState::Visible => continue,
                FogState::Explored => ([0, 0, 0, 130], 0.5, 0.0),
                FogState::Unexplored => ([4, 6, 10, 255], 0.64, 0.4),
            };
            let (x, y) = tile_centre(t);
            view.instance(&(ty as u32 * 1024 + tx as u32))
                .look(
                    Shape::rounded_box(Vec2::splat(half), corner, shade)
                        .blend(Blend::Alpha)
                        .layer(L_FOG),
                )
                .look(place(x, y));
        }
    }
}

fn hud(
    read: &Read,
    view: &mut ViewTick,
    layout: &Layout,
    local: PlayerId,
    control: Control,
    at: impl Fn(f32, f32) -> (f32, f32),
) {
    let s = layout.scale as f32;
    let (w, h) = (layout.width as f32, layout.height as f32);
    // A box given in points, top-left and size.
    let panel = |view: &mut ViewTick,
                 key: &str,
                 x: f32,
                 y: f32,
                 bw: f32,
                 bh: f32,
                 fill: [u8; 4],
                 layer: i16| {
        let (px, py) = at(x + bw / 2.0, y + bh / 2.0);
        view.instance(key)
            .look(
                Shape::rounded_box(Vec2::new(bw / 2.0 / s, bh / 2.0 / s), 0.0, fill)
                    .blend(if fill[3] == 255 {
                        Blend::Opaque
                    } else {
                        Blend::Alpha
                    })
                    .layer(layer),
            )
            .look(place(px, py));
    };
    let text = |view: &mut ViewTick,
                key: &str,
                line: &str,
                x: f32,
                y: f32,
                size: f32,
                align: Alignment| {
        let (px, py) = at(x, y);
        view.instance(key)
            .look(
                Text::new(line, size / s, INK)
                    .alignment(align)
                    .layer(L_HUD + 3),
            )
            .look(place(px, py));
    };
    let top = layout.top as f32;
    let bar = layout.bar as f32;
    panel(view, "top", 0.0, 0.0, w, top, PANEL, L_HUD);
    panel(view, "bar", 0.0, h - bar, w, bar, PANEL, L_HUD);
    panel(view, "top-edge", 0.0, top - 2.0, w, 2.0, ARMED, L_HUD + 1);
    panel(view, "bar-edge", 0.0, h - bar, w, 2.0, ARMED, L_HUD + 1);

    let players = *read.resource::<Players>();
    let seat = players.seats[local.index()];
    let units: Vec<(Entity, Unit)> = read.query::<&Unit>().iter().map(|(e, u)| (e, *u)).collect();
    let buildings: Vec<(Entity, Building)> = read
        .query::<&Building>()
        .iter()
        .map(|(e, b)| (e, *b))
        .collect();
    let (used, cap) = sim::food(&units, &buildings, local);
    let selected = &read.resource::<Selection>().units;
    let unit_of = |e: Entity| units.iter().find(|(o, _)| *o == e).map(|(_, u)| *u);
    let building_of = |e: Entity| buildings.iter().find(|(o, _)| *o == e).map(|(_, b)| *b);

    let mut line = String::new();
    for (name, n) in [
        ("GOLD ", seat.gold),
        ("  LUMBER ", seat.lumber),
        ("  FOOD ", used),
    ] {
        line.push_str(name);
        number(&mut line, n);
    }
    line.push('/');
    number(&mut line, cap);
    for (name, n) in [
        ("  W", seat.weapons),
        (" A", seat.armor),
        ("  P", local.0 + 1),
    ] {
        line.push_str(name);
        number(&mut line, u32::from(n));
    }
    let size = (top - 10.0).min(w / line.len() as f32 / 0.8).max(6.0);
    text(
        view,
        "resources",
        &line,
        8.0,
        top - 7.0,
        size,
        Alignment::Start,
    );

    let faction = seat.faction;
    let slots = Context::of(selected, unit_of, building_of).slots(control.armed);
    let narrow = layout.slots[0].w < 70;
    let mut i = 0;
    let mut button =
        |view: &mut ViewTick, area: crate::controls::Area, label: &str, cost: &str, lit: bool| {
            let fill = if lit { ARMED } else { BUTTON };
            let (x, y, bw, bh) = (area.x as f32, area.y as f32, area.w as f32, area.h as f32);
            let (px, py) = at(x + bw / 2.0, y + bh / 2.0);
            view.instance(&(2000 + i * 3))
                .look(
                    Shape::rounded_box(Vec2::new(bw / 2.0 / s, bh / 2.0 / s), 5.0 / s, fill)
                        .outline(2.0 / s, [20, 14, 8, 255])
                        .layer(L_HUD + 1),
                )
                .look(place(px, py));
            let size = (bh * 0.4).min(bw * 0.9 / (label.len().max(1) as f32 * 0.75));
            let lift = if cost.is_empty() { 0.4 } else { 0.0 };
            let (lx, ly) = at(x + bw / 2.0, y + bh / 2.0 + size * lift);
            view.instance(&(2001 + i * 3))
                .look(
                    Text::new(label, size / s, INK)
                        .alignment(Alignment::Center)
                        .layer(L_HUD + 3),
                )
                .look(place(lx, ly));
            if !cost.is_empty() {
                let small = (bh * 0.26).min(bw * 0.95 / (cost.len() as f32 * 0.75));
                let (cx, cy) = at(x + bw / 2.0, y + bh - 4.0);
                view.instance(&(2002 + i * 3))
                    .look(
                        Text::new(cost, small / s, GOLD)
                            .alignment(Alignment::Center)
                            .layer(L_HUD + 3),
                    )
                    .look(place(cx, cy));
            }
            i += 1;
        };
    for (area, id) in layout.slots.iter().zip(slots) {
        let Some(id) = id else { continue };
        let lit = matches!(
            (id, control.armed),
            (ButtonId::Move, Armed::Move)
                | (ButtonId::Harvest, Armed::Harvest)
                | (ButtonId::Attack, Armed::Attack)
        ) || matches!((id, control.armed), (ButtonId::Place(a), Armed::Place { kind }) if a == kind);
        let mut cost = String::new();
        let price = match id {
            ButtonId::Place(kind) => Some(kind.cost()),
            ButtonId::Train(unit) => Some(unit.stats().cost),
            ButtonId::Research(upgrade) => {
                let next = level(&seat, upgrade) + 1;
                if next > Upgrade::MAX {
                    cost.push_str("MAX");
                    None
                } else {
                    let (g, l, _) = upgrade.cost(next);
                    Some((g, l))
                }
            }
            _ => None,
        };
        if let Some((g, l)) = price {
            number(&mut cost, g);
            if l > 0 {
                cost.push('/');
                number(&mut cost, l);
            }
        }
        button(view, *area, label(id, faction, narrow), &cost, lit);
    }
    for (area, dir) in layout.pads {
        let label = match dir {
            [-1, 0] => "<",
            [0, -1] => "^",
            [0, 1] => "v",
            _ => ">",
        };
        button(view, area, label, "", control.pan == dir);
    }

    let mine: Vec<Unit> = selected.iter().filter_map(|&e| unit_of(e)).collect();
    let mut status = String::new();
    match mine.as_slice() {
        _ if matches!(control.armed, Armed::Place { .. }) => status.push_str("TAP WHERE TO BUILD"),
        [] if control.armed != Armed::None && control.armed != Armed::Menu => {
            status.push_str("TAP A TILE")
        }
        [] => {
            if let Some(b) = selected.iter().find_map(|&e| building_of(e)) {
                match b.training.map(|t| t.job) {
                    Some(Job::Unit { kind }) => {
                        status.push_str("TRAINING ");
                        status.push_str(unit_name(kind, faction));
                    }
                    Some(Job::Research { upgrade }) => {
                        status.push_str("RESEARCHING ");
                        status.push_str(upgrade_name(upgrade));
                    }
                    None if !b.built() => status.push_str("UNDER CONSTRUCTION"),
                    None => {
                        status.push_str(building_name(b.kind, false));
                        status.push_str("  HP ");
                        number(&mut status, u32::from(b.hp));
                        status.push('/');
                        number(&mut status, u32::from(b.kind.hp()));
                    }
                }
            }
        }
        [one] => {
            let doing = match (one.task, one.cargo) {
                (Task::Idle, _) => "IDLE",
                (Task::Move { .. }, _) => "MOVING",
                (Task::AttackMove { .. }, _) => "ADVANCING",
                (Task::Attack { .. }, _) => "FIGHTING",
                (Task::Build { .. }, _) => "BUILDING",
                (Task::Harvest { .. }, _) if one.work > 0 => "HARVESTING",
                (Task::Harvest { .. }, _) => "GOING TO HARVEST",
                (Task::Return { .. }, Cargo::Gold) => "CARRYING GOLD",
                (Task::Return { .. }, _) => "CARRYING LUMBER",
            };
            status.push_str(unit_name(one.kind, faction));
            status.push_str("  HP ");
            number(&mut status, u32::from(one.hp));
            status.push_str("  ");
            status.push_str(doing);
        }
        many => {
            number(&mut status, many.len() as u32);
            status.push_str(" UNITS");
        }
    }
    let size = 12.0_f32.min(w / 30.0).max(7.0);
    text(
        view,
        "status",
        &status,
        8.0,
        h - bar - 8.0,
        size,
        Alignment::Start,
    );

    let banner = match players.outcome {
        Outcome::InProgress => None,
        Outcome::Winner { player } if player == local => Some("VICTORY"),
        Outcome::Winner { .. } => Some("DEFEAT"),
        Outcome::Draw => Some("DRAW"),
    };
    if let Some(banner) = banner {
        let bw = (w * 0.7).min(420.0);
        let bh = 70.0_f32.min(h / 5.0);
        let (x, y) = ((w - bw) / 2.0, (h - bh) / 2.0);
        panel(view, "banner", x, y, bw, bh, [20, 14, 8, 230], L_HUD + 2);
        let size = (bh * 0.55).min(bw * 0.9 / (banner.len() as f32 * 0.75));
        text(
            view,
            "banner-text",
            banner,
            w / 2.0,
            h / 2.0 + size * 0.4,
            size,
            Alignment::Center,
        );
    }

    if let Some(drag) = control.drag.filter(|d| d.moved && !d.order) {
        let (ax, ay) = world(drag.from);
        let (bx, by) = world(drag.to);
        let (half, centre) = (
            Vec2::new((ax - bx).abs() / 2.0, (ay - by).abs() / 2.0),
            ((ax + bx) / 2.0, (ay + by) / 2.0),
        );
        view.instance("drag")
            .look(
                Shape::rounded_box(half, 0.0, [96, 240, 96, 40])
                    .outline(1.5 / s, SELECTED)
                    .blend(Blend::Alpha)
                    .layer(L_MARK + 5),
            )
            .look(place(centre.0, centre.1));
    }
}

/// Appends a number's decimal digits, without the formatting machinery.
fn number(out: &mut String, n: u32) {
    let mut digits = [0u8; 10];
    let (mut n, mut len) = (n, 0);
    loop {
        digits[len] = b'0' + (n % 10) as u8;
        len += 1;
        n /= 10;
        if n == 0 {
            break;
        }
    }
    for &d in digits[..len].iter().rev() {
        out.push(char::from(d));
    }
}

fn label(id: ButtonId, faction: Faction, narrow: bool) -> &'static str {
    match (id, narrow) {
        (ButtonId::Move, _) => "MOVE",
        (ButtonId::Harvest, true) => "HARV",
        (ButtonId::Harvest, false) => "HARVEST",
        (ButtonId::Return, true) => "BACK",
        (ButtonId::Return, false) => "RETURN",
        (ButtonId::Stop, _) => "STOP",
        (ButtonId::Attack, true) => "ATK",
        (ButtonId::Attack, false) => "ATTACK",
        (ButtonId::Menu, _) => "BUILD",
        (ButtonId::More, _) => "MORE",
        (ButtonId::Cancel, true) => "BACK",
        (ButtonId::Cancel, false) => "CANCEL",
        (ButtonId::Place(kind), narrow) => building_name(kind, narrow),
        (ButtonId::Train(unit), _) => unit_name(unit, faction),
        (ButtonId::Research(upgrade), _) => upgrade_name(upgrade),
    }
}

fn building_name(kind: BuildingKind, narrow: bool) -> &'static str {
    match (kind, narrow) {
        (BuildingKind::Hall, _) => "HALL",
        (BuildingKind::Farm, _) => "FARM",
        (BuildingKind::Barracks, true) => "BARR",
        (BuildingKind::Barracks, false) => "BARRACKS",
        (BuildingKind::LumberMill, _) => "MILL",
        (BuildingKind::Blacksmith, _) => "SMITH",
        (BuildingKind::Tower, _) => "TOWER",
        (BuildingKind::Stable, _) => "STABLE",
        (BuildingKind::Workshop, true) => "WORKS",
        (BuildingKind::Workshop, false) => "WORKSHOP",
    }
}

fn upgrade_name(upgrade: Upgrade) -> &'static str {
    match upgrade {
        Upgrade::Weapons => "WEAPON",
        Upgrade::Armor => "ARMOR",
    }
}

fn unit_name(unit: UnitKind, faction: Faction) -> &'static str {
    match (unit, faction) {
        (UnitKind::Worker, Faction::Ember) => "DIGGER",
        (UnitKind::Worker, Faction::Tide) => "PORTER",
        (UnitKind::Melee, Faction::Ember) => "BRUTE",
        (UnitKind::Melee, Faction::Tide) => "WARDEN",
        (UnitKind::Ranged, Faction::Ember) => "SPEAR",
        (UnitKind::Ranged, Faction::Tide) => "ARCHER",
        (UnitKind::Rider, Faction::Ember) => "RAIDER",
        (UnitKind::Rider, Faction::Tide) => "LANCER",
        (UnitKind::Catapult, Faction::Ember) => "HURLER",
        (UnitKind::Catapult, Faction::Tide) => "MANGONEL",
    }
}
