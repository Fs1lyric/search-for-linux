//! Port of ExtensionNative.swift — Chrome native messaging hosts.
#[cfg(test)]
mod tests;

use gio::glib;
use serde_json::{Value, json};
use std::path::PathBuf;

fn origin(id: &str) -> String {
    format!("chrome-extension://{id}/")
}

// ExtensionNative.swift 63–108. Linux Chromium profiles and /etc replace
// macOS Application Support. Keep the probe first and Vivaldi/Opera last.
fn folders() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if crate::store::testing() {
        dirs.push(crate::store::folder().join("NativeMessagingHosts"));
    }
    let profile = |browser: &str| {
        glib::user_config_dir()
            .join(browser)
            .join("NativeMessagingHosts")
    };
    dirs.extend(
        [
            "google-chrome",
            "chromium",
            "microsoft-edge",
            "BraveSoftware/Brave-Browser",
            "google-chrome-for-testing",
        ]
        .map(profile),
    );
    dirs.extend(
        [
            "/etc/opt/chrome/native-messaging-hosts",
            "/etc/chromium/native-messaging-hosts",
            "/etc/opt/edge/native-messaging-hosts",
            "/etc/opt/chrome_for_testing/native-messaging-hosts",
        ]
        .map(PathBuf::from),
    );
    dirs.extend(["vivaldi", "opera"].map(profile));
    dirs
}

fn host_in(name: &str, id: &str, dirs: &[PathBuf]) -> Result<PathBuf, String> {
    if !name.split('.').all(|part| {
        !part.is_empty()
            && part
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    }) {
        return Err("Invalid native messaging host name".into());
    }
    const MISSING: &str = "Specified native messaging host not found.";
    for dir in dirs {
        let Ok(bytes) = std::fs::read(dir.join(format!("{name}.json"))) else {
            continue;
        };
        let Ok(manifest) = serde_json::from_slice::<Value>(&bytes) else {
            continue;
        };
        let Some(path) = manifest["path"].as_str() else {
            continue;
        };
        let allowed = manifest["allowed_origins"].as_array();
        if !allowed.is_some_and(|a| {
            a.iter().all(Value::is_string) && a.contains(&Value::String(origin(id)))
        }) {
            return Err("Access to the specified native messaging host is forbidden.".into());
        }
        let program = dir.join(path);
        let path =
            std::ffi::CString::new(program.as_os_str().as_encoded_bytes()).map_err(|_| MISSING)?;
        // SAFETY: path is NUL-terminated and lives through access().
        if unsafe { libc::access(path.as_ptr(), libc::X_OK) } != 0 {
            return Err(MISSING.into());
        }
        return Ok(program);
    }
    Err(MISSING.into())
}

use futures_channel::oneshot;
use gio::prelude::*;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::ffi::OsStr;
use std::rc::Rc;
use std::time::{Duration, Instant};

const EXIT_GRACE: Duration = Duration::from_millis(1500);
const KILL_GRACE: Duration = Duration::from_secs(2);
const FRAME_CAP: usize = 1 << 20;
const EXITED: &str = "Native host has exited.";

fn later(delay: Duration, action: impl FnOnce() + 'static) {
    glib::MainContext::ref_thread_default().spawn_local(async move {
        glib::timeout_future(delay).await;
        action();
    });
}

type Reply = Result<Value, String>;
type Waiter = (usize, oneshot::Sender<Reply>);

// ExtensionNative.swift 240–460. GIO serializes callbacks on our main
// context. Both pipes use asynchronous I/O so a blocked write cannot
// hold up the stop signals or a final reply.
struct HostPipe {
    process: gio::Subprocess,
    name: String,
    cancel: gio::Cancellable,
    buffer: RefCell<Vec<u8>>,
    writes: RefCell<VecDeque<(Vec<u8>, Option<usize>)>>,
    writing: Cell<bool>,
    waiters: RefCell<VecDeque<Waiter>>,
    next: Cell<usize>,
    stopped: Cell<bool>,
    output_closed: Cell<bool>,
    finished: Cell<bool>,
    ending: Cell<bool>,
    on_message: Box<dyn Fn(Value)>,
    on_exit: Box<dyn Fn()>,
    /// A connected host runs in a process group of its own, as Chrome
    /// launches it, and the whole group is stopped with the connection
    /// (idea 1549: 181 copies of 1Password's helper left running). A
    /// one-shot host (sendNativeMessage) is stopped by its pid alone, so a
    /// program it starts for the user (a player, an editor) runs on.
    group: Cell<i32>,
    /// Our two pipes' inodes, and when the host started (clock ticks since
    /// boot), by which a process outside the group that holds the
    /// connection is found: it holds one of these pipes and started after.
    ours: RefCell<Vec<u64>>,
    began: Cell<u64>,
}

thread_local! {
    /// Every host running, so Search quitting stops them all (stop_all).
    static RUNNING: RefCell<Vec<std::rc::Weak<HostPipe>>> = const { RefCell::new(Vec::new()) };
}

impl HostPipe {
    fn start(
        argv: &[&OsStr],
        name: &str,
        whole_group: bool,
        message: impl Fn(Value) + 'static,
        exit: impl Fn() + 'static,
        terminated: impl FnOnce(String) + 'static,
    ) -> Result<Rc<Self>, String> {
        use gio::SubprocessFlags as Flags;
        let launcher =
            gio::SubprocessLauncher::new(Flags::STDIN_PIPE | Flags::STDOUT_PIPE | Flags::STDERR_SILENCE);
        if whole_group {
            launcher.set_child_setup(|| unsafe {
                libc::setpgid(0, 0);
            });
        }
        let process = launcher
            .spawn(argv)
            .map_err(|e| format!("Native host could not start: {e}"))?;
        let pipe = Rc::new(Self {
            process,
            name: name.into(),
            cancel: gio::Cancellable::new(),
            buffer: Default::default(),
            writes: Default::default(),
            writing: Cell::new(false),
            waiters: Default::default(),
            next: Cell::new(0),
            stopped: Cell::new(false),
            output_closed: Cell::new(false),
            finished: Cell::new(false),
            ending: Cell::new(false),
            on_message: Box::new(message),
            on_exit: Box::new(exit),
            group: Cell::new(0),
            ours: RefCell::new(Vec::new()),
            began: Cell::new(0),
        });
        if whole_group {
            if let Some(pid) = pipe.pid() {
                pipe.group.set(pid);
                pipe.began.set(procs::began(pid).unwrap_or(0));
                // Both ends of a pipe are one inode: the host's input and
                // output, read as it starts, are ours.
                *pipe.ours.borrow_mut() =
                    [0, 1].into_iter().filter_map(|fd| procs::pipe_inode(pid, fd)).collect();
            }
        }
        RUNNING.with(|r| {
            let mut all = r.borrow_mut();
            all.retain(|w| w.upgrade().is_some());
            all.push(Rc::downgrade(&pipe));
        });
        pipe.read();
        let p = pipe.clone();
        pipe.process
            .wait_async(gio::Cancellable::NONE, move |result| {
                let first = if p.stopped.get() {
                    "stopped by the browser"
                } else if p.output_closed.get() {
                    "its output closed first"
                } else {
                    "exited on its own"
                };
                let how = if let Err(e) = result {
                    e.to_string()
                } else if p.process.has_signaled() {
                    format!("signal {}", p.process.term_sig())
                } else {
                    format!("status {}", p.process.exit_status())
                };
                // A connected host that handed its work to a process of its
                // own keeps its connection, as in Chrome, where it ends when
                // the output closes (idea 1689).
                let handed_over = !p.stopped.get() && !p.output_closed.get() && p.handed_over();
                if handed_over {
                    terminated(format!("{how}, handed over to a process of its own that holds the connection"));
                } else {
                    terminated(format!("{how}, {first}"));
                }
                if p.stopped.get() || p.output_closed.get() {
                    p.finish();
                } else if handed_over {
                    // Read on: the output closing ends it.
                } else if !p.finished.get() {
                    later(EXIT_GRACE, move || {
                        p.finish();
                        p.end();
                    });
                }
            });
        Ok(pipe)
    }

    fn read(self: &Rc<Self>) {
        let p = self.clone();
        self.process.stdout_pipe().unwrap().read_bytes_async(
            65536,
            glib::Priority::DEFAULT,
            Some(&self.cancel),
            move |chunk| {
                if p.finished.get() || p.stopped.get() {
                    return;
                }
                if let Ok(bytes) = chunk
                    && !bytes.is_empty()
                {
                    p.take(&bytes);
                    if !p.ending.get() {
                        p.read();
                    }
                } else {
                    p.output_closed.set(true);
                    p.finish();
                    p.end();
                }
            },
        );
    }

    fn take(self: &Rc<Self>, chunk: &[u8]) {
        let mut buf = self.buffer.borrow_mut();
        buf.extend_from_slice(chunk);
        let mut offset = 0;
        while buf.len() - offset >= 4 {
            let len = u32::from_le_bytes(buf[offset..offset + 4].try_into().unwrap()) as usize;
            if len > FRAME_CAP {
                eprintln!("Host {} announced a message over 1 MB", self.name);
                buf.clear();
                self.finish();
                self.end();
                return;
            }
            let end = offset + 4 + len;
            if end > buf.len() {
                break;
            }
            if let Ok(value) = serde_json::from_slice(&buf[offset + 4..end]) {
                let waiter = self.waiters.borrow_mut().pop_front();
                if let Some((_, tx)) = waiter {
                    let _ = tx.send(Ok(value));
                } else {
                    (self.on_message)(value);
                }
            } else {
                eprintln!("Host {} sent a message that isn't JSON", self.name);
            }
            offset = end;
        }
        buf.drain(..offset);
    }

    fn wait(&self) -> Result<(usize, oneshot::Receiver<Reply>), String> {
        if self.finished.get() {
            return Err(EXITED.into());
        }
        let id = self.next.get();
        self.next.set(id + 1);
        let (tx, rx) = oneshot::channel();
        self.waiters.borrow_mut().push_back((id, tx));
        Ok((id, rx))
    }

    #[cfg(test)]
    fn read_one(&self) -> impl Future<Output = Reply> + use<> {
        let pending = self.wait();
        async move { pending?.1.await.map_err(|_| EXITED)? }
    }

    async fn request(self: &Rc<Self>, message: &Value) -> Reply {
        let (id, rx) = self.wait()?;
        if let Err(error) = self.enqueue(message, Some(id)) {
            self.write_failed(Some(id), error);
        }
        rx.await.map_err(|_| EXITED)?
    }

    fn write_failed(&self, id: Option<usize>, error: String) {
        if let Some(id) = id {
            let mut waiters = self.waiters.borrow_mut();
            if let Some(index) = waiters.iter().position(|w| w.0 == id) {
                let (_, tx) = waiters.remove(index).unwrap();
                let _ = tx.send(Err(error));
            }
        } else {
            eprintln!("A message to host {} wasn't sent: {error}", self.name);
        }
    }

    fn write(self: &Rc<Self>, message: &Value) -> Result<(), String> {
        self.enqueue(message, None)
    }

    fn enqueue(self: &Rc<Self>, message: &Value, id: Option<usize>) -> Result<(), String> {
        if self.ending.get() {
            return Err(EXITED.into());
        }
        let mut bytes = vec![0; 4];
        serde_json::to_writer(&mut bytes, message).map_err(|e| e.to_string())?;
        let len = bytes.len() - 4;
        if len > FRAME_CAP {
            return Err("Message too long for a native host".into());
        }
        bytes[..4].copy_from_slice(&(len as u32).to_le_bytes());
        self.writes.borrow_mut().push_back((bytes, id));
        self.flush();
        Ok(())
    }

    fn flush(self: &Rc<Self>) {
        if self.writing.get() {
            return;
        }
        let input = self.process.stdin_pipe().unwrap();
        if self.ending.get() {
            let _ = input.close(gio::Cancellable::NONE);
            return;
        }
        let Some((frame, id)) = self.writes.borrow_mut().pop_front() else {
            return;
        };
        self.writing.set(true);
        let p = self.clone();
        input.write_all_async(
            frame,
            glib::Priority::DEFAULT,
            Some(&self.cancel),
            move |result| {
                if let Err((_, e)) | Ok((_, _, Some(e))) = result {
                    p.write_failed(id, e.to_string());
                }
                p.writing.set(false);
                p.flush();
            },
        );
    }

    fn stop(self: &Rc<Self>) {
        self.stopped.set(true);
        if self.process.identifier().is_none() {
            self.finish();
        }
        self.end();
    }

    fn end(self: &Rc<Self>) {
        if self.ending.replace(true) {
            return;
        }
        self.cancel.cancel();
        self.writes.borrow_mut().clear();
        self.flush();
        let strays = self.strays();
        if !strays.is_empty() {
            eprintln!(
                "Host {} left {} process(es) outside its group holding its connection: stopped with it",
                self.name,
                strays.len()
            );
            procs::signal(&strays, libc::SIGTERM);
        }
        self.signal(libc::SIGTERM);
        let (process, group) = (self.process.clone(), self.group.get());
        later(KILL_GRACE, move || {
            procs::signal(&strays, libc::SIGKILL);
            if group > 0 {
                unsafe { libc::kill(-group, libc::SIGKILL) };
            } else if process.identifier().is_some() {
                process.force_exit()
            }
        });
    }

    fn pid(&self) -> Option<i32> {
        self.process.identifier().and_then(|s| s.parse().ok())
    }

    /// The host itself, or its whole group.
    fn signal(&self, signal: i32) {
        let group = self.group.get();
        if group > 0 {
            if unsafe { libc::kill(-group, 0) } == 0 {
                unsafe { libc::kill(-group, signal) };
            }
        } else if self.process.identifier().is_some() {
            self.process.send_signal(signal);
        }
    }

    fn group_runs(&self) -> bool {
        let group = self.group.get();
        if group > 0 {
            unsafe { libc::kill(-group, 0) == 0 }
        } else {
            self.process.identifier().is_some()
        }
    }

    /// Processes outside the host's group that hold its connection and
    /// started after it (a child that called setsid, a daemonized
    /// grandchild). Only a connected host's are looked for.
    fn strays(&self) -> Vec<(i32, u64)> {
        let ours = self.ours.borrow().clone();
        let began = self.began.get();
        if ours.is_empty() || began == 0 {
            return Vec::new();
        }
        procs::holders(&ours)
            .into_iter()
            .filter(|pid| Some(*pid) != self.pid())
            .filter_map(|pid| procs::began(pid).filter(|t| *t >= began).map(|t| (pid, t)))
            .collect()
    }

    /// Whether the host, gone, left its group or a stray holding the
    /// connection.
    fn handed_over(&self) -> bool {
        let group = self.group.get();
        if group == 0 {
            return false;
        }
        let group_alive = unsafe { libc::kill(-group, 0) == 0 };
        group_alive || !self.strays().is_empty()
    }

    fn finish(&self) {
        if self.finished.replace(true) {
            return;
        }
        self.waiters.borrow_mut().clear();
        (self.on_exit)();
    }
}

use crate::platform::web_extension::MessagePort;
use std::collections::HashMap;
use std::path::Path;

// ExtensionNative.swift 19–61, 110–239.
thread_local! {
 static PROCESS_ENDS:RefCell<HashMap<String,(Instant,String)>>=RefCell::new(HashMap::new());
 static LIVE:RefCell<Vec<Rc<Live>>>=const {RefCell::new(Vec::new())};
}

fn since(elapsed: Duration) -> String {
    format!("{:.2} s", elapsed.as_secs_f64())
}

pub fn process_ended(id: &str, why: &str) {
    PROCESS_ENDS.with(|ends| {
        ends.borrow_mut()
            .insert(id.into(), (Instant::now(), why.into()))
    });
    let held = LIVE.with(|live| live.borrow().iter().filter(|l| l.id == id).count());
    eprintln!(
        "An extension's process ended ({why}) with {held} port(s) to apps open: they go with it"
    );
}

fn let_go_reason(id: &str, now: Instant) -> String {
    PROCESS_ENDS.with(|ends| {
        if let Some((at, why)) = ends.borrow().get(id)
            && now.max(*at) - now.min(*at) < Duration::from_secs(3)
        {
            return format!("its process had just ended ({why})");
        }
        "its page or worker closed the port, reloaded or went".into()
    })
}

pub async fn send(message: &Value, name: &str, id: &str) -> Reply {
    let program = host_in(name, id, &folders())?;
    let pipe = HostPipe::start(
        &[program.as_os_str(), origin(id).as_ref()],
        name,
        false,
        |_| {},
        || {},
        |_| {},
    )?;
    let reply = pipe.request(message).await;
    pipe.stop();
    reply
}

struct Live {
    pipe: Rc<HostPipe>,
    port: Rc<MessagePort>,
    id: String,
    worker: Cell<bool>,
    started: Instant,
}

pub fn connect(port: Rc<MessagePort>, id: &str) -> Result<(), String> {
    let name = &port.application_identifier;
    if name.is_empty() {
        return Err("No host named".into());
    }
    // The browser's own ends, which the shim asks for by name: a worker's
    // sockets and an extension's credentialed fetches. Never a program.
    if name == crate::extension_socket::NAME {
        crate::extension_socket::connect(port, id);
        return Ok(());
    }
    if name == crate::extension_fetch::NAME {
        crate::extension_fetch::connect(port, id);
        return Ok(());
    }
    let program = host_in(name, id, &folders())?;
    connect_host(port, id, &program)
}

fn connect_host(port: Rc<MessagePort>, id: &str, program: &Path) -> Result<(), String> {
    stop_orphans();
    let name = port.application_identifier.clone();
    let started = Instant::now();
    eprintln!("Host {name} started for a port");
    let output = port.clone();
    let closed = port.clone();
    let label = name.clone();
    // GIO starts delivering callbacks on the next turn of this main context.
    let pipe = HostPipe::start(
        &[program.as_os_str(), origin(id).as_ref()],
        &name,
        true,
        // What a host says on a port that has gone is dropped (idea 797).
        move |v| {
            if !output.is_disconnected() {
                output.send_message(&v)
            }
        },
        move || {
            closed.disconnect();
            LIVE.with(|live| live.borrow_mut().retain(|l| !Rc::ptr_eq(&l.port, &closed)));
        },
        move |note| {
            eprintln!(
                "Host {label} ended: {note}, {} after it started",
                since(started.elapsed())
            )
        },
    )
    .inspect_err(|_| port.disconnect())?;
    let live = Rc::new(Live {
        pipe,
        port: port.clone(),
        id: id.into(),
        worker: Cell::new(false),
        started,
    });
    let weak = Rc::downgrade(&live);
    *port.message_handler.borrow_mut() = Some(Box::new(move |message| {
        if let Some(live) = weak.upgrade() {
            live.take(message);
        }
    }));
    let weak = Rc::downgrade(&live);
    let id = id.to_owned();
    *port.disconnect_handler.borrow_mut() = Some(Box::new(move || {
        let when = since(started.elapsed());
        let (id, name) = (id.clone(), name.clone());
        later(Duration::from_millis(250), move || {
            eprintln!(
                "Port to {name} closed by the extension: {}, {when} after its host started; its host is stopped",
                let_go_reason(&id, Instant::now())
            );
        });
        if let Some(live) = weak.upgrade() {
            live.pipe.stop();
        }
    }));
    LIVE.with(|all| all.borrow_mut().push(live));
    Ok(())
}

impl Live {
    fn take(self: &Rc<Self>, message: &Value) {
        if let Some(word) = message.get("__searchNative") {
            if word != "here?" {
                return;
            }
            let already = self.worker.replace(true);
            self.port.send_message(&json!({"__searchNative":"here"}));
            if !already {
                self.beat();
            }
            return;
        }
        if let Err(error) = self.pipe.write(message) {
            eprintln!("A message to host {} wasn't sent: {error}", self.pipe.name);
        }
    }

    // Only workers answer the shim's heartbeat. Never send it to the host.
    fn beat(self: &Rc<Self>) {
        let weak = Rc::downgrade(self);
        later(Duration::from_secs(25), move || {
            if let Some(live) = weak.upgrade()
                && !live.port.is_disconnected()
            {
                live.port.send_message(&json!({"__searchNative":"alive"}));
                live.beat();
            }
        });
    }

    fn stop(&self, why: &str) {
        eprintln!(
            "Stopping host {}: {why} ({}), {} after it started",
            self.pipe.name,
            let_go_reason(&self.id, Instant::now()),
            since(self.started.elapsed())
        );
        self.pipe.stop();
    }
}

pub fn stop_orphans() {
    for live in LIVE.with(|all| all.borrow().clone()) {
        if live.port.is_disconnected() {
            live.stop("its port went unannounced");
        }
    }
}

pub fn stop_worker_hosts(id: &str) {
    for live in LIVE.with(|all| all.borrow().clone()) {
        if live.worker.get() && live.id == id {
            live.port.disconnect_handler.borrow_mut().take();
            live.stop("the extension's worker started again");
            live.port.disconnect();
        }
    }
}

/// Search quitting: every host stopped at once, those that ignore SIGTERM
/// and their input's end included, and what a host left outside its group
/// (idea 1549). Never waits on a write stuck on a host that doesn't read.
pub fn stop_all() {
    stop_all_within(Duration::from_millis(300));
}

fn stop_all_within(grace: Duration) {
    let pipes: Vec<Rc<HostPipe>> =
        RUNNING.with(|r| r.borrow_mut().drain(..).filter_map(|w| w.upgrade()).collect());
    if pipes.is_empty() {
        return;
    }
    let strays: Vec<(i32, u64)> = pipes.iter().flat_map(|p| p.strays()).collect();
    for pipe in &pipes {
        pipe.stopped.set(true);
        pipe.ending.set(true);
        pipe.cancel.cancel();
        pipe.signal(libc::SIGTERM);
    }
    procs::signal(&strays, libc::SIGTERM);
    let until = Instant::now() + grace;
    while Instant::now() < until && (pipes.iter().any(|p| p.group_runs()) || procs::alive(&strays)) {
        std::thread::sleep(Duration::from_millis(20));
    }
    for pipe in &pipes {
        pipe.signal(libc::SIGKILL);
        if pipe.group.get() == 0 && pipe.process.identifier().is_some() {
            pipe.process.force_exit();
        }
    }
    procs::signal(&strays, libc::SIGKILL);
}

/// What /proc says about processes: which hold a pipe, and when each
/// started (so a pid reused since is never signalled).
mod procs {
    /// The inode of the pipe `fd` of `pid` is, from its /proc link
    /// ("pipe:[1234]"); both ends of a pipe share it.
    pub fn pipe_inode(pid: i32, fd: i32) -> Option<u64> {
        let link = std::fs::read_link(format!("/proc/{pid}/fd/{fd}")).ok()?;
        parse_pipe(&link.to_string_lossy())
    }

    pub fn parse_pipe(link: &str) -> Option<u64> {
        link.strip_prefix("pipe:[")?.strip_suffix(']')?.parse().ok()
    }

    /// When a process of ours started, in clock ticks since boot; `None`
    /// for one that isn't there or isn't ours.
    pub fn began(pid: i32) -> Option<u64> {
        use std::os::unix::fs::MetadataExt;
        if pid <= 0 {
            return None;
        }
        let meta = std::fs::metadata(format!("/proc/{pid}")).ok()?;
        if meta.uid() != unsafe { libc::getuid() } {
            return None;
        }
        start_time(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    /// Field 22 of /proc/<pid>/stat, read after the name's closing
    /// parenthesis: a name can hold spaces and parentheses.
    pub fn start_time(stat: &str) -> Option<u64> {
        let after = &stat[stat.rfind(')')? + 1..];
        after.split_whitespace().nth(19)?.parse().ok()
    }

    /// Our own processes, other than Search, holding any of these pipes.
    pub fn holders(inodes: &[u64]) -> Vec<i32> {
        let me = std::process::id() as i32;
        let Ok(dir) = std::fs::read_dir("/proc") else { return Vec::new() };
        let mut found = Vec::new();
        for entry in dir.flatten() {
            let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<i32>().ok()) else { continue };
            if pid == me || began(pid).is_none() {
                continue;
            }
            let Ok(fds) = std::fs::read_dir(format!("/proc/{pid}/fd")) else { continue };
            let holds = fds.flatten().any(|fd| {
                std::fs::read_link(fd.path())
                    .ok()
                    .and_then(|l| parse_pipe(&l.to_string_lossy()))
                    .is_some_and(|i| inodes.contains(&i))
            });
            if holds {
                found.push(pid);
            }
        }
        found
    }

    pub fn signal(strays: &[(i32, u64)], signal: i32) {
        for (pid, began_at) in strays {
            if began(*pid) == Some(*began_at) {
                unsafe { libc::kill(*pid, signal) };
            }
        }
    }

    pub fn alive(strays: &[(i32, u64)]) -> bool {
        strays.iter().any(|(pid, t)| began(*pid) == Some(*t))
    }
}
