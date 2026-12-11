//! Raw input to commands. Each seat's pointer (mouse or one finger), keys and
//! on-screen buttons become [`Command`]s; the simulation sees nothing else. The
//! camera and the half-made gesture are saved per seat, so every machine turns
//! the same input into the same commands.
use crate::sim::{self, Command, PlayerId, TilePos, MAP_HEIGHT, MAP_WIDTH, SUB};
use exact_game_core::{Data, Input, Player, PointerPhase, World};

/// The actions a seat's keys and mouse buttons press.
pub const ACTIONS: [&str; 9] = [
    "pan_left",
    "pan_right",
    "pan_up",
    "pan_down",
    "move",
    "harvest",
    "return",
    "stop",
    "order",
];

/// How far the camera pans in a tick, in sixty-fourths of a tile.
pub const PAN: i32 = 12;
/// How far a pointer moves, in points, before a press becomes a drag.
pub const DRAG_POINTS: i32 = 6;

/// A command button armed by a tap, waiting for the tile it applies to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub enum Armed {
    #[default]
    None,
    Move,
    Harvest,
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Data)]
pub struct Controls {
    pub seats: [Control; PlayerId::COUNT],
}

/// What a button on the command bar does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ButtonId {
    Move,
    Harvest,
    Return,
    Stop,
    Pan(i8, i8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Button {
    pub id: ButtonId,
    pub label: &'static str,
    /// Top-left corner and size, in points.
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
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
    pub buttons: [Button; 8],
}

impl Layout {
    pub fn new(width: i32, height: i32) -> Layout {
        let (width, height) = (width.max(64), height.max(64));
        let top = 26;
        let bar = (height / 8).clamp(44, 60);
        let gap = 4;
        let w = ((width - gap * 9) / 8).clamp(20, 96);
        let h = bar - gap * 2;
        let y = height - bar + gap;
        let ids = [
            (ButtonId::Move, "MOVE"),
            (ButtonId::Harvest, "HARVEST"),
            (ButtonId::Return, "RETURN"),
            (ButtonId::Stop, "STOP"),
            (ButtonId::Pan(-1, 0), "<"),
            (ButtonId::Pan(0, -1), "^"),
            (ButtonId::Pan(0, 1), "v"),
            (ButtonId::Pan(1, 0), ">"),
        ];
        let buttons = std::array::from_fn(|i| {
            let (id, label) = ids[i];
            // Commands from the left edge, the pan pad from the right.
            let x = if i < 4 {
                gap + i as i32 * (w + gap)
            } else {
                width - (8 - i as i32) * (w + gap)
            };
            Button {
                id,
                label,
                x,
                y,
                w,
                h,
            }
        });
        let field = width.min(height - top - bar);
        Layout {
            width,
            height,
            top,
            bar,
            scale: (field / 11).clamp(20, 56),
            buttons,
        }
    }

    /// The layout for a view size in sixty-fourths of a point.
    pub fn of(view_size: [u32; 2]) -> Layout {
        let points = |v: u32| (v / 64).min(1 << 14) as i32;
        Layout::new(points(view_size[0]), points(view_size[1]))
    }

    pub fn button_at(&self, point: [i32; 2]) -> Option<ButtonId> {
        let [x, y] = point;
        self.buttons
            .iter()
            .find(|b| x >= b.x && y >= b.y && x < b.x + b.w && y < b.y + b.h)
            .map(|b| b.id)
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
pub fn setup(world: &mut World) {
    let mut controls = Controls::default();
    let halls: Vec<(PlayerId, [i32; 2])> = world
        .query::<&sim::Building>()
        .iter()
        .map(|(_, b)| (b.owner, b.centre()))
        .collect();
    for (player, centre) in halls {
        controls.seats[player.index()].camera = clamp_camera(centre);
    }
    world.insert_resource(controls);
}

fn clamp_camera(at: [i32; 2]) -> [i32; 2] {
    [
        at[0].clamp(0, i32::from(MAP_WIDTH) * SUB),
        at[1].clamp(0, i32::from(MAP_HEIGHT) * SUB),
    ]
}

/// The commands a seat's input makes this tick, in the order it made them.
pub fn read(world: &mut World, input: &Input, player: PlayerId) -> Vec<Command> {
    let keys = input.player(Player(player.0));
    let was = world.resource::<Controls>().seats[player.index()];
    let mut c = was;
    let mut commands = Vec::new();
    let down = |action| keys.held(action) || keys.pressed(action);
    if keys.pressed("move") {
        c.armed = Armed::Move;
    }
    if keys.pressed("harvest") {
        c.armed = Armed::Harvest;
    }
    if keys.pressed("return") {
        commands.push(Command::ReturnCargo);
    }
    if keys.pressed("stop") {
        c.armed = Armed::None;
        commands.push(Command::Stop);
    }
    let order = down("order");
    for pointer in keys.pointers() {
        let layout = Layout::of(pointer.view_size);
        let screen = pointer.position;
        let point = [screen[0] / 64, screen[1] / 64];
        let world_at = layout.to_world(c.camera, screen);
        match pointer.phase {
            PointerPhase::Down => {
                c.drag = None;
                c.pan = [0, 0];
                match layout.button_at(point) {
                    Some(ButtonId::Move) => c.armed = Armed::Move,
                    Some(ButtonId::Harvest) => c.armed = Armed::Harvest,
                    Some(ButtonId::Return) => commands.push(Command::ReturnCargo),
                    Some(ButtonId::Stop) => {
                        c.armed = Armed::None;
                        commands.push(Command::Stop);
                    }
                    Some(ButtonId::Pan(x, y)) => c.pan = [x, y],
                    None if layout.on_bars(point) => {}
                    None => {
                        c.drag = Some(Drag {
                            from: world_at,
                            to: world_at,
                            screen,
                            moved: false,
                            order,
                        })
                    }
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
                    if drag.moved && !drag.order {
                        commands.push(Command::Select {
                            from: drag.from,
                            to: drag.to,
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
    let armed = std::mem::take(&mut c.armed);
    match armed {
        Armed::Move => return Command::MoveTo { tile },
        Armed::Harvest => return Command::Harvest { tile },
        Armed::None => {}
    }
    let own_unit = sim::unit_at(world, player, drag.to).is_some();
    if drag.order || (!own_unit && sim::has_selection(world, player)) {
        Command::Smart { tile }
    } else {
        Command::Select {
            from: drag.to,
            to: drag.to,
        }
    }
}
