mod board_ui;
mod builtin_rom;
mod buzzer;
mod cassette;
mod gate_array;
mod keyboard;
mod machine;
mod palette;
mod tape_ui;

use crate::board_ui::{BoardAction, BoardLayout, BoardUi};
use crate::cassette::{TapeFormat, TransportState};
use crate::gate_array::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::keyboard::sdl_keycode_to_mo5_scancode;
use crate::machine::{Mo5Machine, CYCLES_PER_FRAME};
use crate::tape_ui::{
    ScopeMode, TapeButton, TapeChip, TapeUi, UiLayout, TAPE_COLLAPSED_WIDTH, TAPE_PANEL_WIDTH,
};

use sdl2::audio::AudioSpecDesired;
use sdl2::event::{Event, WindowEvent};
use sdl2::keyboard::Keycode;
use sdl2::mouse::MouseButton;
use sdl2::pixels::PixelFormatEnum;
use sdl2::rect::Rect;
use sdl2::render::BlendMode;
use sdl2::video::FullscreenType;

use std::env;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process;
use std::thread;
use std::time::{Duration, Instant};

struct CliArgs {
    rom_path: Option<PathBuf>,
    cart_path: Option<PathBuf>,
    k7_path: Option<PathBuf>,
    k7_out_path: PathBuf,
    no_tape_ui: bool,
    tape_collapsed: bool,
    board: bool,
    export_kicad: Option<PathBuf>,
    headless: bool,
    frames: Option<u64>,
    dump_ppm: Option<PathBuf>,
    vcd_path: Option<PathBuf>,
    scale: u32,
    no_audio: bool,
}

fn print_help() {
    println!("caemu-mo5 — Cycle-accurate Thomson MO5 emulator");
    println!();
    println!("USAGE:");
    println!("    caemu-mo5 [OPTIONS]");
    println!();
    println!("OPTIONS:");
    println!("    --rom <PATH>       Load external 4KB or 16KB MO5 system ROM");
    println!("    --cart <PATH>      Load optional MEMO5 cartridge ROM ($B000-$EFFF)");
    println!("    --k7 <PATH>        Load MO5 .k7/.k5/.wav cassette tape image (auto-PLAY)");
    println!("    --wav <PATH>       Load PCM .wav cassette tape image (auto-PLAY)");
    println!("    --k7-out <PATH>    Output path when saving recorded tapes (default: recorded.k7)");
    println!("    --no-tape-ui       Hide interactive cassette deck panel in GUI");
    println!("    --tape-collapsed   Start GUI with cassette deck collapsed to a slim rail (F2)");
    println!("    --board            Start GUI in live interactive motherboard visualizer view");
    println!("    --export-kicad <D> Export KiCad 8 project (.kicad_pro, .kicad_sch, .net) to <D>");
    println!("    --headless         Run without SDL2 GUI window");
    println!("    --frames <N>       Stop after N frames (default: 10 in headless)");
    println!("    --dump-ppm <PATH>  Write final 352x232 framebuffer to PPM file");
    println!("    --vcd <PATH>       Write VCD waveform log to file");
    println!("    --scale <N>        GUI window integer scale factor (default: 3)");
    println!("    --no-audio         Disable SDL2 buzzer audio");
    println!("    -h, --help         Show this help message");
}

fn parse_args() -> CliArgs {
    let mut args = CliArgs {
        rom_path: None,
        cart_path: None,
        k7_path: None,
        k7_out_path: PathBuf::from("recorded.k7"),
        no_tape_ui: false,
        tape_collapsed: false,
        board: false,
        export_kicad: None,
        headless: false,
        frames: None,
        dump_ppm: None,
        vcd_path: None,
        scale: 3,
        no_audio: false,
    };

    let mut it = env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "-h" | "--help" => {
                print_help();
                process::exit(0);
            }
            "--headless" => args.headless = true,
            "--no-audio" => args.no_audio = true,
            "--no-tape-ui" => args.no_tape_ui = true,
            "--tape-collapsed" => args.tape_collapsed = true,
            "--board" => args.board = true,
            "--export-kicad" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--export-kicad requires a directory path");
                    process::exit(2);
                });
                args.export_kicad = Some(PathBuf::from(v));
            }
            "--rom" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--rom requires a path");
                    process::exit(2);
                });
                args.rom_path = Some(PathBuf::from(v));
            }
            "--cart" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--cart requires a path");
                    process::exit(2);
                });
                args.cart_path = Some(PathBuf::from(v));
            }
            "--k7" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--k7 requires a path");
                    process::exit(2);
                });
                args.k7_path = Some(PathBuf::from(v));
            }
            "--wav" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--wav requires a path");
                    process::exit(2);
                });
                args.k7_path = Some(PathBuf::from(v));
            }
            "--k7-out" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--k7-out requires a path");
                    process::exit(2);
                });
                args.k7_out_path = PathBuf::from(v);
            }
            "--frames" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--frames requires a count");
                    process::exit(2);
                });
                args.frames = Some(v.parse().unwrap_or_else(|_| {
                    eprintln!("Invalid --frames value: {}", v);
                    process::exit(2);
                }));
            }
            "--dump-ppm" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--dump-ppm requires a path");
                    process::exit(2);
                });
                args.dump_ppm = Some(PathBuf::from(v));
            }
            "--vcd" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--vcd requires a path");
                    process::exit(2);
                });
                args.vcd_path = Some(PathBuf::from(v));
            }
            "--scale" => {
                let v = it.next().unwrap_or_else(|| {
                    eprintln!("--scale requires an integer");
                    process::exit(2);
                });
                args.scale = v.parse::<u32>().unwrap_or(3).max(1);
            }
            other => {
                eprintln!("Unknown argument: {}", other);
                print_help();
                process::exit(2);
            }
        }
    }
    args
}

fn load_tape_file_into_machine(machine: &mut Mo5Machine, path: &Path, auto_play: bool) -> Result<String, String> {
    let data = fs::read(path).map_err(|e| format!("Failed to read tape {}: {}", path.display(), e))?;
    let name = path
        .file_name()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string());
    machine.load_tape(&data, name.clone())?;
    if auto_play {
        machine.cassette.borrow_mut().state.press_play();
    }
    Ok(name)
}

fn run_headless(machine: &mut Mo5Machine, args: &CliArgs) {
    let target_frames = args.frames.unwrap_or(10);
    let start = Instant::now();
    for _ in 0..target_frames {
        machine.step_frame();
        let _ = machine.take_audio_samples();
    }
    let elapsed = start.elapsed().as_secs_f64();
    let cycles = machine.total_cycles();
    let fps = if elapsed > 0.0 {
        (target_frames as f64) / elapsed
    } else {
        0.0
    };
    let mhz = if elapsed > 0.0 {
        (cycles as f64) / (elapsed * 1_000_000.0)
    } else {
        0.0
    };
    println!(
        "Executed {} frames ({} E-cycles) in {:.3}s ({:.1} FPS, {:.2} MHz)",
        target_frames, cycles, elapsed, fps, mhz
    );

    if let Some(ppm_path) = &args.dump_ppm {
        if let Err(e) = machine.write_ppm(ppm_path) {
            eprintln!("Failed to write PPM {:?}: {}", ppm_path, e);
            process::exit(1);
        }
        println!("Wrote framebuffer to {}", ppm_path.display());
    }
}

struct EventLoopState {
    dragging_seek: bool,
    tape_collapsed: bool,
    board_view: bool,
    sim_paused: bool,
    step_cycles_req: usize,
}

fn toggle_tape_collapsed(loop_state: &mut EventLoopState, tape_ui: &mut Option<TapeUi<'_>>) {
    let Some(ui) = tape_ui else {
        return;
    };
    loop_state.tape_collapsed = !loop_state.tape_collapsed;
    loop_state.dragging_seek = false;
    ui.hover_btn = None;
    ui.hover_chip = None;
    ui.hover_toggle = false;
    if !loop_state.tape_collapsed {
        ui.set_banner("CASSETTE DECK EXPANDED");
    }
}

fn toggle_board_view(
    machine: &mut Mo5Machine,
    state: &mut EventLoopState,
    tape_ui: &mut Option<TapeUi<'_>>,
) {
    state.board_view = !state.board_view;
    machine.board.set_track_activity(state.board_view);
    if !state.board_view {
        state.sim_paused = false;
    }
    if let Some(ui) = tape_ui {
        ui.set_banner(if state.board_view {
            "BOARD VIEW: CLICK ANY IC TO INSPECT"
        } else {
            "DISPLAY VIEW"
        });
    }
}

fn handle_tape_button(btn: TapeButton, machine: &mut Mo5Machine, tape_ui: &mut Option<TapeUi<'_>>) {
    let mut cas_ref = machine.cassette.borrow_mut();
    let cas = &mut cas_ref.state;
    match btn {
        TapeButton::Rec => {
            cas.press_rec();
            if let Some(ui) = tape_ui {
                ui.set_banner("REC ENGAGED (WAITING FOR CA2 MOTOR)");
            }
        }
        TapeButton::Play => {
            if !cas.loaded {
                if let Some(ui) = tape_ui {
                    ui.set_banner("NO TAPE LOADED - DROP .K7 ON WINDOW");
                }
            } else {
                cas.press_play();
                if let Some(ui) = tape_ui {
                    ui.set_banner("PLAY ENGAGED (READY FOR LOAD / RUN)");
                }
            }
        }
        TapeButton::Rew => {
            cas.press_rew();
            if let Some(ui) = tape_ui {
                ui.set_banner(if cas.transport == TransportState::Rewinding {
                    "REWINDING TAPE"
                } else {
                    "STOPPED"
                });
            }
        }
        TapeButton::Ff => {
            cas.press_ff();
            if let Some(ui) = tape_ui {
                ui.set_banner(if cas.transport == TransportState::FastForwarding {
                    "FAST-FORWARDING TAPE"
                } else {
                    "STOPPED"
                });
            }
        }
        TapeButton::StopEject => {
            let was_stopped = cas.transport == TransportState::Stopped;
            let was_loaded = cas.loaded;
            cas.press_stop_eject();
            if let Some(ui) = tape_ui {
                if !was_loaded {
                    ui.set_banner("INSERTED BLANK CASSETTE FOR RECORDING");
                } else if was_stopped {
                    ui.set_banner("TAPE EJECTED");
                } else {
                    ui.set_banner("STOPPED");
                }
            }
        }
        TapeButton::Pause => {
            cas.toggle_pause();
            if let Some(ui) = tape_ui {
                ui.set_banner(if cas.paused { "PAUSED" } else { "RESUMED" });
            }
        }
    }
}

fn handle_tape_chip(
    chip: TapeChip,
    machine: &mut Mo5Machine,
    tape_ui: &mut Option<TapeUi<'_>>,
    loop_state: &mut EventLoopState,
    k7_out_path: &Path,
) {
    if chip == TapeChip::BoardView {
        toggle_board_view(machine, loop_state, tape_ui);
        return;
    }
    let mut cas_ref = machine.cassette.borrow_mut();
    let cas = &mut cas_ref.state;
    match chip {
        TapeChip::Turbo => {
            cas.turbo_mode = !cas.turbo_mode;
            if let Some(ui) = tape_ui {
                ui.set_banner(if cas.turbo_mode {
                    "TURBO TAPE ENABLED (FAST LOAD)"
                } else {
                    "REAL-TIME 1200 BAUD TAPE"
                });
            }
        }
        TapeChip::Audio => {
            cas.tape_audio = !cas.tape_audio;
            if let Some(ui) = tape_ui {
                ui.set_banner(if cas.tape_audio {
                    "TAPE AUDIO MONITOR ON"
                } else {
                    "TAPE AUDIO MONITOR OFF"
                });
            }
        }
        TapeChip::RewZero => {
            cas.rewind_to_start();
            if let Some(ui) = tape_ui {
                ui.set_banner("REWOUND TO 00:00");
            }
        }
        TapeChip::EjectNew => {
            if cas.loaded {
                cas.eject();
                if let Some(ui) = tape_ui {
                    ui.set_banner("TAPE EJECTED");
                }
            } else {
                cas.insert_blank();
                if let Some(ui) = tape_ui {
                    ui.set_banner("INSERTED BLANK TAPE FOR RECORDING");
                }
            }
        }
        TapeChip::SaveK7 => {
            if cas.recorded_bytes.is_empty() {
                if let Some(ui) = tape_ui {
                    ui.set_banner("NOTHING RECORDED YET");
                }
            } else {
                match cas.save_recorded_k7(k7_out_path) {
                    Ok(n) => {
                        if let Some(ui) = tape_ui {
                            ui.set_banner(format!(
                                "SAVED {} BYTES TO {}",
                                n,
                                k7_out_path.display()
                            ));
                        }
                    }
                    Err(e) => {
                        eprintln!("Failed to save K7 {}: {}", k7_out_path.display(), e);
                        if let Some(ui) = tape_ui {
                            ui.set_banner("SAVE FAILED (SEE TERMINAL)");
                        }
                    }
                }
            }
        }
        TapeChip::BoardView => {}
    }
}

fn poll_events(
    events: &mut sdl2::EventPump,
    machine: &mut Mo5Machine,
    layout: &UiLayout,
    board_layout: &BoardLayout,
    tape_ui: &mut Option<TapeUi<'_>>,
    board_ui: &mut BoardUi,
    loop_state: &mut EventLoopState,
    k7_out_path: &Path,
    kicad_out_dir: &Path,
) -> bool {
    for event in events.poll_iter() {
        match event {
            Event::Quit { .. }
            | Event::Window {
                win_event: WindowEvent::Close,
                ..
            } => return false,
            Event::DropFile { filename, .. } => {
                let path = PathBuf::from(&filename);
                match load_tape_file_into_machine(machine, &path, true) {
                    Ok(name) => {
                        println!("Loaded cassette {} (PLAY engaged)", name);
                        if let Some(ui) = tape_ui {
                            ui.set_banner(format!("LOADED {} (PLAY READY)", name));
                        }
                    }
                    Err(err) => {
                        eprintln!("{}", err);
                        if let Some(ui) = tape_ui {
                            ui.set_banner("FAILED TO LOAD DROPPED FILE");
                        }
                    }
                }
            }
            Event::MouseMotion { x, y, .. } => {
                if loop_state.dragging_seek {
                    if let Some(frac) = layout.hit_seek_bar_x_only(x) {
                        machine.cassette.borrow_mut().state.seek_fraction(frac);
                    }
                } else {
                    if let Some(ui) = tape_ui {
                        ui.hover_toggle = layout.hit_toggle(x, y);
                        ui.hover_btn = layout.hit_button(x, y);
                        ui.hover_chip = layout.hit_chip(x, y);
                    }
                    if loop_state.board_view {
                        board_ui.hover_action = board_layout.hit_action(x, y);
                        board_ui.hover_comp = board_layout.hit_chip(x, y);
                    } else {
                        board_ui.hover_action = None;
                        board_ui.hover_comp = None;
                    }
                }
            }
            Event::MouseButtonDown {
                mouse_btn: MouseButton::Left,
                x,
                y,
                ..
            } => {
                if loop_state.board_view && board_layout.area.contains_point(sdl2::rect::Point::new(x, y)) {
                    if let Some(act) = board_layout.hit_action(x, y) {
                        match act {
                            BoardAction::ExportKicad => match machine.export_kicad(kicad_out_dir) {
                                Ok(paths) => {
                                    println!(
                                        "Exported KiCad 8 project ({} components, {} nets): {}, {}, {}",
                                        paths.component_count,
                                        paths.net_count,
                                        paths.project_file.display(),
                                        paths.schematic_file.display(),
                                        paths.netlist_file.display()
                                    );
                                    let banner = format!("EXPORTED KICAD: {}", kicad_out_dir.display());
                                    board_ui.set_banner(banner.clone());
                                    if let Some(ui) = tape_ui {
                                        ui.set_banner(banner);
                                    }
                                }
                                Err(e) => {
                                    eprintln!("KiCad export failed: {}", e);
                                    board_ui.set_banner("KICAD EXPORT FAILED");
                                    if let Some(ui) = tape_ui {
                                        ui.set_banner("KICAD EXPORT FAILED");
                                    }
                                }
                            },
                            BoardAction::ToggleScreen => toggle_board_view(machine, loop_state, tape_ui),
                            BoardAction::TogglePause => loop_state.sim_paused = !loop_state.sim_paused,
                            BoardAction::StepCycle => {
                                loop_state.sim_paused = true;
                                loop_state.step_cycles_req += 1;
                            }
                            BoardAction::StepFrame => {
                                loop_state.sim_paused = true;
                                loop_state.step_cycles_req += CYCLES_PER_FRAME;
                            }
                        }
                    } else if board_layout.hit_pip(x, y) {
                        toggle_board_view(machine, loop_state, tape_ui);
                    } else if let Some(comp) = board_layout.hit_chip(x, y) {
                        board_ui.selected_comp = comp;
                    }
                } else if layout.hit_toggle(x, y) {
                    toggle_tape_collapsed(loop_state, tape_ui);
                } else if let Some(btn) = layout.hit_button(x, y) {
                    handle_tape_button(btn, machine, tape_ui);
                } else if let Some(frac) = layout.hit_seek_bar(x, y) {
                    loop_state.dragging_seek = true;
                    machine.cassette.borrow_mut().state.seek_fraction(frac);
                } else if let Some(chip) = layout.hit_chip(x, y) {
                    handle_tape_chip(chip, machine, tape_ui, loop_state, k7_out_path);
                } else if layout.hit_scope(x, y) {
                    if let Some(ui) = tape_ui {
                        ui.scope_mode = ui.scope_mode.next();
                        ui.set_banner(match ui.scope_mode {
                            ScopeMode::MfmFlux => "SCOPE: MFM FLUX + SPECTRUM",
                            ScopeMode::AudioWave => "SCOPE: AUDIO OSCILLOSCOPE",
                        });
                    }
                } else if layout.hit_cassette_window(x, y) {
                    let loaded = machine.cassette.borrow().state.loaded;
                    if !loaded {
                        machine.cassette.borrow_mut().state.insert_blank();
                        if let Some(ui) = tape_ui {
                            ui.set_banner("INSERTED BLANK TAPE (OR DROP .K7)");
                        }
                    } else if let Some(ui) = tape_ui {
                        let count = machine.cassette.borrow().state.files.len();
                        ui.set_banner(format!("CASSETTE READY ({} DIRECTORY ENTRIES)", count));
                    }
                }
            }
            Event::MouseButtonUp {
                mouse_btn: MouseButton::Left,
                ..
            } => {
                loop_state.dragging_seek = false;
            }
            Event::KeyDown {
                keycode: Some(code),
                repeat: false,
                ..
            } => match code {
                Keycode::F2 => toggle_tape_collapsed(loop_state, tape_ui),
                Keycode::F3 => toggle_board_view(machine, loop_state, tape_ui),
                Keycode::F4 => {
                    if let Some(ui) = tape_ui {
                        ui.scope_mode = ui.scope_mode.next();
                        ui.set_banner(match ui.scope_mode {
                            ScopeMode::MfmFlux => "SCOPE: MFM FLUX + SPECTRUM",
                            ScopeMode::AudioWave => "SCOPE: AUDIO OSCILLOSCOPE",
                        });
                    }
                }
                Keycode::F5 => handle_tape_button(TapeButton::Play, machine, tape_ui),
                Keycode::F6 => handle_tape_button(TapeButton::StopEject, machine, tape_ui),
                Keycode::F7 => handle_tape_button(TapeButton::Rew, machine, tape_ui),
                Keycode::F8 => handle_tape_button(TapeButton::Ff, machine, tape_ui),
                Keycode::F9 => handle_tape_button(TapeButton::Pause, machine, tape_ui),
                Keycode::F10 => handle_tape_chip(TapeChip::Turbo, machine, tape_ui, loop_state, k7_out_path),
                Keycode::F11 => handle_tape_chip(TapeChip::Audio, machine, tape_ui, loop_state, k7_out_path),
                Keycode::F12 => machine.reset(),
                _ => {
                    if let Some(sc) = sdl_keycode_to_mo5_scancode(code) {
                        machine.set_key(sc, true);
                    }
                }
            },
            Event::KeyUp {
                keycode: Some(code),
                ..
            } => {
                if let Some(sc) = sdl_keycode_to_mo5_scancode(code) {
                    machine.set_key(sc, false);
                }
            }
            _ => {}
        }
    }
    true
}

fn target_window_width(cur_h: u32, collapsed: bool) -> u32 {
    let screen_w = ((cur_h as f32) * (SCREEN_WIDTH as f32 / SCREEN_HEIGHT as f32))
        .round()
        .max(160.0) as u32;
    screen_w + if collapsed {
        TAPE_COLLAPSED_WIDTH
    } else {
        TAPE_PANEL_WIDTH
    }
}

fn run_gui(machine: &mut Mo5Machine, args: &CliArgs) -> Result<(), String> {
    sdl2::hint::set("SDL_NO_SIGNAL_HANDLERS", "1");
    let sdl = sdl2::init()?;
    let video = sdl.video()?;

    let show_tape_ui = !args.no_tape_ui;
    let tape_init_w = if show_tape_ui {
        if args.tape_collapsed {
            TAPE_COLLAPSED_WIDTH
        } else {
            TAPE_PANEL_WIDTH
        }
    } else {
        0
    };
    let init_w = (SCREEN_WIDTH as u32) * args.scale + tape_init_w;
    let init_h = ((SCREEN_HEIGHT as u32) * args.scale).max(if show_tape_ui { 420 } else { 232 });

    let window = video
        .window("Thomson MO5 - caemu 6809E", init_w, init_h)
        .position_centered()
        .resizable()
        .build()
        .map_err(|e| e.to_string())?;

    let mut canvas = window
        .into_canvas()
        .build()
        .map_err(|e| e.to_string())?;
    canvas.set_blend_mode(BlendMode::Blend);

    let texture_creator = canvas.texture_creator();
    let mut texture = texture_creator
        .create_texture_streaming(
            PixelFormatEnum::RGB888,
            SCREEN_WIDTH as u32,
            SCREEN_HEIGHT as u32,
        )
        .map_err(|e| e.to_string())?;

    let mut tape_ui = if show_tape_ui {
        Some(TapeUi::new(&texture_creator)?)
    } else {
        None
    };

    let (_audio_sub, audio_dev) = if !args.no_audio {
        match sdl.audio() {
            Ok(audio) => {
                let spec = AudioSpecDesired {
                    freq: Some(44_100),
                    channels: Some(1),
                    samples: Some(512),
                };
                match audio.open_queue::<i16, _>(None, &spec) {
                    Ok(dev) => (Some(audio), Some(dev)),
                    Err(e) => {
                        eprintln!("Warning: failed to open SDL2 audio device: {}", e);
                        (Some(audio), None)
                    }
                }
            }
            Err(e) => {
                eprintln!("Warning: failed to initialize SDL2 audio: {}", e);
                (None, None)
            }
        }
    } else {
        (None, None)
    };

    if let Some(dev) = &audio_dev {
        dev.resume();
    }

    let mut events = sdl.event_pump()?;
    let frame_duration = Duration::from_micros(20_000); // ~50 Hz PAL
    let mut frames_done = 0u64;
    let mut pixel_bytes = vec![0u8; SCREEN_WIDTH * SCREEN_HEIGHT * 4];
    let mut loop_state = EventLoopState {
        dragging_seek: false,
        tape_collapsed: args.tape_collapsed,
        board_view: args.board,
        sim_paused: false,
        step_cycles_req: 0,
    };
    machine.board.set_track_activity(loop_state.board_view);
    let mut board_ui = BoardUi::new(machine);
    let mut audio_snap = [0i16; 512];
    let mut prev_collapsed = loop_state.tape_collapsed;

    'running: loop {
        let frame_start = Instant::now();
        let (mut win_w, mut win_h) = canvas.output_size().unwrap_or((init_w, init_h));
        let mut layout = UiLayout::compute(win_w, win_h, show_tape_ui, loop_state.tape_collapsed);
        let left_w = layout
            .panel_rect
            .map(|p| p.x().max(160) as u32)
            .unwrap_or(win_w);
        let mut board_layout = BoardLayout::compute(Rect::new(0, 0, left_w, win_h));

        let mut stepped = false;
        let kicad_dir = args
            .export_kicad
            .as_deref()
            .unwrap_or_else(|| Path::new("mo5_kicad"));
        if !loop_state.sim_paused {
            let mut remaining = CYCLES_PER_FRAME;
            while remaining > 0 {
                if !poll_events(
                    &mut events,
                    machine,
                    &layout,
                    &board_layout,
                    &mut tape_ui,
                    &mut board_ui,
                    &mut loop_state,
                    &args.k7_out_path,
                    kicad_dir,
                ) {
                    break 'running;
                }
                let chunk = remaining.min(1024);
                for _ in 0..chunk {
                    machine.step_cycle();
                }
                remaining -= chunk;
            }
            stepped = true;
            frames_done += 1;
        } else {
            if !poll_events(
                &mut events,
                machine,
                &layout,
                &board_layout,
                &mut tape_ui,
                &mut board_ui,
                &mut loop_state,
                &args.k7_out_path,
                kicad_dir,
            ) {
                break 'running;
            }
            let req = loop_state.step_cycles_req;
            if req > 0 {
                loop_state.step_cycles_req = 0;
                for _ in 0..req {
                    machine.step_cycle();
                }
                stepped = true;
            }
        }

        if show_tape_ui && loop_state.tape_collapsed != prev_collapsed {
            prev_collapsed = loop_state.tape_collapsed;
            if canvas.window().fullscreen_state() == FullscreenType::Off {
                let (_cur_w, cur_h) = canvas.window().size();
                let new_w = target_window_width(cur_h, loop_state.tape_collapsed);
                let _ = canvas.window_mut().set_size(new_w, cur_h);
            }
            let size = canvas.output_size().unwrap_or((init_w, init_h));
            win_w = size.0;
            win_h = size.1;
            layout = UiLayout::compute(win_w, win_h, show_tape_ui, loop_state.tape_collapsed);
            let new_left_w = layout
                .panel_rect
                .map(|p| p.x().max(160) as u32)
                .unwrap_or(win_w);
            board_layout = BoardLayout::compute(Rect::new(0, 0, new_left_w, win_h));
        }

        if loop_state.board_view {
            board_ui.sample(machine, stepped);
        }

        if stepped {
            machine.cassette.borrow_mut().state.step_ui_transport();
        }
        if let Some(ui) = &mut tape_ui {
            ui.tick_banner();
        }
        board_ui.tick_banner();

        let turbo = !loop_state.sim_paused && machine.cassette_turbo_active();
        let tape_audio_on = machine.cassette.borrow().state.tape_audio;
        if loop_state.sim_paused || (turbo && !tape_audio_on) {
            let _ = machine.take_audio_samples();
        } else if let Some(dev) = &audio_dev {
            let samples = machine.take_audio_samples();
            if dev.size() < 44_100 * 2 / 4 {
                let _ = dev.queue_audio(&samples);
            }
        } else {
            let _ = machine.take_audio_samples();
        }

        if !turbo || (frames_done % 8 == 0) {
            let fb = machine.framebuffer();
            for (i, &px) in fb.iter().enumerate() {
                let off = i * 4;
                let bytes = px.to_ne_bytes();
                pixel_bytes[off..off + 4].copy_from_slice(&bytes);
            }

            texture
                .update(None, &pixel_bytes, SCREEN_WIDTH * 4)
                .map_err(|e| e.to_string())?;
            canvas.set_draw_color(sdl2::pixels::Color::RGB(12, 14, 18));
            canvas.clear();
            if loop_state.board_view {
                board_ui.render(&mut canvas, &board_layout, machine, &texture, loop_state.sim_paused)?;
            } else {
                canvas.copy(&texture, None, Some(layout.screen_rect))?;
            }
            if let Some(ui) = &tape_ui {
                machine.audio_scope_snapshot(&mut audio_snap);
                let cas = machine.cassette.borrow();
                ui.render(&mut canvas, &layout, &cas.state, &audio_snap, loop_state.board_view)?;
            }
            canvas.present();
        }

        if let Some(limit) = args.frames {
            if !loop_state.sim_paused && frames_done >= limit {
                break 'running;
            }
        }

        if loop_state.sim_paused {
            thread::sleep(Duration::from_millis(16));
        } else if !turbo {
            let elapsed = frame_start.elapsed();
            if elapsed < frame_duration {
                thread::sleep(frame_duration - elapsed);
            }
        }
    }

    if let Some(ppm_path) = &args.dump_ppm {
        machine
            .write_ppm(ppm_path)
            .map_err(|e| format!("Failed to write PPM: {}", e))?;
    }

    canvas.window_mut().hide();
    let _ = io::stdout().flush();
    let _ = io::stderr().flush();

    // Bypass libsdl2's PulseAudio/ALSA audio device teardown (SDL_CloseAudioDevice
    // deadlocks in pthread_join on this host); the OS reclaims all resources on exit.
    process::exit(0);
}

fn main() {
    let args = parse_args();

    let ext_rom = args.rom_path.as_ref().map(|p| {
        fs::read(p).unwrap_or_else(|e| {
            eprintln!("Failed to read ROM {}: {}", p.display(), e);
            process::exit(1);
        })
    });

    let cart_rom = args.cart_path.as_ref().map(|p| {
        fs::read(p).unwrap_or_else(|e| {
            eprintln!("Failed to read cartridge {}: {}", p.display(), e);
            process::exit(1);
        })
    });

    let mut machine = Mo5Machine::new(
        ext_rom.as_deref(),
        cart_rom.as_deref(),
        args.vcd_path.as_deref(),
    )
    .unwrap_or_else(|e| {
        eprintln!("Failed to initialize MO5 machine: {}", e);
        process::exit(1);
    });

    if let Some(k7_path) = &args.k7_path {
        match load_tape_file_into_machine(&mut machine, k7_path, true) {
            Ok(name) => {
                let cas = &machine.cassette.borrow().state;
                if cas.format == TapeFormat::Wav {
                    let secs = cas.total_time_secs().round() as u32;
                    println!(
                        "Loaded WAV cassette {} ({} Hz, {:02}:{:02}, PLAY engaged)",
                        name,
                        cas.sample_rate_hz.round() as u32,
                        secs / 60,
                        secs % 60
                    );
                } else {
                    println!(
                        "Loaded cassette {} ({} file headers, PLAY engaged)",
                        name,
                        cas.files.len()
                    );
                }
            }
            Err(e) => {
                eprintln!("{}", e);
                process::exit(1);
            }
        }
    }

    if let Some(kicad_dir) = &args.export_kicad {
        match machine.export_kicad(kicad_dir) {
            Ok(paths) => {
                println!(
                    "Exported KiCad 8 project ({} components, {} nets):\n  {}\n  {}\n  {}",
                    paths.component_count,
                    paths.net_count,
                    paths.project_file.display(),
                    paths.schematic_file.display(),
                    paths.netlist_file.display()
                );
            }
            Err(e) => {
                eprintln!("Failed to export KiCad project to {}: {}", kicad_dir.display(), e);
                process::exit(1);
            }
        }
        if args.headless
            && args.frames.is_none()
            && args.dump_ppm.is_none()
            && args.vcd_path.is_none()
        {
            return;
        }
    }

    if args.headless {
        run_headless(&mut machine, &args);
    } else if let Err(err) = run_gui(&mut machine, &args) {
        eprintln!("SDL2 error: {}", err);
        process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cassette::{build_synthetic_mo5_k7, k7_to_test_wav};
    use crate::keyboard::scancode;
    use std::collections::HashSet;

    #[test]
    fn mo5_boot_framebuffer_and_palette_test() {
        let mut mo5 = Mo5Machine::new(None, None, None).unwrap();
        for _ in 0..4 {
            mo5.step_frame();
        }
        let fb = mo5.framebuffer();
        assert_eq!(fb.len(), SCREEN_WIDTH * SCREEN_HEIGHT);

        let unique_colors: HashSet<u32> = fb.iter().copied().collect();
        // Demo ROM renders 16-color palette + yellow/white/cyan text on blue background
        assert!(
            unique_colors.len() >= 16,
            "Expected >= 16 unique colors in framebuffer, got {}",
            unique_colors.len()
        );
    }

    #[test]
    fn mo5_50hz_cb1_irq_counter_test() {
        let mut mo5 = Mo5Machine::new(None, None, None).unwrap();
        for _ in 0..5 {
            mo5.step_frame();
        }
        let ram = &mo5.user_ram.borrow().state.mem;
        let count = ((ram[0x2000] as u16) << 8) | (ram[0x2001] as u16);
        assert!(
            (4..=6).contains(&count),
            "Expected ~5 VBL IRQ ticks after 5 frames, got {}",
            count
        );
    }

    #[test]
    fn mo5_vram_bank_switching_isolation_test() {
        let mut mo5 = Mo5Machine::new(None, None, None).unwrap();
        for _ in 0..4 {
            mo5.step_frame();
        }
        let forme = mo5.forme_ram.borrow();
        let couleur = mo5.couleur_ram.borrow();
        // Swatch row y=40, col=4..6 (color 0 = $00 in couleur, $FF in forme)
        let off = 40 * 40 + 4;
        assert_eq!(forme.state.mem[off], 0xFF);
        assert_eq!(couleur.state.mem[off], 0x00);
        // Swatch color 1 at col=6: couleur = $11, forme = $FF
        assert_eq!(forme.state.mem[off + 2], 0xFF);
        assert_eq!(couleur.state.mem[off + 2], 0x11);
    }

    #[test]
    fn mo5_keyboard_matrix_through_pia_test() {
        let mut mo5 = Mo5Machine::new(None, None, None).unwrap();
        // Run 6 frames so init finishes and main loop enters IRQ-synced scan
        for _ in 0..6 {
            mo5.step_frame();
        }

        // Press 'A' and run 2 frames
        mo5.set_key(scancode::KEY_A, true);
        for _ in 0..2 {
            mo5.step_frame();
        }
        mo5.set_key(scancode::KEY_A, false);
        mo5.step_frame();

        // Press '5' (changes border color to 5 and appends '5' to $2011)
        mo5.set_key(scancode::KEY_5, true);
        for _ in 0..2 {
            mo5.step_frame();
        }
        mo5.set_key(scancode::KEY_5, false);

        let ram = &mo5.user_ram.borrow().state.mem;
        assert_eq!(ram[0x2010], b'A', "Expected 'A' in input buffer $2010");
        assert_eq!(ram[0x2011], b'5', "Expected '5' in input buffer $2011");
        assert_eq!(ram[0x2006], 5 << 1, "Expected border color 5 in $2006");
    }

    /// Build a self-contained 6809E test ROM that turns CA2 motor ON via System PIA,
    /// decodes MO5 1200-baud MFM from PA7 ($A7C0 bit 7) into RAM $2100.., verifies $3C $5A $00
    /// header sync, and shuts off CA2 motor upon completion.
    fn build_cassette_reader_test_rom() -> Vec<u8> {
        let mut rom = vec![0xFFu8; 16384];
        let mut code = Vec::<u8>::new();
        let base = 0xF000usize;

        let emit = |c: &mut Vec<u8>, bytes: &[u8]| c.extend_from_slice(bytes);

        // Helpers to build 6809 machine code cleanly
        // Direct-page / RAM scratch: $2080 = cur_pol ($00 or $80)
        // Store decoded header bytes at $2100..
        // Done marker $5A at $20FF.

        // Reset ($F000):
        emit(&mut code, &[0x1A, 0x50]); // ORCC #$50 (disable IRQ/FIRQ)
        emit(&mut code, &[0x10, 0xCE, 0x2F, 0x00]); // LDS #$2F00
        emit(&mut code, &[0xCE, 0xA7, 0xC0]); // LDU #$A7C0 (System PIA base)
        emit(&mut code, &[0x7F, 0x20, 0x80]); // CLR $2080 (cur_pol = 0)
        emit(&mut code, &[0x7F, 0x20, 0xFF]); // CLR $20FF (done = 0)

        // Configure PIA: CRA=0, DDRA=$5F (PA7 input, PA6/PA4..0 out), CRA=$34 (CA2=0 motor ON, ORA selected)
        emit(&mut code, &[0x6F, 0x02]); // CLR 2,U (CRA = 0 -> select DDRA)
        emit(&mut code, &[0x86, 0x5F, 0xA7, 0xC4]); // LDA #$5F; STA ,U (DDRA=$5F)
        emit(&mut code, &[0x86, 0x34, 0xA7, 0xC2]); //Wait: indexed $A7 02 is STA 2,U! Let's fix carefully:
        // Wait: clear and re-emit cleanly with exact 6809 opcodes:
        code.clear();

        // 0xF000:
        emit(&mut code, &[0x1A, 0x50]); // ORCC #$50
        emit(&mut code, &[0x10, 0xCE, 0x2F, 0x00]); // LDS #$2F00
        emit(&mut code, &[0xCE, 0xA7, 0xC0]); // LDU #$A7C0 (U = PIA)
        emit(&mut code, &[0x7F, 0x20, 0x80]); // CLR $2080 (cur_pol = 0)
        emit(&mut code, &[0x7F, 0x20, 0xFF]); // CLR $20FF (done = 0)

        emit(&mut code, &[0x6F, 0x42]); // CLR 2,U  (6F 42 = CLR 2,U -> CRA=0)
        emit(&mut code, &[0x86, 0x5F]); // LDA #$5F
        emit(&mut code, &[0xA7, 0xC4]); // STA ,U   (DDRA=$5F)
        emit(&mut code, &[0x86, 0x34]); // LDA #$34
        emit(&mut code, &[0xA7, 0x42]); // STA 2,U  (CRA=$34 -> CA2=0 motor ON, ORA selected)

        // Initialize cur_pol to initial PA7 state (AND #$80 -> STA $2080)
        emit(&mut code, &[0xA6, 0xC4]); // LDA ,U
        emit(&mut code, &[0x84, 0x80]); // ANDA #$80
        emit(&mut code, &[0xB7, 0x20, 0x80]); // STA $2080

        // Call NEXT_EDGE once to lock onto edge (placeholders patched below)
        let call_sync_off = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR NEXT_EDGE

        // Sync loop: shift bits into D until D == $3C5A
        emit(&mut code, &[0xCC, 0x00, 0x00]); // LDD #$0000
        let sync_loop_off = code.len();
        let call_rb1_off = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BIT (B preserved? No, READ_BIT clobbers B, so save D!)
        // Wait: READ_BIT clobbers A and B! Let's store shift word at $2082-$2083!
        code.truncate(sync_loop_off);

        // Initialize $2082:$2083 = 0
        emit(&mut code, &[0x7F, 0x20, 0x82]); // CLR $2082
        emit(&mut code, &[0x7F, 0x20, 0x83]); // CLR $2083
        let sync_loop = code.len();
        let call_rb_sync = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BIT (bit in Carry)
        emit(&mut code, &[0x79, 0x20, 0x83]); // ROL $2083 (LSB)
        emit(&mut code, &[0x79, 0x20, 0x82]); // ROL $2082 (MSB)
        emit(&mut code, &[0xFC, 0x20, 0x82]); // LDD $2082
        emit(&mut code, &[0x10, 0x83, 0x3C, 0x5A]); // CMPD #$3C5A
        let bne_rel = (sync_loop as isize) - ((code.len() + 2) as isize);
        emit(&mut code, &[0x26, bne_rel as u8]); // BNE sync_loop

        // Found $3C5A! Now read type ($00) and len ($11)
        let call_byte_type = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BYTE -> B = type
        // Read length
        let call_byte_len = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BYTE -> B = raw len
        emit(&mut code, &[0x5A]); // DECB (sz2 = raw_len - 1 = 16 bytes for header + sum)
        emit(&mut code, &[0xF7, 0x20, 0x84]); // STB $2084 (byte counter)
        emit(&mut code, &[0x8E, 0x21, 0x00]); // LDX #$2100

        let read_hdr_loop = code.len();
        let call_byte_hdr = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BYTE -> B
        emit(&mut code, &[0xE7, 0x80]); // STB ,X+
        emit(&mut code, &[0x7A, 0x20, 0x84]); // DEC $2084
        let bne_hdr = (read_hdr_loop as isize) - ((code.len() + 2) as isize);
        emit(&mut code, &[0x26, bne_hdr as u8]); // BNE read_hdr_loop

        // Turn motor OFF: CRA = $3C -> CA2 = 1
        emit(&mut code, &[0x86, 0x3C]); // LDA #$3C
        emit(&mut code, &[0xA7, 0x42]); // STA 2,U
        emit(&mut code, &[0x86, 0x5A]); // LDA #$5A
        emit(&mut code, &[0xB7, 0x20, 0xFF]); // STA $20FF (done marker)

        // Spin forever
        emit(&mut code, &[0x20, 0xFE]); // BRA *

        // --- Subroutine READ_BYTE ($2085 = bit counter, $2086 = byte shift) -> returns byte in B ---
        let read_byte_addr = (base + code.len()) as u16;
        emit(&mut code, &[0x86, 0x08]); // LDA #8
        emit(&mut code, &[0xB7, 0x20, 0x85]); // STA $2085
        let rb_loop = code.len();
        let call_rb_in_byte = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR READ_BIT (bit in Carry)
        emit(&mut code, &[0x79, 0x20, 0x86]); // ROL $2086
        emit(&mut code, &[0x7A, 0x20, 0x85]); // DEC $2085
        let bne_rb = (rb_loop as isize) - ((code.len() + 2) as isize);
        emit(&mut code, &[0x26, bne_rb as u8]); // BNE rb_loop
        emit(&mut code, &[0xF6, 0x20, 0x86]); // LDB $2086
        emit(&mut code, &[0x39]); // RTS

        // --- Subroutine READ_BIT -> returns bit in Carry ---
        let read_bit_addr = (base + code.len()) as u16;
        let call_ne_1 = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR NEXT_EDGE -> B = ~9us ticks
        emit(&mut code, &[0xC1, 0x45]); // CMPB #69 (~621 us)
        emit(&mut code, &[0x24, 0x06]); // BHS is_zero (+6 bytes)
        let call_ne_2 = code.len();
        emit(&mut code, &[0xBD, 0x00, 0x00]); // JSR NEXT_EDGE (2nd half of '1' bit)
        emit(&mut code, &[0x1A, 0x01]); // ORCC #$01 (Carry = 1)
        emit(&mut code, &[0x39]); // RTS
        // is_zero:
        emit(&mut code, &[0x1C, 0xFE]); // ANDCC #$FE (Carry = 0)
        emit(&mut code, &[0x39]); // RTS

        // --- Subroutine NEXT_EDGE -> returns tick count in B (9 cycles/iter = 9 us) ---
        let next_edge_addr = (base + code.len()) as u16;
        emit(&mut code, &[0x5F]); // CLRB
        emit(&mut code, &[0x7D, 0x20, 0x80]); // TST $2080 (cur_pol)
        emit(&mut code, &[0x2B, 0x0B]); // BMI wait_for_0 (+11 bytes)
        // wait_for_1:
        emit(&mut code, &[0x5C]); // INCB (2)
        emit(&mut code, &[0xA6, 0xC4]); // LDA ,U (4)
        emit(&mut code, &[0x2A, 0xFB]); // BPL wait_for_1 (3) => -5 bytes
        emit(&mut code, &[0x86, 0x80]); // LDA #$80
        emit(&mut code, &[0xB7, 0x20, 0x80]); // STA $2080
        emit(&mut code, &[0x39]); // RTS
        // wait_for_0: (11 bytes after BMI)
        emit(&mut code, &[0x5C]); // INCB
        emit(&mut code, &[0xA6, 0xC4]); // LDA ,U
        emit(&mut code, &[0x2B, 0xFB]); // BMI wait_for_0 => -5 bytes
        emit(&mut code, &[0x7F, 0x20, 0x80]); // CLR $2080
        emit(&mut code, &[0x39]); // RTS

        let patch_u16 = |c: &mut Vec<u8>, off: usize, addr: u16| {
            c[off + 1] = (addr >> 8) as u8;
            c[off + 2] = addr as u8;
        };
        let _ = call_rb1_off;
        patch_u16(&mut code, call_sync_off, next_edge_addr);
        patch_u16(&mut code, call_rb_sync, read_bit_addr);
        patch_u16(&mut code, call_byte_type, read_byte_addr);
        patch_u16(&mut code, call_byte_len, read_byte_addr);
        patch_u16(&mut code, call_byte_hdr, read_byte_addr);
        patch_u16(&mut code, call_rb_in_byte, read_bit_addr);
        patch_u16(&mut code, call_ne_1, next_edge_addr);
        patch_u16(&mut code, call_ne_2, next_edge_addr);

        rom[0x3000..0x3000 + code.len()].copy_from_slice(&code);
        // Reset vector -> $F000
        rom[0x3FFE] = 0xF0;
        rom[0x3FFF] = 0x00;
        rom
    }

    #[test]
    fn mo5_cassette_load_through_pia_test() {
        let rom = build_cassette_reader_test_rom();
        let k7 = build_synthetic_mo5_k7("HELLO", b"10 PRINT \"HI\"\r");

        let mut mo5 = Mo5Machine::new(Some(&rom), None, None).unwrap();
        mo5.load_tape(&k7, String::from("hello.k7")).unwrap();
        mo5.cassette.borrow_mut().state.press_play();

        for _ in 0..85 {
            mo5.step_frame();
            if mo5.user_ram.borrow().state.mem[0x20FF] == 0x5A {
                break;
            }
        }

        let ram = &mo5.user_ram.borrow().state.mem;
        assert_eq!(ram[0x20FF], 0x5A, "Cassette reader ROM did not finish in time");
        assert_eq!(
            &ram[0x2100..0x210B],
            b"HELLO   BAS",
            "Decoded header mismatch: {:?}",
            &ram[0x2100..0x210B]
        );
        assert!(
            !mo5.cassette.borrow().state.motor_on,
            "Expected CA2 motor OFF after reading header"
        );
    }

    #[test]
    fn mo5_wav_load_through_pia_test() {
        let rom = build_cassette_reader_test_rom();
        let k7 = build_synthetic_mo5_k7("HELLO", b"10 PRINT \"HI\"\r");
        let wav = k7_to_test_wav(&k7, 44_100);

        let mut mo5 = Mo5Machine::new(Some(&rom), None, None).unwrap();
        mo5.load_tape(&wav, String::from("hello.wav")).unwrap();
        mo5.cassette.borrow_mut().state.press_play();

        for _ in 0..85 {
            mo5.step_frame();
            if mo5.user_ram.borrow().state.mem[0x20FF] == 0x5A {
                break;
            }
        }

        let ram = &mo5.user_ram.borrow().state.mem;
        assert_eq!(ram[0x20FF], 0x5A, "Cassette reader ROM did not finish WAV load in time");
        assert_eq!(
            &ram[0x2100..0x210B],
            b"HELLO   BAS",
            "Decoded WAV header mismatch: {:?}",
            &ram[0x2100..0x210B]
        );
        assert!(
            !mo5.cassette.borrow().state.motor_on,
            "Expected CA2 motor OFF after reading WAV header"
        );
    }

    #[test]
    fn mo5_buzzer_ac_audio_test() {
        let mut rom = vec![0xFFu8; 16384];
        // $F000: ORCC #$50; LDU #$A7C0; CLR 3,U (CRB=0); LDA #$01; STA 1,U (DDRB=$01); LDA #$04; STA 3,U (CRB=$04 -> ORB)
        // $F011: LDA #$FF (255 loops of ~1ms = ~250ms tone) -> toggle bit 0 of ORB every ~500us
        let mut code = Vec::new();
        code.extend_from_slice(&[0x1A, 0x50]); // ORCC #$50
        code.extend_from_slice(&[0xCE, 0xA7, 0xC0]); // LDU #$A7C0
        code.extend_from_slice(&[0x6F, 0x43]); // CLR 3,U (CRB=0)
        code.extend_from_slice(&[0x86, 0x01]); // LDA #$01
        code.extend_from_slice(&[0xA7, 0x41]); // STA 1,U (DDRB=$01)
        code.extend_from_slice(&[0x86, 0x04]); // LDA #$04
        code.extend_from_slice(&[0xA7, 0x43]); // STA 3,U (CRB=$04)
        code.extend_from_slice(&[0xC6, 0x60]); // LDB #$60 (96 toggles)
        // loop:
        code.extend_from_slice(&[0x63, 0x41]); // COM 1,U (toggle PB0)
        code.extend_from_slice(&[0x8E, 0x00, 0x3E]); // LDX #$003E (~500 us delay)
        code.extend_from_slice(&[0x30, 0x1F]); // LEAX -1,X (5 cyc)
        code.extend_from_slice(&[0x26, 0xFC]); // BNE -4 (3 cyc)
        code.extend_from_slice(&[0x5A]); // DECB
        code.extend_from_slice(&[0x26, 0xF4]); // BNE loop
        // silence:
        code.extend_from_slice(&[0x6F, 0x41]); // CLR 1,U
        code.extend_from_slice(&[0x20, 0xFE]); // BRA *

        rom[0x3000..0x3000 + code.len()].copy_from_slice(&code);
        rom[0x3FFE] = 0xF0;
        rom[0x3FFF] = 0x00;

        let mut mo5 = Mo5Machine::new(Some(&rom), None, None).unwrap();
        for _ in 0..3 {
            mo5.step_frame();
        }
        let tone_samples = mo5.take_audio_samples();
        let min_s = tone_samples.iter().copied().min().unwrap_or(0);
        let max_s = tone_samples.iter().copied().max().unwrap_or(0);
        assert!(
            max_s > 5000 && min_s < -5000,
            "Expected strong AC buzzer waveform (>5000 / <-5000), got min={} max={}",
            min_s,
            max_s
        );

        // Hold PB0 constant for 60 frames and verify DC blocker settles back near 0
        for _ in 0..60 {
            mo5.step_frame();
        }
        let idle_samples = mo5.take_audio_samples();
        let last = *idle_samples.last().unwrap_or(&9999);
        assert!(
            last.abs() < 100,
            "Expected DC-blocked idle sample to settle near 0, got {}",
            last
        );
    }

    fn verify_balanced_sexpr(text: &str) {
        let mut depth = 0i32;
        let mut in_string = false;
        let mut escaped = false;
        for ch in text.chars() {
            if in_string {
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    in_string = false;
                }
                continue;
            }
            match ch {
                '"' => in_string = true,
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    assert!(depth >= 0, "Negative paren depth in S-expression");
                }
                _ => {}
            }
        }
        assert!(!in_string && !escaped && depth == 0, "Unbalanced S-expression");
    }

    #[test]
    fn mo5_kicad_export_test() {
        let mo5 = Mo5Machine::new(None, None, None).unwrap();
        let out_dir = std::env::temp_dir().join("caemu_mo5_kicad_integration_test");
        let _ = fs::remove_dir_all(&out_dir);

        let paths = mo5.export_kicad(&out_dir).unwrap();
        assert_eq!(paths.component_count, 16);
        assert!(paths.net_count >= 50);

        let sch = fs::read_to_string(&paths.schematic_file).unwrap();
        let net = fs::read_to_string(&paths.netlist_file).unwrap();
        let pro = fs::read_to_string(&paths.project_file).unwrap();

        verify_balanced_sexpr(&sch);
        verify_balanced_sexpr(&net);
        assert!(pro.contains("\"thomson_mo5.kicad_pro\""));
        assert!(sch.contains("(instances\n      (project \"thomson_mo5\""));

        for comp_ref in [
            "U1", "U2", "U3", "U5", "U6", "U7", "U8", "U9", "U10", "J1", "J2", "SP1", "PWR1",
            "PWR2", "SW1", "JP1",
        ] {
            let needle = format!("(comp (ref \"{}\")", comp_ref);
            assert!(net.contains(&needle), "Missing comp {} in netlist", comp_ref);
            let inst_needle = format!("(reference \"{}\")", comp_ref);
            assert!(
                sch.contains(&inst_needle),
                "Missing instance ref {} in schematic",
                comp_ref
            );
        }

        for expected_net in [
            "A0",
            "A15",
            "D0",
            "D7",
            "VCC",
            "GND",
            "IRQ_N",
            "CA2_K7_MOTOR",
            "PB0_BUZZER",
            "CS_ROM_N",
        ] {
            let net_needle = format!("(name \"{}\")", expected_net);
            assert!(
                net.contains(&net_needle),
                "Missing net {} in netlist",
                expected_net
            );
            let lbl_needle = format!("(global_label \"{}\"", expected_net);
            assert!(
                sch.contains(&lbl_needle),
                "Missing global_label {} in schematic",
                expected_net
            );
        }

        let _ = fs::remove_dir_all(&out_dir);
    }

    #[test]
    fn collapsed_window_width_fits_screen_and_rail_test() {
        let col_w = target_window_width(696, true);
        let exp_w = target_window_width(696, false);
        assert_eq!(col_w, 1056 + TAPE_COLLAPSED_WIDTH);
        assert_eq!(exp_w, 1056 + TAPE_PANEL_WIDTH);

        let col_layout = UiLayout::compute(col_w, 696, true, true);
        assert_eq!(col_layout.screen_rect.x(), 0);
        assert_eq!(col_layout.screen_rect.right(), 1056);
    }

    fn type_ascii_line_to_open_rom(mo5: &mut Mo5Machine, line: &str) {
        use scancode::*;
        for ch in line.bytes() {
            let (shift, sc) = match ch {
                b'0' => (false, KEY_0),
                b'1' => (false, KEY_1),
                b'2' => (false, KEY_2),
                b'3' => (false, KEY_3),
                b'4' => (false, KEY_4),
                b'5' => (false, KEY_5),
                b'6' => (false, KEY_6),
                b'7' => (false, KEY_7),
                b'8' => (false, KEY_8),
                b'9' => (false, KEY_9),
                b'A' => (false, KEY_A),
                b'B' => (false, KEY_B),
                b'C' => (false, KEY_C),
                b'D' => (false, KEY_D),
                b'E' => (false, KEY_E),
                b'F' => (false, KEY_F),
                b'G' => (false, KEY_G),
                b'H' => (false, KEY_H),
                b'I' => (false, KEY_I),
                b'J' => (false, KEY_J),
                b'K' => (false, KEY_K),
                b'L' => (false, KEY_L),
                b'M' => (false, KEY_M),
                b'N' => (false, KEY_N),
                b'O' => (false, KEY_O),
                b'P' => (false, KEY_P),
                b'Q' => (false, KEY_Q),
                b'R' => (false, KEY_R),
                b'S' => (false, KEY_S),
                b'T' => (false, KEY_T),
                b'U' => (false, KEY_U),
                b'V' => (false, KEY_V),
                b'W' => (false, KEY_W),
                b'X' => (false, KEY_X),
                b'Y' => (false, KEY_Y),
                b'Z' => (false, KEY_Z),
                b' ' => (false, KEY_SPACE),
                b',' => (false, KEY_COMMA),
                b';' => (true, KEY_COMMA),
                b'.' => (false, KEY_DOT),
                b'-' => (false, KEY_MINUS),
                b'=' => (false, KEY_PLUS),
                b'*' => (false, KEY_STAR),
                b'/' => (false, KEY_SLASH),
                b'+' => (true, KEY_PLUS),
                b':' => (true, KEY_DOT),
                b'$' => (true, KEY_4),
                b'^' => (true, KEY_AT),
                b'&' => (true, KEY_6),
                b'"' => (true, KEY_2),
                b'(' => (true, KEY_8),
                b')' => (true, KEY_9),
                other => panic!("Unsupported test char: {}", other as char),
            };
            if shift {
                mo5.set_key(KEY_SHIFT, true);
            }
            mo5.set_key(sc, true);
            mo5.step_frame();
            mo5.set_key(sc, false);
            if shift {
                mo5.set_key(KEY_SHIFT, false);
            }
            mo5.step_frame();
        }
        mo5.set_key(KEY_ENTER, true);
        mo5.step_frame();
        mo5.set_key(KEY_ENTER, false);
        mo5.step_frame();
    }

    #[test]
    fn mo5_open_c_rom_end_to_end_test() {
        let rom_path = Path::new("../mo5-rom/build/mo5.rom");
        if !rom_path.exists() {
            return;
        }
        let rom = fs::read(rom_path).expect("Failed to read mo5.rom");
        assert_eq!(rom.len(), 16384);

        let mut mo5 = Mo5Machine::new(Some(&rom), None, None).unwrap();
        for _ in 0..32 {
            mo5.step_frame();
        }

        // 1. Stored BASIC program: FOR/NEXT + &H hex + arithmetic + POKE + RUN
        type_ascii_line_to_open_rom(&mut mo5, "10 FOR I=1 TO 5:POKE &H3800+I,I*10:NEXT");
        type_ascii_line_to_open_rom(&mut mo5, "RUN");
        for _ in 0..10 {
            mo5.step_frame();
        }
        {
            let ram = &mo5.user_ram.borrow().state.mem;
            assert_eq!(
                &ram[0x3801..=0x3805],
                &[10, 20, 30, 40, 50],
                "BASIC FOR/NEXT + POKE failed: {:?}",
                &ram[0x3801..=0x3805]
            );
        }

        // 2. Graphics: CLS + filled yellow box + red circle
        type_ascii_line_to_open_rom(&mut mo5, "CLS:LINE(10,10)-(60,50),3,BF:CIRCLE(160,100),20,1");
        for _ in 0..110 {
            mo5.step_frame();
        }
        {
            let forme = mo5.forme_ram.borrow();
            let couleur = mo5.couleur_ram.borrow();
            // Pixel (20, 20) inside yellow (3) filled box: row=20, col=2, bit=0x08
            let box_off = 20 * 40 + 2;
            assert_ne!(forme.state.mem[box_off] & 0x08, 0, "Expected pixel set in filled box");
            assert_eq!(couleur.state.mem[box_off] >> 4, 3, "Expected yellow (3) fg color in box");

            // Top of circle (160, 80): row=80, col=20, bit=0x80
            let circ_off = 80 * 40 + 20;
            assert_ne!(forme.state.mem[circ_off] & 0x80, 0, "Expected pixel set at circle top");
            assert_eq!(couleur.state.mem[circ_off] >> 4, 1, "Expected red (1) fg color on circle");
        }

        // 3. Sound: BEEP and PLAY "T9L8 DO RE MI"
        let _ = mo5.take_audio_samples();
        type_ascii_line_to_open_rom(&mut mo5, "BEEP");
        type_ascii_line_to_open_rom(&mut mo5, "PLAY \"T9L8 DO RE MI\"");
        for _ in 0..90 {
            mo5.step_frame();
        }
        let samples = mo5.take_audio_samples();
        let max_s = samples.iter().copied().max().unwrap_or(0);
        let min_s = samples.iter().copied().min().unwrap_or(0);
        assert!(
            max_s > 4000 && min_s < -4000,
            "Expected strong AC buzzer/PLAY waveform (>4000 / <-4000), got min={} max={}",
            min_s,
            max_s
        );

        // 4. Cassette LOAD "" + RUN from synthetic .k7 tape
        let k7 = build_synthetic_mo5_k7("TEST", b"10 POKE &H3810,99\r");
        mo5.load_tape(&k7, String::from("test.k7")).unwrap();
        mo5.cassette.borrow_mut().state.press_play();
        type_ascii_line_to_open_rom(&mut mo5, "LOAD \"\"");
        let mut saw_motor_on = false;
        for _ in 0..320 {
            mo5.step_frame();
            let motor = mo5.cassette.borrow().state.motor_on;
            if motor {
                saw_motor_on = true;
            } else if saw_motor_on {
                break;
            }
        }
        assert!(saw_motor_on, "Expected cassette motor ON during LOAD \"\"");
        assert!(
            !mo5.cassette.borrow().state.motor_on,
            "Expected cassette motor OFF after LOAD \"\""
        );
        type_ascii_line_to_open_rom(&mut mo5, "RUN");
        for _ in 0..10 {
            mo5.step_frame();
        }
        assert_eq!(
            mo5.user_ram.borrow().state.mem[0x3810],
            99,
            "Expected cassette-loaded BASIC program to POKE 99 into $3810"
        );
    }

    #[test]
    fn mo5_open_c_rom_basic_features_test() {
        let rom_path = Path::new("../mo5-rom/build/mo5.rom");
        if !rom_path.exists() {
            return;
        }
        let rom = fs::read(rom_path).expect("Failed to read mo5.rom");
        assert_eq!(rom.len(), 16384);

        let mut mo5 = Mo5Machine::new(Some(&rom), None, None).unwrap();
        for _ in 0..32 {
            mo5.step_frame();
        }

        // 1. DATA/READ/RESTORE + auto-DIM arrays + ^ power + INT + nested strings + IF..THEN..ELSE
        type_ascii_line_to_open_rom(&mut mo5, "10 DATA 10,20,30:READ A(0),A(1),A(2):RESTORE:READ X");
        type_ascii_line_to_open_rom(&mut mo5, "20 POKE &H3800,A(2)+X:POKE $3801,2^5+INT(3)");
        type_ascii_line_to_open_rom(&mut mo5, "30 S$=\"ABCDEF\":POKE $3802,VAL(RIGHT$(STR$(123),2))");
        type_ascii_line_to_open_rom(&mut mo5, "40 T$=LEFT$(MID$(S$,2,4),2):IF T$=\"BC\" THEN A=7:B=8 ELSE A=1:B=2");
        type_ascii_line_to_open_rom(&mut mo5, "50 IF T$=\"NO\" THEN C=7:D=8 ELSE C=3:D=4");
        type_ascii_line_to_open_rom(&mut mo5, "60 POKE $3803,A:POKE $3804,B:POKE $3805,C:POKE $3806,D");
        type_ascii_line_to_open_rom(&mut mo5, "RUN");
        for _ in 0..20 {
            mo5.step_frame();
        }
        {
            let ram = &mo5.user_ram.borrow().state.mem;
            assert_eq!(&ram[0x3800..=0x3806], &[40, 35, 23, 7, 8, 3, 4]);
        }

        // 2. LOCATE, SPC, POS(0), CSRLIN, FRE(0), COLOR ,bg,bd + BOX ...,F
        type_ascii_line_to_open_rom(&mut mo5, "CLS");
        for _ in 0..10 {
            mo5.step_frame();
        }
        type_ascii_line_to_open_rom(
            &mut mo5,
            "LOCATE 5,4:PRINT SPC(3);:POKE $3807,POS(0):POKE $3808,CSRLIN",
        );
        for _ in 0..5 {
            mo5.step_frame();
        }
        type_ascii_line_to_open_rom(&mut mo5, "POKE $3809,FRE(0)/256");
        for _ in 0..5 {
            mo5.step_frame();
        }
        type_ascii_line_to_open_rom(&mut mo5, "COLOR ,1,5:CLS:BOX (10,10)-(30,30),2,F");
        for _ in 0..40 {
            mo5.step_frame();
        }
        {
            let ram = &mo5.user_ram.borrow().state.mem;
            assert_eq!(ram[0x3807], 9, "Expected POS(0) == 9 after LOCATE 5,4 + SPC(3)");
            assert_eq!(ram[0x3808], 5, "Expected CSRLIN == 5 after LOCATE 5,4");
            assert!(ram[0x3809] >= 90, "Expected FRE(0) >= 23040, got {}*256", ram[0x3809]);
        }
        {
            let forme = mo5.forme_ram.borrow();
            let couleur = mo5.couleur_ram.borrow();
            let px_off = 20 * 40 + 2; // pixel (20,20): byte 2, bit 0x08
            assert_ne!(forme.state.mem[px_off] & 0x08, 0, "Expected BOX filled pixel (20,20)");
            assert_eq!(couleur.state.mem[px_off], 0x21, "Expected fg=2 green, bg=1 red");
        }
        assert_eq!(
            (mo5.pia.borrow().state.ora >> 1) & 0x0F,
            5,
            "Expected magenta (5) border after COLOR ,1,5"
        );
    }
}
