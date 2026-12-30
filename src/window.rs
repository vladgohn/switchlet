//! A borderless, see-through window that lies on the desktop and never takes the keyboard.

use crate::config;
use crate::device::{Operation, Seen};
use crate::log;
use crate::paint::Painter;
use crate::panel::{Look, Panel, Spot, Work};
use crate::place::{self, Area, Place};
use crate::stream::{Report, Stream};
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::core::{w, Result, HSTRING, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Accessibility::{SetWinEventHook, HWINEVENTHOOK};
use windows::Win32::UI::Controls::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const CHECK_EVERY: u32 = 5000;
const FRAME: u32 = 400;
const CHECK_TIMER: usize = 1;
const FRAME_TIMER: usize = 2;
const WM_ANSWER: u32 = WM_APP;
const WM_TRAY: u32 = WM_APP + 1;
const MENU_CORNER: usize = 1;
const MENU_QUIT: usize = 2;
const MENU_CONFIG: usize = 3;
const MENU_LOG: usize = 4;
const MENU_DEVICES: usize = 5;

struct Press {
    spot: Option<Spot>,
    /// Where in the window the mouse went down.
    x: i32,
    y: i32,
    dragging: bool,
}

struct State {
    panel: Panel,
    painter: Painter,
    place: Place,
    folder: PathBuf,
    /// Counts loaded configs, so answers to an older one are thrown away.
    generation: u32,
    config_time: Option<[SystemTime; 2]>,
    /// What is wrong with panel.toml or devices.toml. The last good one stays in use.
    config_error: Option<String>,
    streams: Vec<Stream>,
    /// Last logged state of every button.
    logged: Vec<(Seen, Operation)>,
    drawn: (Vec<Look>, f32),
    press: Option<Press>,
    animating: bool,
    tooltip: HWND,
    /// Sent to all windows when Explorer has started again and lost the tray icons.
    taskbar_created: u32,
    tip: String,
}

/// What a background thread found out.
enum Answer {
    Check { device: usize, ticket: u32, on: bool },
    Act { device: usize, ticket: u32, result: std::result::Result<(), String> },
    Greeted { device: usize },
    Report(Report),
}

thread_local!(static STATE: RefCell<Option<State>> = const { RefCell::new(None) });

/// Windows may call back while a call of ours is running. Such nested messages skip the state instead of crashing.
fn with<R>(f: impl FnOnce(&mut State) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut s| s.as_mut().map(f)))
}

pub fn run(panel: Panel, painter: Painter, place: Place, folder: PathBuf) -> Result<()> {
    unsafe {
        let _single = CreateMutexW(None, false, w!("SwitchletSingleInstance"))?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Ok(());
        }
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)?;
        let instance: HINSTANCE = GetModuleHandleW(PCWSTR::null())?.into();
        let class = WNDCLASSW {
            lpfnWndProc: Some(procedure),
            hInstance: instance,
            lpszClassName: w!("Switchlet"),
            hCursor: LoadCursorW(None, IDC_HAND)?,
            ..Default::default()
        };
        RegisterClassW(&class);
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            w!("Switchlet"),
            w!("Switchlet"),
            WS_POPUP,
            0, 0, 1, 1,
            None, None, Some(instance), None,
        )?;
        let tooltip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            PCWSTR::null(),
            WS_POPUP | WINDOW_STYLE(TTS_ALWAYSTIP | TTS_NOPREFIX),
            0, 0, 0, 0,
            Some(hwnd), None, Some(instance), None,
        )?;
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                panel,
                painter,
                place,
                generation: 0,
                config_time: modified(&folder),
                config_error: None,
                streams: Vec::new(),
                logged: Vec::new(),
                folder,
                drawn: (Vec::new(), 0.0),
                press: None,
                animating: false,
                tooltip,
                taskbar_created: RegisterWindowMessageW(w!("TaskbarCreated")),
                tip: String::new(),
            })
        });
        tool(hwnd, tooltip, TTM_ADDTOOLW, "");
        with(|s| {
            s.start_streams(hwnd);
            s.refresh(hwnd);
        });
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        tray(hwnd, NIM_ADD);
        SetTimer(Some(hwnd), CHECK_TIMER, CHECK_EVERY, None);
        check(hwnd);
        SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(foreground), 0, 0, WINEVENT_OUTOFCONTEXT);

        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// Icon number in this program, see build.rs: black on a light taskbar, otherwise white.
unsafe fn tray_icon() -> usize {
    let (mut light, mut size) = (0u32, 4u32);
    let _ = RegGetValueW(
        HKEY_CURRENT_USER,
        w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
        w!("SystemUsesLightTheme"),
        RRF_RT_REG_DWORD,
        None,
        Some(&mut light as *mut _ as _),
        Some(&mut size),
    );
    if light == 1 { 3 } else { 2 }
}

unsafe fn tray(hwnd: HWND, action: NOTIFY_ICON_MESSAGE) {
    let dpi = GetDpiForSystem();
    let (w, h) = (GetSystemMetricsForDpi(SM_CXSMICON, dpi), GetSystemMetricsForDpi(SM_CYSMICON, dpi));
    let module: Option<HINSTANCE> = GetModuleHandleW(PCWSTR::null()).ok().map(Into::into);
    let icon = LoadImageW(module, PCWSTR(tray_icon() as _), IMAGE_ICON, w, h, LR_SHARED).unwrap_or_default();
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        hIcon: HICON(icon.0),
        ..Default::default()
    };
    for (to, from) in data.szTip.iter_mut().zip("Switchlet".encode_utf16()) {
        *to = from;
    }
    if !Shell_NotifyIconW(action, &data).as_bool() && action == NIM_ADD {
        log::write("no tray icon");
    }
}

/// Adds or changes the only tooltip, which covers the whole window.
unsafe fn tool(hwnd: HWND, tooltip: HWND, message: u32, text: &str) {
    let text = HSTRING::from(text);
    let info = TTTOOLINFOW {
        // Without the last field: the classic control rejects the full size.
        cbSize: (size_of::<TTTOOLINFOW>() - size_of::<usize>()) as u32,
        uFlags: TTF_IDISHWND | TTF_SUBCLASS,
        hwnd,
        uId: hwnd.0 as usize,
        lpszText: PWSTR(text.as_ptr() as *mut _),
        ..Default::default()
    };
    SendMessageW(tooltip, message, None, Some(LPARAM(&info as *const _ as isize)));
}

fn modified(folder: &Path) -> Option<[SystemTime; 2]> {
    let time = |name| std::fs::metadata(folder.join(name)).and_then(|m| m.modified()).ok();
    Some([time("panel.toml")?, time("devices.toml")?])
}

/// Hands an answer to the window from any thread.
fn send(window: isize, generation: u32, answer: Answer) {
    let raw = Box::into_raw(Box::new(answer));
    unsafe {
        let window = HWND(window as _);
        if PostMessageW(Some(window), WM_ANSWER, WPARAM(generation as usize), LPARAM(raw as isize)).is_err() {
            drop(Box::from_raw(raw));
        }
    }
}

/// Runs the work on threads that end with it.
fn dispatch(hwnd: HWND, work: Vec<Work>) {
    let Some(generation) = with(|s| s.generation) else { return };
    for item in work {
        let window = hwnd.0 as isize;
        std::thread::spawn(move || {
            let answer = match item {
                Work::Check { device, ticket, check } => Answer::Check { device, ticket, on: check.is_on() },
                Work::Act { device, ticket, action, limit } => {
                    Answer::Act { device, ticket, result: action.perform(limit) }
                }
                Work::Greet { device, action } => match action.perform(Duration::from_secs(10)) {
                    Ok(()) => Answer::Greeted { device },
                    Err(_) => return, // tried again later
                },
                Work::Open(address) => return open(&address),
            };
            send(window, generation, answer);
        });
    }
}

/// Opens a page or a file with its usual program.
fn open(what: &str) {
    unsafe { ShellExecuteW(None, w!("open"), &HSTRING::from(what), None, None, SW_SHOWNORMAL) };
}

fn check(hwnd: HWND) {
    let work = with(|s| {
        s.reload(hwnd);
        s.panel.checks(Instant::now())
    });
    dispatch(hwnd, work.unwrap_or_default());
}
/// "Show desktop" puts the desktop above ordinary windows, so the panel goes on top for that time.
unsafe extern "system" fn foreground(_: HWINEVENTHOOK, _: u32, window: HWND, _: i32, _: i32, _: u32, _: u32) {
    let mut name = [0u16; 64];
    let length = GetClassNameW(window, &mut name) as usize;
    let after: &[HWND] = match String::from_utf16_lossy(&name[..length]).as_str() {
        "WorkerW" | "Progman" => &[HWND_TOPMOST],
        // The taskbar and its pop-ups say nothing about the desktop.
        "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "Switchlet" | "" => return,
        _ => &[HWND_NOTOPMOST, HWND_BOTTOM],
    };
    if let Ok(hwnd) = FindWindowW(w!("Switchlet"), PCWSTR::null()) {
        for &place in after {
            let _ = SetWindowPos(hwnd, Some(place), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

fn point(l: LPARAM) -> (i32, i32) {
    (l.0 as i16 as i32, (l.0 >> 16) as i16 as i32)
}

unsafe extern "system" fn procedure(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            let (x, y) = point(l);
            with(|s| s.mouse_move(hwnd, x, y));
        }
        WM_MOUSELEAVE => {
            with(|s| {
                s.panel.hover = None;
                s.refresh(hwnd);
            });
        }
        WM_LBUTTONDOWN => {
            let (x, y) = point(l);
            SetCapture(hwnd);
            with(|s| {
                let spot = s.spot_at(hwnd, x, y);
                s.press = Some(Press { spot, x, y, dragging: false });
            });
        }
        WM_LBUTTONUP => {
            let (x, y) = point(l);
            let work = with(|s| s.release(hwnd, x, y));
            let _ = ReleaseCapture();
            dispatch(hwnd, work.unwrap_or_default());
        }
        WM_CAPTURECHANGED => {
            with(|s| s.press = None);
        }
        WM_RBUTTONUP => menu(hwnd),
        WM_TRAY if matches!(l.0 as u32, WM_RBUTTONUP | WM_LBUTTONUP) => menu(hwnd),
        WM_SETCURSOR if with(|s| s.panel.hover.is_none()) == Some(true) => {
            SetCursor(LoadCursorW(None, IDC_ARROW).ok());
            return LRESULT(1);
        }
        WM_TIMER if w.0 == CHECK_TIMER => check(hwnd),
        WM_TIMER if w.0 == FRAME_TIMER => {
            with(|s| {
                s.panel.frame += 1;
                s.refresh(hwnd);
            });
        }
        WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => check(hwnd),
        WM_ANSWER => {
            let answer = *Box::from_raw(l.0 as *mut Answer);
            with(|s| {
                if w.0 as u32 == s.generation {
                    s.answer(hwnd, answer);
                }
            });
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => {
            with(|s| {
                s.drawn.0.clear(); // draw again even if no button changed
                s.refresh(hwnd);
            });
            tray(hwnd, NIM_MODIFY); // the theme or the scale may be new
        }
        WM_DESTROY => {
            tray(hwnd, NIM_DELETE);
            PostQuitMessage(0);
        }
        _ if with(|s| s.taskbar_created) == Some(message) => tray(hwnd, NIM_ADD),
        _ => return DefWindowProcW(hwnd, message, w, l),
    }
    LRESULT(0)
}

unsafe fn menu(hwnd: HWND) {
    let Ok(menu) = CreatePopupMenu() else { return };
    let _ = AppendMenuW(menu, MF_STRING, MENU_CONFIG, w!("Panel"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_DEVICES, w!("Devices"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_LOG, w!("Log"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_CORNER, w!("Corner"));
    let _ = AppendMenuW(menu, MF_STRING, MENU_QUIT, w!("Quit"));
    let mut at = POINT::default();
    let _ = GetCursorPos(&mut at);
    let _ = SetForegroundWindow(hwnd); // otherwise a click elsewhere does not close the menu
    let chosen = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, hwnd, None);
    let _ = DestroyMenu(menu);
    let file = |name: &str| with(|s| s.folder.join(name).to_string_lossy().into_owned());
    match chosen.0 as usize {
        MENU_CONFIG => file("panel.toml").iter().for_each(|f| open(f)),
        MENU_DEVICES => file("devices.toml").iter().for_each(|f| open(f)),
        MENU_LOG => file("switchlet.log").iter().for_each(|f| open(f)),
        MENU_CORNER => {
            with(|s| {
                s.place = Place::default();
                s.place.save(&s.folder.join("position.txt"));
                s.drawn.0.clear();
                s.refresh(hwnd);
            });
        }
        MENU_QUIT => {
            let _ = DestroyWindow(hwnd);
        }
        _ => {}
    }
}

fn scale_of(hwnd: HWND) -> f32 {
    unsafe { GetDpiForWindow(hwnd) as f32 / 96.0 }
}

fn area(r: RECT) -> Area {
    Area { left: r.left, top: r.top, right: r.right, bottom: r.bottom }
}

unsafe fn primary_area() -> Area {
    let mut r = RECT::default();
    let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut r as *mut _ as _), Default::default());
    area(r)
}

/// Work area of the display the panel is on, or of the nearest one.
unsafe fn nearest_area(x: i32, y: i32, w: i32, h: i32) -> Area {
    let monitor = MonitorFromRect(&RECT { left: x, top: y, right: x + w, bottom: y + h }, MONITOR_DEFAULTTONEAREST);
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(monitor, &mut info).as_bool() {
        area(info.rcWork)
    } else {
        primary_area()
    }
}

impl State {
    fn spot_at(&self, hwnd: HWND, x: i32, y: i32) -> Option<Spot> {
        self.panel.hit(&self.panel.grid(scale_of(hwnd)), x, y)
    }

    fn hover_at(&self, hwnd: HWND, x: i32, y: i32) -> Option<Spot> {
        self.spot_at(hwnd, x, y).filter(|s| self.panel.clickable(*s))
    }

    fn start_streams(&mut self, hwnd: HWND) {
        let (window, generation) = (hwnd.0 as isize, self.generation);
        self.streams.clear(); // stops the old ones
        for command in &self.panel.config.streams {
            let tell = move |report| send(window, generation, Answer::Report(report));
            self.streams.push(Stream::start(command.clone(), tell));
        }
    }

    /// Takes a changed panel.toml or devices.toml into use. Waits while something is starting or stopping.
    fn reload(&mut self, hwnd: HWND) {
        let time = modified(&self.folder);
        if time.is_none() || time == self.config_time || self.panel.busy() {
            return;
        }
        self.config_time = time;
        match config::load(&self.folder) {
            Ok(config) => {
                self.panel = Panel::new(config);
                self.generation += 1;
                self.config_error = None;
                self.logged.clear();
                self.start_streams(hwnd);
                log::write("config loaded");
            }
            Err(error) => {
                log::write(&format!("config: {error}"));
                self.config_error = Some(error);
            }
        }
        self.refresh(hwnd);
    }

    fn log_changes(&mut self) {
        let now: Vec<_> = self.panel.devices.iter().map(|d| (d.seen, d.operation.clone())).collect();
        self.logged.resize(now.len(), (Seen::Unknown, Operation::None));
        for ((new, old), b) in now.iter().zip(&self.logged).zip(&self.panel.config.buttons) {
            if new.1 != old.1 {
                match &new.1 {
                    Operation::Busy { goal, .. } => log::write(&format!("{} -> {goal:?}", b.id)),
                    Operation::Failed { reason, .. } => log::write(&format!("{} failed: {reason}", b.id)),
                    Operation::None => {}
                }
            }
            if new.0 != old.0 {
                log::write(&format!("{} {:?}", b.id, new.0));
            }
        }
        self.logged = now;
    }

    unsafe fn mouse_move(&mut self, hwnd: HWND, x: i32, y: i32) {
        if let Some(press) = &mut self.press {
            let scale = scale_of(hwnd);
            let threshold = (4.0 * scale) as i32;
            press.dragging |= (x - press.x).abs() > threshold || (y - press.y).abs() > threshold;
            if press.dragging {
                let mut r = RECT::default();
                let _ = GetWindowRect(hwnd, &mut r);
                let (w, h) = (r.right - r.left, r.bottom - r.top);
                let (x, y) = (r.left + x - press.x, r.top + y - press.y);
                let (x, y) = place::fit(x, y, w, h, nearest_area(x, y, w, h), scale, true);
                self.place = Place::from_pixels(x, y, h, primary_area(), scale);
                SendMessageW(self.tooltip, TTM_POP, None, None);
                let _ = SetWindowPos(hwnd, None, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
            }
            return;
        }
        let hover = self.hover_at(hwnd, x, y);
        if self.panel.hover != hover {
            self.panel.hover = hover;
            SendMessageW(self.tooltip, TTM_POP, None, None);
            self.refresh(hwnd);
        }
        let mut track = TRACKMOUSEEVENT {
            cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
            dwFlags: TME_LEAVE,
            hwndTrack: hwnd,
            dwHoverTime: 0,
        };
        let _ = TrackMouseEvent(&mut track);
    }

    fn release(&mut self, hwnd: HWND, x: i32, y: i32) -> Vec<Work> {
        let Some(press) = self.press.take() else { return Vec::new() };
        if press.dragging {
            self.place.save(&self.folder.join("position.txt"));
            return Vec::new();
        }
        let mut work = Vec::new();
        if let Some(spot) = press.spot.filter(|b| self.spot_at(hwnd, x, y) == Some(*b)) {
            work = self.panel.click(spot, Instant::now());
            // Disarming hides the power button from under the mouse.
            self.panel.hover = self.hover_at(hwnd, x, y);
        }
        self.refresh(hwnd);
        work
    }

    fn answer(&mut self, hwnd: HWND, answer: Answer) {
        let devices = &mut self.panel.devices;
        match answer {
            Answer::Check { device, ticket, on } => devices[device].check_done(ticket, on),
            Answer::Act { device, ticket, result } => devices[device].action_done(ticket, result, Instant::now()),
            Answer::Greeted { device } => devices[device].greet = false,
            Answer::Report(report) => self.panel.report(report),
        }
        self.refresh(hwnd);
    }

    /// Brings the screen in line with the state. Draws only if something visible changed.
    fn refresh(&mut self, hwnd: HWND) {
        self.panel.tick(Instant::now());
        self.log_changes();
        let animating = self.panel.animating();
        if animating != self.animating {
            self.animating = animating;
            unsafe {
                if animating {
                    self.panel.frame = 0;
                    SetTimer(Some(hwnd), FRAME_TIMER, FRAME, None);
                } else {
                    let _ = KillTimer(Some(hwnd), FRAME_TIMER);
                }
            }
        }
        let tip = match (&self.config_error, self.panel.hover) {
            (_, None) => String::new(),
            (Some(error), _) => error.clone(),
            (None, Some(spot)) => self.panel.tip(spot).to_string(),
        };
        if tip != self.tip {
            unsafe { tool(hwnd, self.tooltip, TTM_UPDATETIPTEXTW, &tip) };
            self.tip = tip;
        }
        let (looks, scale) = (self.panel.looks(), scale_of(hwnd));
        if (&looks, scale) != (&self.drawn.0, self.drawn.1) {
            if let Some(image) = self.painter.paint(&looks, &self.panel.grid(scale), scale) {
                let _ = unsafe { self.show(hwnd, &image, scale) };
            }
            self.drawn = (looks, scale);
        }
    }

    unsafe fn show(&self, hwnd: HWND, image: &tiny_skia::Pixmap, scale: f32) -> Result<()> {
        let (width, height) = (image.width() as i32, image.height() as i32);
        let (x, y) = self.place.to_pixels(height, primary_area(), scale);
        let (x, y) = place::fit(x, y, width, height, nearest_area(x, y, width, height), scale, false);

        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                biHeight: -height, // top row first
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
        let out = std::slice::from_raw_parts_mut(bits as *mut u8, (width * height * 4) as usize);
        for (to, from) in out.chunks_exact_mut(4).zip(image.data().chunks_exact(4)) {
            to.copy_from_slice(&[from[2], from[1], from[0], from[3]]);
        }
        let memory = CreateCompatibleDC(None);
        let before = SelectObject(memory, bitmap.into());
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA as u8,
            ..Default::default()
        };
        let result = UpdateLayeredWindow(
            hwnd, None,
            Some(&POINT { x, y }),
            Some(&SIZE { cx: width, cy: height }),
            Some(memory),
            Some(&POINT::default()),
            COLORREF(0),
            Some(&blend),
            ULW_ALPHA,
        );
        SelectObject(memory, before);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(memory);
        result
    }
}
