mod autostart;
mod explorer;
mod core;
mod model;
mod progress;
mod rclone;
mod shell;
mod upload;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::Value;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, RunEvent, State, WindowEvent};

use crate::core::{Core, DriveView, NewDrive, Paths, SystemInfo};
use crate::model::{Drive, Settings};
use crate::rclone::Rclone;

type CoreState<'a> = State<'a, Arc<Core>>;

/// Выполнить долгую операцию вне главного потока.
async fn blocking<T, F>(core: &CoreState<'_>, f: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce(Arc<Core>) -> Result<T, String> + Send + 'static,
{
    let core = core.inner().clone();
    tauri::async_runtime::spawn_blocking(move || f(core)).await.map_err(|e| e.to_string())?
}

#[tauri::command]
fn system_info(core: CoreState<'_>) -> SystemInfo {
    core.system_info()
}

#[tauri::command]
fn list_drives(core: CoreState<'_>) -> Vec<DriveView> {
    core.list()
}

#[tauri::command]
fn free_letters(core: CoreState<'_>, except_id: Option<String>) -> Vec<String> {
    core.free_letters(except_id)
}

#[tauri::command]
async fn create_drive(core: CoreState<'_>, input: NewDrive) -> Result<Drive, String> {
    blocking(&core, move |c| c.create_drive(input)).await
}

#[tauri::command]
async fn update_drive(core: CoreState<'_>, drive: Drive, params: BTreeMap<String, String>) -> Result<(), String> {
    blocking(&core, move |c| c.update_drive(drive, params)).await
}

#[tauri::command]
async fn reauthorize(core: CoreState<'_>, id: String) -> Result<(), String> {
    blocking(&core, move |c| c.reauthorize(&id)).await
}

#[tauri::command]
fn cancel_auth(core: CoreState<'_>) {
    core.cancel_auth();
}

#[tauri::command]
async fn remote_params(core: CoreState<'_>, id: String) -> Result<BTreeMap<String, String>, String> {
    blocking(&core, move |c| c.remote_params(&id)).await
}

#[tauri::command]
async fn app_key(core: CoreState<'_>, backend: String) -> Result<BTreeMap<String, String>, String> {
    blocking(&core, move |c| Ok(c.app_key(&backend))).await
}

#[tauri::command]
async fn smb_shares(core: CoreState<'_>, params: BTreeMap<String, String>, id: Option<String>) -> Result<Vec<String>, String> {
    blocking(&core, move |c| c.smb_shares(&params, id.as_deref())).await
}

#[tauri::command]
async fn delete_drive(core: CoreState<'_>, id: String) -> Result<(), String> {
    blocking(&core, move |c| c.delete_drive(&id)).await
}

#[tauri::command]
async fn mount_drive(core: CoreState<'_>, id: String) -> Result<(), String> {
    blocking(&core, move |c| c.mount(&id)).await
}

#[tauri::command]
async fn unmount_drive(core: CoreState<'_>, id: String, force: bool) -> Result<(), String> {
    blocking(&core, move |c| c.unmount(&id, force)).await
}

#[tauri::command]
async fn drive_stats(core: CoreState<'_>) -> Result<HashMap<String, Value>, String> {
    blocking(&core, |c| Ok(c.stats())).await
}

#[tauri::command]
async fn drive_usage(core: CoreState<'_>) -> Result<HashMap<String, Value>, String> {
    blocking(&core, |c| Ok(c.usage())).await
}

#[tauri::command]
fn drive_log(core: CoreState<'_>, id: String) -> String {
    core.log(&id)
}

#[tauri::command]
fn get_settings(core: CoreState<'_>) -> Settings {
    core.settings()
}

#[tauri::command]
fn set_settings(core: CoreState<'_>, settings: Settings) -> Result<(), String> {
    core.set_settings(settings)
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    std::process::Command::new("explorer.exe").arg(path).spawn().map(|_| ()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn export_backup(core: CoreState<'_>, path: String) -> Result<usize, String> {
    blocking(&core, move |c| c.export_backup(&path)).await
}

#[tauri::command]
async fn import_backup(core: CoreState<'_>, path: String) -> Result<usize, String> {
    blocking(&core, move |c| c.import_backup(&path)).await
}

#[tauri::command]
async fn mount_auto(core: CoreState<'_>) -> Result<(), String> {
    blocking(&core, |c| {
        c.mount_auto();
        Ok(())
    })
    .await
}

/// Ставит WinFsp из комплекта программы (Windows спросит разрешение администратора).
#[tauri::command]
async fn install_winfsp(app: AppHandle) -> Result<(), String> {
    let msi = bundled_file(&app, "winfsp.msi");
    tauri::async_runtime::spawn_blocking(move || {
        let Some(msi) = msi else {
            return Err("Установщик WinFsp не найден рядом с программой. Переустановите SkyMount.".into());
        };
        let status = std::process::Command::new("msiexec")
            .arg("/i")
            .arg(&msi)
            .args(["/passive", "/norestart"])
            .status()
            .map_err(|e| format!("Не удалось запустить установщик: {e}"))?;
        if crate::core::winfsp_installed() {
            Ok(())
        } else {
            Err(format!("WinFsp не установился (код {}).", status.code().unwrap_or(-1)))
        }
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn upload_files(core: CoreState<'_>, sources: Vec<String>, dest: String) -> Result<usize, String> {
    blocking(&core, move |c| c.upload(sources, dest)).await
}

#[tauri::command]
fn progress_dismiss(app: AppHandle) {
    crate::progress::dismiss(&app);
}

#[tauri::command]
fn cancel_upload(core: CoreState<'_>, id: String) {
    core.cancel_upload(&id);
}

/// Ошибка без окна программы (запуск из меню Проводника, окно могло быть скрыто).
fn native_error(app: &AppHandle, msg: &str) {
    use tauri_plugin_dialog::{DialogExt, MessageDialogKind};
    app.dialog().message(msg).title("SkyMount").kind(MessageDialogKind::Error).blocking_show();
}

/// Команды из Проводника: `--paste <папка>` (файлы из буфера обмена) и `--send <файлы...>`.
fn handle_args(app: &AppHandle, args: Vec<String>) {
    let paste = args.iter().position(|a| a == "--paste");
    let send = args.iter().position(|a| a == "--send");
    if paste.is_none() && send.is_none() {
        return;
    }
    let app = app.clone();
    std::thread::spawn(move || {
        let core = app.state::<Arc<Core>>().inner().clone();
        let res = if let Some(i) = paste {
            let dest = args.get(i + 1).cloned().unwrap_or_default();
            crate::shell::clipboard_files().and_then(|files| core.upload(files, dest))
        } else {
            let files: Vec<String> = args[send.unwrap() + 1..].to_vec();
            core.wait_mounting();
            let letters = core.mounted_letters();
            if letters.is_empty() {
                Err("Нет подключённых дисков SkyMount — подключите диск и повторите.".to_string())
            } else {
                use tauri_plugin_dialog::DialogExt;
                show_main(&app);
                let picked = app
                    .dialog()
                    .file()
                    .set_title("Куда отправить в облако")
                    .set_directory(format!("{}\\", letters[0]))
                    .blocking_pick_folder();
                match picked.and_then(|p| p.into_path().ok()) {
                    Some(dest) => core.upload(files, dest.to_string_lossy().into_owned()),
                    None => return,
                }
            }
        };
        match res {
            Ok(_) => show_main(&app),
            Err(e) => native_error(&app, &e),
        }
    });
}

fn show_main(app: &AppHandle) {
    if let Some(w) = app.get_webview_window("main") {
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
    }
}

/// Возможные места файла из комплекта (папка bin установленной программы или исходников).
fn bundled_candidates(app: &AppHandle, name: &str) -> Vec<PathBuf> {
    let mut c = Vec::new();
    if let Ok(res) = app.path().resource_dir() {
        c.push(res.join("bin").join(name));
        c.push(res.join(name));
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|p| p.parent().map(|p| p.to_path_buf())) {
        c.push(dir.join("bin").join(name));
        c.push(dir.join(name));
    }
    // Installed builds use only their own resources, never the developer's checkout.
    #[cfg(debug_assertions)]
    c.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("bin").join(name));
    c
}

fn bundled_file(app: &AppHandle, name: &str) -> Option<PathBuf> {
    bundled_candidates(app, name).into_iter().find(|p| p.is_file())
}

fn find_rclone(app: &AppHandle) -> PathBuf {
    bundled_file(app, "rclone.exe").unwrap_or_else(|| bundled_candidates(app, "rclone.exe").remove(0))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, args, _cwd| {
            if args.iter().any(|a| a == "--paste" || a == "--send") {
                handle_args(app, args);
            } else {
                show_main(app);
            }
        }))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let data = app.path().app_data_dir()?;
            let local = app.path().app_local_data_dir()?;
            let paths = Paths {
                store: data.join("drives.json"),
                runtime: data.join("runtime.json"),
                logs: data.join("logs"),
                cache: local.join("cache"),
                data: data.clone(),
            };
            let rclone = Rclone { exe: find_rclone(&handle), config: data.join("rclone.conf") };
            let core = Core::new(handle.clone(), paths, rclone);
            app.manage(core.clone());

            // Трей
            let open = MenuItem::with_id(app, "open", "Открыть SkyMount", true, None::<&str>)?;
            let mount_all = MenuItem::with_id(app, "mount_all", "Подключить все диски", true, None::<&str>)?;
            let unmount_all = MenuItem::with_id(app, "unmount_all", "Отключить все диски", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "Выход", true, None::<&str>)?;
            let sep1 = PredefinedMenuItem::separator(app)?;
            let sep2 = PredefinedMenuItem::separator(app)?;
            let menu = Menu::with_items(app, &[&open, &sep1, &mount_all, &unmount_all, &sep2, &quit])?;
            TrayIconBuilder::with_id("main")
                .icon(app.default_window_icon().cloned().expect("нет иконки"))
                .tooltip("SkyMount")
                .menu(&menu)
                .show_menu_on_left_click(false)
                .on_menu_event(|app, event| {
                    let core = app.state::<Arc<Core>>().inner().clone();
                    match event.id.as_ref() {
                        "open" => show_main(app),
                        "mount_all" => {
                            std::thread::spawn(move || core.mount_all());
                        }
                        "unmount_all" => {
                            std::thread::spawn(move || core.unmount_all());
                        }
                        "quit" => app.exit(0),
                        _ => {}
                    }
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } =
                        event
                    {
                        show_main(tray.app_handle());
                    }
                })
                .build(app)?;

            // Подхватываем уже работающие диски и подключаем «автоматические».
            let from_shell = std::env::args().any(|a| a == "--paste" || a == "--send");
            let minimized = from_shell || std::env::args().any(|a| a == "--minimized") || core.settings().start_minimized;
            if !minimized {
                show_main(&handle);
            }
            core.init_autostart();
            let h2 = handle.clone();
            let h3 = handle.clone();
            let core2 = core.clone();
            std::thread::spawn(move || {
                core.init_cache_dir();
                core.adopt_running();
                core.mount_auto();
                handle_args(&h2, std::env::args().collect());
            });
            // Окошко «Отправка в облако» у трея и подсказка на значке.
            let core3 = core2.clone();
            std::thread::spawn(move || crate::progress::run(h3, core2));
            // Окно копирования Проводника: удержание последнего файла и отмена.
            if let Some(script) = bundled_file(&handle, "explorer-watch.ps1") {
                std::thread::spawn(move || crate::explorer::run(core3, script));
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let core = window.app_handle().state::<Arc<Core>>();
                if core.settings().close_to_tray {
                    api.prevent_close();
                    let _ = window.hide();
                } else {
                    window.app_handle().exit(0);
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            system_info,
            list_drives,
            free_letters,
            create_drive,
            update_drive,
            reauthorize,
            cancel_auth,
            remote_params,
            app_key,
            smb_shares,
            delete_drive,
            mount_drive,
            unmount_drive,
            drive_stats,
            drive_usage,
            drive_log,
            get_settings,
            upload_files,
            cancel_upload,
            progress_dismiss,
            set_settings,
            open_path,
            install_winfsp,
            export_backup,
            import_backup,
            mount_auto,
        ])
        .build(tauri::generate_context!())
        .expect("не удалось запустить SkyMount");

    app.run(|app, event| {
        if let RunEvent::Exit = event {
            if let Some(core) = app.try_state::<Arc<Core>>() {
                core.cancel_auth();
                core.unmount_all();
            }
        }
    });
}
