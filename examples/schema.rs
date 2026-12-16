//! The shapes the page build reads: the game's arguments, input and names, the
//! seed `page.mjs` states, and the bridge's messages: `zz.order` in from the relay
//! and `zz.seat` after a loaded save, `zz.order` and `zz.hash` out to it.
use exact_game_core::data::Shape;
use exact_game_core::Data;
use zugzug::controls::ACTIONS;
use zugzug::sim::{Order, HASH_TOPIC, ORDER_TOPIC, SEAT_TOPIC};
use zugzug::{HashCheck, TheGame, SEED};

/// A shape as the page's wire module reads it, sequences and strings capped.
fn shape(s: &Shape) -> String {
    let fields = |fields: &[exact_game_core::data::Field]| {
        fields
            .iter()
            .map(|f| format!("[{:?},{}]", f.name, shape(&f.shape)))
            .collect::<Vec<_>>()
            .join(",")
    };
    match s {
        Shape::Record(r) => format!("{{record:[{}]}}", fields(&r.fields)),
        Shape::Enum(e) => {
            let variants: Vec<String> = e
                .variants
                .iter()
                .map(|v| format!("[{}, {:?}, [{}]]", v.tag, v.name, fields(&v.fields)))
                .collect();
            format!("{{variants:[{}]}}", variants.join(","))
        }
        Shape::Array(item, n) => format!("{{array:[{n},{}]}}", shape(item)),
        Shape::Option(item) => format!("{{option:{}}}", shape(item)),
        Shape::Seq(item, cap) => {
            let max = if cap.0 == u32::MAX { 256 } else { cap.0 };
            format!("{{seq:{},max:{max}}}", shape(item))
        }
        Shape::Str(cap) => format!("{{str:{}}}", if cap.0 == u32::MAX { 4096 } else { cap.0 }),
        other => format!("'{other:?}'"),
    }
}

fn main() {
    let order = format!("{ORDER_TOPIC:?}:{}", shape(&Order::shape()));
    let hash = format!("{HASH_TOPIC:?}:{}", shape(&HashCheck::shape()));
    println!("export const publications = {{}};");
    let seat = format!("{SEAT_TOPIC:?}:{}", shape(&u8::shape()));
    println!("export const messagesIn = {{{order},{seat}}};");
    println!("export const messagesOut = {{{order},{hash}}};");
    println!(
        "export const bridgeWire = {};",
        shape(&Vec::<exact_game_web::HostRecord>::shape())
    );
    println!("export const actions = {ACTIONS:?};");
    exact_game_web::schema::print::<TheGame>(SEED);
}
