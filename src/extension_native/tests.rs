//! ExtensionNative.swift and HostPipeTests.swift.
use super::*;

#[test]
fn only_registered_origins_and_valid_names() {
    let dir = gio::glib::mkdtemp(std::env::temp_dir().join("native-XXXXXX")).unwrap();
    let folders = [dir.clone(), dir.join("other")];
    std::fs::create_dir(&folders[1]).unwrap();
    for bad in ["", ".a", "a.", "a..b", "../a", "A", "a-b"] {
        assert_eq!(
            host_in(bad, "abc", &folders).unwrap_err(),
            "Invalid native messaging host name"
        );
    }
    let file = dir.join("org.a_2.json");
    let manifest = json!({"path":"host","allowed_origins":["chrome-extension://abc/"]});
    std::fs::write(&file, manifest.to_string()).unwrap();
    std::os::unix::fs::symlink("/bin/true", dir.join("host")).unwrap();
    assert_eq!(
        host_in("org.a_2", "abc", &folders).unwrap(),
        dir.join("host")
    );
    std::fs::write(
        folders[1].join("org.a_2.json"),
        json!({"path":"/bin/true","allowed_origins":["chrome-extension://def/"]}).to_string(),
    )
    .unwrap();
    assert_eq!(
        host_in("org.a_2", "def", &folders).unwrap_err(),
        "Access to the specified native messaging host is forbidden."
    );
    std::fs::write(file, "invalid").unwrap();
    assert_eq!(
        host_in("org.a_2", "def", &folders).unwrap(),
        PathBuf::from("/bin/true")
    );
    std::fs::remove_dir_all(dir).unwrap();
}
fn run(f: impl Future<Output = ()>) {
    let ctx = glib::MainContext::new();
    ctx.with_thread_default(|| {
        ctx.block_on(glib::future_with_timeout(Duration::from_secs(8), f))
            .unwrap()
    })
    .unwrap();
}

#[derive(Default)]
struct Events {
    messages: RefCell<Vec<Value>>,
    exits: Cell<usize>,
    note: RefCell<String>,
}

fn host(body: &str) -> (Rc<HostPipe>, Rc<Events>) {
    host_as(body, false)
}

fn host_as(body: &str, whole_group: bool) -> (Rc<HostPipe>, Rc<Events>) {
    let script = format!(
        r#"
import os,sys,json,time,struct,signal
def read():
    return json.loads(sys.stdin.buffer.read(struct.unpack('<I',sys.stdin.buffer.read(4))[0]))
def send(obj):
    data=json.dumps(obj).encode()
    sys.stdout.buffer.write(struct.pack('<I',len(data))+data)
    sys.stdout.buffer.flush()
{body}
"#
    );
    let events = Rc::new(Events::default());
    let (a, b, c) = (events.clone(), events.clone(), events.clone());
    let pipe = HostPipe::start(
        &["/usr/bin/python3".as_ref(), "-c".as_ref(), script.as_ref()],
        "test",
        whole_group,
        move |v| a.messages.borrow_mut().push(v),
        move || b.exits.set(b.exits.get() + 1),
        move |s| *c.note.borrow_mut() = s,
    )
    .unwrap();
    (pipe, events)
}

async fn settle(f: impl Fn() -> bool) {
    while !f() {
        glib::timeout_future(Duration::from_millis(10)).await
    }
}
async fn ended(p: &Rc<HostPipe>, e: &Events) {
    settle(|| !e.note.borrow().is_empty() && e.exits.get() > 0).await;
    p.stop();
    assert_eq!(e.exits.get(), 1);
    assert!(p.process.identifier().is_none());
}

#[test]
fn large_reply_then_immediate_exit() {
    run(async {
        let (p, e) = host("read(); send({'blob':'x'*200000})");
        let first = p.read_one();
        let second = p.read_one();
        p.write(&json!(1)).unwrap();
        assert_eq!(first.await.unwrap()["blob"].as_str().unwrap().len(), 200000);
        assert_eq!(second.await.unwrap_err(), "Native host has exited.");
        ended(&p, &e).await;
    })
}

#[test]
fn unread_reply_at_exit() {
    run(async {
        let (p, e) = host("send(1); time.sleep(.1); send('y'*30000)");
        assert_eq!(p.read_one().await.unwrap(), 1);
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(p.read_one().await.unwrap().as_str().unwrap().len(), 30000);
        ended(&p, &e).await;
    })
}

#[test]
fn long_lived_echo() {
    run(async {
        let (p, e) = host("while True: send(read()['n'])");
        for n in 0..5 {
            p.write(&json!({"n":n})).unwrap();
        }
        settle(|| e.messages.borrow().len() == 5).await;
        assert_eq!(
            *e.messages.borrow(),
            json!([0, 1, 2, 3, 4]).as_array().unwrap().clone()
        );
        p.write(&json!({"n":5})).unwrap();
        settle(|| e.messages.borrow().len() == 6).await;
        glib::timeout_future(Duration::from_millis(500)).await;
        assert_eq!(e.exits.get(), 0);
        assert!(p.process.identifier().is_some());
        p.stop();
        ended(&p, &e).await;
    })
}

#[test]
fn stop_ends_once() {
    run(async {
        let (p, e) = host("send(1); time.sleep(60)");
        p.read_one().await.unwrap();
        p.stop();
        p.stop();
        ended(&p, &e).await;
    })
}

#[test]
fn termination_reason() {
    run(async {
        let (p, e) = host("sys.exit(3)");
        ended(&p, &e).await;
        assert!(e.note.borrow().starts_with("status 3, "));
        let (p, e) = host("send(1); time.sleep(60)");
        p.read_one().await.unwrap();
        p.stop();
        ended(&p, &e).await;
        assert_eq!(*e.note.borrow(), "signal 15, stopped by the browser");
    })
}

#[test]
fn stop_after_exit() {
    run(async {
        let (p, e) = host("send('bye')");
        settle(|| p.process.identifier().is_none()).await;
        p.stop();
        ended(&p, &e).await;
    })
}

#[test]
fn closed_output_stops_host() {
    run(async {
        let (p, e) = host("send(1); os.close(1); time.sleep(60)");
        settle(|| e.exits.get() == 1).await;
        assert_eq!(e.messages.borrow().len(), 1);
        glib::future_with_timeout(KILL_GRACE * 3 / 4, ended(&p, &e))
            .await
            .unwrap();
    })
}

#[test]
fn ignoring_term_is_killed() {
    run(async {
        let (p, e) =
            host("signal.signal(signal.SIGTERM,signal.SIG_IGN); os.close(1); time.sleep(60)");
        settle(|| e.exits.get() == 1).await;
        glib::timeout_future(KILL_GRACE / 2).await;
        assert!(p.process.identifier().is_some());
        ended(&p, &e).await;
        assert!(e.note.borrow().starts_with("signal 9,"));
    })
}

#[test]
fn overlong_is_stopped() {
    run(async {
        let (p, e) = host("read(); os.write(1,struct.pack('<I',1048577)); time.sleep(60)");
        assert_eq!(
            p.request(&json!(1)).await.unwrap_err(),
            "Native host has exited."
        );
        ended(&p, &e).await;
    })
}

#[test]
fn exactly_at_cap() {
    run(async {
        let (p, e) = host("read(); send({'pad':'x'*(1048576-len(json.dumps({'pad':''})))})");
        assert_eq!(
            p.request(&json!(1)).await.unwrap()["pad"]
                .as_str()
                .unwrap()
                .len(),
            FRAME_CAP - r#"{"pad": ""}"#.len()
        );
        ended(&p, &e).await;
    })
}

#[test]
fn inherited_output_ends_after_grace() {
    run(async {
        let (p, e) =
            host("read(); child=os.fork()\nif not child: time.sleep(5); os._exit(0)\nos._exit(0)");
        let start = Instant::now();
        assert_eq!(
            p.request(&json!(1)).await.unwrap_err(),
            "Native host has exited."
        );
        assert!(start.elapsed() < EXIT_GRACE + Duration::from_secs(1));
        assert_eq!(p.write(&json!(1)).unwrap_err(), "Native host has exited.");
        ended(&p, &e).await;
    })
}

#[test]
fn quick_replies() {
    run(async {
        for n in 0..30 {
            let (p, e) = host("send(read()['n'])");
            assert_eq!(p.request(&json!({"n":n})).await.unwrap(), n);
            p.stop();
            ended(&p, &e).await;
        }
    })
}

#[test]
fn request_after_end() {
    run(async {
        let (p, e) = host("pass");
        ended(&p, &e).await;
        assert_eq!(
            p.request(&json!(1)).await.unwrap_err(),
            "Native host has exited."
        );
        assert_eq!(p.read_one().await.unwrap_err(), "Native host has exited.");
    })
}

#[test]
fn silent_exit_fails_waiters() {
    run(async {
        let (p, e) = host("read()");
        assert_eq!(
            p.request(&json!(1)).await.unwrap_err(),
            "Native host has exited."
        );
        ended(&p, &e).await;
    })
}

#[test]
fn malformed_skipped_and_valid_before_oversize_delivered() {
    run(async {
        let (p, e) = host(
            "os.write(1,struct.pack('<I',1)+b'?'+struct.pack('<I',1)+b'7'+struct.pack('<I',1048577))",
        );
        assert!(p.write(&json!("x".repeat(FRAME_CAP))).is_err());
        assert_eq!(p.read_one().await.unwrap(), 7);
        ended(&p, &e).await;
    })
}

#[test]
fn worker_restart_leaves_page_ports_and_other_extensions_open() {
    run(async {
        use std::os::unix::fs::PermissionsExt;
        let dir = glib::mkdtemp(std::env::temp_dir().join("native-XXXXXX")).unwrap();
        let program = dir.join("echo");
        std::fs::write(&program,"#!/bin/sh\n[ \"$1\" = \"chrome-extension://abc/\" ] || [ \"$1\" = \"chrome-extension://def/\" ] || exit 1\nexec /bin/cat\n").unwrap();
        std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).unwrap();
        let messages = Rc::new(RefCell::new(Vec::new()));
        let out = messages.clone();
        let worker = MessagePort::new(
            "host",
            "abc",
            move |v| out.borrow_mut().push(v.clone()),
            || {},
        );
        let page = MessagePort::new("host", "abc", |_| {}, || {});
        let other = MessagePort::new("host", "def", |_| {}, || {});
        for port in [&worker, &page, &other] {
            connect_host(port.clone(), &port.extension_id, &program).unwrap();
        }
        for port in [&worker, &other] {
            port.received(&json!({"__searchNative":"here?"}));
        }
        worker.received(&json!({"__searchNative":"alive"}));
        worker.received(&json!(42));
        settle(|| messages.borrow().len() >= 2).await;
        assert_eq!(
            *messages.borrow(),
            vec![json!({"__searchNative":"here"}), json!(42)]
        );
        stop_worker_hosts("abc");
        assert!(worker.is_disconnected());
        assert!(!page.is_disconnected() && !other.is_disconnected());
        page.disconnect();
        stop_orphans();
        other.did_disconnect();
        settle(|| LIVE.with(|l| l.borrow().is_empty())).await;
        std::fs::remove_dir_all(dir).unwrap();
    });
}

#[test]
fn recently_lost_process() {
    process_ended("abc", "crash");
    assert_eq!(
        let_go_reason("abc", Instant::now()),
        "its process had just ended (crash)"
    );
    assert_eq!(
        let_go_reason("abc", Instant::now() + Duration::from_secs(3)),
        let_go_reason("def", Instant::now())
    );
    assert_eq!(since(Duration::from_millis(210)), "0.21 s");
}

// HostPipeTests.swift (i)–(n): process groups, a host that hands over to a
// process of its own, and Search quitting (ideas 1549, 1689).

fn pid_file() -> std::path::PathBuf {
    std::env::temp_dir().join(format!("sfl-host-{}.pid", crate::ids::uuid()))
}

fn pid_in(file: &std::path::Path) -> Option<i32> {
    std::fs::read_to_string(file).ok()?.trim().parse().ok()
}

fn alive(file: &std::path::Path) -> bool {
    pid_in(file).is_some_and(|pid| {
        (unsafe { libc::kill(pid, 0) == 0 })
            && !std::fs::read_to_string(format!("/proc/{pid}/stat")).unwrap_or_default().contains(") Z ")
    })
}

fn reap(file: &std::path::Path) {
    if let Some(pid) = pid_in(file) {
        unsafe { libc::kill(pid, libc::SIGKILL) };
    }
    let _ = std::fs::remove_file(file);
}

async fn wait_until(limit: Duration, f: impl Fn() -> bool) -> bool {
    let until = Instant::now() + limit;
    while Instant::now() < until {
        if f() {
            return true;
        }
        glib::timeout_future(Duration::from_millis(20)).await
    }
    f()
}

/// A child that ignores SIGTERM, writes its pid, then echoes until its
/// input ends; the host exits at once. `escape`: the child leaves the
/// host's group first (setsid), as 1Password's helper does.
fn handover(child: &std::path::Path, escape: bool) -> String {
    format!(
        r#"
if os.fork() == 0:
    {setsid}
    signal.signal(signal.SIGTERM, signal.SIG_IGN)
    open({path:?}, "w").write(str(os.getpid()))
    while True:
        try:
            m = read()
        except Exception:
            break
        send({{"echo": m["n"], "from": os.getpid()}})
    while True: time.sleep(60)
time.sleep(0.05)
"#,
        setsid = if escape { "os.setsid()" } else { "pass" },
        path = child.to_string_lossy()
    )
}

#[test]
fn child_a_connected_host_handed_over_to_keeps_the_connection() {
    run(async {
        let child = pid_file();
        let (p, e) = host_as(&handover(&child, false), true);
        assert!(wait_until(Duration::from_secs(3), || alive(&child) && !e.note.borrow().is_empty()).await);
        assert!(e.note.borrow().contains("handed over"), "{}", e.note.borrow());
        glib::timeout_future(EXIT_GRACE + Duration::from_millis(500)).await;
        assert_eq!(e.exits.get(), 0, "the connection ended with the host's exit");
        for n in 0..3 {
            let reply = p.request(&json!({"n": n})).await.unwrap();
            assert_eq!(reply["echo"], json!(n));
            assert_eq!(reply["from"].as_i64().map(|v| v as i32), pid_in(&child));
        }
        p.stop();
        assert!(wait_until(KILL_GRACE + Duration::from_secs(2), || !alive(&child)).await, "its child was left running");
        reap(&child);
    })
}

#[test]
fn connection_ends_when_the_child_handed_over_to_ends() {
    run(async {
        let child = pid_file();
        let body = format!(
            "if os.fork() == 0:\n    open({:?}, 'w').write(str(os.getpid()))\n    m = read()\n    send({{'bye': m['n']}})\n    os._exit(0)\ntime.sleep(0.05)",
            child.to_string_lossy()
        );
        let (p, e) = host_as(&body, true);
        assert!(wait_until(Duration::from_secs(3), || alive(&child)).await);
        glib::timeout_future(EXIT_GRACE + Duration::from_millis(300)).await;
        assert_eq!(e.exits.get(), 0);
        let reply = p.request(&json!({"n": 7})).await.unwrap();
        assert_eq!(reply["bye"], json!(7));
        assert!(wait_until(Duration::from_secs(3), || e.exits.get() == 1).await, "the connection outlived its last process");
        p.stop();
        assert_eq!(e.exits.get(), 1);
        reap(&child);
    })
}

#[test]
fn stopping_after_the_host_exited_stops_what_it_left() {
    run(async {
        let child = pid_file();
        let (p, e) = host_as(&handover(&child, false), true);
        assert!(wait_until(Duration::from_secs(3), || alive(&child) && !e.note.borrow().is_empty()).await);
        p.stop();
        assert!(wait_until(KILL_GRACE + Duration::from_secs(2), || !alive(&child)).await, "its child was left running");
        reap(&child);
    })
}

#[test]
fn a_child_that_left_the_group_keeps_the_connection_and_goes_with_the_port() {
    run(async {
        let child = pid_file();
        let (p, e) = host_as(&handover(&child, true), true);
        assert!(wait_until(Duration::from_secs(3), || alive(&child) && !e.note.borrow().is_empty()).await);
        let pid = pid_in(&child).unwrap();
        assert_ne!(unsafe { libc::getpgid(pid) }, p.group.get(), "the child is meant to have left the host's group");
        // A process that holds nothing of the connection: never signalled.
        let bystander = std::process::Command::new("/usr/bin/sleep").arg("30").spawn().unwrap();
        glib::timeout_future(EXIT_GRACE + Duration::from_millis(500)).await;
        assert_eq!(e.exits.get(), 0, "the connection ended with the host's exit");
        let reply = p.request(&json!({"n": 3})).await.unwrap();
        assert_eq!(reply["echo"], json!(3));
        assert_eq!(reply["from"].as_i64().map(|v| v as i32), Some(pid));
        p.stop();
        assert!(wait_until(KILL_GRACE + Duration::from_secs(2), || !alive(&child)).await, "the child outside the group was left running");
        let bystander_pid = bystander.id() as i32;
        assert_eq!(unsafe { libc::kill(bystander_pid, 0) }, 0, "a process that held nothing of the connection was stopped");
        unsafe { libc::kill(bystander_pid, libc::SIGKILL) };
        reap(&child);
    })
}

#[test]
fn stop_all_ends_every_host_at_once() {
    run(async {
        let stubborn = pid_file();
        let child = pid_file();
        let body = format!(
            "signal.signal(signal.SIGTERM, signal.SIG_IGN)\nopen({:?}, 'w').write(str(os.getpid()))\nwhile True: time.sleep(60)",
            stubborn.to_string_lossy()
        );
        let (first, _) = host_as(&body, true);
        let (second, _) = host_as(&handover(&child, false), true);
        assert!(wait_until(Duration::from_secs(3), || alive(&stubborn) && alive(&child)).await);
        let began = Instant::now();
        stop_all();
        assert!(began.elapsed() < Duration::from_secs(1));
        assert!(wait_until(Duration::from_secs(1), || !alive(&stubborn) && !alive(&child)).await, "a host outlived the quit");
        drop((first, second));
        reap(&stubborn);
        reap(&child);
    })
}

/// sendNativeMessage hosts are stopped by their pid only: one that starts a
/// program for the user and answers leaves that program running.
#[test]
fn one_shot_host_leaves_what_it_started_running() {
    run(async {
        let launched = pid_file();
        let body = format!(
            "if os.fork() == 0:\n    os.close(0); os.close(1)\n    open({:?}, 'w').write(str(os.getpid()))\n    while True: time.sleep(60)\nread()\nsend({{'ok': True}})\ntime.sleep(30)",
            launched.to_string_lossy()
        );
        let (p, _) = host_as(&body, false);
        let reply = p.request(&json!({"go": 1})).await.unwrap();
        p.stop();
        assert_eq!(reply["ok"], json!(true));
        assert!(wait_until(Duration::from_secs(2), || alive(&launched)).await);
        glib::timeout_future(KILL_GRACE + Duration::from_millis(500)).await;
        assert!(alive(&launched), "what the host started was stopped with it");
        reap(&launched);
    })
}

#[test]
fn proc_fields_are_read() {
    assert_eq!(procs::parse_pipe("pipe:[12345]"), Some(12345));
    assert_eq!(procs::parse_pipe("socket:[1]"), None);
    let stat = "42 (a (weird) name) S 1 42 42 0 -1 4194560 0 0 0 0 0 0 0 0 20 0 1 0 98765 0 0";
    assert_eq!(procs::start_time(stat), Some(98765));
    assert!(procs::began(std::process::id() as i32).is_some());
}
