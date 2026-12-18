//! Окошко «Отправка в облако» у трея: само появляется, когда файлы уходят в облако,
//! показывает реальную скорость и прогресс и само закрывается, когда всё отправлено.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter, Manager, PhysicalPosition, WebviewUrl, WebviewWindowBuilder};

use crate::core::Core;
use crate::rclone;

const LABEL: &str = "progress";
/// Окно не показываем ради мелочей (автосохранения, служебные файлы).
const MIN_BYTES: u64 = 20 * 1024 * 1024;
const MIN_FILES: usize = 5;
/// Всплывающее окошко отключено: остаётся только подсказка на значке в трее.
const SHOW_POPUP: bool = false;

/// Пользователь закрыл окно крестиком — не показываем до следующей отправки.
pub static DISMISSED: AtomicBool = AtomicBool::new(false);

pub fn create_window(app: &AppHandle) {
    let _ = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::App("progress.html".into()))
        .title("SkyMount — отправка в облако")
        .inner_size(360.0, 128.0)
        .resizable(false)
        .decorations(false)
        .always_on_top(true)
        .skip_taskbar(true)
        .visible(false)
        .focused(false)
        .focusable(false)
        .build();
}

pub fn dismiss(app: &AppHandle) {
    DISMISSED.store(true, Ordering::SeqCst);
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

fn show(app: &AppHandle) {
    let Some(w) = app.get_webview_window(LABEL) else { return };
    if let Ok(Some(m)) = w.primary_monitor() {
        let wa = m.work_area();
        let sf = m.scale_factor();
        let (ww, wh) = ((360.0 * sf) as i32, (128.0 * sf) as i32);
        let margin = (12.0 * sf) as i32;
        let x = wa.position.x + wa.size.width as i32 - ww - margin;
        let y = wa.position.y + wa.size.height as i32 - wh - margin;
        let _ = w.set_position(PhysicalPosition::new(x, y));
    }
    let _ = w.show();
}

fn hide(app: &AppHandle) {
    if let Some(w) = app.get_webview_window(LABEL) {
        let _ = w.hide();
    }
}

#[derive(Default)]
struct Session {
    queue: HashMap<String, u64>,
    done_bytes: u64,
    done_files: u64,
}

pub fn run(app: AppHandle, core: Arc<Core>) {
    let mut sess: HashMap<String, Session> = HashMap::new();
    let mut busy_ticks = 0u32;
    let mut shown = false;
    let mut done_at: Option<Instant> = None;
    let mut last_done = 0u64;
    let mut last_t = Instant::now();
    let mut speed = 0f64;
    let mut last_tip = usize::MAX;

    loop {
        std::thread::sleep(Duration::from_secs(1));
        let drives = core.mounted_rc();
        let (mut files_left, mut files_done, mut total, mut done) = (0usize, 0u64, 0u64, 0u64);
        let mut letters: Vec<String> = Vec::new();

        for (id, letter, port, pass) in &drives {
            // Диски без кэша очереди не имеют — для них rc вернёт ошибку.
            let Ok(q) = rclone::rc(*port, pass, "vfs/queue", json!({}), Duration::from_secs(2)) else { continue };
            let items: HashMap<String, u64> = q["queue"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|x| Some((x["name"].as_str()?.to_string(), x["size"].as_u64().unwrap_or(0))))
                        .collect()
                })
                .unwrap_or_default();
            let st = rclone::rc(*port, pass, "core/stats", json!({}), Duration::from_secs(2)).unwrap_or(Value::Null);
            let s = sess.entry(id.clone()).or_default();
            for (name, size) in &s.queue {
                if !items.contains_key(name) {
                    s.done_bytes += size;
                    s.done_files += 1;
                }
            }
            s.queue = items;
            let inprog: u64 = st["transferring"]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|t| {
                            let size = *s.queue.get(t["name"].as_str()?)?;
                            Some(t["bytes"].as_u64().unwrap_or(0).min(size))
                        })
                        .sum()
                })
                .unwrap_or(0);
            let qbytes: u64 = s.queue.values().sum();
            if !s.queue.is_empty() || s.done_files > 0 {
                letters.push(letter.clone());
            }
            files_left += s.queue.len();
            files_done += s.done_files;
            total += s.done_bytes + qbytes;
            done += s.done_bytes + inprog;
        }
        sess.retain(|id, _| drives.iter().any(|d| &d.0 == id));

        let dt = last_t.elapsed().as_secs_f64().max(0.2);
        last_t = Instant::now();
        let inst = done.saturating_sub(last_done) as f64 / dt;
        last_done = done;
        speed = if speed == 0.0 { inst } else { speed * 0.7 + inst * 0.3 };

        if files_left != last_tip {
            last_tip = files_left;
            let tip = if files_left > 0 {
                format!("SkyMount — отправляется в облако: {files_left}")
            } else {
                "SkyMount".to_string()
            };
            if let Some(t) = app.tray_by_id("main") {
                let _ = t.set_tooltip(Some(tip));
            }
        }

        let payload = |finished: bool| {
            json!({
                "done": finished, "filesLeft": files_left, "filesDone": files_done,
                "totalBytes": total, "doneBytes": if finished { total } else { done },
                "speed": speed, "drives": letters,
            })
        };

        if files_left > 0 {
            busy_ticks += 1;
            done_at = None;
            let big = total >= MIN_BYTES || files_left + files_done as usize >= MIN_FILES;
            if SHOW_POPUP && !shown && busy_ticks >= 2 && big && !DISMISSED.load(Ordering::SeqCst) {
                show(&app);
                shown = true;
            }
            let _ = app.emit_to(LABEL, "upload-progress", payload(false));
        } else {
            busy_ticks = 0;
            if shown && done_at.is_none() {
                let _ = app.emit_to(LABEL, "upload-progress", payload(true));
                done_at = Some(Instant::now());
            }
            let finished_shown = done_at.map(|t| t.elapsed() > Duration::from_secs(6)).unwrap_or(false);
            if !shown || finished_shown {
                if shown {
                    hide(&app);
                    shown = false;
                }
                done_at = None;
                sess.values_mut().for_each(|s| {
                    s.done_bytes = 0;
                    s.done_files = 0;
                });
                last_done = 0;
                speed = 0.0;
                DISMISSED.store(false, Ordering::SeqCst);
            }
        }
    }
}
