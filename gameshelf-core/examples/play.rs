//! Runs a game headless and reports speed; writes the last frame as a PPM.
//!
//! cargo run --release -p gameshelf-core --example play -- nes game.nes 600 out.ppm
//! cargo run --release -p gameshelf-core --example play -- gb game.gb 600 out.ppm
//! cargo run --release -p gameshelf-core --example play -- path/to/core_libretro.dylib game.gb 600 out.ppm

#![allow(clippy::chunks_exact_to_as_chunks)]

use std::time::Instant;

use gameshelf_core::{EmulatorKind, EmulatorSession, System};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 4 {
        eprintln!("usage: play <nes|gb|core.dylib> <rom> <frames> [out.ppm]");
        std::process::exit(2);
    }
    let kind = match args[1].as_str() {
        "nes" => EmulatorKind::Native {
            system: System::Nes,
        },
        "gb" => EmulatorKind::Native {
            system: System::GameBoyColor,
        },
        core => EmulatorKind::Libretro {
            core_path: core.into(),
            system_dir: std::env::temp_dir()
                .join("gameshelf-system")
                .to_string_lossy()
                .into(),
            options: vec![],
        },
    };
    let frames: u32 = args[3].parse().expect("frames");
    let save = std::env::temp_dir().join("gameshelf-play.srm");
    let session =
        EmulatorSession::open(kind, args[2].clone(), save.to_string_lossy().into()).expect("open");
    let av = session.av_info().unwrap();
    println!("av: {av:?}");
    let start = Instant::now();
    let mut last = None;
    let mut samples = 0usize;
    for i in 0..frames {
        // Press Start now and then, so menus move on.
        let buttons = if i % 120 < 5 { 1 << 3 } else { 0 };
        let frame = session.run_frame(buttons).expect("frame");
        samples += frame.audio.len() / 2;
        last = Some(frame);
    }
    let elapsed = start.elapsed();
    let frame = last.unwrap();
    let colors: std::collections::HashSet<_> = frame
        .rgba
        .chunks_exact(4)
        .map(|p| (p[0], p[1], p[2]))
        .collect();
    println!(
        "{frames} frames in {:.2?} ({:.0} fps), {}x{}, {} colours, {} audio frames ({:.0}/s of game time)",
        elapsed,
        frames as f64 / elapsed.as_secs_f64(),
        frame.width,
        frame.height,
        colors.len(),
        samples,
        samples as f64 / (frames as f64 / av.fps)
    );
    let state = std::env::temp_dir().join("gameshelf-play.state");
    session
        .save_state(state.to_string_lossy().into())
        .expect("save state");
    session
        .load_state(state.to_string_lossy().into())
        .expect("load state");
    println!(
        "state: {} bytes, reloaded",
        std::fs::metadata(&state).unwrap().len()
    );
    if let Some(out) = args.get(4) {
        let mut ppm = format!("P6\n{} {}\n255\n", frame.width, frame.height).into_bytes();
        for p in frame.rgba.chunks_exact(4) {
            ppm.extend_from_slice(&p[..3]);
        }
        std::fs::write(out, ppm).unwrap();
    }
    session.close();
}
