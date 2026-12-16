//! Runs every tests/programs/NAME.asm and compares with NAME.out (stdout) and NAME.err (stderr
//! must contain it). NAME.in, if present, is fed to stdin.

use std::io::Write;
use std::process::{Command, Stdio};

#[test]
fn programs() {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/programs");
    let mut failed = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "asm") {
            continue;
        }
        let read = |ext| std::fs::read_to_string(path.with_extension(ext)).ok();
        let mut child = Command::new(env!("CARGO_BIN_EXE_rmars"))
            .arg(&path)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(read("in").unwrap_or_default().as_bytes()).unwrap();
        let out = child.wait_with_output().unwrap();
        let stdout = String::from_utf8_lossy(&out.stdout);
        let stderr = String::from_utf8_lossy(&out.stderr);
        let name = path.file_name().unwrap().to_string_lossy();
        if read("out").unwrap_or_default() != stdout {
            failed.push(format!("{name}: stdout\n{stdout}"));
        }
        match read("err") {
            Some(e) if !stderr.contains(e.trim()) => failed.push(format!("{name}: stderr\n{stderr}")),
            None if !stderr.is_empty() => failed.push(format!("{name}: unexpected stderr\n{stderr}")),
            _ => {}
        }
    }
    assert!(failed.is_empty(), "\n{}", failed.join("\n"));
}
