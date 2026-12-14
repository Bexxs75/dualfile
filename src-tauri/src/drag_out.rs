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
    /// Portal transfer key of the running drag (created on first request, reused, stopped at the end).
    key: Mutex<Option<String>>,
}

impl DragOut {
    pub fn set(&self, paths: Vec<String>) {
        let starting = !paths.is_empty();
        *self.paths.lock().unwrap_or_else(|e| e.into_inner()) = paths;
        // The portal key must outlive the drag: Qt/KDE targets fetch the files only after their drop menu ("Copy here").
        // So it is stopped when the next drag starts (or when the app ends and the D-Bus connection closes).
        let old = if starting { self.key.lock().unwrap_or_else(|e| e.into_inner()).take() } else { None };
        #[cfg(target_os = "linux")]
        if let Some(key) = old {
            stop_transfer(&key);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = old;
    }
    pub fn get(&self) -> Vec<String> {
        self.paths.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }
}

/// Nur absolute lokale Pfade; Prozent-Kodierung übernimmt `glib::filename_to_uri`.
fn uris(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .filter(|p| p.starts_with('/'))
        .filter_map(|p| gtk::glib::filename_to_uri(p, None).ok().map(|u| u.to_string()))
        .collect()
}

#[tauri::command]
pub fn drag_out_set(state: tauri::State<'_, Arc<DragOut>>, paths: Vec<String>) {
    state.set(paths);
}

/// Registers the files with the document portal (org.freedesktop.portal.FileTransfer) and returns the transfer key.
#[cfg(target_os = "linux")]
fn portal_proxy() -> Result<zbus::blocking::Proxy<'static>, Box<dyn std::error::Error>> {
    // The portal ties a transfer to the D-Bus connection that started it: keep one for the app's lifetime.
    static CONNECTION: std::sync::OnceLock<zbus::blocking::Connection> = std::sync::OnceLock::new();
    if CONNECTION.get().is_none() {
        let _ = CONNECTION.set(zbus::blocking::Connection::session()?);
    }
    let connection = CONNECTION.get().ok_or("no session bus")?;
    Ok(zbus::blocking::Proxy::new(
        connection,
        "org.freedesktop.portal.Documents",
        "/org/freedesktop/portal/documents",
        "org.freedesktop.portal.FileTransfer",
    )?)
}

#[cfg(target_os = "linux")]
fn stop_transfer(key: &str) {
    if let Ok(proxy) = portal_proxy() {
        let _ = proxy.call::<_, _, ()>("StopTransfer", &(key,));
    }
}

#[cfg(target_os = "linux")]
fn portal_key(state: &DragOut, paths: &[String]) -> Result<String, Box<dyn std::error::Error>> {
    use std::collections::HashMap;
    use std::os::fd::{AsFd, OwnedFd};
    use zbus::zvariant::{Fd, Value};
    if let Some(key) = state.key.lock().unwrap_or_else(|e| e.into_inner()).clone() {
        return Ok(key);
    }
    let proxy = portal_proxy()?;
    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("writable", false.into());
    options.insert("autostop", false.into());
    let key: String = proxy.call("StartTransfer", &(options,))?;
    let owned: Vec<OwnedFd> = paths
        .iter()
        .filter_map(|p| open_path(p))
        .collect();
    let fds: Vec<Fd<'_>> = owned.iter().map(|fd| Fd::from(fd.as_fd())).collect();
    let none: HashMap<&str, Value<'_>> = HashMap::new();
    proxy.call::<_, _, ()>("AddFiles", &(key.as_str(), fds, none))?;
    *state.key.lock().unwrap_or_else(|e| e.into_inner()) = Some(key.clone());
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
    use gtk::glib::translate::{from_glib_borrow, ToGlibPtr};
    use gtk::prelude::*;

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
        if paths.len() < 2 {
            return; // one file: WebKit's own data is complete
        }
        match selection.target().name().as_str() {
            "text/uri-list" => {
                let list = uris(&paths);
                let refs: Vec<&str> = list.iter().map(String::as_str).collect();
                selection.set_uris(&refs);
            }
            // Plain text: the URIs, one per line (as Dolphin does), so Firefox & Co. do not treat a bare file name as a URL.
            "text/plain" | "text/plain;charset=utf-8" | "UTF8_STRING" | "STRING" => {
                selection.set_text(&uris(&paths).join("\n"));
            }
            // KDE/Qt (and GTK 4) prefer the file-transfer portal key over the URI list; WebKit registered only the first file.
            "application/vnd.portal.filetransfer" | "application/vnd.portal.files" => {
                match portal_key(state, &paths) {
                    Ok(key) => {
                        selection.set(&selection.target(), 8, key.as_bytes());
                    }
                    Err(error) => eprintln!("drag-out: portal transfer failed: {error}"),
                }
            }
            _ => {}
        }
    }

    /// Hängt den Handler hinter den von WebKit (`G_CONNECT_AFTER`; WebKit setzt die Daten im Klassen-Handler).
    pub fn install(window: &tauri::WebviewWindow, state: Arc<DragOut>) {
        let _ = window.with_webview(move |webview| {
            let widget: gtk::Widget = webview.inner().clone().upcast();
            let user = Box::into_raw(Box::new(state)) as gtk::glib::ffi::gpointer;
            // SAFETY: the callback has the `drag-data-get` signature; the boxed Arc lives as long as the app.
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

    #[test]
    fn uris_are_percent_encoded_and_local_only() {
        let list = uris(&["/home/t/mit leer#zeichen %äö.txt".into(), "relative".into(), "sftp:x!/a".into()]);
        assert_eq!(list, vec!["file:///home/t/mit%20leer%23zeichen%20%25%C3%A4%C3%B6.txt".to_string()]);
    }
}
