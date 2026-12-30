//! Worker thread owning the Python bridge child process.

use crate::config::{log_line, Paths};
use crate::events::{UiEvent, UiSender};
use crate::runtime::RuntimeInfo;
use serde_json::{json, Value};
use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::Duration;

#[cfg(windows)]
use std::os::windows::process::CommandExt;
#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

enum BridgeCmd {
    Request { id: u64, method: String, params: Value },
    Restart,
    Shutdown,
}

pub struct BridgeHandle {
    tx: Sender<BridgeCmd>,
}

impl BridgeHandle {
    pub fn request(&self, id: u64, method: &str, params: Value) {
        let _ = self.tx.send(BridgeCmd::Request {
            id,
            method: method.to_string(),
            params,
        });
    }

    pub fn restart(&self) {
        let _ = self.tx.send(BridgeCmd::Restart);
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(BridgeCmd::Shutdown);
    }
}

struct ChildState {
    child: Child,
    stdin: Option<ChildStdin>,
}

impl ChildState {
    fn shutdown(&mut self) {
        self.stdin.take();
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub fn spawn(runtime: RuntimeInfo, paths: Paths, tx: UiSender) -> BridgeHandle {
    let (cmd_tx, cmd_rx) = mpsc::channel::<BridgeCmd>();
    let _ = thread::Builder::new().name("bridge-worker".into()).spawn(move || {
        worker_loop(runtime, paths, cmd_rx, tx);
    });
    BridgeHandle { tx: cmd_tx }
}

fn start_child(
    runtime: &RuntimeInfo,
    paths: &Paths,
    ui_tx: UiSender,
    generation: u64,
) -> Result<ChildState, String> {
    let mut cmd = Command::new(&runtime.python_exe);
    cmd.args(["-X", "utf8", "-B", "-m", "tinytuya_ui_bridge"])
        .current_dir(&runtime.runtime_dir)
        .env("TINYTUYA_UI_PYLIB", paths.pylib_dir())
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    let mut child = cmd.spawn().map_err(|e| format!("failed to start {}: {e}", runtime.python_exe.display()))?;
    let stdin = child.stdin.take();
    let stdout = child.stdout.take().ok_or_else(|| "bridge stdout not captured".to_string())?;
    let stderr = child.stderr.take();

    if let Some(stderr) = stderr {
        let log_path = paths.bridge_log_file();
        if let Ok(meta) = std::fs::metadata(&log_path) {
            if meta.len() > 2_000_000 {
                let _ = std::fs::rename(&log_path, paths.logs_dir().join("bridge.old.log"));
            }
        }
        let ui_tx = ui_tx.clone();
        let _ = thread::Builder::new().name("bridge-stderr".into()).spawn(move || {
            let reader = BufReader::new(stderr);
            for line in reader.lines().map_while(Result::ok) {
                if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&log_path) {
                    let _ = writeln!(f, "{line}");
                }
                ui_tx.send(UiEvent::BridgeStderr(line));
            }
        });
    }

    let out_tx = ui_tx.clone();
    let _ = thread::Builder::new().name("bridge-stdout".into()).spawn(move || {
        let reader = BufReader::new(stdout);
        let mut reason = String::new();
        for line in reader.lines() {
            match line {
                Ok(line) => {
                    let trimmed = line.trim();
                    if trimmed.is_empty() {
                        continue;
                    }
                    match serde_json::from_str::<Value>(trimmed) {
                        Ok(value) => {
                            out_tx.send(UiEvent::Bridge(value));
                        }
                        Err(e) => {
                            out_tx.send(UiEvent::BridgeStderr(format!(
                                "non-JSON bridge stdout: {e}: {}",
                                trimmed.chars().take(300).collect::<String>()
                            )));
                        }
                    }
                }
                Err(e) => {
                    reason = format!("stdout read error: {e}");
                    break;
                }
            }
        }
        out_tx.send(UiEvent::BridgeExited { generation, reason });
    });

    Ok(ChildState { child, stdin })
}

fn write_request(state: &mut ChildState, id: u64, method: &str, params: &Value) -> Result<(), String> {
    let line = json!({ "id": id, "method": method, "params": params }).to_string();
    let stdin = state.stdin.as_mut().ok_or_else(|| "bridge stdin is closed".to_string())?;
    stdin.write_all(line.as_bytes()).map_err(|e| format!("write to bridge: {e}"))?;
    stdin.write_all(b"\n").map_err(|e| format!("write to bridge: {e}"))?;
    stdin.flush().map_err(|e| format!("flush bridge stdin: {e}"))?;
    Ok(())
}

fn worker_loop(runtime: RuntimeInfo, paths: Paths, cmd_rx: Receiver<BridgeCmd>, ui_tx: UiSender) {
    let mut current: Option<ChildState> = None;
    let mut generation: u64 = 0;

    let ensure_child = |current: &mut Option<ChildState>, generation: &mut u64| -> bool {
        if let Some(state) = current.as_mut() {
            match state.child.try_wait() {
                Ok(Some(_)) => {
                    *current = None;
                }
                _ => return true,
            }
        }
        *generation += 1;
        match start_child(&runtime, &paths, ui_tx.clone(), *generation) {
            Ok(state) => {
                *current = Some(state);
                ui_tx.send(UiEvent::BridgeStarted(*generation));
                true
            }
            Err(e) => {
                ui_tx.send(UiEvent::BridgeLaunchError(e));
                false
            }
        }
    };

    while let Ok(cmd) = cmd_rx.recv() {
        match cmd {
            BridgeCmd::Request { id, method, params } => {
                if !ensure_child(&mut current, &mut generation) {
                    continue;
                }
                let mut result = write_request(current.as_mut().unwrap(), id, &method, &params);
                if result.is_err() {
                    // The child likely died between requests: restart once and retry.
                    if let Some(mut state) = current.take() {
                        state.shutdown();
                    }
                    if ensure_child(&mut current, &mut generation) {
                        result = write_request(current.as_mut().unwrap(), id, &method, &params);
                    }
                }
                if let Err(e) = result {
                    log_line(&format!("bridge request {method} failed: {e}"));
                    ui_tx.send(UiEvent::BridgeLaunchError(e));
                }
            }
            BridgeCmd::Restart => {
                if let Some(mut state) = current.take() {
                    state.shutdown();
                }
                generation += 1;
                match start_child(&runtime, &paths, ui_tx.clone(), generation) {
                    Ok(state) => {
                        current = Some(state);
                        ui_tx.send(UiEvent::BridgeStarted(generation));
                    }
                    Err(e) => {
                        ui_tx.send(UiEvent::BridgeLaunchError(e));
                    }
                }
            }
            BridgeCmd::Shutdown => {
                if let Some(mut state) = current.take() {
                    state.shutdown();
                }
                break;
            }
        }
    }
    if let Some(mut state) = current.take() {
        state.shutdown();
    }
    // Give the stdout reader a moment to publish the exit event before the process ends.
    thread::sleep(Duration::from_millis(20));
}
