//! Быстрая отправка файлов в облако без кэша: файлы читаются прямо с исходного
//! места и уходят несколькими параллельными загрузками через rc того же rclone,
//! который держит диск.

use std::collections::{BTreeSet, VecDeque};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::rclone;

pub struct Item {
    pub src_fs: String,
    pub src_remote: String,
    pub dst_fs: String,
    pub dst_remote: String,
    pub size: u64,
}

/// Что добавить в отправку (собирается из выбранных файлов и папок).
#[derive(Default)]
pub struct Batch {
    pub items: Vec<Item>,
    /// Пустые папки, которые нужно создать: (dst_fs, путь).
    pub mkdirs: Vec<(String, String)>,
    /// Папка назначения относительно корня диска — её список обновляем по ходу.
    pub refresh: String,
    /// Отправленные папки относительно корня диска — сбросить их кэш списков в конце.
    pub forget: Vec<String>,
}

#[derive(Default)]
struct State {
    items: VecDeque<Item>,
    workers: usize,
    finished: bool,
    total: u64,
    done: u64,
    failed: u64,
    total_bytes: u64,
    done_bytes: u64,
    errors: Vec<String>,
    refresh: BTreeSet<String>,
    forget: BTreeSet<String>,
    last_refresh: Option<Instant>,
}

pub struct Upload {
    app: AppHandle,
    drive_id: String,
    port: u16,
    pass: String,
    parallel: usize,
    cancel: AtomicBool,
    st: Mutex<State>,
}

impl Upload {
    pub fn new(app: AppHandle, drive_id: String, port: u16, pass: String, parallel: usize) -> Arc<Self> {
        Arc::new(Self {
            app,
            drive_id,
            port,
            pass,
            parallel: parallel.max(1),
            cancel: AtomicBool::new(false),
            st: Mutex::new(State::default()),
        })
    }

    fn rc(&self, method: &str, body: Value, timeout: Duration) -> Result<Value, String> {
        rclone::rc(self.port, &self.pass, method, body, timeout)
    }

    /// Добавить файлы в очередь. `false` — отправка уже завершилась, нужна новая.
    pub fn add(self: &Arc<Self>, batch: Batch) -> bool {
        for (fs, dir) in &batch.mkdirs {
            let _ = self.rc("operations/mkdir", json!({ "fs": fs, "remote": dir }), Duration::from_secs(60));
        }
        let mut st = self.st.lock().unwrap();
        if st.finished {
            return false;
        }
        for it in batch.items {
            st.total += 1;
            st.total_bytes += it.size;
            st.items.push_back(it);
        }
        st.refresh.insert(batch.refresh);
        st.forget.extend(batch.forget);
        let target = self.parallel.min(st.workers + st.items.len());
        let extra = target.saturating_sub(st.workers);
        st.workers += extra;
        if st.workers == 0 {
            // Нечего отправлять (только пустые папки) — сразу завершаем.
            st.finished = true;
            drop(st);
            self.finish();
            return true;
        }
        drop(st);
        for _ in 0..extra {
            let me = self.clone();
            std::thread::spawn(move || me.worker());
        }
        true
    }

    pub fn cancel(&self) {
        self.cancel.store(true, Ordering::SeqCst);
    }

    pub fn active(&self) -> bool {
        !self.st.lock().unwrap().finished
    }

    pub fn snapshot(&self) -> Value {
        let st = self.st.lock().unwrap();
        json!({
            "total": st.total, "done": st.done, "failed": st.failed,
            "totalBytes": st.total_bytes, "doneBytes": st.done_bytes,
            "cancelling": self.cancel.load(Ordering::SeqCst),
        })
    }

    fn worker(self: Arc<Self>) {
        loop {
            let item = {
                let mut st = self.st.lock().unwrap();
                if self.cancel.load(Ordering::SeqCst) {
                    st.items.clear();
                }
                match st.items.pop_front() {
                    Some(it) => it,
                    None => {
                        st.workers -= 1;
                        if st.workers > 0 {
                            return;
                        }
                        st.finished = true;
                        drop(st);
                        self.finish();
                        return;
                    }
                }
            };
            let res = self.copy(&item);
            let refresh_now = {
                let mut st = self.st.lock().unwrap();
                match res {
                    Ok(()) => {
                        st.done += 1;
                        st.done_bytes += item.size;
                    }
                    Err(e) => {
                        st.failed += 1;
                        if st.errors.len() < 20 {
                            st.errors.push(format!("{}: {e}", item.dst_remote));
                        }
                    }
                }
                let due = st.last_refresh.map(|t| t.elapsed() > Duration::from_secs(5)).unwrap_or(true);
                if due {
                    st.last_refresh = Some(Instant::now());
                }
                due
            };
            if refresh_now {
                self.refresh_dirs();
            }
        }
    }

    fn copy(&self, it: &Item) -> Result<(), String> {
        let start = self.rc(
            "operations/copyfile",
            json!({
                "srcFs": it.src_fs, "srcRemote": it.src_remote,
                "dstFs": it.dst_fs, "dstRemote": it.dst_remote,
                "_async": true,
            }),
            Duration::from_secs(30),
        );
        let jobid = match start {
            Ok(v) => match v["jobid"].as_u64() {
                Some(id) => id,
                None => return Err(v["error"].as_str().unwrap_or("rclone не принял задачу").to_string()),
            },
            Err(e) => {
                // rclone недоступен (диск отключили) — дальше пытаться бессмысленно.
                self.cancel();
                return Err(format!("нет связи с rclone: {e}"));
            }
        };
        let mut stop_sent = false;
        let mut fails = 0;
        loop {
            std::thread::sleep(Duration::from_millis(500));
            if self.cancel.load(Ordering::SeqCst) && !stop_sent {
                let _ = self.rc("job/stop", json!({ "jobid": jobid }), Duration::from_secs(5));
                stop_sent = true;
            }
            match self.rc("job/status", json!({ "jobid": jobid }), Duration::from_secs(10)) {
                Ok(st) => {
                    fails = 0;
                    if st["finished"].as_bool().unwrap_or(false) {
                        return if st["success"].as_bool().unwrap_or(false) {
                            Ok(())
                        } else if stop_sent {
                            Err("отменено".into())
                        } else {
                            Err(st["error"].as_str().unwrap_or("ошибка").to_string())
                        };
                    }
                }
                Err(e) => {
                    fails += 1;
                    if fails >= 10 {
                        self.cancel();
                        return Err(format!("нет связи с rclone: {e}"));
                    }
                }
            }
        }
    }

    fn refresh_dirs(&self) {
        let dirs: Vec<String> = self.st.lock().unwrap().refresh.iter().cloned().collect();
        for d in dirs {
            let body = if d.is_empty() { json!({}) } else { json!({ "dir": d }) };
            let _ = self.rc("vfs/refresh", body, Duration::from_secs(30));
        }
    }

    fn finish(&self) {
        let forget: Vec<String> = self.st.lock().unwrap().forget.iter().cloned().collect();
        for d in forget {
            let _ = self.rc("vfs/forget", json!({ "dir": d }), Duration::from_secs(10));
        }
        self.refresh_dirs();
        let st = self.st.lock().unwrap();
        let _ = self.app.emit(
            "upload-finished",
            json!({
                "id": self.drive_id, "done": st.done, "failed": st.failed, "total": st.total,
                "cancelled": self.cancel.load(Ordering::SeqCst), "errors": st.errors,
            }),
        );
    }
}

/// Путь относительно корня (с прямыми слешами).
fn rel_slash(base: &Path, p: &Path) -> String {
    p.strip_prefix(base).unwrap_or(p).to_string_lossy().replace('\\', "/")
}

/// Собрать список файлов для отправки. `dst_fs` — папка назначения в формате rclone.
pub fn collect(sources: &[String], dst_fs: &str, dest_rel: &str) -> Result<Batch, String> {
    let mut b = Batch { refresh: dest_rel.to_string(), ..Default::default() };
    for s in sources {
        let p = Path::new(s.trim());
        let meta = std::fs::symlink_metadata(p).map_err(|e| format!("{s}: {e}"))?;
        let parent = p.parent().ok_or_else(|| format!("Нельзя отправить диск целиком: {s}"))?;
        let name = p.file_name().ok_or_else(|| format!("Странный путь: {s}"))?.to_string_lossy().into_owned();
        let src_fs = parent.to_string_lossy().into_owned();
        if meta.is_file() {
            b.items.push(Item {
                src_fs,
                src_remote: name.clone(),
                dst_fs: dst_fs.to_string(),
                dst_remote: name,
                size: meta.len(),
            });
        } else if meta.is_dir() {
            walk(p, parent, &src_fs, dst_fs, &mut b);
            b.forget.push(if dest_rel.is_empty() { name } else { format!("{dest_rel}/{name}") });
        }
    }
    Ok(b)
}

fn walk(dir: &Path, base: &Path, src_fs: &str, dst_fs: &str, b: &mut Batch) {
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut any = false;
    for e in rd.flatten() {
        any = true;
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_symlink() {
            continue;
        }
        if ft.is_dir() {
            walk(&p, base, src_fs, dst_fs, b);
        } else if ft.is_file() {
            let rel = rel_slash(base, &p);
            let size = e.metadata().map(|m| m.len()).unwrap_or(0);
            b.items.push(Item {
                src_fs: src_fs.to_string(),
                src_remote: rel.clone(),
                dst_fs: dst_fs.to_string(),
                dst_remote: rel,
                size,
            });
        }
    }
    if !any {
        b.mkdirs.push((dst_fs.to_string(), rel_slash(base, dir)));
    }
}
