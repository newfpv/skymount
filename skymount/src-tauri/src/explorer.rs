//! Связь с окном копирования Проводника.
//!
//! Скрипт `explorer-watch.ps1` через UI Automation читает окна копирования
//! Проводника (текущий файл, сколько осталось, нажата ли «Отмена»). По этим
//! данным SkyMount подсказывает rclone (`vfs/copyhint`), какой файл последний —
//! rclone держит его, пока не догрузится вся очередь, и окно Проводника
//! закрывается только когда всё уже в облаке. При отмене копирования rclone сразу
//! отпускает Проводник, а принятые, но ещё не отправленные файлы этой операции
//! удаляются (только для копирования: при переносе оригиналы уже удалены).

use std::collections::HashMap;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::core::Core;
use crate::rclone;

struct Op {
    start: Instant,
}

#[derive(Default)]
struct State {
    ops: HashMap<String, Op>,
    first_seen: HashMap<(String, String), Instant>,
    hint_active: bool,
}

pub fn run(core: Arc<Core>, script: PathBuf) {
    loop {
        if core.copy_targets().is_empty() || !script.is_file() {
            std::thread::sleep(Duration::from_secs(2));
            continue;
        }
        let mut child = match spawn(&script) {
            Some(c) => c,
            None => {
                std::thread::sleep(Duration::from_secs(10));
                continue;
            }
        };
        let Some(out) = child.stdout.take() else {
            stop(&mut child);
            continue;
        };
        // Читаем строки в отдельном потоке и берём только самую свежую,
        // чтобы подсказки rclone не отставали от окна Проводника.
        let latest: Arc<Mutex<Option<String>>> = Arc::new(Mutex::new(None));
        let alive = Arc::new(AtomicBool::new(true));
        {
            let latest = latest.clone();
            let alive = alive.clone();
            std::thread::spawn(move || {
                for line in BufReader::new(out).split(b'\n') {
                    let Ok(line) = line else { break };
                    *latest.lock().unwrap() = Some(String::from_utf8_lossy(&line).trim().to_string());
                }
                alive.store(false, Ordering::SeqCst);
            });
        }
        let mut st = State::default();
        while alive.load(Ordering::SeqCst) {
            std::thread::sleep(Duration::from_millis(200));
            let targets = core.copy_targets();
            if targets.is_empty() {
                break;
            }
            let Some(text) = latest.lock().unwrap().take() else { continue };
            if let Ok(v) = serde_json::from_str::<Value>(&text) {
                handle(&mut st, &targets, v);
            }
        }
        stop(&mut child);
        std::thread::sleep(Duration::from_secs(2));
    }
}

fn spawn(script: &PathBuf) -> Option<Child> {
    let mut cmd = Command::new("powershell.exe");
    cmd.args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .arg("250")
        .arg(std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    rclone::hide_window(&mut cmd);
    cmd.spawn().ok()
}

fn stop(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Диск, на который может идти копирование: (id, буква, порт rc, пароль rc).
pub type Target = (String, String, u16, String);

fn rc(t: &Target, method: &str, body: Value) -> Result<Value, String> {
    rclone::rc(t.2, &t.3, method, body, Duration::from_secs(2))
}

fn handle(st: &mut State, targets: &[Target], v: Value) {
    let ops: Vec<Value> = match v {
        Value::Array(a) => a,
        Value::Null => Vec::new(),
        other => vec![other],
    };
    let now = Instant::now();

    if ops.is_empty() {
        if st.hint_active {
            for t in targets {
                let _ = rc(t, "vfs/copyhint", json!({ "name": "", "remaining": -1 }));
            }
            st.hint_active = false;
        }
        st.ops.clear();
        st.first_seen.clear();
        return;
    }
    st.hint_active = true;

    // Когда каждый файл встал в очередь отправки — чтобы при отмене знать,
    // какие файлы пришли от этого копирования.
    let mut queues: Vec<(&Target, Vec<String>)> = Vec::new();
    for t in targets {
        let names: Vec<String> = rc(t, "vfs/queue", json!({}))
            .ok()
            .and_then(|q| q["queue"].as_array().cloned())
            .unwrap_or_default()
            .iter()
            .filter_map(|x| x["name"].as_str().map(String::from))
            .collect();
        for n in &names {
            st.first_seen.entry((t.0.clone(), n.clone())).or_insert(now);
        }
        queues.push((t, names));
    }
    for op in &ops {
        let id = op["id"].as_str().unwrap_or("").to_string();
        st.ops.entry(id).or_insert(Op { start: now });
    }
    st.ops.retain(|id, _| ops.iter().any(|o| o["id"].as_str() == Some(id.as_str())));

    let cancelling: Vec<&Value> = ops.iter().filter(|o| o["cancel"].as_bool().unwrap_or(false)).collect();
    if !cancelling.is_empty() {
        // Отмена: сразу отпускаем Проводник...
        for t in targets {
            let _ = rc(t, "vfs/copyhint", json!({ "name": "", "remaining": -2 }));
        }
        // ...и убираем принятые, но не отправленные файлы этого копирования.
        for op in cancelling {
            let title = op["title"].as_str().unwrap_or("");
            if !is_copy(title) {
                continue;
            }
            let dst = op["dst"].as_str().unwrap_or("");
            let Some(start) = op["id"].as_str().and_then(|id| st.ops.get(id)).map(|o| o.start) else { continue };
            let since = start.checked_sub(Duration::from_secs(3)).unwrap_or(start);
            for (t, names) in &queues {
                for name in names {
                    let seen = st.first_seen.get(&(t.0.clone(), name.clone())).copied();
                    if seen.map(|s| s >= since).unwrap_or(false) && in_destination(dst, name, &t.1) {
                        let path = format!("{}\\{}", t.1, name.replace('/', "\\"));
                        let _ = std::fs::remove_file(&path);
                    }
                }
            }
        }
        return;
    }

    // Подсказка rclone: копирование, ближе всех к концу.
    let best = ops
        .iter()
        .filter(|o| o["rem"].as_i64().unwrap_or(-1) >= 0)
        .min_by_key(|o| o["rem"].as_i64().unwrap_or(i64::MAX));
    if let Some(o) = best {
        let hint = json!({
            "name": o["name"].as_str().unwrap_or(""),
            "remaining": o["rem"].as_i64().unwrap_or(-1),
            "bytes": o["bytes"].as_i64().unwrap_or(-1),
        });
        for t in targets {
            let _ = rc(t, "vfs/copyhint", hint.clone());
        }
    }
}

/// Копирование, а не перенос: при переносе оригиналы уже удалены, файлы трогать нельзя.
fn is_copy(title: &str) -> bool {
    let t = title.trim_start().to_lowercase();
    t.starts_with("копирование") || t.starts_with("copying")
}

/// Лежит ли файл в папке назначения из окна копирования. Корень диска
/// показывается как «Имя (Z:)».
fn in_destination(dst: &str, name: &str, letter: &str) -> bool {
    let dst = dst.trim();
    if dst.is_empty() {
        return false;
    }
    if dst.to_uppercase().ends_with(&format!("({})", letter.to_uppercase())) {
        return true;
    }
    // Windows не показывает пробелы и точки в конце имени, а в облаке они есть.
    let clean = |s: &str| s.trim_end_matches([' ', '.']).to_lowercase();
    let dst = clean(dst);
    let segs: Vec<&str> = name.split('/').collect();
    segs[..segs.len().saturating_sub(1)].iter().any(|s| clean(s) == dst)
}
