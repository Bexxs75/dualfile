//! Dualfile: Tauri shell around `dualfile-core`. The web UI reaches the file system only
//! through the commands in `commands.rs`; the core reports back through `core-event`.

mod anonymize;
#[cfg(target_os = "linux")]
mod app_id_migration;
mod appimage_relocation;
mod autostart;
mod background_portal;
mod close;
mod close_policy;
mod commands;
mod compare;
mod conflict;
mod connection_editor;
mod connections;
mod convert;
mod desktop_entry;
mod devices;
mod diagnostics;
mod discovery;
mod drag_out;
mod exclusions;
#[cfg(target_os = "linux")]
mod filemanager1;
mod folder_integration;
mod item_error;
mod keychain;
mod lanes;
mod launch_targets;
#[cfg(target_os = "linux")]
mod legacy_instance;
mod mount_guard;
mod places;
mod plans;
mod plugins;
mod regex_tools;
mod search;
mod settings_window;
mod similar_space;
mod sort;
mod space;
#[cfg(unix)]
mod ssh_prompt;
mod state;
mod system;
mod terminal;
mod thumbnails;
mod validate;
mod verification;
mod watch;
mod window_state;

use convert::CoreEventDto;
use state::{AppState, EventSink};
use std::path::PathBuf;
use std::sync::mpsc;
use std::sync::Arc;
use std::time::Duration;
use tauri::{Emitter, Manager, RunEvent};

/// Name of the event the UI listens to (`CoreEvent` in `src/ipc/types.ts`).
pub(crate) static CONFIRMED_CLOSE: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

pub const CORE_EVENT: &str = "core-event";

struct TauriSink(tauri::AppHandle);

impl EventSink for TauriSink {
    fn emit(&self, event: CoreEventDto) {
        // A failing emit means the window is gone; there is nobody left to tell.
        if matches!(event, CoreEventDto::UndoChanged) {
            let _ = self.0.emit("undo-changed", ());
        } else {
            let _ = self.0.emit(CORE_EVENT, event);
        }
    }
}

fn home_dir() -> PathBuf {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .unwrap_or_else(|| PathBuf::from("/"))
}

/// Window setup that needs the running app: state, sidebar, tray and the first window.
fn setup(app: &mut tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    diagnostics::log_start();
    window_state::initialize_backend();
    let places = Arc::new(places::Places::default());
    places::start(app.handle().clone(), places.clone());
    app.manage(places);
    app.manage(Arc::new(settings_window::SettingsRelay::default()));
    let drag_out = Arc::new(drag_out::DragOut::default());
    app.manage(drag_out.clone());
    #[cfg(target_os = "linux")]
    if let Some(window) = app.get_webview_window("main") {
        drag_out::install(&window, drag_out);
    }
    // Title bar / task bar icon (X11 and XWayland; Wayland desktops take
    // it from the start-menu entry that matches the application id).
    if let (Some(window), Some(icon)) = (app.get_webview_window("main"), app.default_window_icon())
    {
        let _ = window.set_icon(icon.clone());
    }
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.set_title(&format!("Dualfile {}", app.package_info().version));
    }
    let sink = Arc::new(TauriSink(app.handle().clone()));
    #[cfg(unix)]
    let state = {
        let bridge = Arc::new(ssh_prompt::SshPromptBridge::new(app.handle().clone()));
        app.manage(bridge.clone());
        AppState::with_remote(
            sink,
            home_dir(),
            dualfile_core::settings::config_dir(),
            connections::RemoteParts::production_with_prompt(Some(bridge)),
        )
    };
    #[cfg(not(unix))]
    let state = AppState::new(sink, home_dir(), dualfile_core::settings::config_dir());
    let settings = state.load_settings().settings;
    state
        .discovery
        .set_enabled(settings.sidebar_discovery, &TauriSink(app.handle().clone()));
    if let Some(window) = app.get_webview_window("main") {
        // Before the window is shown: GTK applies the position when it maps the window.
        if window_state::custom_title_bar(&settings.title_bar, window_state::is_wayland()) {
            use gtk::prelude::GtkWindowExt;
            // Without a GTK window the system title bar simply stays.
            if let Ok(gtk_window) = window.gtk_window() {
                gtk_window.set_decorated(false);
                // KWin on Wayland draws its own title bar for a window that only says "undecorated";
                // an (empty) client-side title bar makes GTK announce that it draws its own.
                gtk_window.set_titlebar(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
            }
        }
        window_state::restore(&window);
        system::show_at_start(
            &window,
            autostart::minimized_requested(std::env::args_os()),
            settings.tray_enabled,
        );
    }
    // Folders and files named on the command line (xdg-open, "Show in folder"): kept until the
    // web view has loaded and asks for them.
    if let Some(queue) = app.try_state::<launch_targets::LaunchQueue>() {
        queue.push(launch_targets::parse(
            std::env::args_os().skip(1),
            &std::env::current_dir().unwrap_or_default(),
        ));
    }
    state
        .discovery
        .start(Arc::new(TauriSink(app.handle().clone())));
    app.manage(Arc::new(state));
    app.manage(Arc::new(terminal::TerminalManager::default()));
    #[cfg(target_os = "linux")]
    system::watch_minimize(app.handle())?;
    Ok(())
}

fn on_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if window.label() == settings_window::SETTINGS_LABEL {
        if let tauri::WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            settings_window::request_close(window.app_handle(), settings_window::AfterClose::None);
        }
        return;
    }
    if window.label() != "main" {
        return;
    }
    if let tauri::WindowEvent::Moved(position) = event {
        window_state::track(window.app_handle(), *position);
    }
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        // Forgejo #180: tells a lost close request from one that hangs later.
        log::info!("Schließen des Hauptfensters angefragt");
        // Here the window is still shown, whether it then closes or hides to the tray.
        window_state::save(window.app_handle());
        if *system::INSTALLING.read().unwrap_or_else(|e| e.into_inner()) {
            api.prevent_close();
            return;
        }
        if window
            .app_handle()
            .get_webview_window(settings_window::SETTINGS_LABEL)
            .is_some()
        {
            settings_window::request_close(window.app_handle(), settings_window::AfterClose::Main);
            api.prevent_close();
            return;
        }
        let count = window
            .try_state::<Arc<AppState>>()
            .map_or(0, |state| state.active_jobs_count());
        use std::sync::atomic::Ordering;
        match close::decide(
            count,
            CONFIRMED_CLOSE.load(Ordering::SeqCst),
            close::SAVING.load(Ordering::SeqCst),
            close::READY.load(Ordering::SeqCst),
            system::tray_usable(window.app_handle())
                && !system::QUIT_REQUESTED.load(Ordering::SeqCst),
        ) {
            close::Decision::Allow => connection_editor::mark_main_closing(),
            close::Decision::Hide => {
                api.prevent_close();
                let _ = window.hide();
            }
            close::Decision::Confirm => {
                api.prevent_close();
                let _ = window.emit(CORE_EVENT, CoreEventDto::CloseRequested { count });
            }
            close::Decision::Wait => api.prevent_close(),
            close::Decision::Save => {
                api.prevent_close();
                close::begin(window);
            }
        }
    }
}

fn on_run_event(handle: &tauri::AppHandle, event: RunEvent) {
    if matches!(&event, RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == settings_window::SETTINGS_LABEL)
    {
        handle
            .state::<Arc<settings_window::SettingsRelay>>()
            .destroyed(handle);
    }
    // An editor window alone would keep the process alive after the main window is gone.
    if matches!(&event, RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main")
    {
        connection_editor::mark_main_closing();
        connection_editor::destroy_children(handle);
    }
    if matches!(&event, RunEvent::Exit)
        || matches!(&event, RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main")
    {
        if let Some(manager) = handle.try_state::<Arc<terminal::TerminalManager>>() {
            manager.shutdown();
        }
    }
    #[cfg(unix)]
    if matches!(&event, RunEvent::WindowEvent { label, event: tauri::WindowEvent::Destroyed, .. } if label == "main")
        || matches!(&event, RunEvent::Exit)
    {
        if let Some(bridge) = handle.try_state::<Arc<ssh_prompt::SshPromptBridge>>() {
            bridge.close();
        }
    }
    if let RunEvent::Exit = event {
        handle.state::<Arc<places::Places>>().stop();
        if CONFIRMED_CLOSE.load(std::sync::atomic::Ordering::SeqCst) {
            return;
        }
        // Jobs get cancelled and clean up their temporary files; do not wait forever.
        if let Some(state) = handle.try_state::<Arc<AppState>>() {
            let state = Arc::clone(state.inner());
            let (done, finished) = mpsc::channel();
            std::thread::spawn(move || {
                state.shutdown();
                let _ = done.send(());
            });
            let _ = finished.recv_timeout(Duration::from_secs(5));
        }
    }
}

/// A second start (or the old endpoint) handed over its arguments: queue the folders and
/// files, tell the web view, and bring the window to the front as before.
pub(crate) fn handle_launch(
    app: &tauri::AppHandle,
    args: impl IntoIterator<Item = String>,
    cwd: &str,
) {
    let batch = launch_targets::parse(args, std::path::Path::new(cwd));
    deliver_launch(app, batch);
}

pub(crate) fn deliver_launch(app: &tauri::AppHandle, batch: launch_targets::LaunchBatch) {
    if !batch.is_empty() {
        if let Some(queue) = app.try_state::<launch_targets::LaunchQueue>() {
            queue.push(batch);
            let _ = app.emit(launch_targets::OPEN_TARGETS_EVENT, ());
        }
    }
    if let Some(window) = app.get_webview_window("main") {
        system::bring_to_front(&window);
    }
}

pub fn run() {
    if let Err(error) = appimage_relocation::receive_handoff() {
        eprintln!("AppImage relocation handoff failed; continuing startup: {error}");
        appimage_relocation::HANDOFF_FAILED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    // Wayland application id = start-menu entry name, so the compositor finds the
    // entry (and its icon) for the title bar as well as the task bar.
    #[cfg(target_os = "linux")]
    gtk::glib::set_prgname(Some(desktop_entry::ID));
    diagnostics::install_panic_hook();
    let builder = tauri::Builder::default().manage(launch_targets::LaunchQueue::default());
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(legacy_instance::plugin());
    let builder = builder
        // Both instance guards precede migration and state construction. The legacy
        // endpoint also activates 0.4.0 and handles old executables started after us.
        .plugin(tauri_plugin_single_instance::init(|app, args, cwd| {
            handle_launch(app, args.into_iter().skip(1), &cwd);
        }))
        .plugin(diagnostics::plugin())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_process::init());
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(app_id_migration::plugin());
    // After the instance guards: only the primary instance offers the file manager service.
    #[cfg(target_os = "linux")]
    let builder = builder.plugin(filemanager1::plugin());
    let app = builder
        .plugin(window_state::plugin())
        .setup(setup)
        .on_window_event(on_window_event)
        .invoke_handler(tauri::generate_handler![
            places::places_snapshot,
            places::discovery_snapshot,
            places::places_mount_affected,
            commands::places_save_connection,
            devices::device_list,
            devices::device_mount,
            devices::device_unmount,
            devices::device_eject,
            devices::device_power_off,
            places::fstab_mount,
            places::fstab_unmount,
            places::places_mount_unmount,
            commands::trash_empty,
            places::places_space,
            places::places_set_visible,
            places::trash_open_system,
            places::sidebar_resize_window,
            settings_window::settings_window_open,
            settings_window::settings_window_close,
            settings_window::settings_window_attach,
            settings_window::settings_window_push,
            settings_window::settings_window_send,
            settings_window::settings_window_zoomed,
            settings_window::settings_window_hold,
            terminal::terminal_open,
            terminal::terminal_write,
            terminal::terminal_resize,
            terminal::terminal_close,
            appimage_relocation::appimage_relocation_status,
            appimage_relocation::appimage_relocate,
            system::system_status,
            folder_integration::folder_integration_set,
            system::start_menu_set,
            system::autostart_set,
            system::tray_set,
            system::tray_hide,
            system::update_check,
            system::update_install,
            system::update_cancel,
            system::app_restart,
            system::release_open,
            launch_targets::take_launch_targets,
            commands::undo_list,
            commands::undo_run,
            commands::ssh_prompt_answer,
            commands::local_drives,
            commands::system_places_list,
            commands::system_places_import,
            commands::system_mount_connect,
            commands::system_mount_unmount,
            commands::ssh_hosts_list,
            commands::ssh_host_resolve,
            connection_editor::connection_editor_open,
            connection_editor::connection_editor_close,
            commands::list,
            commands::home_dir,
            commands::refresh_search_hits,
            commands::clipboard_identities,
            commands::check_search_sources,
            commands::plan_transfer,
            commands::edit_transfer,
            commands::run_transfer,
            commands::copy,
            commands::check_names,
            commands::check_file_content,
            commands::cancel_file_content,
            commands::detect_file_kinds,
            commands::check_exclusion_pattern,
            commands::exclusion_status,
            commands::duplicate,
            commands::move_items,
            commands::pack_archive,
            commands::trash,
            commands::restore_from_trash,
            commands::trash_list,
            commands::trash_restore,
            commands::trash_purge,
            commands::plan_delete,
            commands::delete_permanent,
            commands::rename,
            commands::rename_many,
            commands::regex_replace,
            commands::make_dir,
            commands::make_file,
            commands::open_external,
            commands::open_url,
            commands::app_confirm_close,
            commands::app_close_now,
            commands::answer_item_error,
            commands::job_pause,
            commands::job_resume,
            commands::cancel_job,
            commands::answer_conflict,
            commands::jobs,
            commands::load_settings,
            commands::discard_interrupted_move,
            commands::save_settings,
            commands::watch,
            commands::file_info,
            commands::media_tags,
            commands::read_block,
            commands::find_in_file,
            commands::cancel_search,
            commands::compare_dirs,
            commands::space_free,
            commands::folder_size,
            commands::cancel_folder_size,
            commands::usage_start,
            commands::usage_node,
            commands::usage_close,
            commands::dupes_start,
            commands::similar_start,
            commands::similar_page,
            commands::similar_close,
            commands::similar_suggest,
            commands::similar_thumbnail,
            commands::thumbnail_get,
            commands::thumbnail_cancel_batch,
            commands::system_check,
            commands::thumbnail_video_available,
            commands::thumbnail_cache_info,
            commands::thumbnail_cache_clear,
            commands::similar_trash,
            commands::dupes_page,
            commands::dupes_close,
            commands::dupes_suggest,
            commands::dupes_trash,
            commands::compare_page,
            commands::compare_close,
            commands::plan_sync,
            commands::sync_plan_page,
            commands::run_sync,
            commands::external_tool_run,
            commands::program_check,
            commands::program_run,
            commands::sort_plan,
            commands::sort_plan_page,
            commands::sort_run,
            commands::diff_files,
            commands::search_start,
            commands::search_page,
            commands::search_close,
            commands::connections_list,
            commands::connection_save,
            commands::connection_delete,
            commands::connection_connect,
            commands::connection_trust,
            commands::connection_reset_trust,
            commands::connection_disconnect,
            commands::secret_set,
            commands::secret_clear,
            commands::plugins_list,
            commands::plugin_activate,
            commands::plugin_deactivate,
            commands::plugin_trust_reset,
            commands::plugin_diagnostics,
            commands::plugin_columns,
            commands::plugin_preview,
            diagnostics::log_info,
            diagnostics::log_read,
            diagnostics::log_save,
            diagnostics::log_open_folder,
            diagnostics::report_issue_url,
            diagnostics::log_frontend,
            drag_out::drag_out_set,
            drag_out::drag_shift,
            drag_out::drag_entry_hover,
        ])
        .build(tauri::generate_context!())
        .expect("Dualfile konnte nicht gestartet werden");

    app.run(on_run_event);
}
