mod authentication; mod commands; mod connections; mod database; mod discovery; mod error; mod metadata; mod model;
mod mongodb; mod mysql; mod postgres; mod query;
#[cfg(test)] mod live_tests; mod redis; mod security; mod sqlgen; mod sqlite; mod storage;

use std::sync::Arc;
use tauri::Manager;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(|app| {
            let dir = app.path().app_data_dir()?;
            std::fs::create_dir_all(&dir).ok();
            security::init(&dir);
            let storage = Arc::new(storage::Storage::open(dir).map_err(|e| e.to_string())?);
            let mgr = Arc::new(connections::Manager::new(storage));
            let sweeper = mgr.clone();
            tauri::async_runtime::spawn(async move {
                loop { tokio::time::sleep(std::time::Duration::from_secs(60)).await; sweeper.sweep().await; }
            });
            app.manage(commands::AppState { mgr, meta: Default::default() });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            commands::list_connections, commands::save_connection, commands::delete_connection, commands::test_connection,
            commands::connect, commands::disconnect, commands::active_connections, commands::discover,
            commands::list_databases, commands::list_schemas, commands::list_objects, commands::structure,
            commands::browse, commands::mutate, commands::execute, commands::admin, commands::history, commands::clear_history,
        ])
        .run(tauri::generate_context!())
        .expect("error while running DBDeck");
}
