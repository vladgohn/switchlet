//! Ways to find out whether something is on. Every one has a hard time limit and runs on its own thread.

use std::io::{self, Read};
use std::net::{IpAddr, SocketAddr, TcpStream, ToSocketAddrs};
use std::os::windows::{io::AsRawHandle, process::CommandExt};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{CloseHandle, HANDLE, WAIT_OBJECT_0};
use windows::Win32::NetworkManagement::IpHelper::*;
use windows::Win32::System::JobObjects::*;
use windows::Win32::System::Threading::{WaitForSingleObject, CREATE_NO_WINDOW};

const OUTPUT_LIMIT: u64 = 64 * 1024;

#[derive(Clone, PartialEq, Debug)]
pub enum Check {
    /// `ttl_below`: a sleeping Mac answers with TTL 255, an awake one with 64.
    Ping { host: String, limit: Duration, ttl_below: Option<u8> },
    Tcp { address: String, limit: Duration },
    /// On if the program succeeds and, when given, its output contains the text.
    Run { program: String, args: Vec<String>, contains: Option<String>, limit: Duration },
    /// All of them, in this order. Stops at the first miss, the rest never run.
    All(Vec<Check>),
    /// The first one that answers is enough.
    Any(Vec<Check>),
}

/// The system SSH client with the keys and settings of the user. Never asks for anything and never hangs.
pub fn ssh(host: &str, command: &str) -> (String, Vec<String>) {
    let root = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into());
    let mut args: Vec<String> = Vec::new();
    for option in ["BatchMode=yes", "ConnectTimeout=3", "LogLevel=ERROR", "ServerAliveInterval=2", "ServerAliveCountMax=1"] {
        args.extend(["-o".into(), option.into()]);
    }
    args.extend(["--".into(), host.into(), command.into()]);
    (format!("{root}\\System32\\OpenSSH\\ssh.exe"), args)
}

impl Check {
    pub fn is_on(&self) -> bool {
        match self {
            Check::Ping { host, limit, ttl_below } => {
                ping(host, *limit).is_some_and(|ttl| ttl_below.is_none_or(|max| ttl < max))
            }
            Check::Tcp { address, limit } => address
                .to_socket_addrs()
                .ok()
                .and_then(|mut found| found.next())
                .is_some_and(|a: SocketAddr| TcpStream::connect_timeout(&a, *limit).is_ok()),
            Check::Run { program, args, contains, limit } => run(program, args, *limit)
                .is_ok_and(|out| contains.as_ref().is_none_or(|t| out.to_lowercase().contains(&t.to_lowercase()))),
            Check::All(checks) => checks.iter().all(Check::is_on),
            Check::Any(checks) => checks.iter().any(Check::is_on),
        }
    }
}

/// Returns the TTL of the answer.
fn ping(host: &str, limit: Duration) -> Option<u8> {
    let address = (host, 0).to_socket_addrs().ok()?.find_map(|a| match a.ip() {
        IpAddr::V4(v4) => Some(u32::from_ne_bytes(v4.octets())),
        IpAddr::V6(_) => None,
    })?;
    unsafe {
        let icmp = IcmpCreateFile().ok()?;
        let data = [0u8; 8];
        // u64 keeps the buffer aligned for the reply structure
        let mut buffer = [0u64; 32];
        let count = IcmpSendEcho(
            icmp,
            address,
            data.as_ptr() as _,
            data.len() as u16,
            None,
            buffer.as_mut_ptr() as _,
            size_of_val(&buffer) as u32,
            limit.as_millis() as u32,
        );
        let _ = IcmpCloseHandle(icmp);
        let reply = &*(buffer.as_ptr() as *const ICMP_ECHO_REPLY);
        (count > 0 && reply.Status == 0).then_some(reply.Options.Ttl)
    }
}

/// A program together with everything it starts.
pub struct Job(HANDLE);
unsafe impl Send for Job {}

impl Job {
    /// `bound`: the program dies when the job is closed, even if Switchlet crashes.
    pub fn with(child: &Child, bound: bool) -> Result<Self, String> {
        unsafe {
            let job = Job(CreateJobObjectW(None, None).map_err(|e| e.message())?);
            if bound {
                let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
                limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
                let size = size_of_val(&limits) as u32;
                SetInformationJobObject(job.0, JobObjectExtendedLimitInformation, &limits as *const _ as _, size)
                    .map_err(|e| e.message())?;
            }
            AssignProcessToJobObject(job.0, HANDLE(child.as_raw_handle())).map_err(|e| e.message())?;
            Ok(job)
        }
    }

    pub fn kill(&self) {
        unsafe {
            let _ = TerminateJobObject(self.0, 1);
        }
    }
}

impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

fn collect(mut pipe: impl Read + Send + 'static) -> Receiver<String> {
    let (to, from) = mpsc::channel();
    thread::spawn(move || {
        let mut kept = Vec::new();
        let _ = pipe.by_ref().take(OUTPUT_LIMIT).read_to_end(&mut kept);
        let _ = to.send(String::from_utf8_lossy(&kept).into_owned());
        let _ = io::copy(&mut pipe, &mut io::sink());
    });
    from
}

/// Runs a program without a window or a shell. When time is up, it dies together with everything it started.
/// Returns its output, or the last line it printed as the reason of the failure.
pub fn run(program: &str, args: &[String], limit: Duration) -> Result<String, String> {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW.0)
        .spawn()
        .map_err(|e| format!("{program}: {e}"))?;
    let job = Job::with(&child, false).inspect_err(|_| {
        let _ = child.kill();
    })?;
    let (out, err) = (collect(child.stdout.take().unwrap()), collect(child.stderr.take().unwrap()));
    let handle = HANDLE(child.as_raw_handle());
    if unsafe { WaitForSingleObject(handle, limit.as_millis() as u32) } != WAIT_OBJECT_0 {
        job.kill();
        return Err("No answer".into());
    }
    let status = child.wait().map_err(|e| e.to_string())?;
    // Something it left running may keep the output open for ever.
    let text = |from: Receiver<String>| from.recv_timeout(Duration::from_secs(1)).unwrap_or_default();
    let (out, err) = (text(out), text(err));
    if status.success() {
        return Ok(out);
    }
    let last = |text: &str| text.lines().rev().map(str::trim).find(|l| !l.is_empty()).map(String::from);
    Err(last(&err).or_else(|| last(&out)).unwrap_or_else(|| status.to_string()))
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;
    use std::time::Instant;

    const SHORT: Duration = Duration::from_millis(800);
    fn cmd(line: &str) -> (String, Vec<String>) {
        ("cmd.exe".into(), vec!["/c".into(), line.into()])
    }

    #[test]
    fn tcp_sees_an_open_and_a_closed_port() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap().to_string();
        let check = Check::Tcp { address, limit: SHORT };
        assert!(check.is_on());
        drop(listener);
        assert!(!check.is_on());
    }

    #[test]
    fn ping_reads_the_ttl() {
        let check = |ttl_below| Check::Ping { host: "127.0.0.1".into(), limit: SHORT, ttl_below };
        assert!(check(None).is_on());
        assert!(check(Some(255)).is_on());
        assert!(!check(Some(10)).is_on());
    }

    /// The sleeping Mac: a wrong TTL must stop the check before the SSH step, because SSH wakes it.
    #[test]
    fn a_wrong_ttl_never_reaches_the_next_step() {
        let marker = std::env::temp_dir().join(format!("switchlet-{}", std::process::id()));
        let (program, args) = cmd(&format!("echo x>{}", marker.display()));
        let step = |ttl| {
            Check::All(vec![
                Check::Ping { host: "127.0.0.1".into(), limit: SHORT, ttl_below: Some(ttl) },
                Check::Run { program: program.clone(), args: args.clone(), contains: None, limit: SHORT * 5 },
            ])
        };
        assert!(!step(10).is_on());
        assert!(!marker.exists());
        assert!(step(255).is_on());
        assert!(marker.exists());
        let _ = std::fs::remove_file(marker);
    }

    #[test]
    fn a_hung_program_and_its_children_are_killed_on_time() {
        // The inner ping keeps the output open: if it survived, this would last 30 s.
        let (program, args) = cmd("cmd /c ping -n 30 127.0.0.1");
        let started = Instant::now();
        assert!(run(&program, &args, SHORT).unwrap_err() == "No answer");
        assert!(started.elapsed() < Duration::from_secs(4));
    }

    #[test]
    fn a_failure_reports_the_last_line() {
        let (program, args) = cmd("echo first& echo the reason 1>&2& exit 3");
        assert_eq!(run(&program, &args, SHORT * 5).unwrap_err(), "the reason");
    }
}
