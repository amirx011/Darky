use darky_core::config;
use darky_core::pty::{PtyEvent, PtyManager};
use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{Manager, State};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct SpawnedPty {
    id: u32,
    shell: String,
    cwd: String,
}

#[tauri::command]
fn spawn_pty(
    cols: u16,
    rows: u16,
    shell: Option<String>,
    cwd: Option<String>,
    channel: Channel<PtyEvent>,
    manager: State<'_, PtyManager>,
) -> Result<SpawnedPty, String> {
    let resolved = PtyManager::resolve_shell(shell.as_deref());
    let initial_cwd = PtyManager::initial_cwd(cwd.as_deref());
    let id = manager.spawn(Some(resolved.clone()), cwd, cols, rows, move |event| {
        let _ = channel.send(event);
    })?;
    Ok(SpawnedPty {
        id,
        shell: resolved,
        cwd: initial_cwd,
    })
}

#[tauri::command]
fn pty_cwd(id: u32, manager: State<'_, PtyManager>) -> Result<String, String> {
    manager.cwd(id)
}

#[tauri::command]
fn write_pty(id: u32, data: String, manager: State<'_, PtyManager>) -> Result<(), String> {
    manager.write(id, &data)
}

#[tauri::command]
fn resize_pty(
    id: u32,
    cols: u16,
    rows: u16,
    manager: State<'_, PtyManager>,
) -> Result<(), String> {
    manager.resize(id, cols, rows)
}

#[tauri::command]
fn close_pty(id: u32, manager: State<'_, PtyManager>) -> Result<(), String> {
    manager.close(id)
}

#[tauri::command]
fn load_config() -> Result<Option<String>, String> {
    Ok(config::load_config())
}

#[tauri::command]
fn save_config(config_json: String) -> Result<(), String> {
    config::save_config(&config_json)
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_clipboard_manager::init())
        .manage(PtyManager::new())
        .invoke_handler(tauri::generate_handler![
            spawn_pty,
            write_pty,
            resize_pty,
            close_pty,
            pty_cwd,
            load_config,
            save_config
        ])
        .build(tauri::generate_context!())
        .expect("error while building Darky");

    app.run(|handle, event| {
        if let tauri::RunEvent::Exit = event {
            let manager = handle.state::<PtyManager>();
            manager.close_all();
        }
    });
}
