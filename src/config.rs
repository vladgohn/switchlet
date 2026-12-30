//! panel.toml: what the buttons are, how to check them and what a click does.

use crate::action::{self, Action};
use crate::check::{ssh, Check};
use serde::Deserialize;
use std::path::Path;
use std::time::Duration;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    columns: Vec<f32>,
    #[serde(default)]
    button: Vec<ButtonText>,
    #[serde(default)]
    stream: Vec<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ButtonText {
    id: String,
    at: (usize, usize),
    #[serde(default = "one")]
    span: usize,
    icon: Option<String>,
    icon_on: Option<String>,
    label: Option<String>,
    #[serde(default)]
    style: Style,
    /// Colour of "on". Green if absent.
    #[serde(default)]
    style_on: Style,
    #[serde(default)]
    busy: Busy,
    #[serde(default = "three_minutes")]
    timeout: u64,
    needs: Option<String>,
    check: Option<CheckText>,
    on: Option<ActionText>,
    off: Option<ActionText>,
    open: Option<String>,
    once_on: Option<ActionText>,
    target: Option<String>,
    click: Option<ActionText>,
    guard: Option<Guard>,
    #[serde(default)]
    tip: String,
    #[serde(default)]
    tip_on: String,
    #[serde(default)]
    tip_off: String,
    #[serde(default)]
    tip_busy: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CheckText {
    ping: Option<Vec<String>>,
    ttl_below: Option<u8>,
    tcp: Option<String>,
    ssh: Option<String>,
    command: Option<String>,
    run: Option<Vec<String>>,
    contains: Option<String>,
    stream: Option<String>,
    every: Option<u64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ActionText {
    wake_on_lan: Option<Vec<String>>,
    ssh: Option<String>,
    command: Option<String>,
    run: Option<Vec<String>>,
    contains: Option<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    State,
    Accent,
    Danger,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Busy {
    /// The icon turns into an hourglass, the label keeps its colour.
    #[default]
    Hourglass,
    /// Icon and label turn amber.
    Tint,
}

#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Guard {
    pub at: (usize, usize),
    pub label: String,
    pub armed: String,
}

fn one() -> usize {
    1
}
fn three_minutes() -> u64 {
    180
}

pub enum Source {
    Poll { check: Check, every: Duration },
    /// A long-running helper reports it under this name.
    Stream(String),
}

pub struct Button {
    pub id: String,
    pub at: (usize, usize),
    pub span: usize,
    pub icon: Option<String>,
    pub icon_on: Option<String>,
    pub label: Option<String>,
    pub style: Style,
    pub style_on: Style,
    pub busy: Busy,
    pub limit: Duration,
    /// Off whenever that button is off. Starting this one shows that one as busy too.
    pub needs: Option<usize>,
    pub source: Option<Source>,
    pub on: Option<Action>,
    pub off: Option<Action>,
    pub open: Option<String>,
    /// Runs each time the device comes on, again and again until it succeeds.
    pub once_on: Option<Action>,
    /// A click turns that button off with this action.
    pub target: Option<(usize, Action)>,
    pub guard: Option<Guard>,
    pub tip: String,
    pub tip_on: String,
    pub tip_off: String,
    pub tip_busy: String,
}

pub struct Config {
    pub columns: Vec<f32>,
    pub rows: i32,
    pub buttons: Vec<Button>,
    pub streams: Vec<Vec<String>>,
}

/// `{app}` in programs and arguments is the folder of Switchlet.
pub fn parse(text: &str, app: &Path) -> Result<Config, String> {
    let file: File = toml::from_str(text).map_err(|e| {
        let line = e.span().map_or(1, |s| text[..s.start].matches('\n').count() + 1);
        format!("line {line}: {}", e.message())
    })?;
    let app = app.to_string_lossy();
    let expand = |args: Vec<String>| args.into_iter().map(|a| a.replace("{app}", &app)).collect::<Vec<_>>();
    let ids: Vec<String> = file.button.iter().map(|b| b.id.clone()).collect();
    let find = |from: &str, id: &str| ids.iter().position(|i| i == id).ok_or(format!("{from}: no button '{id}'"));

    let mut buttons = Vec::new();
    for b in file.button {
        let id = b.id;
        if ids.iter().filter(|i| **i == id).count() > 1 {
            return Err(format!("{id}: used twice"));
        }
        let act = |a: Option<ActionText>| a.map(|a| action(a, &expand)).transpose().map_err(|e| format!("{id}: {e}"));
        let end = b.at.1 + b.span;
        if b.at.0 == 0 || b.at.1 == 0 || b.span == 0 || end > file.columns.len() + 1 {
            return Err(format!("{id}: outside the grid"));
        }
        if b.guard.as_ref().is_some_and(|g| g.at.0 == 0 || g.at.1 == 0 || g.at.1 > file.columns.len()) {
            return Err(format!("{id}: guard outside the grid"));
        }
        let target = match (b.target, act(b.click)?) {
            (Some(t), Some(a)) => Some((find(&id, &t)?, a)),
            (None, None) => None,
            _ => return Err(format!("{id}: target and click go together")),
        };
        buttons.push(Button {
            at: b.at,
            span: b.span,
            icon: b.icon,
            icon_on: b.icon_on,
            label: b.label,
            style: b.style,
            style_on: b.style_on,
            busy: b.busy,
            limit: Duration::from_secs(b.timeout),
            needs: b.needs.map(|n| find(&id, &n)).transpose()?,
            source: b.check.map(|c| source(c, &expand)).transpose().map_err(|e| format!("{id}: {e}"))?,
            on: act(b.on)?,
            off: act(b.off)?,
            open: b.open,
            once_on: act(b.once_on)?,
            target,
            guard: b.guard,
            tip: b.tip,
            tip_on: b.tip_on,
            tip_off: b.tip_off,
            tip_busy: b.tip_busy,
            id,
        });
    }
    for (index, b) in buttons.iter().enumerate() {
        // Only one level: a chain could loop.
        if b.needs.is_some_and(|n| n == index || buttons[n].needs.is_some()) {
            return Err(format!("{}: the needed button must not need another one", b.id));
        }
    }
    let rows = buttons.iter().flat_map(|b| [Some(b.at.0), b.guard.as_ref().map(|g| g.at.0)]).flatten().max();
    let streams = file.stream.into_iter().map(expand).collect::<Vec<_>>();
    if streams.iter().any(Vec::is_empty) {
        return Err("stream: no program".into());
    }
    Ok(Config { columns: file.columns, rows: rows.ok_or("no buttons")? as i32, buttons, streams })
}

fn program(mut args: Vec<String>) -> Result<(String, Vec<String>), String> {
    if args.is_empty() {
        return Err("run: no program".into());
    }
    let program = args.remove(0);
    Ok((program, args))
}

fn source(c: CheckText, expand: &impl Fn(Vec<String>) -> Vec<String>) -> Result<Source, String> {
    if let Some(name) = c.stream {
        return Ok(Source::Stream(name));
    }
    let mut steps = Vec::new();
    if let Some(hosts) = c.ping {
        let limit = Duration::from_millis(700);
        steps.push(Check::Any(
            hosts.into_iter().map(|host| Check::Ping { host, limit, ttl_below: c.ttl_below }).collect(),
        ));
    }
    if let Some(address) = c.tcp {
        steps.push(Check::Tcp { address, limit: Duration::from_millis(800) });
    }
    let limit = Duration::from_secs(5);
    if let Some(host) = c.ssh {
        let (program, args) = ssh(&host, &c.command.ok_or("ssh needs a command")?);
        steps.push(Check::Run { program, args, contains: c.contains, limit });
    } else if let Some(run) = c.run {
        let (program, args) = program(expand(run))?;
        steps.push(Check::Run { program, args, contains: c.contains, limit });
    }
    if steps.is_empty() {
        return Err("empty check".into());
    }
    Ok(Source::Poll { check: Check::All(steps), every: Duration::from_secs(c.every.unwrap_or(0)) })
}

fn action(a: ActionText, expand: &impl Fn(Vec<String>) -> Vec<String>) -> Result<Action, String> {
    if let Some(macs) = a.wake_on_lan {
        return macs.iter().map(|m| action::mac(m).ok_or(format!("bad MAC {m}"))).collect::<Result<_, _>>().map(Action::Wake);
    }
    let (program, args) = match (a.ssh, a.run) {
        (Some(host), None) => ssh(&host, &a.command.ok_or("ssh needs a command")?),
        (None, Some(run)) => program(expand(run))?,
        _ => return Err("an action is wake_on_lan, ssh or run".into()),
    };
    Ok(Action::Run { program, args, contains: a.contains })
}

#[cfg(test)]
mod tests {
    use super::*;
    pub const EXAMPLE: &str = include_str!("../assets/example.toml");

    fn error(text: &str) -> String {
        parse(text, Path::new("C:\\app")).err().unwrap()
    }

    #[test]
    fn the_example_is_valid() {
        let config = parse(EXAMPLE, Path::new("C:\\app")).unwrap();
        assert_eq!((config.buttons.len(), config.rows, config.streams.len()), (9, 3, 1));
    }

    #[test]
    fn mistakes_name_the_line_or_the_button() {
        assert!(error("columns = [10]\n[[button]]\nid = \"a\"\nat = [1, 1]\ncolour = 3\n").starts_with("line 5:"));
        assert!(error("columns = [10]\n[[button]]\nid = \"a\"\nat = [1, 2]\n").contains("a: outside the grid"));
        assert!(error("columns = [10]\n[[button]]\nid = \"a\"\nat = [1, 1]\nneeds = \"b\"\n").contains("no button 'b'"));
        assert!(error("columns = [10]\n[[button]]\nid = \"a\"\nat = [1, 1]\non = { wake_on_lan = [\"12\"] }\n").contains("bad MAC"));
    }

    #[test]
    fn app_folder_is_filled_in() {
        let text = "columns = [10]\nstream = [[\"{app}\\\\x.exe\", \"a\"]]\n[[button]]\nid = \"a\"\nat = [1, 1]\n";
        assert_eq!(parse(text, Path::new("C:\\app")).unwrap().streams[0][0], "C:\\app\\x.exe");
    }
}
