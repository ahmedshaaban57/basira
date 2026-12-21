#[tauri::command]
fn app_version() -> &'static str {
    basira_core::version()
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_shell::init())
        .invoke_handler(tauri::generate_handler![app_version])
        .run(tauri::generate_context!())
        .expect("Basira Studio could not start");
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_comes_from_the_core() {
        assert_eq!(super::app_version(), basira_core::version());
    }
}
