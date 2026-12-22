use crate::i18n::{Locale, t};
use iced::futures::StreamExt;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use zbus::zvariant::{ObjectPath, OwnedValue, Value};
use zbus::{Connection, Proxy};

static REQ_COUNTER: AtomicU64 = AtomicU64::new(1);

struct PortalChooserConfig<'a> {
    token_prefix: &'a str,
    title: &'a str,
    accept_label: &'a str,
    directory: bool,
    multiple: bool,
    kind_label: &'a str,
}

async fn open_portal_file_chooser(cfg: PortalChooserConfig<'_>) -> Result<Vec<PathBuf>, String> {
    let conn = Connection::session()
        .await
        .map_err(|e| format!("Failed to connect to session D-Bus: {e}"))?;

    let unique = conn
        .unique_name()
        .ok_or_else(|| "Failed to retrieve unique D-Bus name".to_string())?
        .as_str()
        .trim_start_matches(':')
        .replace('.', "_");

    let seq = REQ_COUNTER.fetch_add(1, Ordering::Relaxed);
    let token = format!("{}_{}_{seq}", cfg.token_prefix, std::process::id());
    let req_path = format!("/org/freedesktop/portal/desktop/request/{unique}/{token}");
    let obj_path = ObjectPath::try_from(req_path.as_str())
        .map_err(|e| format!("Failed to create request object path: {e}"))?;

    let req_proxy = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        obj_path,
        "org.freedesktop.portal.Request",
    )
    .await
    .map_err(|e| format!("Failed to create Portal Request proxy: {e}"))?;

    let mut response_stream = req_proxy
        .receive_signal("Response")
        .await
        .map_err(|e| format!("Failed to subscribe to Portal Response signal: {e}"))?;

    let chooser = Proxy::new(
        &conn,
        "org.freedesktop.portal.Desktop",
        "/org/freedesktop/portal/desktop",
        "org.freedesktop.portal.FileChooser",
    )
    .await
    .map_err(|e| format!("Failed to create FileChooser proxy: {e}"))?;

    let mut options: HashMap<&str, Value<'_>> = HashMap::new();
    options.insert("handle_token", Value::from(token.as_str()));
    if cfg.directory {
        options.insert("directory", Value::from(true));
    }
    options.insert("multiple", Value::from(cfg.multiple));
    options.insert("accept_label", Value::from(cfg.accept_label));

    let _handle: zbus::zvariant::OwnedObjectPath = chooser
        .call("OpenFile", &("", cfg.title, options))
        .await
        .map_err(|e| format!("Failed to call {}: {e}", cfg.kind_label))?;

    let Some(signal) = response_stream.next().await else {
        return Ok(Vec::new());
    };

    let (code, results): (u32, HashMap<String, OwnedValue>) = signal
        .body()
        .deserialize()
        .map_err(|e| format!("Failed to parse {} response: {e}", cfg.kind_label))?;

    if code == 1 {
        // Return an empty list if the user canceled
        return Ok(Vec::new());
    }
    if code != 0 {
        return Err(format!("file picker failed (portal code {code})"));
    }

    let mut paths = Vec::new();
    if let Some(uris_val) = results.get("uris")
        && let Ok(uris) = <Vec<String>>::try_from(uris_val.clone())
    {
        for uri in uris {
            if let Some(path) = file_uri_to_path(&uri) {
                let matches_kind = if cfg.directory {
                    path.is_dir()
                } else {
                    path.is_file()
                };
                if matches_kind {
                    paths.push(path);
                }
            }
        }
    }
    Ok(paths)
}

async fn pick_files_cli_fallback(title: &str) -> Result<Vec<PathBuf>, String> {
    // Try zenity first, then kdialog, for desktops without xdg-desktop-portal.
    if let Ok(out) = tokio::process::Command::new("zenity")
        .args([
            "--file-selection",
            "--multiple",
            "--separator=\n",
            "--title",
            title,
        ])
        .kill_on_drop(true)
        .output()
        .await
    {
        if out.status.success() {
            let paths = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| PathBuf::from(l.trim()))
                .filter(|p| p.is_file())
                .collect();
            return Ok(paths);
        }
        // Exit code 1 means user cancelled zenity.
        if out.status.code() == Some(1) {
            return Ok(Vec::new());
        }
    }

    if let Ok(out) = tokio::process::Command::new("kdialog")
        .args(["--getopenfilename", "--multiple", "--separate-output", "--title", title])
        .kill_on_drop(true)
        .output()
        .await
    {
        if out.status.success() {
            let paths = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| PathBuf::from(l.trim()))
                .filter(|p| p.is_file())
                .collect();
            return Ok(paths);
        }
        if out.status.code() == Some(1) {
            return Ok(Vec::new());
        }
    }

    Err("Unable to open file chooser (xdg-desktop-portal / zenity / kdialog)".into())
}

/// Opens the native file chooser via XDG Desktop Portal (`org.freedesktop.portal.FileChooser`).
pub async fn pick_files(locale: Locale) -> Result<Vec<PathBuf>, String> {
    let title = t(locale, "Select files to attach");
    match open_portal_file_chooser(PortalChooserConfig {
        token_prefix: "gemini_ui",
        title,
        accept_label: t(locale, "Attach"),
        directory: false,
        multiple: true,
        kind_label: t(locale, "File picker"),
    })
    .await
    {
        Ok(paths) => Ok(paths),
        Err(portal_err) => match pick_files_cli_fallback(title).await {
            Ok(paths) => Ok(paths),
            Err(_) => Err(portal_err),
        },
    }
}

async fn pick_folder_cli_fallback(title: &str) -> Result<Option<PathBuf>, String> {
    if let Ok(out) = tokio::process::Command::new("zenity")
        .args(["--file-selection", "--directory", "--title", title])
        .kill_on_drop(true)
        .output()
        .await
    {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| PathBuf::from(l.trim()))
                .find(|p| p.is_dir());
            return Ok(path);
        }
        if out.status.code() == Some(1) {
            return Ok(None);
        }
    }

    if let Ok(out) = tokio::process::Command::new("kdialog")
        .args(["--getexistingdirectory", "--title", title])
        .kill_on_drop(true)
        .output()
        .await
    {
        if out.status.success() {
            let path = String::from_utf8_lossy(&out.stdout)
                .lines()
                .map(|l| PathBuf::from(l.trim()))
                .find(|p| p.is_dir());
            return Ok(path);
        }
        if out.status.code() == Some(1) {
            return Ok(None);
        }
    }

    Err("Unable to open folder chooser (xdg-desktop-portal / zenity / kdialog)".into())
}

/// Selects a single allowed folder for remote control via XDG Desktop Portal.
pub async fn pick_folder(locale: Locale) -> Result<Option<PathBuf>, String> {
    let title = t(locale, "Select folder to allow for remote control");
    match open_portal_file_chooser(PortalChooserConfig {
        token_prefix: "gemini_ui_dir",
        title,
        accept_label: t(locale, "Allow"),
        directory: true,
        multiple: false,
        kind_label: t(locale, "Folder picker"),
    })
    .await
    {
        Ok(paths) => Ok(paths.into_iter().next()),
        Err(portal_err) => match pick_folder_cli_fallback(title).await {
            Ok(path) => Ok(path),
            Err(_) => Err(portal_err),
        },
    }
}

pub(crate) fn file_uri_to_path(uri: &str) -> Option<PathBuf> {
    let after_scheme = uri.strip_prefix("file://")?;
    let raw = if after_scheme.starts_with('/') {
        after_scheme
    } else if after_scheme
        .get(..10)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("localhost/"))
    {
        &after_scheme[9..]
    } else {
        return None;
    };

    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2]))
        {
            out.push((hi << 4) | lo);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }

    if out.contains(&0) {
        return None;
    }

    #[cfg(unix)]
    {
        use std::ffi::OsString;
        use std::os::unix::ffi::OsStringExt;
        Some(PathBuf::from(OsString::from_vec(out)))
    }
    #[cfg(not(unix))]
    {
        let decoded = String::from_utf8(out).ok()?;
        Some(PathBuf::from(decoded))
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_uri_decodes_standard_and_localhost_paths() {
        assert_eq!(
            file_uri_to_path("file:///home/user/doc.txt"),
            Some(PathBuf::from("/home/user/doc.txt"))
        );
        assert_eq!(
            file_uri_to_path("file://localhost/home/user/doc.txt"),
            Some(PathBuf::from("/home/user/doc.txt"))
        );
        assert_eq!(
            file_uri_to_path("file://LOCALHOST/var/log/app.log"),
            Some(PathBuf::from("/var/log/app.log"))
        );
        // Reject remote hosts, invalid schemes, and NUL bytes.
        assert_eq!(file_uri_to_path("file://otherhost/share/a.txt"), None);
        assert_eq!(file_uri_to_path("file://localhost"), None);
        assert_eq!(file_uri_to_path("https://example.com/a.txt"), None);
        assert_eq!(file_uri_to_path("file:///tmp/bad%00name.txt"), None);
    }

    #[test]
    fn file_uri_decodes_percent_encoded_unicode_and_spaces() {
        assert_eq!(
            file_uri_to_path("file:///tmp/caf%C3%A9%20file%201.png"),
            Some(PathBuf::from("/tmp/café file 1.png"))
        );
        assert_eq!(
            file_uri_to_path("file://localhost/tmp/hello%20world%2520.txt"),
            Some(PathBuf::from("/tmp/hello world%20.txt"))
        );
    }

    #[cfg(unix)]
    #[test]
    fn file_uri_preserves_non_utf8_bytes_losslessly() {
        use std::os::unix::ffi::OsStrExt;

        let path = file_uri_to_path("file:///tmp/raw_%FF%FE_file.bin")
            .expect("non-UTF-8 byte filename should be preserved");
        assert_eq!(path.as_os_str().as_bytes(), b"/tmp/raw_\xff\xfe_file.bin");
    }
}
