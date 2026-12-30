//! What a click does and how each state looks. Knows nothing about windows or networks.

use crate::action::Action;
use crate::check::Check;
use crate::config::{Busy, Config, Source, Style};
use crate::device::{Device, Operation, Seen};
use crate::layout::Grid;
use crate::stream::Report;
use crate::theme::{self, Rgba};
use std::time::{Duration, Instant};

const HOURGLASS: [&str; 3] = ["timer-sand", "timer-sand-complete", "timer-sand-paused"];
/// A failed `once_on` program is tried again after this time.
const GREET_AGAIN: Duration = Duration::from_secs(10);

/// One button, ready to be drawn.
#[derive(Clone, PartialEq, Debug)]
pub struct Look {
    pub at: (usize, usize),
    pub span: usize,
    pub icon: Option<String>,
    pub label: Option<String>,
    pub icon_ink: Rgba,
    pub label_ink: Rgba,
    pub fill: Rgba,
}

/// Something under the mouse.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Spot {
    Button(usize),
    Guard(usize),
}

/// Work for a background thread.
#[derive(Clone, PartialEq, Debug)]
pub enum Work {
    Check { device: usize, ticket: u32, check: Check },
    Act { device: usize, ticket: u32, action: Action, limit: Duration },
    Greet { device: usize, action: Action },
    Open(String),
}

pub struct Panel {
    pub config: Config,
    pub devices: Vec<Device>,
    pub armed: Option<usize>,
    pub hover: Option<Spot>,
    pub frame: usize,
    greeted: Option<Instant>,
}

impl Panel {
    pub fn new(config: Config) -> Self {
        let devices = config.buttons.iter().map(|_| Device::new()).collect();
        Self { config, devices, armed: None, hover: None, frame: 0, greeted: None }
    }

    pub fn grid(&self, scale: f32) -> Grid {
        Grid::new(&self.config.columns, self.config.rows, scale)
    }

    pub fn hit(&self, grid: &Grid, x: i32, y: i32) -> Option<Spot> {
        let inside = |at: (usize, usize), span| {
            let r = grid.cell(at.0, at.1, span);
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        };
        self.config.buttons.iter().enumerate().find_map(|(i, b)| {
            if self.visible(i) && inside(b.at, b.span) {
                Some(Spot::Button(i))
            } else if b.guard.as_ref().is_some_and(|g| inside(g.at, 1)) {
                Some(Spot::Guard(i))
            } else {
                None
            }
        })
    }

    /// A button without actions is only a light: no highlight, no hand cursor.
    pub fn clickable(&self, spot: Spot) -> bool {
        let Spot::Button(i) = spot else { return true };
        let b = &self.config.buttons[i];
        b.target.is_some() || b.on.is_some() || b.off.is_some() || b.open.is_some()
    }

    /// A guarded button hides until it is armed.
    fn visible(&self, button: usize) -> bool {
        self.config.buttons[button].guard.is_none() || self.armed == Some(button)
    }

    /// Something changes with time: the hourglass turns or a red button waits to become grey.
    pub fn animating(&self) -> bool {
        self.devices.iter().any(|d| d.operation != Operation::None)
    }

    pub fn busy(&self) -> bool {
        self.devices.iter().any(|d| d.busy() || d.acting)
    }

    pub fn checks(&mut self, now: Instant) -> Vec<Work> {
        self.settle();
        let mut work = Vec::new();
        let may_greet = self.greeted.is_none_or(|at| now >= at + GREET_AGAIN);
        for (device, b) in self.config.buttons.iter().enumerate() {
            if let (Some(action), true, true) = (&b.once_on, self.devices[device].greet, may_greet) {
                self.greeted = Some(now);
                work.push(Work::Greet { device, action: action.clone() });
            }
            let Some(Source::Poll { check, every }) = &b.source else { continue };
            let host_off = b.needs.is_some_and(|n| self.devices[n].seen != Seen::On);
            let d = &mut self.devices[device];
            let early = !d.busy() && d.checked.is_some_and(|at| now < at + *every);
            // While the action program runs, the state only flickers.
            if host_off || d.acting || early {
                continue;
            }
            if let Some(ticket) = d.begin_check(now) {
                work.push(Work::Check { device, ticket, check: check.clone() });
            }
        }
        work
    }

    pub fn report(&mut self, report: Report) {
        for (device, b) in self.config.buttons.iter().enumerate() {
            if matches!(&b.source, Some(Source::Stream(name)) if *name == report.name) {
                let d = &mut self.devices[device];
                if report.away {
                    d.set(Seen::Off); // it has left this computer, which may be what a click asked for
                }
                d.set(if report.on { Seen::On } else { Seen::Off });
                d.away = report.away;
                d.fault = report.fault.clone();
            }
        }
    }

    pub fn tick(&mut self, now: Instant) {
        self.devices.iter_mut().for_each(|d| d.tick(now));
        self.settle();
    }

    /// A device whose host is off is off too, whatever was seen last.
    fn settle(&mut self) {
        for (device, b) in self.config.buttons.iter().enumerate() {
            if b.needs.is_some_and(|n| self.devices[n].seen == Seen::Off) {
                self.devices[device].set(Seen::Off);
            }
        }
    }

    fn start(&mut self, device: usize, goal: Seen, action: Action, now: Instant) -> Vec<Work> {
        let limit = self.config.buttons[device].limit;
        let mut work = Vec::new();
        if let Some(ticket) = self.devices[device].start(goal, limit, now) {
            if let (Some(host), Seen::On) = (self.config.buttons[device].needs, goal) {
                if let Some(wake) = self.config.buttons[host].on.clone() {
                    work.extend(self.start(host, Seen::On, wake, now));
                }
            }
            work.push(Work::Act { device, ticket, action, limit });
        }
        work
    }

    pub fn click(&mut self, spot: Spot, now: Instant) -> Vec<Work> {
        let index = match spot {
            Spot::Guard(i) => {
                self.armed = if self.armed == Some(i) { None } else { Some(i) };
                return Vec::new();
            }
            Spot::Button(i) => i,
        };
        let b = &self.config.buttons[index];
        if let Some((device, action)) = b.target.clone() {
            self.armed = None;
            return self.start(device, Seen::Off, action, now);
        }
        if self.devices[index].away {
            return Vec::new();
        }
        let on = self.devices[index].seen == Seen::On;
        match (on, &b.on, &b.off, &b.open) {
            (true, _, _, Some(address)) => vec![Work::Open(address.clone())],
            (true, _, Some(off), _) => self.start(index, Seen::Off, off.clone(), now),
            (false, Some(on), _, _) => self.start(index, Seen::On, on.clone(), now),
            _ => Vec::new(),
        }
    }

    /// Only what the button does not show by itself: what a click does, or what went wrong.
    pub fn tip(&self, spot: Spot) -> &str {
        let Spot::Button(index) = spot else { return "" };
        let (b, d) = (&self.config.buttons[index], &self.devices[index]);
        if b.target.is_some() {
            return &b.tip;
        }
        match (&d.operation, &d.fault, d.seen) {
            (Operation::Failed { reason, .. }, _, _) => reason,
            (Operation::Busy { .. }, _, _) => &b.tip_busy,
            (_, Some(fault), _) => fault,
            (_, _, Seen::On) if d.away => "",
            (_, _, Seen::On) => &b.tip_on,
            (_, _, Seen::Off) => &b.tip_off,
            (_, _, Seen::Unknown) => "",
        }
    }

    pub fn looks(&self) -> Vec<Look> {
        let mut looks = Vec::new();
        for (index, b) in self.config.buttons.iter().enumerate() {
            let fill = |spot| if self.hover == Some(spot) { theme::SURFACE_HOVER } else { theme::SURFACE };
            if let Some(guard) = &b.guard {
                let armed = self.armed == Some(index);
                let ink = if armed { theme::ACCENT } else { theme::CAUTION };
                looks.push(Look {
                    at: guard.at,
                    span: 1,
                    icon: None,
                    label: Some(if armed { &guard.armed } else { &guard.label }.clone()),
                    icon_ink: ink,
                    label_ink: ink,
                    fill: fill(Spot::Guard(index)),
                });
            }
            if !self.visible(index) {
                continue;
            }
            let d = &self.devices[index];
            let ink = match b.style {
                Style::Accent => theme::ACCENT,
                Style::Danger => theme::DANGER,
                Style::State if d.fault.is_some() => theme::DANGER,
                Style::State if d.seen == Seen::On && b.style_on == Style::Accent && !d.away => theme::ACCENT,
                Style::State if d.seen == Seen::On => theme::ON,
                Style::State => theme::OFF,
            };
            let icon = if d.seen == Seen::On { b.icon_on.as_ref().or(b.icon.as_ref()) } else { b.icon.as_ref() };
            let mut look = Look {
                at: b.at,
                span: b.span,
                icon: icon.cloned(),
                label: b.label.clone(),
                icon_ink: ink,
                label_ink: ink,
                fill: fill(Spot::Button(index)),
            };
            if b.style == Style::Danger && self.hover == Some(Spot::Button(index)) {
                look.fill = theme::DANGER_HOVER;
            }
            match &d.operation {
                Operation::Busy { .. } if b.busy == Busy::Hourglass => {
                    look.icon = Some(HOURGLASS[self.frame % HOURGLASS.len()].into());
                    look.icon_ink = theme::BUSY;
                }
                Operation::Busy { .. } => (look.icon_ink, look.label_ink) = (theme::BUSY, theme::BUSY),
                Operation::Failed { .. } => (look.icon_ink, look.label_ink) = (theme::DANGER, theme::DANGER),
                Operation::None => {}
            }
            looks.push(look);
        }
        looks
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn panel(seen: Seen) -> Panel {
        let config = crate::config::parse(include_str!("../assets/example/panel.toml"), include_str!("../assets/example/devices.toml"), "C:\\app".as_ref()).unwrap();
        let mut p = Panel::new(config);
        p.devices.iter_mut().for_each(|d| d.set(seen));
        p
    }
    fn id(p: &Panel, name: &str) -> usize {
        p.config.buttons.iter().position(|b| b.id == name).unwrap()
    }
    fn click(p: &mut Panel, name: &str) -> Vec<Work> {
        let i = id(p, name);
        p.click(Spot::Button(i), Instant::now())
    }
    /// Which devices start an action.
    fn acts(p: &Panel, work: &[Work]) -> Vec<String> {
        work.iter()
            .filter_map(|w| match w { Work::Act { device, .. } => Some(p.config.buttons[*device].id.clone()), _ => None })
            .collect()
    }
    fn checked(p: &mut Panel, name: &str, now: Instant) -> bool {
        let i = id(p, name);
        p.checks(now).iter().any(|w| matches!(w, Work::Check { device, .. } if *device == i))
    }

    #[test]
    fn power_is_hidden_until_armed_and_disarms_itself() {
        let mut p = panel(Seen::On);
        let grid = p.grid(1.0);
        assert_eq!(p.hit(&grid, 125, 10), None);
        let arm = p.hit(&grid, 100, 10).unwrap();
        assert!(p.click(arm, Instant::now()).is_empty());
        let power = p.hit(&grid, 125, 10).unwrap();
        let work = p.click(power, Instant::now());
        assert_eq!(acts(&p, &work), ["turbo"]);
        assert_eq!(p.armed, None);
    }

    #[test]
    fn a_plain_click_never_turns_a_computer_off() {
        let mut p = panel(Seen::On);
        for name in ["turbo", "mini", "mega"] {
            assert!(click(&mut p, name).is_empty());
        }
    }

    #[test]
    fn double_click_starts_one_action() {
        let mut p = panel(Seen::Off);
        assert_eq!(click(&mut p, "nano").len(), 1);
        assert!(click(&mut p, "nano").is_empty());
    }

    #[test]
    fn dr_wakes_turbo_but_never_turns_it_off() {
        let mut p = panel(Seen::Off);
        let work = click(&mut p, "dr");
        assert_eq!(acts(&p, &work), ["turbo", "dr"]);
        let mut p = panel(Seen::On);
        let work = click(&mut p, "dr");
        assert_eq!(acts(&p, &work), ["dr"]);
    }

    #[test]
    fn dr_follows_turbo_and_rests_while_its_script_runs() {
        let (mut p, now) = (panel(Seen::On), Instant::now());
        assert!(checked(&mut p, "dr", now));
        click(&mut p, "dr");
        assert!(!checked(&mut p, "dr", now + Duration::from_secs(60)));
        let mut p = panel(Seen::On);
        let turbo = id(&p, "turbo");
        p.devices[turbo].set(Seen::Off);
        assert!(!checked(&mut p, "dr", now));
        assert_eq!(p.devices[id(&p, "dr")].seen, Seen::Off);
    }

    #[test]
    fn hourglass_keeps_the_label_and_failure_is_red() {
        let mut p = panel(Seen::Off);
        click(&mut p, "mega");
        let mega = id(&p, "mega");
        let at = p.config.buttons[mega].at;
        let look = |p: &Panel| p.looks().into_iter().find(|l| l.at == at).unwrap();
        assert_eq!((look(&p).icon.unwrap().as_str(), look(&p).icon_ink, look(&p).label_ink), ("timer-sand", theme::BUSY, theme::OFF));
        p.tick(Instant::now() + Duration::from_secs(181));
        assert_eq!(look(&p).label_ink, theme::DANGER);
        assert_eq!(p.tip(Spot::Button(mega)), "No answer");
    }

    #[test]
    fn hover_changes_only_the_fill() {
        let mut p = panel(Seen::On);
        let before = p.looks();
        p.hover = Some(Spot::Button(0));
        let after = p.looks();
        assert_eq!(Look { fill: theme::SURFACE, ..after[0].clone() }, before[0]);
        assert_eq!(after[0].fill, theme::SURFACE_HOVER);
        assert_eq!(after[1..], before[1..]);
    }

    #[test]
    fn helper_reports_change_the_icon_and_show_faults() {
        let mut p = panel(Seen::Off);
        let pad = id(&p, "pad");
        let at = p.config.buttons[pad].at;
        let mut look = |away, fault: Option<&str>| {
            p.report(Report { name: "pad".into(), on: true, away, fault: fault.map(String::from) });
            p.looks().into_iter().find(|l| l.at == at).unwrap()
        };
        assert_eq!((look(true, None).icon.unwrap().as_str(), look(true, None).icon_ink), ("xbox-pad", theme::ON));
        assert_eq!(look(false, None).icon_ink, theme::ACCENT);
        assert_eq!(look(false, Some("No input")).icon_ink, theme::DANGER);
    }

    #[test]
    fn a_pad_with_the_console_is_left_alone_and_a_release_may_end_there() {
        let mut p = panel(Seen::Off);
        let pad = id(&p, "pad");
        let report = |away| Report { name: "pad".into(), on: true, away, fault: None };
        p.report(report(true));
        assert!(click(&mut p, "pad").is_empty());
        assert_eq!(p.tip(Spot::Button(pad)), "");
        p.report(report(false));
        assert_eq!(click(&mut p, "pad").len(), 1);
        p.report(report(true));
        assert!(!p.devices[pad].busy());
    }

    #[test]
    fn the_console_is_only_a_light() {
        for seen in [Seen::Off, Seen::On] {
            let mut p = panel(seen);
            let xbox = id(&p, "xbox");
            assert!(!p.clickable(Spot::Button(xbox)));
            assert!(click(&mut p, "xbox").is_empty());
            assert!(p.clickable(Spot::Button(0)));
        }
    }

    #[test]
    fn the_greeting_runs_until_it_succeeds() {
        let (mut p, now) = (panel(Seen::Off), Instant::now());
        let turbo = id(&p, "turbo");
        let greets = |p: &mut Panel, s| p.checks(now + Duration::from_secs(s)).iter().any(|w| matches!(w, Work::Greet { .. }));
        assert!(!greets(&mut p, 0));
        p.devices[turbo].set(Seen::On);
        assert!(greets(&mut p, 1));
        assert!(!greets(&mut p, 5));
        assert!(greets(&mut p, 12));
        p.devices[turbo].greet = false;
        p.devices[turbo].set(Seen::On);
        assert!(!greets(&mut p, 60));
    }
}
