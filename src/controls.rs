//! Raw input to commands. The local seat's pointer (mouse or one finger), keys and
//! on-screen buttons become [`Command`]s; the simulation sees nothing else. The
//! camera and the half-made gesture are saved per seat, so every machine turns
//! the same input into the same commands. Which seat is local is the host's
//! choice (`Args::seat`) and lives here, never in the match.
use crate::sim::{
    self, Building, BuildingKind, Command, PlayerId, TilePos, Unit, UnitKind, MAP_HEIGHT,
    MAP_WIDTH, SUB,
};
use exact_game_core::{Data, Input, Player, PointerPhase, World};

/// The actions the local seat's keys and mouse buttons press.
pub const ACTIONS: [&str; 16] = [
    "pan_left",
    "pan_right",
    "pan_up",
    "pan_down",
    "move",
    "harvest",
    "return",
    "stop",
    "attack",
    "slot1",
    "slot2",
    "slot3",
    "slot4",
    "slot5",
    "cancel",
    "order",
];

/// How far the camera pans in a tick, in sixty-fourths of a tile.
pub const PAN: i32 = 12;
/// How far a pointer moves, in points, before a press becomes a drag.
pub const DRAG_POINTS: i32 = 6;
/// Command slots on the bar, left of the pan pad.
pub const SLOTS: usize = 5;

/// A command button armed by a tap, waiting for the tile it applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Armed {
    #[default]
    None,
    Move,
    Harvest,
    Attack,
    /// The build menu is open on the bar.
    Menu,
    /// A building's ghost follows the pointer until a tap lays it.
    Place {
        kind: BuildingKind,
    },
}

/// A press on the map that has not been released: a tap or, once it moves, a box.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Data)]
pub struct Drag {
    /// Where it started and where it is, in sixty-fourths of a tile.
    pub from: [i32; 2],
    pub to: [i32; 2],
    /// Where it started on screen, in sixty-fourths of a point.
    pub screen: [i32; 2],
    pub moved: bool,
    /// Pressed with the order button (right-click): always a command.
    pub order: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub struct Control {
    /// The point at the centre of the view, in sixty-fourths of a tile.
    pub camera: [i32; 2],
    pub drag: Option<Drag>,
    pub armed: Armed,
    /// An on-screen pan button held down.
    pub pan: [i8; 2],
    /// The map point last under the pointer, for a building's ghost.
    pub hover: [i32; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub struct Controls {
    /// The seat this machine plays and shows.
    pub local: PlayerId,
    pub seats: [Control; PlayerId::COUNT],
}

/// What a button on the command bar does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonId {
    Move,
    Harvest,
    Return,
    Stop,
    Attack,
    Menu,
    Place(BuildingKind),
    Cancel,
    Train(UnitKind),
}

/// What the seat has selected, which decides the bar's buttons.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Context {
    pub workers: bool,
    pub fighters: bool,
    /// A selected building that stands, and whether it is training.
    pub building: Option<BuildingKind>,
}

impl Context {
    pub fn of(units: &[Unit], buildings: &[Building], player: PlayerId) -> Context {
        let mine = units.iter().filter(|u| u.owner == player && u.selected);
        let mut c = Context::default();
        for u in mine {
            c.workers |= u.kind == UnitKind::Worker;
            c.fighters |= u.kind.fights();
        }
        c.building = buildings
            .iter()
            .find(|b| b.owner == player && b.selected && b.built())
            .map(|b| b.kind);
        c
    }

    pub fn of_world(world: &World, player: PlayerId) -> Context {
        let units: Vec<Unit> = sim::units(world).into_iter().map(|(_, u)| u).collect();
        let buildings: Vec<Building> = sim::buildings(world).into_iter().map(|(_, b)| b).collect();
        Context::of(&units, &buildings, player)
    }

    /// The bar's command slots, left to right.
    pub fn slots(self, armed: Armed) -> [Option<ButtonId>; SLOTS] {
        use ButtonId::*;
        if armed == Armed::Menu || matches!(armed, Armed::Place { .. }) {
            return [
                Some(Place(BuildingKind::Farm)),
                Some(Place(BuildingKind::Barracks)),
                Some(Place(BuildingKind::LumberMill)),
                None,
                Some(Cancel),
            ];
        }
        if self.workers {
            return [
                Some(Move),
                Some(Harvest),
                Some(Return),
                Some(Menu),
                Some(Stop),
            ];
        }
        if self.fighters {
            return [Some(Move), Some(Attack), Some(Stop), None, None];
        }
        match self.building {
            Some(BuildingKind::TownHall) => [Some(Train(UnitKind::Worker)), None, None, None, None],
            Some(BuildingKind::Barracks) => [
                Some(Train(UnitKind::Melee)),
                Some(Train(UnitKind::Ranged)),
                None,
                None,
                None,
            ],
            _ => [None; SLOTS],
        }
    }
}

/// A box on screen, in points.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Area {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Area {
    fn contains(self, [x, y]: [i32; 2]) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }
}

/// The screen: a resource bar on top, a command bar below, the map between.
/// Integer points, so the tick and the drawing agree exactly.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layout {
    pub width: i32,
    pub height: i32,
    pub top: i32,
    pub bar: i32,
    /// Points a tile.
    pub scale: i32,
    pub slots: [Area; SLOTS],
    /// The pan pad: left, up, down, right.
    pub pads: [(Area, [i8; 2]); 4],
}

impl Layout {
    pub fn new(width: i32, height: i32) -> Layout {
        let (width, height) = (width.max(64), height.max(64));
        let top = 26;
        let bar = (height / 8).clamp(44, 60);
        let gap = 4;
        let n = SLOTS as i32 + 4;
        let w = ((width - gap * (n + 1)) / n).clamp(20, 96);
        let h = bar - gap * 2;
        let y = height - bar + gap;
        let area = |x| Area { x, y, w, h };
        let slots = std::array::from_fn(|i| area(gap + i as i32 * (w + gap)));
        let dirs = [[-1, 0], [0, -1], [0, 1], [1, 0]];
        let pads = std::array::from_fn(|i| (area(width - (4 - i as i32) * (w + gap)), dirs[i]));
        let field = width.min(height - top - bar);
        Layout {
            width,
            height,
            top,
            bar,
            scale: (field / 11).clamp(20, 56),
            slots,
            pads,
        }
    }

    /// The layout for a view size in sixty-fourths of a point.
    pub fn of(view_size: [u32; 2]) -> Layout {
        let points = |v: u32| (v / 64).min(1 << 14) as i32;
        Layout::new(points(view_size[0]), points(view_size[1]))
    }

    pub fn on_bars(&self, point: [i32; 2]) -> bool {
        point[1] < self.top || point[1] >= self.height - self.bar
    }

    /// The map point under a screen point (sixty-fourths of a point), in
    /// sixty-fourths of a tile.
    pub fn to_world(&self, camera: [i32; 2], screen: [i32; 2]) -> [i32; 2] {
        let half = [self.width * 32, self.height * 32];
        [
            camera[0] + (screen[0] - half[0]) / self.scale,
            camera[1] + (screen[1] - half[1]) / self.scale,
        ]
    }
}

/// Where each seat's camera starts: over its town hall.
pub fn setup(world: &mut World, local: PlayerId) {
    let mut controls = Controls {
        local,
        ..Controls::default()
    };
    for (_, b) in sim::buildings(world) {
        let c = &mut controls.seats[b.owner.index()];
        c.camera = clamp_camera(b.centre());
        c.hover = c.camera;
    }
    world.insert_resource(controls);
}

fn clamp_camera(at: [i32; 2]) -> [i32; 2] {
    [
        at[0].clamp(0, i32::from(MAP_WIDTH) * SUB),
        at[1].clamp(0, i32::from(MAP_HEIGHT) * SUB),
    ]
}

/// What a button does: arm it, open a menu, or give a command now.
fn press(c: &mut Control, id: ButtonId, commands: &mut Vec<Command>) {
    match id {
        ButtonId::Move => c.armed = Armed::Move,
        ButtonId::Harvest => c.armed = Armed::Harvest,
        ButtonId::Attack => c.armed = Armed::Attack,
        ButtonId::Menu => c.armed = Armed::Menu,
        ButtonId::Place(kind) => c.armed = Armed::Place { kind },
        ButtonId::Cancel => c.armed = Armed::None,
        ButtonId::Return => commands.push(Command::ReturnCargo),
        ButtonId::Stop => {
            c.armed = Armed::None;
            commands.push(Command::Stop);
        }
        ButtonId::Train(unit) => commands.push(Command::Train { unit }),
    }
}

/// The commands the local seat's input (device `Player(0)`) makes this tick, in
/// the order it made them.
pub fn read(world: &mut World, input: &Input, player: PlayerId) -> Vec<Command> {
    let keys = input.player(Player(0));
    let was = world.resource::<Controls>().seats[player.index()];
    let mut c = was;
    let mut commands = Vec::new();
    let down = |action| keys.held(action) || keys.pressed(action);
    let slots = Context::of_world(world, player).slots(c.armed);
    for (action, id) in [
        ("move", ButtonId::Move),
        ("harvest", ButtonId::Harvest),
        ("attack", ButtonId::Attack),
        ("return", ButtonId::Return),
        ("stop", ButtonId::Stop),
        ("cancel", ButtonId::Cancel),
    ] {
        if keys.pressed(action) {
            press(&mut c, id, &mut commands);
        }
    }
    for (i, action) in ["slot1", "slot2", "slot3", "slot4", "slot5"]
        .iter()
        .enumerate()
    {
        if let (true, Some(id)) = (keys.pressed(action), slots[i]) {
            press(&mut c, id, &mut commands);
        }
    }
    let order = down("order");
    for pointer in keys.pointers() {
        let layout = Layout::of(pointer.view_size);
        let screen = pointer.position;
        let point = [screen[0] / 64, screen[1] / 64];
        let world_at = layout.to_world(c.camera, screen);
        if !layout.on_bars(point) {
            c.hover = world_at;
        }
        match pointer.phase {
            PointerPhase::Down => {
                c.drag = None;
                c.pan = [0, 0];
                let slot = layout.slots.iter().position(|a| a.contains(point));
                let pad = layout.pads.iter().find(|(a, _)| a.contains(point));
                if let Some(id) = slot.and_then(|i| slots[i]) {
                    press(&mut c, id, &mut commands);
                } else if let Some((_, dir)) = pad {
                    c.pan = *dir;
                } else if !layout.on_bars(point) {
                    c.drag = Some(Drag {
                        from: world_at,
                        to: world_at,
                        screen,
                        moved: false,
                        order,
                    });
                }
            }
            PointerPhase::Move => {
                if let Some(drag) = c.drag.as_mut() {
                    drag.to = world_at;
                    let far = DRAG_POINTS * 64;
                    let (dx, dy) = (screen[0] - drag.screen[0], screen[1] - drag.screen[1]);
                    drag.moved |= dx.abs() > far || dy.abs() > far;
                }
            }
            PointerPhase::Up => {
                c.pan = [0, 0];
                if let Some(mut drag) = c.drag.take() {
                    drag.to = world_at;
                    let placing = matches!(c.armed, Armed::Place { .. });
                    if drag.moved && !drag.order && !placing {
                        commands.push(Command::Select {
                            start: drag.from,
                            end: drag.to,
                        });
                    } else {
                        commands.push(tap(world, player, &mut c, drag));
                    }
                }
            }
            PointerPhase::Cancel => {
                c.pan = [0, 0];
                c.drag = None;
            }
        }
    }
    let pan = [
        i32::from(c.pan[0]) + i32::from(down("pan_right")) - i32::from(down("pan_left")),
        i32::from(c.pan[1]) + i32::from(down("pan_down")) - i32::from(down("pan_up")),
    ];
    c.camera = clamp_camera([c.camera[0] + pan[0] * PAN, c.camera[1] + pan[1] * PAN]);
    if c != was {
        world.resource_mut::<Controls>().seats[player.index()] = c;
    }
    commands
}

/// A press released where it began: a command where one is meant, else a selection.
fn tap(world: &World, player: PlayerId, c: &mut Control, drag: Drag) -> Command {
    let tile = TilePos::containing(drag.to);
    match std::mem::take(&mut c.armed) {
        Armed::Move => return Command::MoveTo { tile },
        Armed::Harvest => return Command::Harvest { tile },
        Armed::Attack => return Command::Attack { tile },
        Armed::Place { kind } => {
            return Command::Build {
                kind,
                tile: sim::origin_at(kind, tile),
            }
        }
        Armed::None | Armed::Menu => {}
    }
    let own_unit = sim::unit_at(world, player, drag.to).is_some();
    if drag.order || (!own_unit && sim::has_selection(world, player)) {
        Command::Smart { tile }
    } else {
        Command::Select {
            start: drag.to,
            end: drag.to,
        }
    }
}
