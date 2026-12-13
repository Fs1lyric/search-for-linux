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
