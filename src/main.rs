//! The game in a window: `cargo run`. `cargo run -- --held --ticks 60 --hash` runs
//! it with no window and prints the hash it ran to.
#![forbid(unsafe_code)]

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    use exact_game_native::{run, Options, Start};
    use exact_game_web::WebGame;
    use zugzug::{bindings, Args, TheGame, IDENTITY, SEED};

    let args = Args {
        ai: zugzug::sim::ai::NORMAL,
        ..Args::default()
    };
    let start = Start::new(IDENTITY, args)
        .seed(SEED)
        .producers(<TheGame as WebGame>::producers);
    run::<TheGame>(Options {
        title: "Zugzug",
        start,
        bindings: Some(bindings()),
        size: [960.0, 600.0],
    })
}

#[cfg(target_arch = "wasm32")]
fn main() {}
