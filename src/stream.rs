//! Long-running helpers that print a line per change: `<name> on|off|away [what is wrong]`.
//! `away`: works, but with another machine, so there is nothing to do here.

use crate::check::Job;
use std::io::{BufRead, BufReader, Read};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::System::Threading::CREATE_NO_WINDOW;

const LINE_LIMIT: u64 = 300;

#[derive(PartialEq, Debug)]
pub struct Report {
    pub name: String,
    pub on: bool,
    pub away: bool,
    pub fault: Option<String>,
}

fn read(line: &str) -> Option<Report> {
    let mut parts = line.trim().splitn(3, ' ');
    let name = parts.next()?.to_string();
    let (on, away) = match parts.next()? {
        "on" => (true, false),
        "away" => (true, true),
        "off" => (false, false),
        _ => return None,
    };
    Some(Report { name, on, away, fault: parts.next().map(String::from) })
}

/// Stops the helper when dropped.
pub struct Stream {
    stop: Arc<AtomicBool>,
    job: Arc<Mutex<Option<Job>>>,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(job) = self.job.lock().unwrap().take() {
            job.kill();
        }
    }
}

impl Stream {
    /// Starts the helper again if it ends by itself.
    pub fn start(command: Vec<String>, tell: impl Fn(Report) + Send + 'static) -> Self {
        let stream = Self { stop: Arc::default(), job: Arc::default() };
        let (stop, slot) = (stream.stop.clone(), stream.job.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::SeqCst) {
                let child = Command::new(&command[0])
                    .args(&command[1..])
                    .stdin(Stdio::null())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(CREATE_NO_WINDOW.0)
                    .spawn();
                if let Ok(mut child) = child {
                    {
                        // Under the lock, so a stop cannot slip between the start and the job.
                        let mut slot = slot.lock().unwrap();
                        *slot = Job::with(&child, true).ok();
                        if slot.is_none() || stop.load(Ordering::SeqCst) {
                            let _ = child.kill();
                        }
                    }
                    let mut out = BufReader::new(child.stdout.take().unwrap());
                    let mut line = String::new();
                    while matches!(out.by_ref().take(LINE_LIMIT).read_line(&mut line), Ok(n) if n > 0) {
                        if let Some(report) = read(&line) {
                            tell(report);
                        }
                        line.clear();
                    }
                    let _ = child.wait();
                    slot.lock().unwrap().take();
                }
                if !stop.load(Ordering::SeqCst) {
                    std::thread::sleep(Duration::from_secs(10));
                }
            }
        });
        stream
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Instant;

    #[test]
    fn lines() {
        assert_eq!(read("pad on\r\n"), Some(Report { name: "pad".into(), on: true, away: false, fault: None }));
        assert_eq!(read("pad on No input").unwrap().fault.unwrap(), "No input");
        assert!(read("pad away").unwrap().away);
        assert_eq!(read("garbage"), None);
        assert_eq!(read("pad maybe"), None);
    }

    #[test]
    fn reports_and_stops() {
        let (to, from) = mpsc::channel();
        let command = ["cmd.exe", "/c", "echo pad on& ping -n 30 127.0.0.1 >nul"].map(String::from).to_vec();
        let stream = Stream::start(command, move |r| to.send(r).unwrap());
        assert!(from.recv_timeout(Duration::from_secs(5)).unwrap().on);
        let started = Instant::now();
        drop(stream);
        // The sender lives in the thread: the channel closes when the thread has ended.
        assert!(matches!(from.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected)));
        assert!(started.elapsed() < Duration::from_secs(4));
    }
}
