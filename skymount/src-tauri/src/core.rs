use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Emitter};

use crate::model::{is_oauth, Drive, Settings, Status, Store};
use crate::rclone::{self, Rclone};

pub struct Paths {
    pub data: PathBuf,
    pub store: PathBuf,
    pub runtime: PathBuf,
    pub logs: PathBuf,
    pub cache: PathBuf,
}

/// Запущенный процесс `rclone mount`.
struct Running {
    pid: u32,
    port: u16,
    pass: String,
    letter: String,
    /// None — процесс остался от прошлого запуска программы и был «подхвачен».
    child: Option<Child>,
}

#[derive(Serialize, Deserialize, Clone)]
struct RuntimeEntry {
    pid: u32,
    port: u16,
    pass: String,
    letter: String,
}

#[derive(Serialize)]
pub struct DriveView {
    #[serde(flatten)]
    pub drive: Drive,
    pub status: Status,
}

#[derive(Serialize)]
pub struct SystemInfo {
    pub winfsp: bool,
    pub rclone_found: bool,
    pub rclone_version: String,
    pub rclone_path: String,
    pub data_dir: String,
    pub cache_dir: String,
    pub default_cache_dir: String,
}

#[derive(Deserialize)]
pub struct NewDrive {
    pub drive: Drive,
    pub params: BTreeMap<String, String>,
}

pub struct Core {
    pub app: AppHandle,
    pub paths: Paths,
    pub rclone: Rclone,
    store: Mutex<Store>,
    running: Mutex<HashMap<String, Running>>,
    status: Mutex<HashMap<String, Status>>,
    auth_child: Mutex<Option<Child>>,
    uploads: Mutex<HashMap<String, Arc<crate::upload::Upload>>>,
}

impl Core {
    pub fn new(app: AppHandle, paths: Paths, rclone: Rclone) -> Arc<Self> {
        let _ = std::fs::create_dir_all(&paths.data);
        let _ = std::fs::create_dir_all(&paths.logs);
        let _ = std::fs::create_dir_all(&paths.cache);
        let store: Store = std::fs::read_to_string(&paths.store)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default();
        Arc::new(Self {
            app,
            paths,
            rclone,
            store: Mutex::new(store),
            running: Mutex::new(HashMap::new()),
            status: Mutex::new(HashMap::new()),
            auth_child: Mutex::new(None),
            uploads: Mutex::new(HashMap::new()),
        })
    }

    // ---------- хранилище настроек ----------

    fn save_store(&self, store: &Store) -> Result<(), String> {
        let s = serde_json::to_string_pretty(store).map_err(|e| e.to_string())?;
        let tmp = self.paths.store.with_extension("json.tmp");
        std::fs::write(&tmp, s).map_err(|e| format!("Не удалось сохранить настройки: {e}"))?;
        std::fs::rename(&tmp, &self.paths.store).map_err(|e| format!("Не удалось сохранить настройки: {e}"))
    }

    fn save_runtime(&self) {
        let running = self.running.lock().unwrap();
        let map: HashMap<String, RuntimeEntry> = running
            .iter()
            .map(|(id, r)| {
                (id.clone(), RuntimeEntry { pid: r.pid, port: r.port, pass: r.pass.clone(), letter: r.letter.clone() })
            })
            .collect();
        if let Ok(s) = serde_json::to_string(&map) {
            let _ = std::fs::write(&self.paths.runtime, s);
        }
    }

    pub fn settings(&self) -> Settings {
        self.store.lock().unwrap().settings.clone()
    }

    pub fn set_settings(&self, mut settings: Settings) -> Result<(), String> {
        settings.autostart_init = true;
        settings.cache_dir = settings.cache_dir.trim().trim_end_matches(['\\', '/']).to_string();
        let old = self.settings();
        let new_cache = self.resolve_cache_dir(&settings.cache_dir);
        if new_cache != self.cache_dir() {
            if !self.running.lock().unwrap().is_empty() {
                return Err("Сначала отключите все диски — потом меняйте папку кэша.".into());
            }
            let pending = self.unsent_in_cache(None);
            if pending > 0 {
                return Err(format!(
                    "В старом кэше {pending} файл(ов) ещё не отправлены в облако. Подключите диски и дождитесь окончания отправки, потом меняйте папку."
                ));
            }
            std::fs::create_dir_all(&new_cache).map_err(|e| format!("Не удалось создать папку кэша: {e}"))?;
            let probe = new_cache.join(".skymount-write-test");
            std::fs::write(&probe, b"ok").map_err(|e| format!("Нет доступа на запись в папку кэша: {e}"))?;
            let _ = std::fs::remove_file(&probe);
        }
        if settings.autostart != old.autostart || !old.autostart_init {
            crate::autostart::apply(settings.autostart)?;
        }
        let mut store = self.store.lock().unwrap();
        store.settings = settings;
        self.save_store(&store)
    }

    /// При первом запуске включаем автозапуск; дальше просто обновляем путь к exe в реестре.
    pub fn init_autostart(&self) {
        let mut store = self.store.lock().unwrap();
        if !store.settings.autostart_init {
            store.settings.autostart = true;
            store.settings.autostart_init = true;
            let _ = self.save_store(&store);
        }
        if store.settings.autostart {
            let _ = crate::autostart::apply(true);
        }
    }

    /// Один раз выбираем для кэша самый удобный несистемный диск (SSD с наибольшим
    /// свободным местом, иначе HDD), чтобы не нагружать и не забивать диск C:.
    pub fn init_cache_dir(&self) {
        let s = self.settings();
        if s.cache_auto {
            return;
        }
        let mut chosen = String::new();
        if s.cache_dir.is_empty() && self.unsent_in_cache(None) == 0 {
            let script = "$sys=$env:SystemDrive; Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | Where-Object { $_.DeviceID -ne $sys -and $_.FreeSpace -gt 50GB } | ForEach-Object { $p=Get-Partition -DriveLetter $_.DeviceID[0] -ErrorAction SilentlyContinue; if ($p) { $m=(Get-PhysicalDisk | Where-Object DeviceId -eq $p.DiskNumber).MediaType; [pscustomobject]@{L=$_.DeviceID; S=[int]($m -eq 'SSD'); F=$_.FreeSpace} } } | Sort-Object S,F -Descending | Select-Object -First 1 -ExpandProperty L";
            let mut cmd = std::process::Command::new("powershell.exe");
            cmd.args(["-NoProfile", "-NonInteractive", "-Command", script]);
            rclone::hide_window(&mut cmd);
            if let Ok(out) = cmd.output() {
                let l = String::from_utf8_lossy(&out.stdout).trim().to_uppercase();
                if l.len() == 2 && l.ends_with(':') {
                    let dir = PathBuf::from(format!("{l}\\SkyMount Cache"));
                    if std::fs::create_dir_all(&dir).is_ok() {
                        chosen = dir.to_string_lossy().into_owned();
                    }
                }
            }
        }
        let mut store = self.store.lock().unwrap();
        store.settings.cache_auto = true;
        if !chosen.is_empty() {
            store.settings.cache_dir = chosen;
        }
        let _ = self.save_store(&store);
        drop(store);
        // Старый кэш на C: (уже отправленные файлы) больше не нужен — освобождаем место,
        // если его сейчас не держит ни один rclone.
        if self.cache_dir() != self.paths.cache && !rclone_running() {
            for sub in ["vfs", "vfsMeta"] {
                let _ = std::fs::remove_dir_all(self.paths.cache.join(sub));
            }
        }
    }

    /// Сколько файлов сейчас ждут отправки по всем подключённым дискам.
    pub fn total_pending(&self) -> u64 {
        let ids: Vec<String> = self.running.lock().unwrap().keys().cloned().collect();
        ids.iter().map(|id| self.pending_uploads(id)).sum()
    }

    fn resolve_cache_dir(&self, custom: &str) -> PathBuf {
        if custom.trim().is_empty() {
            self.paths.cache.clone()
        } else {
            PathBuf::from(custom.trim())
        }
    }

    /// Текущая папка кэша (своя из настроек или стандартная).
    pub fn cache_dir(&self) -> PathBuf {
        let custom = self.store.lock().unwrap().settings.cache_dir.clone();
        self.resolve_cache_dir(&custom)
    }

    /// Сколько файлов в кэше ещё не отправлено в облако (для одного диска или всех).
    pub fn unsent_in_cache(&self, drive: Option<&Drive>) -> usize {
        fn walk(dir: &Path, n: &mut usize) {
            let Ok(rd) = std::fs::read_dir(dir) else { return };
            for e in rd.flatten() {
                let p = e.path();
                if p.is_dir() {
                    walk(&p, n);
                } else if std::fs::read_to_string(&p).map(|s| s.contains("\"Dirty\": true")).unwrap_or(false) {
                    *n += 1;
                }
            }
        }
        let meta = self.cache_dir().join("vfsMeta");
        let Ok(rd) = std::fs::read_dir(&meta) else { return 0 };
        let prefix = drive.map(|d| d.remote_name());
        let mut n = 0;
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            let hit = match &prefix {
                Some(r) => name == *r || name.starts_with(&format!("{r}{{")),
                None => name.starts_with("sm_"),
            };
            if hit {
                walk(&e.path(), &mut n);
            }
        }
        n
    }

    fn drive(&self, id: &str) -> Result<Drive, String> {
        self.store
            .lock()
            .unwrap()
            .drives
            .iter()
            .find(|d| d.id == id)
            .cloned()
            .ok_or_else(|| "Диск не найден".to_string())
    }

    fn set_status(&self, id: &str, st: Status) {
        self.status.lock().unwrap().insert(id.to_string(), st);
        let _ = self.app.emit("drives-changed", ());
    }

    fn log_path(&self, id: &str) -> PathBuf {
        self.paths.logs.join(format!("{id}.log"))
    }

    // ---------- информация ----------

    pub fn system_info(&self) -> SystemInfo {
        SystemInfo {
            winfsp: winfsp_installed(),
            rclone_found: self.rclone.found(),
            rclone_version: self.rclone.version(),
            rclone_path: self.rclone.exe.to_string_lossy().into_owned(),
            data_dir: self.paths.data.to_string_lossy().into_owned(),
            cache_dir: self.cache_dir().to_string_lossy().into_owned(),
            default_cache_dir: self.paths.cache.to_string_lossy().into_owned(),
        }
    }

    pub fn list(&self) -> Vec<DriveView> {
        self.reap_exited();
        let mut drives = self.store.lock().unwrap().drives.clone();
        // В списке — по алфавиту букв дисков, как в «Этом компьютере».
        drives.sort_by_key(|d| d.letter.to_ascii_uppercase());
        let status = self.status.lock().unwrap();
        drives
            .into_iter()
            .map(|d| {
                let st = status.get(&d.id).cloned().unwrap_or(Status::Unmounted);
                DriveView { drive: d, status: st }
            })
            .collect()
    }

    /// Свободные буквы дисков (плюс буква самого диска при редактировании).
    pub fn free_letters(&self, except_id: Option<String>) -> Vec<String> {
        let used: Vec<String> = self
            .store
            .lock()
            .unwrap()
            .drives
            .iter()
            .filter(|d| Some(&d.id) != except_id.as_ref())
            .map(|d| d.letter.to_uppercase())
            .collect();
        let own = except_id.and_then(|id| self.drive(&id).ok()).map(|d| d.letter.to_uppercase());
        (b'D'..=b'Z')
            .map(|c| format!("{}:", c as char))
            .filter(|l| {
                Some(l) == own.as_ref() || (!used.contains(l) && !Path::new(&format!("{l}\\")).exists())
            })
            .collect()
    }

    // ---------- создание / изменение дисков ----------

    pub fn create_drive(&self, mut input: NewDrive) -> Result<Drive, String> {
        normalize_host(&mut input.params);
        let mut d = input.drive;
        d.id = uuid::Uuid::new_v4().simple().to_string()[..8].to_string();
        d.letter = normalize_letter(&d.letter)?;
        self.check_letter_unique(&d)?;
        if d.name.trim().is_empty() {
            d.name = d.backend.clone();
        }

        let mut args: Vec<String> = vec!["config".into(), "create".into(), d.remote_name(), d.backend.clone()];
        args.extend(rclone::kv_args(&input.params));
        args.push("--obscure".into());

        let res = if is_oauth(&d.backend) { self.run_oauth(args) } else { self.rclone.run(&args).map(|_| ()) };
        if let Err(e) = res {
            let _ = self.rclone.delete_remote(&d.remote_name());
            return Err(e);
        }
        // Проверяем, что хранилище действительно появилось в конфиге.
        let dump = self.rclone.dump()?;
        if !dump.contains_key(&d.remote_name()) {
            return Err("rclone не сохранил подключение".into());
        }

        d.account = self.compute_account(&d);

        let mut store = self.store.lock().unwrap();
        remember_app_key(&mut store, &d.backend, &input.params);
        store.drives.push(d.clone());
        self.save_store(&store)?;
        drop(store);
        let _ = self.app.emit("drives-changed", ());
        Ok(d)
    }

    /// Подпись аккаунта для строки диска: почта Google, user@host и т.п.
    fn compute_account(&self, d: &Drive) -> String {
        let remote = d.remote_name();
        let Ok(dump) = self.rclone.dump() else { return d.account.clone() };
        let Some(p) = dump.get(&remote) else { return d.account.clone() };
        let get = |k: &str| p.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
        let at = |user: String, host: String| if user.is_empty() { host } else { format!("{user}@{host}") };
        match d.backend.as_str() {
            "sftp" | "ftp" | "smb" => at(get("user"), get("host")),
            "webdav" => {
                let url = get("url");
                let host = url.split("://").nth(1).unwrap_or(&url).split('/').next().unwrap_or("").to_string();
                at(get("user"), host)
            }
            "s3" => {
                let bucket = d.remote_path.split('/').next().unwrap_or("");
                format!("{}: {bucket}", get("provider"))
            }
            "mega" | "mailru" => get("user"),
            "drive" => google_email(p.get("token").map(String::as_str).unwrap_or("")).unwrap_or_else(|| d.account.clone()),
            _ => d.account.clone(),
        }
    }

    /// Свободное место на подключённых дисках (rc operations/about).
    pub fn usage(&self) -> HashMap<String, Value> {
        let targets: Vec<(String, u16, String, String)> = {
            let running = self.running.lock().unwrap();
            let status = self.status.lock().unwrap();
            let store = self.store.lock().unwrap();
            running
                .iter()
                .filter(|(id, _)| matches!(status.get(*id), Some(Status::Mounted)))
                .filter_map(|(id, r)| {
                    let d = store.drives.iter().find(|d| &d.id == id)?;
                    let fs = format!("{}:{}", d.remote_name(), d.remote_path.trim_matches('/'));
                    Some((id.clone(), r.port, r.pass.clone(), fs))
                })
                .collect()
        };
        let out = Mutex::new(HashMap::new());
        thread::scope(|s| {
            for (id, port, pass, fs) in &targets {
                let out = &out;
                s.spawn(move || {
                    if let Ok(v) = rclone::rc(*port, pass, "operations/about", json!({ "fs": fs }), Duration::from_secs(20)) {
                        out.lock().unwrap().insert(
                            id.clone(),
                            json!({ "total": v["total"], "used": v["used"], "free": v["free"] }),
                        );
                    }
                });
            }
        });
        out.into_inner().unwrap()
    }

    fn check_letter_unique(&self, d: &Drive) -> Result<(), String> {
        let store = self.store.lock().unwrap();
        if let Some(other) = store.drives.iter().find(|o| o.id != d.id && o.letter.eq_ignore_ascii_case(&d.letter)) {
            return Err(format!("Буква {} уже назначена диску «{}»", d.letter, other.name));
        }
        Ok(())
    }

    pub fn update_drive(&self, drive: Drive, mut params: BTreeMap<String, String>) -> Result<(), String> {
        normalize_host(&mut params);
        let mut d = drive;
        d.letter = normalize_letter(&d.letter)?;
        self.check_letter_unique(&d)?;
        let old = self.drive(&d.id)?;
        d.backend = old.backend.clone();
        if d.perf.cache_mode == "off" && old.perf.cache_mode != "off" {
            let pending = self.unsent_in_cache(Some(&old));
            if pending > 0 {
                return Err(format!(
                    "В кэше {pending} файл(ов) этого диска ещё не отправлены в облако. Без кэша они не уйдут — дождитесь окончания отправки и переключите режим."
                ));
            }
        }

        let kv = rclone::kv_args(&params);
        if !kv.is_empty() {
            let mut args: Vec<String> = vec!["config".into(), "update".into(), d.remote_name()];
            args.extend(kv);
            if is_oauth(&d.backend) {
                args.push("config_refresh_token=false".into());
            }
            args.push("--obscure".into());
            args.push("--non-interactive".into());
            self.rclone.run(&args)?;
        }

        d.account = self.compute_account(&d);
        let mut store = self.store.lock().unwrap();
        remember_app_key(&mut store, &d.backend, &params);
        if let Some(slot) = store.drives.iter_mut().find(|x| x.id == d.id) {
            *slot = d;
        }
        self.save_store(&store)?;
        drop(store);
        let _ = self.app.emit("drives-changed", ());
        Ok(())
    }

    /// Повторная авторизация в браузере (если токен отозван или истёк).
    pub fn reauthorize(&self, id: &str) -> Result<(), String> {
        let d = self.drive(id)?;
        if !is_oauth(&d.backend) {
            return Err("Этому хранилищу авторизация через браузер не нужна".into());
        }
        let args: Vec<String> =
            vec!["config".into(), "update".into(), d.remote_name(), "config_refresh_token=true".into()];
        self.run_oauth(args)?;
        // Могли войти в другой аккаунт — обновляем подпись.
        let account = self.compute_account(&d);
        let mut store = self.store.lock().unwrap();
        if let Some(slot) = store.drives.iter_mut().find(|x| x.id == d.id) {
            slot.account = account;
        }
        self.save_store(&store)?;
        drop(store);
        let _ = self.app.emit("drives-changed", ());
        Ok(())
    }

    /// Запуск rclone, который откроет браузер для входа. Ссылку на вход
    /// передаём в интерфейс на случай, если браузер сам не откроется.
    fn run_oauth(&self, args: Vec<String>) -> Result<(), String> {
        let mut child = self
            .rclone
            .cmd()
            .args(&args)
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|e| format!("Не удалось запустить rclone: {e}"))?;

        let stderr = child.stderr.take();
        let collected = Arc::new(Mutex::new(String::new()));
        let reader = {
            let collected = collected.clone();
            let app = self.app.clone();
            thread::spawn(move || {
                if let Some(s) = stderr {
                    for line in BufReader::new(s).lines().map_while(Result::ok) {
                        if let Some(pos) = line.find("http://127.0.0.1:53682/") {
                            let url: String = line[pos..].split_whitespace().next().unwrap_or("").to_string();
                            let _ = app.emit("auth-url", url);
                        }
                        let mut c = collected.lock().unwrap();
                        c.push_str(&line);
                        c.push('\n');
                    }
                }
            })
        };

        *self.auth_child.lock().unwrap() = Some(child);
        let status = loop {
            let mut guard = self.auth_child.lock().unwrap();
            match guard.as_mut() {
                None => break None, // отменено
                Some(ch) => match ch.try_wait() {
                    Ok(Some(st)) => {
                        *guard = None;
                        break Some(st);
                    }
                    Ok(None) => {}
                    Err(e) => {
                        *guard = None;
                        return Err(e.to_string());
                    }
                },
            }
            drop(guard);
            thread::sleep(Duration::from_millis(250));
        };
        let _ = reader.join();
        match status {
            None => Err("Авторизация отменена".into()),
            Some(st) if st.success() => Ok(()),
            Some(_) => Err(rclone::clean_error(&collected.lock().unwrap())),
        }
    }

    pub fn cancel_auth(&self) {
        if let Some(mut ch) = self.auth_child.lock().unwrap().take() {
            let _ = ch.kill();
            let _ = ch.wait();
        }
    }

    /// Параметры подключения для формы редактирования (без токенов).
    pub fn remote_params(&self, id: &str) -> Result<BTreeMap<String, String>, String> {
        let d = self.drive(id)?;
        let mut dump = self.rclone.dump()?;
        let mut p = dump.remove(&d.remote_name()).unwrap_or_default();
        p.remove("type");
        p.remove("token");
        Ok(p)
    }

    /// Ключ приложения для нового диска: последний введённый для этого облака,
    /// иначе — из уже подключённого диска того же облака.
    pub fn app_key(&self, backend: &str) -> BTreeMap<String, String> {
        let (saved, remotes): (Option<BTreeMap<String, String>>, Vec<String>) = {
            let store = self.store.lock().unwrap();
            (
                store.app_keys.get(backend).cloned(),
                store.drives.iter().filter(|d| d.backend == backend).map(|d| d.remote_name()).collect(),
            )
        };
        if let Some(k) = saved.filter(|k| k.get("client_id").is_some_and(|v| !v.is_empty())) {
            return k;
        }
        let Ok(dump) = self.rclone.dump() else { return BTreeMap::new() };
        for r in remotes {
            let Some(p) = dump.get(&r) else { continue };
            let id = p.get("client_id").map(|s| s.trim().to_string()).unwrap_or_default();
            if !id.is_empty() {
                let mut k = BTreeMap::new();
                k.insert("client_id".to_string(), id);
                k.insert("client_secret".to_string(), p.get("client_secret").cloned().unwrap_or_default());
                return k;
            }
        }
        BTreeMap::new()
    }

    /// Диски и общие папки другого компьютера Windows. Пустой пароль при
    /// редактировании — берём сохранённый у диска `id`.
    pub fn smb_shares(&self, params: &BTreeMap<String, String>, id: Option<&str>) -> Result<Vec<String>, String> {
        let get = |k: &str| params.get(k).map(|s| s.trim().to_string()).unwrap_or_default();
        let host = get("host").trim_start_matches(['\\', '/']).trim_end_matches(['\\', '/']).to_string();
        if host.is_empty() {
            return Err("Укажите имя или IP компьютера".into());
        }
        let plain = params.get("pass").cloned().unwrap_or_default();
        let pass = if !plain.is_empty() {
            self.rclone.obscure(&plain)?
        } else if let Some(id) = id {
            let d = self.drive(id)?;
            self.rclone.dump()?.get(&d.remote_name()).and_then(|p| p.get("pass").cloned()).unwrap_or_default()
        } else {
            String::new()
        };
        self.rclone.smb_shares(&host, &get("user"), &pass, &get("domain"))
    }

    pub fn delete_drive(&self, id: &str) -> Result<(), String> {
        let d = self.drive(id)?;
        if self.running.lock().unwrap().contains_key(id) {
            self.unmount(id, true)?;
        }
        let _ = self.rclone.delete_remote(&d.remote_name());
        let mut store = self.store.lock().unwrap();
        store.drives.retain(|x| x.id != id);
        self.save_store(&store)?;
        drop(store);
        self.status.lock().unwrap().remove(id);
        let _ = std::fs::remove_file(self.log_path(id));
        for sub in ["vfs", "vfsMeta"] {
            let _ = std::fs::remove_dir_all(self.cache_dir().join(sub).join(d.remote_name()));
        }
        let _ = self.app.emit("drives-changed", ());
        Ok(())
    }

    // ---------- подключение / отключение ----------

    pub fn mount(self: &Arc<Self>, id: &str) -> Result<(), String> {
        let d = self.drive(id)?;
        if self.running.lock().unwrap().contains_key(id) {
            return Ok(());
        }
        if !winfsp_installed() {
            return Err("Не установлен WinFsp — без него Windows не покажет облако как диск.".into());
        }
        if !self.rclone.found() {
            return Err(format!("Не найден rclone: {}", self.rclone.exe.display()));
        }
        if Path::new(&format!("{}\\", d.letter)).exists() {
            return Err(format!("Буква {} уже занята другим диском", d.letter));
        }

        let log = self.log_path(id);
        let _ = std::fs::remove_file(&log);
        let port = rclone::free_port();
        let pass = uuid::Uuid::new_v4().simple().to_string();
        let cache = self.cache_dir();
        let _ = std::fs::create_dir_all(&cache);
        let args = rclone::mount_args(&d, &cache, &log, port, &pass);

        let mut cmd = self.rclone.cmd();
        cmd.args(&args).stdout(Stdio::null()).stderr(Stdio::null());
        let proxy = d.proxy.trim();
        if !proxy.is_empty() {
            let proxy = if proxy.contains("://") { proxy.to_string() } else { format!("http://{proxy}") };
            cmd.env("HTTPS_PROXY", &proxy).env("HTTP_PROXY", &proxy).env("NO_PROXY", "127.0.0.1,localhost");
        }
        let child = cmd.spawn().map_err(|e| format!("Не удалось запустить rclone: {e}"))?;

        self.running.lock().unwrap().insert(
            id.to_string(),
            Running { pid: child.id(), port, pass, letter: d.letter.clone(), child: Some(child) },
        );
        self.save_runtime();
        self.set_status(id, Status::Mounting);

        let core = self.clone();
        let id = id.to_string();
        thread::spawn(move || core.watch_mount(&id, &d.letter, &log));
        Ok(())
    }

    /// Ждём, пока диск появится в системе или rclone упадёт.
    fn watch_mount(&self, id: &str, letter: &str, log: &Path) {
        let deadline = Instant::now() + Duration::from_secs(60);
        loop {
            thread::sleep(Duration::from_millis(400));
            let exited = {
                let mut running = self.running.lock().unwrap();
                match running.get_mut(id) {
                    None => return, // отключили, пока подключался
                    Some(r) => match r.child.as_mut().map(|c| c.try_wait()) {
                        Some(Ok(Some(_))) => {
                            running.remove(id);
                            true
                        }
                        _ => false,
                    },
                }
            };
            if exited {
                self.save_runtime();
                self.set_status(id, Status::Error(rclone::last_error_in_log(log)));
                return;
            }
            if Path::new(&format!("{letter}\\")).exists() {
                self.set_status(id, Status::Mounted);
                return;
            }
            if Instant::now() > deadline {
                let _ = self.unmount(id, true);
                self.set_status(
                    id,
                    Status::Error(format!("Диск не подключился за 60 секунд.\n{}", rclone::last_error_in_log(log))),
                );
                return;
            }
        }
    }

    /// Быстрая отправка: файлы `sources` в папку `dest` на подключённом диске SkyMount.
    pub fn upload(&self, sources: Vec<String>, dest: String) -> Result<usize, String> {
        let dest = dest.trim().trim_matches('"').to_string();
        let letter = dest.get(..2).unwrap_or("").to_uppercase();
        let not_ours = || format!("Папка «{dest}» не на подключённом диске SkyMount");
        if letter.len() != 2 || !letter.ends_with(':') {
            return Err(not_ours());
        }
        self.wait_mounting();
        let d = self.store.lock().unwrap().drives.iter().find(|d| d.letter == letter).cloned().ok_or_else(not_ours)?;
        if !matches!(self.status.lock().unwrap().get(&d.id), Some(Status::Mounted)) {
            return Err(format!("Диск {letter} не подключён"));
        }
        if d.read_only {
            return Err(format!("Диск {letter} подключён только для чтения"));
        }
        let (port, pass) = self.running.lock().unwrap().get(&d.id).map(|r| (r.port, r.pass.clone())).ok_or_else(not_ours)?;
        let ours: Vec<String> = {
            let running = self.running.lock().unwrap();
            running.values().map(|r| r.letter.to_uppercase()).collect()
        };
        let sources: Vec<String> = sources.into_iter().map(|s| s.trim().trim_matches('"').to_string()).filter(|s| !s.is_empty()).collect();
        if sources.is_empty() {
            return Err("Нечего отправлять: сначала скопируйте файлы (Ctrl+C)".into());
        }
        if let Some(s) = sources.iter().find(|s| ours.contains(&s.get(..2).unwrap_or("").to_uppercase())) {
            return Err(format!("«{s}» уже лежит в облаке — копируйте с обычного диска"));
        }

        let rel = dest[2..].replace('\\', "/").trim_matches('/').to_string();
        let base = d.remote_path.trim_matches('/');
        let joined = [base, rel.as_str()].iter().filter(|x| !x.is_empty()).cloned().collect::<Vec<_>>().join("/");
        let dst_fs = format!("{}:{}", d.remote_name(), joined);
        let batch = crate::upload::collect(&sources, &dst_fs, &rel)?;
        let n = batch.items.len();

        let mut uploads = self.uploads.lock().unwrap();
        let existing = uploads.get(&d.id).filter(|u| u.active()).cloned();
        drop(uploads);
        let mut batch = Some(batch);
        if let Some(u) = existing {
            // Пока идёт отправка, добавляем в ту же очередь (она завершиться не успела).
            if u.add(batch.take().unwrap()) {
                return Ok(n);
            }
            return Err("Отправка как раз завершилась — повторите".into());
        }
        let u = crate::upload::Upload::new(self.app.clone(), d.id.clone(), port, pass, d.perf.transfers.max(1) as usize);
        uploads = self.uploads.lock().unwrap();
        uploads.insert(d.id.clone(), u.clone());
        drop(uploads);
        u.add(batch.take().unwrap());
        Ok(n)
    }

    /// Подождать, пока диски в процессе подключения подключатся (до минуты).
    pub fn wait_mounting(&self) {
        let deadline = Instant::now() + Duration::from_secs(60);
        while Instant::now() < deadline && self.status.lock().unwrap().values().any(|s| matches!(s, Status::Mounting)) {
            thread::sleep(Duration::from_millis(300));
        }
    }

    /// Подключённые диски: (id, буква, порт rc, пароль rc).
    pub fn mounted_rc(&self) -> Vec<(String, String, u16, String)> {
        let running = self.running.lock().unwrap();
        let status = self.status.lock().unwrap();
        running
            .iter()
            .filter(|(id, _)| matches!(status.get(*id), Some(Status::Mounted)))
            .map(|(id, r)| (id.clone(), r.letter.clone(), r.port, r.pass.clone()))
            .collect()
    }

    /// Подключённые диски с кэшем записи — куда Проводник копирует с удержанием
    /// последнего файла (см. explorer.rs).
    pub fn copy_targets(&self) -> Vec<(String, String, u16, String)> {
        let modes: HashMap<String, String> =
            self.store.lock().unwrap().drives.iter().map(|d| (d.id.clone(), d.perf.cache_mode.clone())).collect();
        self.mounted_rc()
            .into_iter()
            .filter(|(id, ..)| matches!(modes.get(id).map(String::as_str), Some("full") | Some("writes")))
            .collect()
    }

    pub fn mounted_letters(&self) -> Vec<String> {
        let status = self.status.lock().unwrap();
        let mut v: Vec<String> = self
            .store
            .lock()
            .unwrap()
            .drives
            .iter()
            .filter(|d| matches!(status.get(&d.id), Some(Status::Mounted)) && !d.read_only)
            .map(|d| d.letter.clone())
            .collect();
        v.sort();
        v
    }

    pub fn cancel_upload(&self, id: &str) {
        if let Some(u) = self.uploads.lock().unwrap().get(id) {
            u.cancel();
        }
    }

    fn upload_snapshot(&self, id: &str) -> Value {
        match self.uploads.lock().unwrap().get(id) {
            Some(u) if u.active() => u.snapshot(),
            _ => Value::Null,
        }
    }

    /// Сколько файлов ещё ждут загрузки в облако.
    pub fn pending_uploads(&self, id: &str) -> u64 {
        if let Some(u) = self.uploads.lock().unwrap().get(id).filter(|u| u.active()) {
            let s = u.snapshot();
            let left = s["total"].as_u64().unwrap_or(0).saturating_sub(s["done"].as_u64().unwrap_or(0) + s["failed"].as_u64().unwrap_or(0));
            if left > 0 {
                return left;
            }
        }
        let (port, pass) = match self.running.lock().unwrap().get(id) {
            Some(r) => (r.port, r.pass.clone()),
            None => return 0,
        };
        rclone::rc(port, &pass, "vfs/stats", json!({}), Duration::from_secs(2))
            .ok()
            .map(|v| {
                let dc = &v["diskCache"];
                dc["uploadsInProgress"].as_u64().unwrap_or(0) + dc["uploadsQueued"].as_u64().unwrap_or(0)
            })
            .unwrap_or(0)
    }

    /// Отключить диск. Если `force == false` и есть незагруженные файлы,
    /// возвращает ошибку "PENDING:<n>", чтобы интерфейс спросил подтверждение.
    pub fn unmount(&self, id: &str, force: bool) -> Result<(), String> {
        if !force {
            let n = self.pending_uploads(id);
            if n > 0 {
                return Err(format!("PENDING:{n}"));
            }
        }
        let info = self.running.lock().unwrap().get(id).map(|r| (r.port, r.pass.clone(), r.pid, r.letter.clone()));
        let Some((port, pass, pid, letter)) = info else {
            self.set_status(id, Status::Unmounted);
            return Ok(());
        };
        self.set_status(id, Status::Unmounting);

        // Штатное завершение: rclone сам отмонтирует диск.
        let _ = rclone::rc(port, &pass, "core/quit", json!({}), Duration::from_secs(3));
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if !self.is_alive(id) {
                break;
            }
            if Instant::now() > deadline {
                kill_pid(pid);
                if let Some(r) = self.running.lock().unwrap().get_mut(id) {
                    if let Some(c) = r.child.as_mut() {
                        let _ = c.kill();
                        let _ = c.wait();
                    }
                }
                break;
            }
            thread::sleep(Duration::from_millis(300));
        }
        self.running.lock().unwrap().remove(id);
        self.save_runtime();
        notify_drive_removed(&letter);
        self.set_status(id, Status::Unmounted);
        Ok(())
    }

    fn is_alive(&self, id: &str) -> bool {
        let mut running = self.running.lock().unwrap();
        let Some(r) = running.get_mut(id) else { return false };
        match r.child.as_mut() {
            Some(c) => matches!(c.try_wait(), Ok(None)),
            None => {
                let (port, pass, pid) = (r.port, r.pass.clone(), r.pid);
                drop(running);
                rc_pid(port, &pass) == Some(pid)
            }
        }
    }

    pub fn unmount_all(&self) {
        let ids: Vec<String> = self.running.lock().unwrap().keys().cloned().collect();
        thread::scope(|s| {
            for id in &ids {
                s.spawn(move || {
                    let _ = self.unmount(id, true);
                });
            }
        });
    }

    pub fn mount_auto(self: &Arc<Self>) {
        let ids: Vec<String> =
            self.store.lock().unwrap().drives.iter().filter(|d| d.auto_mount).map(|d| d.id.clone()).collect();
        for id in ids {
            if let Err(e) = self.mount(&id) {
                self.set_status(&id, Status::Error(e));
            }
        }
    }

    pub fn mount_all(self: &Arc<Self>) {
        let ids: Vec<String> = self.store.lock().unwrap().drives.iter().map(|d| d.id.clone()).collect();
        for id in ids {
            if let Err(e) = self.mount(&id) {
                self.set_status(&id, Status::Error(e));
            }
        }
    }

    /// Подхватываем диски, которые остались подключёнными после прошлого запуска.
    pub fn adopt_running(&self) {
        let Ok(s) = std::fs::read_to_string(&self.paths.runtime) else { return };
        let Ok(map) = serde_json::from_str::<HashMap<String, RuntimeEntry>>(&s) else { return };
        let known: Vec<String> = self.store.lock().unwrap().drives.iter().map(|d| d.id.clone()).collect();
        for (id, e) in map {
            if !known.contains(&id) {
                continue;
            }
            if rc_pid(e.port, &e.pass) == Some(e.pid) {
                self.running.lock().unwrap().insert(
                    id.clone(),
                    Running { pid: e.pid, port: e.port, pass: e.pass, letter: e.letter, child: None },
                );
                self.status.lock().unwrap().insert(id, Status::Mounted);
            }
        }
        self.save_runtime();
    }

    /// Проверяем, не упал ли какой-нибудь rclone.
    fn reap_exited(&self) {
        let mut dead = Vec::new();
        {
            let mut running = self.running.lock().unwrap();
            for (id, r) in running.iter_mut() {
                if let Some(c) = r.child.as_mut() {
                    if let Ok(Some(_)) = c.try_wait() {
                        dead.push(id.clone());
                    }
                }
            }
            for id in &dead {
                if let Some(r) = running.remove(id) {
                    notify_drive_removed(&r.letter);
                }
            }
        }
        if !dead.is_empty() {
            self.save_runtime();
            let mut status = self.status.lock().unwrap();
            for id in dead {
                if matches!(status.get(&id), Some(Status::Mounted)) {
                    let msg = rclone::last_error_in_log(&self.log_path(&id));
                    status.insert(id, Status::Error(format!("rclone неожиданно завершился.\n{msg}")));
                }
            }
        }
    }

    // ---------- статистика ----------

    pub fn stats(&self) -> HashMap<String, Value> {
        let targets: Vec<(String, u16, String)> = {
            let running = self.running.lock().unwrap();
            let status = self.status.lock().unwrap();
            running
                .iter()
                .filter(|(id, _)| matches!(status.get(*id), Some(Status::Mounted)))
                .map(|(id, r)| (id.clone(), r.port, r.pass.clone()))
                .collect()
        };
        let t = Duration::from_millis(800);
        targets
            .into_iter()
            .map(|(id, port, pass)| {
                let core = rclone::rc(port, &pass, "core/stats", json!({}), t).unwrap_or(Value::Null);
                let vfs = rclone::rc(port, &pass, "vfs/stats", json!({}), t).unwrap_or(Value::Null);
                let upload = self.upload_snapshot(&id);
                let transferring: Vec<Value> = core["transferring"]
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .map(|x| {
                                json!({
                                    "name": x["name"], "size": x["size"], "bytes": x["bytes"],
                                    "speed": x["speed"], "percentage": x["percentage"],
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                let dc = &vfs["diskCache"];
                (
                    id,
                    json!({
                        "bytes": core["bytes"].as_u64().unwrap_or(0),
                        "errors": core["errors"].as_u64().unwrap_or(0),
                        "transfers": core["transfers"].as_u64().unwrap_or(0),
                        "transferring": transferring,
                        "uploadsInProgress": dc["uploadsInProgress"].as_u64().unwrap_or(0),
                        "uploadsQueued": dc["uploadsQueued"].as_u64().unwrap_or(0),
                        "cacheBytes": dc["bytesUsed"].as_u64().unwrap_or(0),
                        "erroredFiles": dc["erroredFiles"].as_u64().unwrap_or(0),
                        "upload": upload,
                    }),
                )
            })
            .collect()
    }

    pub fn log(&self, id: &str) -> String {
        rclone::tail(&self.log_path(id), 300)
    }

    // ---------- резервная копия ----------

    /// Все диски, настройки и конфиг rclone (со входами в аккаунты) в одном файле.
    pub fn export_backup(&self, path: &str) -> Result<usize, String> {
        let store = self.store.lock().unwrap().clone();
        let backup = Backup {
            app: "SkyMount".into(),
            version: 1,
            rclone_conf: std::fs::read_to_string(&self.rclone.config).unwrap_or_default(),
            drives: store.drives,
            settings: store.settings,
        };
        let n = backup.drives.len();
        let s = serde_json::to_string_pretty(&backup).map_err(|e| e.to_string())?;
        std::fs::write(path, s).map_err(|e| format!("Не удалось записать файл: {e}"))?;
        Ok(n)
    }

    /// Заменяет текущие диски и настройки содержимым резервной копии.
    pub fn import_backup(&self, path: &str) -> Result<usize, String> {
        let s = std::fs::read_to_string(path).map_err(|e| format!("Не удалось прочитать файл: {e}"))?;
        let backup: Backup =
            serde_json::from_str(&s).map_err(|_| "Это не файл резервной копии SkyMount".to_string())?;
        if backup.app != "SkyMount" {
            return Err("Это не файл резервной копии SkyMount".into());
        }
        self.unmount_all();
        if self.rclone.config.exists() {
            let _ = std::fs::copy(&self.rclone.config, self.rclone.config.with_extension("conf.bak"));
        }
        std::fs::write(&self.rclone.config, &backup.rclone_conf)
            .map_err(|e| format!("Не удалось записать конфиг rclone: {e}"))?;
        // Путь к программе после переустановки мог измениться — перезаписываем автозапуск.
        let _ = crate::autostart::apply(backup.settings.autostart);
        let n = backup.drives.len();
        let mut store = self.store.lock().unwrap();
        store.drives = backup.drives;
        store.settings = backup.settings;
        self.save_store(&store)?;
        drop(store);
        self.status.lock().unwrap().clear();
        let _ = self.app.emit("drives-changed", ());
        Ok(n)
    }
}

#[derive(Serialize, Deserialize)]
struct Backup {
    app: String,
    version: u32,
    drives: Vec<Drive>,
    settings: Settings,
    rclone_conf: String,
}

/// Почта аккаунта Google по свежему токену из конфига rclone.
fn google_email(token_json: &str) -> Option<String> {
    let tok: Value = serde_json::from_str(token_json).ok()?;
    let access = tok["access_token"].as_str()?;
    let resp = ureq::get("https://www.googleapis.com/drive/v3/about?fields=user(emailAddress)")
        .timeout(Duration::from_secs(10))
        .set("Authorization", &format!("Bearer {access}"))
        .call()
        .ok()?;
    let v: Value = resp.into_json().ok()?;
    v["user"]["emailAddress"].as_str().map(str::to_string)
}

fn rc_pid(port: u16, pass: &str) -> Option<u32> {
    rclone::rc(port, pass, "core/pid", json!({}), Duration::from_millis(800))
        .ok()
        .and_then(|v| v["pid"].as_u64())
        .map(|p| p as u32)
}

/// «\\PC\» → «PC»: адрес компьютера без слэшей.
fn normalize_host(params: &mut BTreeMap<String, String>) {
    if let Some(h) = params.get_mut("host") {
        *h = h.trim().trim_matches(['\\', '/']).to_string();
    }
}

/// Запоминаем введённый ключ приложения облака.
fn remember_app_key(store: &mut Store, backend: &str, params: &BTreeMap<String, String>) {
    let id = params.get("client_id").map(|s| s.trim().to_string());
    let secret = params.get("client_secret").map(|s| s.trim().to_string());
    if id.is_none() && secret.is_none() {
        return;
    }
    let k = store.app_keys.entry(backend.to_string()).or_default();
    if let Some(id) = id {
        k.insert("client_id".into(), id);
    }
    if let Some(s) = secret.filter(|s| !s.is_empty()) {
        k.insert("client_secret".into(), s);
    }
}

/// Сообщаем Проводнику, что диск пропал, — иначе в «Этом компьютере»
/// остаётся призрак отключённого диска до обновления окна.
fn notify_drive_removed(letter: &str) {
    #[cfg(windows)]
    {
        #[link(name = "shell32")]
        unsafe extern "system" {
            fn SHChangeNotify(event: i32, flags: u32, item1: *const u16, item2: *const u16);
        }
        const SHCNE_DRIVEREMOVED: i32 = 0x0000_0080;
        const SHCNE_UPDATEDIR: i32 = 0x0000_1000;
        const SHCNF_PATHW: u32 = 0x0005;
        const SHCNF_FLUSH: u32 = 0x1000;
        let Some(c) = letter.chars().next() else { return };
        let root: Vec<u16> = format!("{}:\\", c.to_ascii_uppercase()).encode_utf16().chain([0]).collect();
        unsafe {
            SHChangeNotify(SHCNE_DRIVEREMOVED, SHCNF_PATHW | SHCNF_FLUSH, root.as_ptr(), std::ptr::null());
            SHChangeNotify(SHCNE_UPDATEDIR, SHCNF_PATHW | SHCNF_FLUSH, root.as_ptr(), std::ptr::null());
        }
    }
}

fn kill_pid(pid: u32) {
    let mut c = std::process::Command::new("taskkill");
    c.args(["/PID", &pid.to_string(), "/T", "/F"]).stdout(Stdio::null()).stderr(Stdio::null());
    rclone::hide_window(&mut c);
    let _ = c.status();
}

fn normalize_letter(l: &str) -> Result<String, String> {
    let c = l.trim().chars().next().map(|c| c.to_ascii_uppercase());
    match c {
        Some(c) if c.is_ascii_uppercase() && c >= 'D' => Ok(format!("{c}:")),
        _ => Err("Выберите букву диска".into()),
    }
}

pub fn winfsp_installed() -> bool {
    #[cfg(windows)]
    {
        use winreg::enums::HKEY_LOCAL_MACHINE;
        use winreg::RegKey;
        let hklm = RegKey::predef(HKEY_LOCAL_MACHINE);
        for key in ["SOFTWARE\\WOW6432Node\\WinFsp", "SOFTWARE\\WinFsp"] {
            if let Ok(k) = hklm.open_subkey(key) {
                if let Ok(dir) = k.get_value::<String, _>("InstallDir") {
                    if Path::new(&dir).join("bin").join("winfsp-x64.dll").exists() {
                        return true;
                    }
                }
            }
        }
        Path::new("C:\\Program Files (x86)\\WinFsp\\bin\\winfsp-x64.dll").exists()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Запущен ли где-нибудь rclone.exe.
fn rclone_running() -> bool {
    let mut cmd = std::process::Command::new("tasklist");
    cmd.args(["/FI", "IMAGENAME eq rclone.exe", "/NH", "/FO", "CSV"]);
    rclone::hide_window(&mut cmd);
    match cmd.output() {
        Ok(out) => String::from_utf8_lossy(&out.stdout).to_lowercase().contains("rclone.exe"),
        Err(_) => true,
    }
}
