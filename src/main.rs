#![windows_subsystem = "windows"]

mod action;
mod check;
mod config;
mod device;
mod draw;
mod layout;
mod log;
mod paint;
mod panel;
mod place;
mod stream;
mod text;
mod theme;
mod window;

use std::path::PathBuf;
use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

const PANEL: &str = include_str!("../assets/example/panel.toml");
const DEVICES: &str = include_str!("../assets/example/devices.toml");

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if let [command @ ("check" | "status"), rest @ ..] = args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        let result = inspect(command, rest.first().copied());
        println!("{}", result.as_ref().unwrap_or_else(|error| error));
        std::process::exit(result.is_err() as i32);
    }
    if let Err(error) = start() {
        log::write(&error);
        unsafe { MessageBoxW(None, &HSTRING::from(error), w!("Switchlet"), MB_ICONERROR) };
    }
}

fn program_folder() -> Result<PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    Ok(exe.parent().ok_or("no program folder")?.to_path_buf())
}

fn not_as_administrator() -> Result<(), String> {
    // The config can start any program, so it must not run with more rights than its owner uses every day.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        return Err("Do not run as administrator".into());
    }
    Ok(())
}

/// `switchlet check [folder]`: are the config files right? Starts nothing.
/// `switchlet status [folder]`: also runs every check once and tells what is on. No action runs.
fn inspect(command: &str, folder: Option<&str>) -> Result<String, String> {
    let folder = folder.map_or_else(program_folder, |f| Ok(f.into()))?;
    let config = config::load(&folder)?;
    for b in &config.buttons {
        for icon in [&b.icon, &b.icon_on].into_iter().flatten() {
            if !paint::has_icon(icon, &folder.join("icons")) {
                return Err(format!("panel.toml, {}: no icon '{icon}'", b.id));
            }
        }
    }
    if command == "check" {
        return Ok("OK".into());
    }
    not_as_administrator()?;
    let lines: Vec<String> = std::thread::scope(|scope| {
        let running: Vec<_> = config
            .buttons
            .iter()
            .filter_map(|b| match b.source.as_ref()? {
                config::Source::Poll { check, .. } => Some((&b.id, scope.spawn(|| check.is_on() || check.is_on()))),
                config::Source::Stream(_) => None,
            })
            .collect();
        running
            .into_iter()
            .map(|(id, answer)| format!("{id} {}", if answer.join().unwrap_or(false) { "on" } else { "off" }))
            .collect()
    });
    Ok(lines.join("\n"))
}

fn start() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = program_folder()?;
    let font = text::Font::bold(theme::FONT).map_err(|e| e.message())?;
    let painter = paint::Painter::new(font, folder.join("icons"));

    #[cfg(feature = "tools")]
    if let [command, state, scale, file] = args.as_slice() {
        if command == "render" {
            return render(painter, state, scale.parse().expect("scale is a number"), file);
        }
    }

    not_as_administrator()?;
    log::open(folder.join("switchlet.log"));
    if !folder.join("panel.toml").exists() {
        for (name, text) in [("devices.toml", DEVICES), ("panel.toml", PANEL)] {
            if !folder.join(name).exists() {
                std::fs::write(folder.join(name), text).map_err(|e| format!("{name}: {e}"))?;
            }
        }
    }
    let panel = panel::Panel::new(config::load(&folder)?);

    // `switchlet --offset 229`: first position, logical px from the left edge. A position set by dragging wins.
    let place = place::Place::load(&folder.join("position.txt")).unwrap_or_else(|| place::Place {
        right: args
            .iter()
            .position(|a| a == "--offset")
            .and_then(|i| args.get(i + 1)?.parse().ok())
            .unwrap_or(0.0),
        up: 0.0,
    });
    window::run(panel, painter, place, folder).map_err(|e| e.message())
}

/// `switchlet render <state> <scale> <file.png>`: draws a reference state without a window.
#[cfg(feature = "tools")]
fn render(mut painter: paint::Painter, state: &str, scale: f32, file: &str) -> Result<(), String> {
    use device::Seen;
    let mut panel = panel::Panel::new(config::parse(PANEL, DEVICES, "".as_ref())?);
    let on = matches!(state, "on" | "hover-turbo");
    for device in &mut panel.devices {
        device.set(if on { Seen::On } else { Seen::Off });
        device.away = on;
    }
    let guarded = panel.config.buttons.iter().position(|b| b.guard.is_some());
    panel.armed = guarded.filter(|_| state == "armed");
    panel.hover = (state == "hover-turbo").then_some(panel::Spot::Button(0));
    if let Some(frame) = state.strip_prefix("busy-") {
        for (device, b) in panel.devices.iter_mut().zip(&panel.config.buttons) {
            if b.on.is_some() && b.busy == config::Busy::Hourglass {
                device.start(Seen::On, b.limit, std::time::Instant::now());
            }
        }
        panel.frame = frame.parse::<usize>().expect("frame") - 1;
    }
    painter.paint(&panel.looks(), &panel.grid(scale), scale).ok_or("paint")?.save_png(file).map_err(|e| e.to_string())
}
