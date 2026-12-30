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

use windows::core::{w, HSTRING};
use windows::Win32::UI::Shell::IsUserAnAdmin;
use windows::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR};

const PANEL: &str = include_str!("../assets/example/panel.toml");
const DEVICES: &str = include_str!("../assets/example/devices.toml");

fn main() {
    if let Err(error) = start() {
        log::write(&error);
        unsafe { MessageBoxW(None, &HSTRING::from(error), w!("Switchlet"), MB_ICONERROR) };
    }
}

fn start() -> Result<(), String> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let folder = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.to_path_buf()))
        .ok_or("no program folder")?;
    let font = text::Font::bold(theme::FONT).map_err(|e| e.message())?;
    let painter = paint::Painter::new(font, folder.join("icons"));

    #[cfg(feature = "tools")]
    if let [command, state, scale, file] = args.as_slice() {
        if command == "render" {
            return render(painter, state, scale.parse().expect("scale is a number"), file);
        }
    }

    // The config can start any program, so it must not run with more rights than its owner uses every day.
    if unsafe { IsUserAnAdmin() }.as_bool() {
        return Err("Do not run as administrator".into());
    }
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
