//! Dateien aus dem Fenster in andere Programme ziehen (Spike #129).
//!
//! Der Drag selbst bleibt der HTML5-Drag der Oberfläche: WebKit startet ihn bei der echten Mausgeste (unter
//! Wayland braucht ein Drag deren Seriennummer, darum wird hier keiner eigenhändig gestartet). WebKitGTK gibt
//! aber über `DataTransfer.setData("text/uri-list")` nur EINE Adresse weiter (die Zeilen werden zu einer URL
//! verklebt). Die Oberfläche meldet deshalb die Pfade des laufenden Drags (`drag_out_set`); ein
//! `drag-data-get`-Handler, der NACH dem von WebKit läuft, ersetzt die uri-list durch alle Pfade.

use std::sync::{Arc, Mutex};

/// Pfade des gerade laufenden Drags; leer, wenn keiner läuft.
#[derive(Default)]
pub struct DragOut {
    paths: Mutex<Vec<String>>,
    generation: Mutex<u64>,
    transfer: Mutex<Transfer>,
    /// The pointer is over a draggable file entry (reported by the frontend before any press).
    over_entry: std::sync::atomic::AtomicBool,
    /// The last left press was on a file entry: the drag that follows carries files.
    file_press: std::sync::atomic::AtomicBool,
    /// Shift was down at that press, before `press_state` hid it from WebKit.
    shift_press: std::sync::atomic::AtomicBool,
}

#[derive(Default)]
enum Transfer {
    #[default]
    New,
    Attempted,
    Ready(String),
}

impl DragOut {
    pub fn set(&self, paths: Vec<String>) {
        let starting = !paths.is_empty();
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = paths;
        // The portal key must outlive the drag: Qt/KDE targets fetch the files only after their drop menu ("Copy here").
        // So it is stopped when the next drag starts (or when the app ends and the D-Bus connection closes).
        if starting {
            let old = std::mem::take(&mut *self.transfer.lock().unwrap_or_else(|e| e.into_inner()));
            if let Transfer::Ready(key) = old {
                // StopTransfer can stall on the same bus as StartTransfer.
                let _ = std::thread::Builder::new().spawn(move || stop_transfer(&key));
            }
        }
    }
    pub fn get(&self) -> Vec<String> {
        self.paths.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Nur absolute lokale Pfade; Prozent-Kodierung übernimmt `glib::filename_to_uri`.
fn local_selection(paths: &[String]) -> Option<(Vec<&str>, Vec<String>)> {
    let (paths, uris): (Vec<_>, Vec<_>) = paths
        .iter()
        .filter(|p| p.starts_with('/') && !p.contains('\0'))
        .filter_map(|p| {
            gtk::glib::filename_to_uri(p, None)
                .ok()
                .map(|u| (p.as_str(), u.to_string()))
        })
        .unzip();
    (!uris.is_empty()).then_some((paths, uris))
}

/// The frontend's stand-in URL (entryInteraction.ts) in data WebKit filled in. WebKit derives several targets
/// from it (text/html, its custom pasteboard data ...), some of them as UTF-16.
fn contains_placeholder(data: &[u8]) -> bool {
    const ASCII: &[u8] = b"dualfile-drag:";
    let utf16: Vec<u8> = ASCII.iter().flat_map(|&byte| [byte, 0]).collect();
    data.windows(ASCII.len()).any(|w| w == ASCII) || data.windows(utf16.len()).any(|w| w == utf16)
}

fn existing_selection(paths: &[String]) -> Option<(Vec<&str>, Vec<String>)> {
    let (paths, uris) = local_selection(paths)?;
    let m = paths.len();
    let (paths, uris): (Vec<_>, Vec<_>) = paths
        .into_iter()
        .zip(uris)
        .filter(|(path, _)| std::fs::symlink_metadata(path).is_ok())
        .unzip();
    let n = m - paths.len();
    if n > 0 {
        eprintln!("drag-out: {n} of {m} paths no longer exist");
    }
    (!paths.is_empty()).then_some((paths, uris))
}

#[tauri::command]
pub async fn drag_out_set(
    state: tauri::State<'_, Arc<DragOut>>,
    app: tauri::State<'_, Arc<crate::state::AppState>>,
    paths: Vec<String>,
    search: Option<crate::state::SearchSources>,
) -> Result<(), crate::convert::UiError> {
    // Clear the previous payload before doing I/O. A late check cannot arm a later drag.
    let generation = {
        let mut current = state.generation.lock().unwrap_or_else(|e| e.into_inner());
        *current += 1;
        state.set(Vec::new());
        *current
    };
    let paths = if let Some(search) = search {
        let app = app.inner().clone();
        tauri::async_runtime::spawn_blocking(move || app.check_drag(&paths, &search).map(|_| paths))
            .await
            .map_err(|_| crate::convert::UiError::internal())??
    } else {
        paths
    };
    let current = state.generation.lock().unwrap_or_else(|e| e.into_inner());
    if *current == generation {
        state.set(paths);
    }
    Ok(())
}

#[tauri::command]
pub fn drag_entry_hover(state: tauri::State<'_, Arc<DragOut>>, over: bool) {
    state
        .over_entry
        .store(over, std::sync::atomic::Ordering::Relaxed);
}

/// WebKit starts no HTML5 drag when Shift is down at mouse press (it reserves that for extending a
/// selection; `EventHandler::handleMousePressEvent`), so Shift-drag ("move") never began (#182).
/// On a file entry the left press is therefore handed to WebKit without Shift. Motion and release keep it,
/// so Shift+click still selects a range; presses elsewhere (text fields, viewer) are untouched.
fn press_state(
    state: gtk::gdk::ModifierType,
    button: u32,
    over_entry: bool,
) -> gtk::gdk::ModifierType {
    if button == 1 && over_entry {
        state - gtk::gdk::ModifierType::SHIFT_MASK
    } else {
        state
    }
}

/// Thunar moves a file dropped on the same disk whenever the source allows moving; other file managers copy or
/// ask (#188). So on XFCE a file drag offers no MOVE, unless Shift was held at the press: that asks for a move.
fn drag_actions(
    actions: gtk::gdk::DragAction,
    xfce: bool,
    shift_at_press: bool,
) -> gtk::gdk::DragAction {
    use gtk::gdk::DragAction;
    if xfce && !shift_at_press && actions.contains(DragAction::COPY) {
        actions - DragAction::MOVE
    } else {
        actions
    }
}

/// Without MOVE in the offer, GTK has no action left when Shift is pressed during the drag, and Dualfile's own
/// windows would refuse the drop. They are told MOVE is possible then. Other programs are separate processes and
/// still see an empty offer.
fn actions_for_own_window(
    actions: gtk::gdk::DragAction,
    xfce: bool,
    own_file_drag: bool,
) -> gtk::gdk::DragAction {
    if xfce && own_file_drag && actions.is_empty() {
        gtk::gdk::DragAction::MOVE
    } else {
        actions
    }
}

/// `XDG_CURRENT_DESKTOP` is a colon-separated list.
fn is_xfce(desktop: &str) -> bool {
    desktop
        .split(':')
        .any(|name| name.eq_ignore_ascii_case("XFCE"))
}

/// WebKitGTK can retain the Shift mask from before key release. Query the pointer
/// on the GTK thread, even while the drag grab keeps key events out of the webview.
#[tauri::command]
pub async fn drag_shift(app: tauri::AppHandle) -> bool {
    use gtk::gdk::{Display, ModifierType};
    use gtk::prelude::*;

    let (tx, rx) = tokio::sync::oneshot::channel();
    if app
        .run_on_main_thread(move || {
            let shift = (|| {
                let display = Display::default()?;
                let pointer = display.default_seat()?.pointer()?;
                let root = display.default_screen().root_window()?;
                let (_, _, _, mask) = root.device_position(&pointer);
                Some(mask.contains(ModifierType::SHIFT_MASK))
            })();
            let _ = tx.send(shift.unwrap_or(false));
        })
        .is_err()
    {
        return false;
    }
    rx.await.unwrap_or(false)
}

/// Registers the files with the document portal (org.freedesktop.portal.FileTransfer) and returns the transfer key.
#[cfg(target_os = "linux")]
fn portal_connection() -> Result<&'static zbus::blocking::Connection, Box<dyn std::error::Error>> {
    // The portal ties a transfer to the D-Bus connection that started it: keep one for the app's lifetime.
    static CONNECTION: std::sync::OnceLock<zbus::blocking::Connection> = std::sync::OnceLock::new();
    if CONNECTION.get().is_none() {
        // Bound worker lifetime (including open descriptors) even after GTK stops waiting.
        let connection = zbus::blocking::connection::Builder::session()?
            .method_timeout(std::time::Duration::from_secs(5))
            .build()?;
        let _ = CONNECTION.set(connection);
    }
    Ok(CONNECTION.get().ok_or("no session bus")?)
}

#[cfg(target_os = "linux")]
fn portal_proxy() -> Result<zbus::blocking::Proxy<'static>, Box<dyn std::error::Error>> {
    Ok(zbus::blocking::Proxy::new(
        portal_connection()?,
        "org.freedesktop.portal.Documents",
        "/org/freedesktop/portal/documents",
        "org.freedesktop.portal.FileTransfer",
    )?)
}

/// Whether the document portal runs. GTK asks the same before it offers the portal targets
/// (`file_transfer_portal_supported`): without the portal they would only promise data nobody can deliver.
#[cfg(target_os = "linux")]
fn portal_running() -> bool {
    (|| -> Result<bool, Box<dyn std::error::Error>> {
        let bus = zbus::blocking::Proxy::new(
            portal_connection()?,
            "org.freedesktop.DBus",
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
        )?;
        Ok(bus.call("NameHasOwner", &("org.freedesktop.portal.Documents",))?)
    })()
    .unwrap_or(false)
}

#[cfg(all(target_os = "linux", not(test)))]
fn stop_transfer(key: &str) {
    if let Ok(proxy) = portal_proxy() {
        let _ = proxy.call::<_, _, ()>("StopTransfer", &(key,));
    }
}

// Unit tests exercise the key lifetime without contacting the session bus.
#[cfg(all(target_os = "linux", test))]
fn stop_transfer(_key: &str) {}

const PORTAL_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(2);

#[cfg(target_os = "linux")]
fn portal_key(state: &DragOut, paths: &[&str]) -> Result<String, String> {
    let paths: Vec<String> = paths.iter().map(|p| p.to_string()).collect();
    request_key(state, PORTAL_TIMEOUT, move || {
        start_transfer(&paths).map_err(|e| e.to_string())
    })
}

fn request_key<F>(state: &DragOut, timeout: std::time::Duration, start: F) -> Result<String, String>
where
    F: FnOnce() -> Result<String, String> + Send + 'static,
{
    let mut transfer = state.transfer.lock().unwrap_or_else(|e| e.into_inner());
    match &*transfer {
        Transfer::Ready(key) => return Ok(key.clone()),
        Transfer::Attempted => return Err("portal transfer unavailable".into()),
        Transfer::New => *transfer = Transfer::Attempted,
    }
    // Rendezvous: if GTK times out, even a simultaneous late key stays with the worker.
    let (tx, rx) = std::sync::mpsc::sync_channel(0);
    std::thread::Builder::new()
        .spawn(move || {
            if let Err(std::sync::mpsc::SendError(Ok(key))) = tx.send(start()) {
                stop_transfer(&key);
            }
        })
        .map_err(|e| e.to_string())?;
    let key = rx.recv_timeout(timeout).map_err(|e| e.to_string())??;
    *transfer = Transfer::Ready(key.clone());
    Ok(key)
}

#[cfg(target_os = "linux")]
fn start_transfer(paths: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    use std::collections::HashMap;
    use std::os::fd::{AsFd, OwnedFd};
    use zbus::zvariant::{Fd, Value};
    let owned: Vec<OwnedFd> = paths.iter().filter_map(|p| open_path(p)).collect();
    if owned.is_empty() {
        return Err("no files could be opened for portal transfer".into());
    }
    let proxy = portal_proxy()?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("writable", false.into());
    options.insert("autostop", false.into());
    let key: String = proxy.call("StartTransfer", &(options,))?;
    let fds: Vec<Fd<'_>> = owned.iter().map(|fd| Fd::from(fd.as_fd())).collect();
    let none: HashMap<&str, Value<'_>> = HashMap::new();
    let result = proxy.call::<_, _, ()>("AddFiles", &(key.as_str(), fds, none));
    drop(owned);
    if let Err(error) = result {
        stop_transfer(&key);
        return Err(error.into());
    }
    Ok(key)
}

/// O_PATH works for files and folders alike and needs no read permission on the content.
#[cfg(target_os = "linux")]
fn open_path(path: &str) -> Option<std::os::fd::OwnedFd> {
    use std::os::fd::FromRawFd;
    let c = std::ffi::CString::new(path).ok()?;
    // SAFETY: plain open(2); the descriptor is owned right away.
    let fd = unsafe { libc::open(c.as_ptr(), libc::O_PATH | libc::O_CLOEXEC) };
    (fd >= 0).then(|| unsafe { std::os::fd::OwnedFd::from_raw_fd(fd) })
}

#[cfg(target_os = "linux")]
mod linux {
    use super::*;
    use tauri::Emitter;
    use gtk::glib::translate::{from_glib, from_glib_borrow, IntoGlib, ToGlibPtr};
    use gtk::prelude::*;
    use std::sync::atomic::{AtomicBool, Ordering};

    static INSTALLED: AtomicBool = AtomicBool::new(false);
    /// The document portal was seen on the session bus (asked off the GTK thread, see `refresh_portal`).
    static PORTAL: AtomicBool = AtomicBool::new(false);
    /// State of the main window for `gtk_drag_begin_with_coordinates`, which GTK calls without user data.
    static STATE: std::sync::OnceLock<Arc<DragOut>> = std::sync::OnceLock::new();

    const URI_LIST: &std::ffi::CStr = c"text/uri-list";
    /// Targets WebKit adds for the placeholder URL: they can only carry that one URL, not the files.
    const URL_TARGETS: [&std::ffi::CStr; 2] = [c"_NETSCAPE_URL", c"text/html"];
    const PORTAL_TARGETS: [&std::ffi::CStr; 2] = [
        c"application/vnd.portal.filetransfer",
        c"application/vnd.portal.files",
    ];

    fn refresh_portal() {
        let _ =
            std::thread::Builder::new().spawn(|| PORTAL.store(portal_running(), Ordering::Relaxed));
    }

    /// Adds the portal targets next to `text/uri-list`, with the same info number, unless they are already
    /// there (GTK >= 3.24.37 adds them itself). Returns whether the list changed.
    ///
    /// # Safety
    /// `list` must be null or a valid `GtkTargetList`.
    pub(super) unsafe fn add_portal_targets(list: *mut gtk::ffi::GtkTargetList) -> bool {
        if list.is_null() {
            return false;
        }
        let atom = |name: &'static std::ffi::CStr| {
            gtk::gdk::ffi::gdk_atom_intern_static_string(name.as_ptr())
        };
        let mut info = 0;
        if gtk::ffi::gtk_target_list_find(list, atom(URI_LIST), &mut info) == 0 {
            return false;
        }
        let mut changed = false;
        for name in PORTAL_TARGETS {
            if gtk::ffi::gtk_target_list_find(list, atom(name), std::ptr::null_mut()) == 0 {
                gtk::ffi::gtk_target_list_add(list, atom(name), 0, info);
                changed = true;
            }
        }
        changed
    }

    /// Takes `_NETSCAPE_URL` and `text/html` off the list of a file drag (forgejo #189, #187). WebKit adds
    /// them because the drag carries a URL. `_NETSCAPE_URL` can only name ONE file, and Caja and Nemo prefer it
    /// over `text/uri-list`: Caja copied just the first of several files, Nemo created a link file.
    /// `text/html` is a link to the frontend's placeholder URL. Returns whether the list changed.
    ///
    /// # Safety
    /// `list` must be null or a valid `GtkTargetList`.
    pub(super) unsafe fn remove_url_targets(list: *mut gtk::ffi::GtkTargetList) -> bool {
        if list.is_null() {
            return false;
        }
        let mut changed = false;
        for name in URL_TARGETS {
            let atom = gtk::gdk::ffi::gdk_atom_intern_static_string(name.as_ptr());
            if gtk::ffi::gtk_target_list_find(list, atom, std::ptr::null_mut()) != 0 {
                gtk::ffi::gtk_target_list_remove(list, atom);
                changed = true;
            }
        }
        changed
    }

    /// Only drags that began on a file entry of the main window carry files.
    fn file_drag() -> bool {
        STATE
            .get()
            .is_some_and(|state| state.file_press.load(Ordering::Relaxed))
    }

    fn on_xfce() -> bool {
        static XFCE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *XFCE.get_or_init(|| {
            std::env::var("XDG_CURRENT_DESKTOP").is_ok_and(|desktop| is_xfce(&desktop))
        })
    }

    type GetActions =
        unsafe extern "C" fn(*mut gtk::gdk::ffi::GdkDragContext) -> gtk::gdk::ffi::GdkDragAction;

    /// Stands in front of GDK's function of the same name (forgejo #188): WebKit asks it which actions a drag
    /// over its view may use. See `actions_for_own_window`.
    ///
    /// # Safety
    /// Called by GDK users with the arguments of `gdk_drag_context_get_actions`.
    #[no_mangle]
    pub unsafe extern "C" fn gdk_drag_context_get_actions(
        context: *mut gtk::gdk::ffi::GdkDragContext,
    ) -> gtk::gdk::ffi::GdkDragAction {
        static REAL: std::sync::OnceLock<Option<GetActions>> = std::sync::OnceLock::new();
        let real = REAL.get_or_init(|| {
            let found = libc::dlsym(libc::RTLD_NEXT, c"gdk_drag_context_get_actions".as_ptr());
            // SAFETY: the next definition after the program is GDK's, with this signature.
            (!found.is_null()).then(|| std::mem::transmute::<*mut libc::c_void, GetActions>(found))
        });
        let Some(real) = real else {
            return 0;
        };
        let actions = real(context);
        // A source widget means the drag started in this process.
        let own = file_drag() && !gtk::ffi::gtk_drag_get_source_widget(context).is_null();
        actions_for_own_window(from_glib(actions), on_xfce(), own).into_glib()
    }

    type DragBegin = unsafe extern "C" fn(
        *mut gtk::ffi::GtkWidget,
        *mut gtk::ffi::GtkTargetList,
        gtk::gdk::ffi::GdkDragAction,
        std::ffi::c_int,
        *mut gtk::gdk::ffi::GdkEvent,
        std::ffi::c_int,
        std::ffi::c_int,
    ) -> *mut gtk::gdk::ffi::GdkDragContext;

    /// Stands in front of GTK's function of the same name (forgejo #186). WebKit starts the HTML5 drag with
    /// it and a target list built by `gtk_target_list_add_uri_targets`; GTK before 3.24.37 (the one in the
    /// AppImage) puts no portal targets on that list, so a sandboxed drop target gets only a path it cannot
    /// open. `data_get` below already answers these targets. The dynamic linker resolves WebKit's call to
    /// the program first (build.rs exports the symbol), and the call is passed on to GTK unchanged. Nothing
    /// is set in the environment, so started programs are not affected.
    ///
    /// # Safety
    /// Called by GTK users with the arguments of `gtk_drag_begin_with_coordinates`.
    #[no_mangle]
    pub unsafe extern "C" fn gtk_drag_begin_with_coordinates(
        widget: *mut gtk::ffi::GtkWidget,
        targets: *mut gtk::ffi::GtkTargetList,
        actions: gtk::gdk::ffi::GdkDragAction,
        button: std::ffi::c_int,
        event: *mut gtk::gdk::ffi::GdkEvent,
        x: std::ffi::c_int,
        y: std::ffi::c_int,
    ) -> *mut gtk::gdk::ffi::GdkDragContext {
        static REAL: std::sync::OnceLock<Option<DragBegin>> = std::sync::OnceLock::new();
        let real = REAL.get_or_init(|| {
            let found = libc::dlsym(libc::RTLD_NEXT, c"gtk_drag_begin_with_coordinates".as_ptr());
            // SAFETY: the next definition after the program is GTK's, with this signature.
            (!found.is_null()).then(|| std::mem::transmute::<*mut libc::c_void, DragBegin>(found))
        });
        let Some(real) = real else {
            return std::ptr::null_mut();
        };
        // Only drags that began on a file entry of the main window carry files.
        let mut actions = actions;
        if let Some(state) = STATE.get().filter(|_| file_drag()) {
            let shift = state.shift_press.load(Ordering::Relaxed);
            actions = drag_actions(from_glib(actions), on_xfce(), shift).into_glib();

            // Independent of the portal: these targets mislead drop targets on every desktop.
            remove_url_targets(targets);
            if PORTAL.load(Ordering::Relaxed) {
                add_portal_targets(targets);
            } else {
                // Started later than Dualfile? Ask again for the next drag, never on the GTK thread.
                refresh_portal();
            }
        }
        real(widget, targets, actions, button, event, x, y)
    }

    unsafe extern "C" fn data_get(
        _widget: *mut gtk::ffi::GtkWidget,
        _context: *mut gtk::gdk::ffi::GdkDragContext,
        data: *mut gtk::ffi::GtkSelectionData,
        _info: u32,
        _time: u32,
        user: gtk::glib::ffi::gpointer,
    ) {
        let state: &DragOut = &*(user as *const Arc<DragOut>);
        let selection: gtk::glib::translate::Borrowed<gtk::SelectionData> = from_glib_borrow(data);
        let paths = state.get();
        let target = selection.target();
        // Never hand out the frontend's placeholder URL (dualfile-drag:out), whatever the target: blank it first,
        // the branches below then put the real files in.
        if contains_placeholder(&selection.data()) {
            selection.set(&target, 8, b"");
        }
        let Some((paths, uris)) = existing_selection(&paths) else {
            return;
        };
        match target.name().as_str() {
            // WebKit fills this from the placeholder URL; give the first real file instead. A file drag no
            // longer offers this target (`remove_url_targets`); this only serves a drag whose press
            // was not seen on a file entry.
            "_NETSCAPE_URL" => {
                let name = paths[0].rsplit('/').next().unwrap_or_default();
                selection.set(&target, 8, format!("{}\n{}", uris[0], name).as_bytes());
            }
            "text/uri-list" => {
                let refs: Vec<&str> = uris.iter().map(String::as_str).collect();
                selection.set_uris(&refs);
            }
            // Plain text: the URIs, one per line (as Dolphin does), so Firefox & Co. do not treat a bare file name as a URL.
            "text/plain" | "text/plain;charset=utf-8" | "UTF8_STRING" | "STRING" => {
                selection.set_text(&uris.join("\n"));
            }
            // KDE/Qt (and GTK 4) prefer the portal target, which needs a transfer key.
            "application/vnd.portal.filetransfer" | "application/vnd.portal.files" => {
                match portal_key(state, &paths) {
                    Ok(key) => {
                        selection.set(&selection.target(), 8, key.as_bytes());
                    }
                    // URI list and plain text still work.
                    Err(error) => eprintln!("drag-out: portal transfer failed: {error}"),
                }
            }
            _ => {}
        }
    }

    /// Hängt den Handler hinter den von WebKit (`G_CONNECT_AFTER`; WebKit setzt die Daten im Klassen-Handler).
    pub fn install(window: &tauri::WebviewWindow, state: Arc<DragOut>) {
        if INSTALLED.swap(true, Ordering::Relaxed) {
            return;
        }
        let _ = STATE.set(state.clone());
        refresh_portal();
        let emitter = window.clone();
        let _ = window.with_webview(move |webview| {
            let widget: gtk::Widget = webview.inner().clone().upcast();
            // Wayland: the first motion after an own drop can list no targets; WebKit would latch onto
            // that and drop nothing. Swallow only this motion (runs before WebKit's handler).
            widget.connect_drag_motion(|_, context, _, _, _| context.list_targets().is_empty());
            // forgejo #191: WebKit's dragleave does not say that the pointer left the window, so spring-loading
            // would go on. wry's `leave` only follows drags with a uri-list (not archive or remote entries):
            // GTK's own signal comes for every drag. It also precedes a drop, which the frontend allows for.
            widget.connect_drag_leave(move |_, _, _| {
                let _ = emitter.emit("drag-left", ());
            });
            let hover = state.clone();
            widget.connect_button_press_event(move |_, event| {
                let over = hover.over_entry.load(Ordering::Relaxed);
                hover
                    .file_press
                    .store(event.button() == 1 && over, Ordering::Relaxed);
                hover.shift_press.store(
                    event.state().contains(gtk::gdk::ModifierType::SHIFT_MASK),
                    Ordering::Relaxed,
                );
                let next = press_state(event.state(), event.button(), over);
                if next != event.state() {
                    let raw: *const gtk::gdk::ffi::GdkEvent = ToGlibPtr::to_glib_none(&**event).0;
                    // SAFETY: a button press event is a GdkEventButton; WebKit's class handler runs after
                    // this one on the same struct.
                    unsafe { (*(raw as *mut gtk::gdk::ffi::GdkEventButton)).state = next.bits() };
                }
                gtk::glib::Propagation::Proceed
            });
            let user = Box::into_raw(Box::new(state)) as gtk::glib::ffi::gpointer;
            // SAFETY: data_get matches the GTK drag-data-get C signature, including the user data argument.
            // The Box<Arc<DragOut>> is intentionally leaked so user data stays valid for the webview's lifetime.
            // Setup installs this handler once for the "main" window, with INSTALLED guarding duplicate calls.
            unsafe {
                gtk::glib::gobject_ffi::g_signal_connect_data(
                    ToGlibPtr::<*mut gtk::ffi::GtkWidget>::to_glib_none(&widget).0 as *mut _,
                    c"drag-data-get".as_ptr(),
                    Some(std::mem::transmute::<
                        unsafe extern "C" fn(
                            *mut gtk::ffi::GtkWidget,
                            *mut gtk::gdk::ffi::GdkDragContext,
                            *mut gtk::ffi::GtkSelectionData,
                            u32,
                            u32,
                            gtk::glib::ffi::gpointer,
                        ),
                        unsafe extern "C" fn(),
                    >(data_get)),
                    user,
                    None,
                    gtk::glib::gobject_ffi::G_CONNECT_AFTER,
                );
            }
        });
    }
}

#[cfg(target_os = "linux")]
pub use linux::install;

#[cfg(test)]
mod tests {
    use super::*;

    /// GDK's atom table has no lock: tests that intern atoms must not run at the same time.
    #[cfg(target_os = "linux")]
    static ATOMS: Mutex<()> = Mutex::new(());

    #[test]
    fn shift_is_hidden_only_from_a_left_press_on_an_entry() {
        use gtk::gdk::ModifierType as M;
        let held = M::SHIFT_MASK | M::CONTROL_MASK;
        assert_eq!(press_state(held, 1, true), M::CONTROL_MASK);
        assert_eq!(press_state(held, 1, false), held);
        assert_eq!(press_state(held, 3, true), held);
    }

    #[test]
    fn xfce_file_drags_offer_no_move_unless_shift_was_held_at_the_press() {
        use gtk::gdk::DragAction as A;
        let both = A::COPY | A::MOVE;
        assert_eq!(drag_actions(both, true, false), A::COPY);
        assert_eq!(drag_actions(both, true, true), both);
        assert_eq!(drag_actions(both, false, false), both);
        // Nothing would be left to offer.
        assert_eq!(drag_actions(A::MOVE, true, false), A::MOVE);

        // Shift during the drag leaves GTK without an action: Dualfile's own windows still move.
        let none = A::empty();
        assert_eq!(actions_for_own_window(none, true, true), A::MOVE);
        assert_eq!(actions_for_own_window(none, true, false), none);
        assert_eq!(actions_for_own_window(none, false, true), none);
        assert_eq!(actions_for_own_window(A::COPY, true, true), A::COPY);

        assert!(is_xfce("XFCE"));
        assert!(is_xfce("X-Custom:xfce"));
        for other in ["KDE", "ubuntu:GNOME", "MATE", "X-Cinnamon", ""] {
            assert!(!is_xfce(other), "{other}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn portal_targets_follow_the_uri_list_and_are_never_doubled() {
        let _atoms = ATOMS.lock().unwrap_or_else(|e| e.into_inner());
        use gtk::ffi::*;
        let atom = |name: &'static std::ffi::CStr| unsafe {
            gtk::gdk::ffi::gdk_atom_intern_static_string(name.as_ptr())
        };
        let portal = [
            atom(c"application/vnd.portal.filetransfer"),
            atom(c"application/vnd.portal.files"),
        ];
        let count = |list: *mut GtkTargetList| unsafe {
            let mut n = 0;
            // The table lists every entry, so doubled targets would show here.
            let table = gtk_target_table_new_from_list(list, &mut n);
            let names: Vec<String> = (0..n as usize)
                .map(|i| {
                    std::ffi::CStr::from_ptr((*table.add(i)).target)
                        .to_string_lossy()
                        .into_owned()
                })
                .collect();
            gtk_target_table_free(table, n);
            names
                .iter()
                .filter(|name| name.starts_with("application/vnd.portal."))
                .count()
        };
        unsafe {
            // A text drag (no URI list) stays as it is.
            let text = gtk_target_list_new(std::ptr::null(), 0);
            gtk_target_list_add(text, atom(c"text/plain"), 0, 1);
            assert!(!linux::add_portal_targets(text));
            assert_eq!(count(text), 0);
            gtk_target_list_unref(text);

            // WebKit's list for a file drag: the portal targets get the info number of the URI list.
            let files = gtk_target_list_new(std::ptr::null(), 0);
            gtk_target_list_add(files, atom(c"text/plain"), 0, 1);
            gtk_target_list_add(files, atom(c"text/uri-list"), 0, 3);
            assert!(linux::add_portal_targets(files));
            for target in portal {
                let mut info = 0;
                assert_ne!(gtk_target_list_find(files, target, &mut info), 0);
                assert_eq!(info, 3);
            }
            // A second call, or a GTK that already added them (>= 3.24.37), must not double them.
            assert!(!linux::add_portal_targets(files));
            assert_eq!(count(files), 2);
            gtk_target_list_unref(files);

            assert!(!linux::add_portal_targets(std::ptr::null_mut()));
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn url_targets_are_removed_and_the_rest_stays() {
        let _atoms = ATOMS.lock().unwrap_or_else(|e| e.into_inner());
        use gtk::ffi::*;
        let atom = |name: &'static std::ffi::CStr| unsafe {
            gtk::gdk::ffi::gdk_atom_intern_static_string(name.as_ptr())
        };
        let has = |list: *mut GtkTargetList, name: &'static std::ffi::CStr| unsafe {
            gtk_target_list_find(list, atom(name), std::ptr::null_mut()) != 0
        };
        unsafe {
            // WebKit's list for a file drag, in its order.
            let files = gtk_target_list_new(std::ptr::null(), 0);
            gtk_target_list_add(files, atom(c"text/plain"), 0, 1);
            gtk_target_list_add(files, atom(c"text/html"), 0, 2);
            gtk_target_list_add(files, atom(c"text/uri-list"), 0, 3);
            gtk_target_list_add(files, atom(c"_NETSCAPE_URL"), 0, 4);
            assert!(linux::remove_url_targets(files));
            assert!(!has(files, c"_NETSCAPE_URL"));
            assert!(!has(files, c"text/html"));
            for kept in [c"text/plain", c"text/uri-list"] {
                assert!(has(files, kept));
            }
            // Removing it does not stand in the way of the portal targets, in either order.
            assert!(linux::add_portal_targets(files));
            assert!(!linux::remove_url_targets(files));
            assert!(has(files, c"application/vnd.portal.filetransfer"));
            assert!(has(files, c"application/vnd.portal.files"));
            assert!(!has(files, c"_NETSCAPE_URL"));
            gtk_target_list_unref(files);

            // Either of the two alone is removed as well.
            for only in [c"text/html", c"_NETSCAPE_URL"] {
                let list = gtk_target_list_new(std::ptr::null(), 0);
                gtk_target_list_add(list, atom(only), 0, 1);
                assert!(linux::remove_url_targets(list));
                assert!(!has(list, only));
                gtk_target_list_unref(list);
            }

            assert!(!linux::remove_url_targets(std::ptr::null_mut()));
        }
    }

    #[test]
    fn placeholder_is_found_in_every_form_webkit_hands_out() {
        assert!(contains_placeholder(b"dualfile-drag:out"));
        assert!(contains_placeholder(
            br#"<a href="dualfile-drag:out">dualfile-drag:out</a>"#
        ));
        let utf16: Vec<u8> = "x dualfile-drag:out"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        assert!(contains_placeholder(&utf16));
        assert!(!contains_placeholder(b"file:///home/t/dualfile-drag.txt"));
        assert!(!contains_placeholder(b""));
    }

    #[test]
    fn selection_requires_at_least_one_local_absolute_path() {
        assert!(local_selection(&[]).is_none());
        assert!(local_selection(&[
            "relative".into(),
            "sftp:x!/a".into(),
            "archive:/tmp/a.zip!/a".into(),
            "trash:".into(),
            "/invalid\0name".into(),
        ])
        .is_none());
        assert!(local_selection(&["/home/t/file.txt".into()]).is_some());

        let path = "/home/t/mit leer#zeichen %äö.txt";
        let mixed = [
            "sftp:x!/a".into(),
            path.into(),
            "relative".into(),
            "/home/t/folder".into(),
        ];
        let (paths, uris) = local_selection(&mixed).unwrap();
        assert_eq!(paths, [path, "/home/t/folder"]);
        assert_eq!(
            uris,
            [
                "file:///home/t/mit%20leer%23zeichen%20%25%C3%A4%C3%B6.txt",
                "file:///home/t/folder"
            ]
        );
    }

    #[test]
    fn existing_selection_keeps_paths_and_uris_in_sync() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("file name");
        let missing = dir.path().join("missing");
        std::fs::write(&file, "").unwrap();
        let file = file.to_str().unwrap();
        let missing = missing.to_str().unwrap();
        let folder = dir.path().to_str().unwrap();
        let reported = [
            "relative".into(),
            file.into(),
            missing.into(),
            folder.into(),
        ];

        assert_eq!(
            existing_selection(&reported),
            local_selection(&[file.into(), folder.into()])
                .map(|(_, uris)| (vec![file, folder], uris))
        );
        assert!(existing_selection(&[missing.into()]).is_none());
    }

    #[test]
    fn transfer_key_survives_drag_end_until_the_next_start() {
        let state = DragOut::default();
        state.set(vec!["/first".into()]);
        assert_eq!(state.get(), ["/first"]);
        assert_eq!(
            request_key(&state, PORTAL_TIMEOUT, || Ok("old-key".into())).unwrap(),
            "old-key"
        );

        state.set(vec![]);
        assert!(state.get().is_empty());
        assert_eq!(
            request_key(&state, PORTAL_TIMEOUT, || Err("duplicate".into())).unwrap(),
            "old-key"
        );

        state.set(vec!["/next".into(), "/another".into()]);
        assert!(matches!(*state.transfer.lock().unwrap(), Transfer::New));
        assert_eq!(state.get(), ["/next", "/another"]);
    }

    #[test]
    fn stalled_portal_times_out_once_per_drag() {
        use std::time::{Duration, Instant};
        let state = DragOut::default();
        state.set(vec!["/first".into()]);
        let (release, wait) = std::sync::mpsc::channel();
        let before = Instant::now();
        let result = request_key(&state, Duration::from_millis(20), move || {
            let _ = wait.recv_timeout(Duration::from_secs(5));
            Ok("late".into())
        });
        assert!(result.is_err());
        assert!(before.elapsed() < Duration::from_secs(1));
        assert!(request_key(&state, PORTAL_TIMEOUT, || Ok("duplicate".into())).is_err());
        release.send(()).unwrap();
        state.set(vec!["/second".into()]);
        assert_eq!(
            request_key(&state, PORTAL_TIMEOUT, || Ok("fresh".into())).unwrap(),
            "fresh"
        );
    }

    #[test]
    fn portal_key_fails_before_dbus_when_no_file_can_be_opened() {
        let state = DragOut::default();
        let error = portal_key(&state, &["/invalid\0name"]).unwrap_err();
        assert_eq!(error, "no files could be opened for portal transfer");
    }
}
