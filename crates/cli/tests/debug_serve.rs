//! A sandboxed debug server stops itself: when nobody uses it, and when its
//! binary is rebuilt. The real binary, on a free port, with scratch state.
#![cfg(debug_assertions)]

use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

struct Server {
    child: Child,
    port: u16,
    exe: PathBuf,
    _dir: tempfile::TempDir,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Server {
    fn start(idle_ms: u32) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let exe = dir.path().join("loopx");
        std::fs::copy(env!("CARGO_BIN_EXE_loopx"), &exe).unwrap();
        let mut cmd = Command::new(&exe);
        cmd.args(["serve", "--port", "0"]);
        for (var, sub) in [
            ("LOOP_ENGINEERING_HOME", "home"),
            ("HOME", "user"),
            ("LOOPX_ROOT", "root"),
            ("LOOP_UPDATE_DIR", "update"),
            ("LOOP_EVENTS_DIR", "events"),
        ] {
            let path = dir.path().join(sub);
            std::fs::create_dir_all(&path).unwrap();
            cmd.env(var, path);
        }
        let mut child = cmd
            .env("LOOPX_DEBUG_IDLE_MS", idle_ms.to_string())
            .env("LOOPX_DEBUG_CHECK_MS", "100")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut line = String::new();
        BufReader::new(child.stdout.as_mut().unwrap())
            .read_line(&mut line)
            .unwrap();
        let port = line
            .split("127.0.0.1:")
            .nth(1)
            .and_then(|r| r.split('/').next())
            .and_then(|p| p.parse().ok())
            .unwrap_or_else(|| panic!("no port in {line:?}"));
        Self {
            child,
            port,
            exe,
            _dir: dir,
        }
    }

    /// An open dashboard page: its event stream, with the first event received.
    fn open_page(&self) -> TcpStream {
        let mut s = TcpStream::connect(("127.0.0.1", self.port)).unwrap();
        write!(
            s,
            "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{}\r\n\r\n",
            self.port
        )
        .unwrap();
        let mut first = [0u8; 12];
        s.read_exact(&mut first).unwrap();
        assert_eq!(&first, b"HTTP/1.1 200");
        s
    }

    fn exit_within(&mut self, limit: Duration) -> Option<(ExitStatus, String)> {
        let end = Instant::now() + limit;
        while Instant::now() < end {
            if let Some(status) = self.child.try_wait().unwrap() {
                let mut err = String::new();
                self.child
                    .stderr
                    .as_mut()
                    .unwrap()
                    .read_to_string(&mut err)
                    .unwrap();
                return Some((status, err));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    }
}

#[test]
fn a_debug_server_quits_when_idle() {
    let mut s = Server::start(500);
    let (status, err) = s
        .exit_within(Duration::from_secs(10))
        .expect("still running");
    assert!(status.success(), "{status} {err}");
    assert!(err.contains("no requests"), "{err}");
}

#[test]
fn an_open_page_keeps_it_up() {
    let mut s = Server::start(500);
    let page = s.open_page();
    assert!(
        s.exit_within(Duration::from_secs(2)).is_none(),
        "quit under an open page"
    );
    drop(page);
    assert!(
        s.exit_within(Duration::from_secs(10)).is_some(),
        "still running"
    );
}

#[test]
fn a_new_build_ends_it_even_with_a_page_open() {
    let mut s = Server::start(600_000);
    let _page = s.open_page();
    let new = s.exe.with_extension("new");
    std::fs::write(&new, "a new build").unwrap();
    std::fs::rename(&new, &s.exe).unwrap();
    let (status, err) = s
        .exit_within(Duration::from_secs(10))
        .expect("still running");
    assert!(status.success(), "{status} {err}");
    assert!(err.contains("was rebuilt"), "{err}");
}
