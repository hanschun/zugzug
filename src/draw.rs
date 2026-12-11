//! What is seen, from saved state only: the map, units and buildings in
//! `present`, and each view's camera, fog of war and HUD in `view`.
use crate::controls::{Armed, ButtonId, Controls, Layout};
use crate::sim::{
    self, Building, Cargo, Faction, Fog, FogState, PlayerId, Players, Task, Terrain, TileKind,
    TilePos, Unit, SUB,
};
use exact_game_2d::{Alignment, Blend, Shape, Text};
use exact_game_core::math::{Pose, Vec2, Vec3};
use exact_game_core::*;
use exact_game_render_core::Place;

/// The seat this machine plays and shows. Seat 0 until the lobby assigns seats.
pub const LOCAL: PlayerId = PlayerId(0);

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
        Faction::Orc => ([96, 150, 64, 255], [40, 60, 24, 255]),
        Faction::Human => ([70, 120, 214, 255], [24, 40, 90, 255]),
    }
}

pub fn present(read: &Read, present: &mut Present, _: &Settings) {
    present.global(|out| {
        let terrain = out.resource::<Terrain>(read);
        let (w, h) = (f32::from(terrain.width), f32::from(terrain.height));
        out.instance("ground")
            .look(Shape::rounded_box(Vec2::new(w / 2.0, h / 2.0), 0.0, GRASS).layer(L_GROUND))
            .look(place(w / 2.0, -h / 2.0));
        for (i, tile) in terrain.tiles.iter().enumerate() {
            let t = TilePos::new(
                (i % terrain.width as usize) as i16,
                (i / terrain.width as usize) as i16,
            );
            let (x, y) = tile_centre(t);
            let key = i as u32 * 2;
            let (base, detail) = match tile.kind {
                TileKind::Grass => continue,
                TileKind::Forest => (FOREST, Some(Shape::circle(0.36, CANOPY))),
                TileKind::GoldMine => (MINE, Some(Shape::circle(0.22, GOLD))),
                TileKind::Water => (WATER, None),
                TileKind::Rock => (ROCK, None),
            };
            out.instance(&key)
                .look(Shape::rounded_box(Vec2::splat(0.5), 0.0, base).layer(L_TERRAIN))
                .look(place(x, y));
            if let Some(detail) = detail {
                out.instance(&(key + 1))
                    .look(detail.layer(L_DETAIL))
                    .look(place(x, y));
            }
        }
    });
    present.each::<Building>(read, |_, building, out| {
        let terrain = out.resource::<Terrain>(read);
        let fog = out.resource::<Fog>(read);
        let players = out.resource::<Players>(read);
        let rect = building.rect();
        let seen = (rect.y..rect.y + rect.h)
            .flat_map(|y| (rect.x..rect.x + rect.w).map(move |x| TilePos::new(x, y)))
            .any(|t| fog.get(&terrain, LOCAL, t) != FogState::Unexplored);
        if !seen {
            return;
        }
        let (body, trim) = faction_colour(players.seats[building.owner.index()].faction);
        let (x, y) = world(building.centre());
        let half = f32::from(rect.w) / 2.0 - 0.08;
        out.instance("wall")
            .look(Shape::rounded_box(Vec2::splat(half), 0.12, trim).layer(L_BUILDING))
            .look(place(x, y));
        out.instance("roof")
            .look(Shape::rounded_box(Vec2::splat(half - 0.3), 0.2, body).layer(L_BUILDING + 1))
            .look(place(x, y));
        out.instance("door")
            .look(
                Shape::rounded_box(Vec2::new(0.25, 0.3), 0.08, [30, 20, 12, 255])
                    .layer(L_BUILDING + 2),
            )
            .look(place(x, y - half + 0.3));
        out.instance("name")
            .look(
                Text::new("HALL", 0.4, INK)
                    .alignment(Alignment::Center)
                    .layer(L_BUILDING + 3),
            )
            .look(place(x, y + 0.1));
    });
    present.each::<Unit>(read, |_, unit, out| {
        let terrain = out.resource::<Terrain>(read);
        let fog = out.resource::<Fog>(read);
        let players = out.resource::<Players>(read);
        if unit.owner != LOCAL && fog.get(&terrain, LOCAL, unit.tile()) != FogState::Visible {
            return;
        }
        let (fill, edge) = faction_colour(players.seats[unit.owner.index()].faction);
        let (x, y) = world(unit.at);
        out.instance("body")
            .look(Shape::circle(0.28, fill).outline(0.05, edge).layer(L_UNIT))
            .look(place(x, y));
        let carried = match unit.cargo {
            Cargo::Empty => None,
            Cargo::Gold => Some(GOLD),
            Cargo::Lumber => Some(LUMBER),
        };
        if let Some(colour) = carried {
            out.instance("cargo")
                .look(
                    Shape::rounded_box(Vec2::splat(0.12), 0.03, colour)
                        .outline(0.03, [20, 16, 8, 255])
                        .layer(L_UNIT + 1),
                )
                .look(place(x + 0.2, y + 0.18));
        }
        if !unit.selected {
            return;
        }
        out.instance("ring")
            .look(Shape::ring(0.4, 0.05, SELECTED).layer(L_MARK))
            .look(place(x, y));
        let full = 0.6;
        let left = full * f32::from(unit.hp) / f32::from(unit.kind.hp().max(1));
        out.instance("hp-back")
            .look(
                Shape::rounded_box(Vec2::new(full / 2.0, 0.05), 0.0, [60, 14, 14, 255])
                    .layer(L_MARK),
            )
            .look(place(x, y + 0.5));
        out.instance("hp")
            .look(Shape::rounded_box(Vec2::new(left / 2.0, 0.05), 0.0, SELECTED).layer(L_MARK + 1))
            .look(place(x - (full - left) / 2.0, y + 0.5));
        let target = match unit.task {
            Task::Move { goal } => Some(goal),
            Task::Harvest { target } => Some(target),
            Task::Return { .. } | Task::Idle => None,
        };
        if let Some(t) = target {
            let (tx, ty) = tile_centre(t);
            out.instance("target")
                .look(
                    Shape::ring(0.3, 0.04, [255, 255, 255, 170])
                        .blend(Blend::Alpha)
                        .layer(L_MARK),
                )
                .look(place(tx, ty));
        }
    });
}

/// The camera over the local seat's view, then the fog and HUD over it.
pub fn view(read: &Read, view: &mut ViewTick) {
    let size = view.size_points();
    let layout = Layout::new(size.width.round() as i32, size.height.round() as i32);
    let control = read.resource::<Controls>().seats[LOCAL.index()];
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
    fog(read, view, &layout, at);
    hud(read, view, &layout, control, at);
}

fn fog(read: &Read, view: &mut ViewTick, layout: &Layout, at: impl Fn(f32, f32) -> (f32, f32)) {
    let terrain = read.resource::<Terrain>();
    let fog = read.resource::<Fog>();
    // Only the tiles on screen, a tile of margin around them.
    let (x0, y0) = at(0.0, 0.0);
    let (x1, y1) = at(layout.width as f32, layout.height as f32);
    let cols =
        (x0.floor() as i32 - 1).max(0)..=(x1.ceil() as i32).min(i32::from(terrain.width) - 1);
    let rows = ((-y0).floor() as i32 - 1).max(0)
        ..=((-y1).ceil() as i32).min(i32::from(terrain.height) - 1);
    for ty in rows {
        for tx in cols.clone() {
            let t = TilePos::new(tx as i16, ty as i16);
            let shade = match fog.get(&terrain, LOCAL, t) {
                FogState::Visible => continue,
                FogState::Explored => [0, 0, 0, 130],
                FogState::Unexplored => [0, 0, 0, 255],
            };
            let (x, y) = tile_centre(t);
            view.instance(&(ty as u32 * 1024 + tx as u32))
                .look(
                    Shape::rounded_box(Vec2::splat(0.5), 0.0, shade)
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
    control: crate::controls::Control,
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

    let seat = read.resource::<Players>().seats[LOCAL.index()];
    let (used, cap) = sim::food(read, LOCAL);
    let line = format!(
        "GOLD {}  LUMBER {}  FOOD {}/{}",
        seat.gold, seat.lumber, used, cap
    );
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

    let narrow = layout.buttons[0].w < 70;
    for (i, b) in layout.buttons.iter().enumerate() {
        let armed = matches!(
            (b.id, control.armed),
            (ButtonId::Move, Armed::Move) | (ButtonId::Harvest, Armed::Harvest)
        );
        let held =
            matches!(b.id, ButtonId::Pan(x, y) if [x, y] == control.pan && control.pan != [0, 0]);
        let fill = if armed || held { ARMED } else { BUTTON };
        let (x, y, bw, bh) = (b.x as f32, b.y as f32, b.w as f32, b.h as f32);
        panel(view, &format!("button{i}"), x, y, bw, bh, fill, L_HUD + 1);
        let label = match (narrow, b.id) {
            (true, ButtonId::Harvest) => "HARV",
            (true, ButtonId::Return) => "BACK",
            _ => b.label,
        };
        let size = (bh * 0.4).min(bw * 0.9 / (label.len() as f32 * 0.75));
        text(
            view,
            &format!("label{i}"),
            label,
            x + bw / 2.0,
            y + bh / 2.0 + size * 0.4,
            size,
            Alignment::Center,
        );
    }

    let mine: Vec<Unit> = read
        .query::<&Unit>()
        .iter()
        .filter(|(_, u)| u.owner == LOCAL && u.selected)
        .map(|(_, u)| *u)
        .collect();
    let status = match mine.as_slice() {
        [] if control.armed != Armed::None => "TAP A TILE".to_string(),
        [] => String::new(),
        [one] => {
            let doing = match (one.task, one.cargo) {
                (Task::Idle, _) => "IDLE",
                (Task::Move { .. }, _) => "MOVING",
                (Task::Harvest { .. }, _) if one.work > 0 => "HARVESTING",
                (Task::Harvest { .. }, _) => "GOING TO HARVEST",
                (Task::Return { .. }, Cargo::Gold) => "CARRYING GOLD",
                (Task::Return { .. }, _) => "CARRYING LUMBER",
            };
            format!("{}  {}", worker_name(read, one.owner), doing)
        }
        many => format!("{} {}S", many.len(), worker_name(read, LOCAL)),
    };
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

fn worker_name(read: &Read, player: PlayerId) -> &'static str {
    match read.resource::<Players>().seats[player.index()].faction {
        Faction::Orc => "PEON",
        Faction::Human => "PEASANT",
    }
}
