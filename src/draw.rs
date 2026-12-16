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

pub fn present(read: &Read, present: &mut Present, _: &Settings) {
    let local = read.resource::<Controls>().local;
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
        let (body, trim) = if built {
            (body, trim)
        } else {
            ([120, 100, 70, 255], [70, 56, 36, 255])
        };
        out.instance("wall")
            .look(Shape::rounded_box(Vec2::splat(half), 0.12, trim).layer(L_BUILDING))
            .look(place(x, y));
        out.instance("roof")
            .look(Shape::rounded_box(Vec2::splat(half - 0.25), 0.2, body).layer(L_BUILDING + 1))
            .look(place(x, y));
        let name = building_name(building.kind, false);
        let size = (0.4_f32).min(f32::from(rect.w) * 1.6 / name.len() as f32);
        out.instance("name")
            .look(
                Text::new(name, size, INK)
                    .alignment(Alignment::Center)
                    .layer(L_BUILDING + 3),
            )
            .look(place(x, y + 0.1));
        if building.shot > 0 {
            let (tx, ty) = world(building.aim);
            let done = 1.0 - f32::from(building.shot) / f32::from(SHOT_TICKS);
            out.instance("shot")
                .look(
                    Shape::circle(0.1, [255, 200, 120, 255])
                        .blend(Blend::Alpha)
                        .layer(L_MARK + 2),
                )
                .look(place(x + (tx - x) * done, y + (ty - y) * done));
        }
        if selected {
            out.instance("ring")
                .look(
                    Shape::rounded_box(Vec2::splat(half + 0.06), 0.12, [0, 0, 0, 0])
                        .outline(0.06, SELECTED)
                        .blend(Blend::Alpha)
                        .layer(L_MARK),
                )
                .look(place(x, y));
        }
        let hurt = building.hp < building.kind.hp();
        let bars = [
            (hurt || selected).then(|| {
                (
                    f32::from(building.hp) / f32::from(building.kind.hp()),
                    SELECTED,
                )
            }),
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
        let (fill, edge) = faction_colour(players.seats[unit.owner.index()].faction);
        let (x, y) = world(unit.at);
        let shape = match unit.kind {
            UnitKind::Worker => Shape::circle(0.26, fill),
            UnitKind::Melee => Shape::rounded_box(Vec2::splat(0.3), 0.08, fill),
            UnitKind::Ranged => Shape::circle(0.3, fill),
        };
        out.instance("body")
            .look(shape.outline(0.06, edge).layer(L_UNIT))
            .look(place(x, y));
        let badge = match unit.kind {
            UnitKind::Worker => None,
            UnitKind::Melee => Some(Shape::rounded_box(Vec2::new(0.06, 0.2), 0.02, INK)),
            UnitKind::Ranged => Some(Shape::ring(0.14, 0.05, INK)),
        };
        if let Some(badge) = badge {
            out.instance("badge")
                .look(badge.layer(L_UNIT + 1))
                .look(place(x, y));
        }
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
        if unit.shot > 0 {
            let (tx, ty) = world(unit.aim);
            let done = 1.0 - f32::from(unit.shot) / f32::from(SHOT_TICKS);
            let (px, py, r, colour) = if unit.kind == UnitKind::Ranged {
                (
                    x + (tx - x) * done,
                    y + (ty - y) * done,
                    0.08,
                    [255, 236, 160, 255],
                )
            } else {
                (tx, ty, 0.18 * (1.0 - done) + 0.05, [255, 120, 80, 220])
            };
            out.instance("shot")
                .look(
                    Shape::circle(r, colour)
                        .blend(Blend::Alpha)
                        .layer(L_MARK + 2),
                )
                .look(place(px, py));
        }
        let hurt = unit.hp < unit.kind.hp();
        if hurt || selected {
            let done = f32::from(unit.hp) / f32::from(unit.kind.hp().max(1));
            meter(out, 0, x, y + 0.5, 0.6, done, SELECTED);
        }
        if !selected {
            return;
        }
        out.instance("ring")
            .look(Shape::ring(0.4, 0.05, SELECTED).layer(L_MARK))
            .look(place(x, y));
        let target = match unit.task {
            Task::Move { goal } | Task::AttackMove { goal } => Some(goal),
            Task::Harvest { target } => Some(target),
            _ => None,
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
    let buildings: Vec<Building> = read.query::<&Building>().iter().map(|(_, b)| *b).collect();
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
    for ty in rows {
        for tx in cols.clone() {
            let t = TilePos::new(tx as i16, ty as i16);
            let shade = match fog.get(&terrain, local, t) {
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

    let players = *read.resource::<Players>();
    let seat = players.seats[local.index()];
    let units: Vec<(Entity, Unit)> = read.query::<&Unit>().iter().map(|(e, u)| (e, *u)).collect();
    let buildings: Vec<(Entity, Building)> = read
        .query::<&Building>()
        .iter()
        .map(|(e, b)| (e, *b))
        .collect();
    let plain_units: Vec<Unit> = units.iter().map(|(_, u)| *u).collect();
    let plain_buildings: Vec<Building> = buildings.iter().map(|(_, b)| *b).collect();
    let (used, cap) = sim::food(&plain_units, &plain_buildings, local);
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
                    Shape::rounded_box(Vec2::new(bw / 2.0 / s, bh / 2.0 / s), 0.0, fill)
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
    }
}
