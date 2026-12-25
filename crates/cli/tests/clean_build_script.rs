//! `bin/scripts/clean-build.sh`, with a stand-in for cargo so nothing is deleted.

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};

fn run(dir: &Path, cargo_exit: i32) -> (Output, String) {
    let (cargo, calls) = (dir.join("cargo"), dir.join("calls"));
    std::fs::write(
        &cargo,
        format!(
            "#!/bin/sh\necho \"$*\" >> '{}'\nexit {cargo_exit}\n",
            calls.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&cargo, std::fs::Permissions::from_mode(0o755)).unwrap();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../bin/scripts/clean-build.sh");
    let out = Command::new("bash")
        .arg(script)
        .env("CARGO", &cargo)
        .output()
        .unwrap();
    (out, std::fs::read_to_string(calls).unwrap_or_default())
}

#[test]
fn it_removes_only_loopx_debug_output() {
    let d = tempfile::tempdir().unwrap();
    let (out, calls) = run(d.path(), 0);
    assert!(out.status.success(), "{out:?}");
    assert_eq!(
        calls.trim(),
        "clean --profile dev -p loopx -p loopx-core -p loopx-server"
    );
}

#[test]
fn a_failed_cleanup_is_reported_but_never_fails_the_install() {
    let d = tempfile::tempdir().unwrap();
    let (out, _) = run(d.path(), 1);
    assert!(out.status.success(), "{out:?}");
    assert!(String::from_utf8_lossy(&out.stderr).contains("could not clean"));
}
