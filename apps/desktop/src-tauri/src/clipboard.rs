use freeflow_desktop_core::ClipboardBackend;

/// Platform-aware clipboard backend that sets OS clipboard-history suppression flags
/// when writing secrets (`ExcludeClipboardContentFromMonitorProcessing` + `CanIncludeInClipboardHistory`
/// on Windows; `org.nspasteboard.ConcealedType` + `org.nspasteboard.TransientType` on macOS).
#[derive(Default)]
pub struct OsClipboardBackend;

impl ClipboardBackend for OsClipboardBackend {
    fn read_text(&self) -> Result<String, String> {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.get_text().map_err(|e| e.to_string())
    }

    fn write_secret_text(&self, text: &str) -> Result<(), String> {
        #[cfg(target_os = "windows")]
        {
            write_windows_concealed_clipboard(text)
        }
        #[cfg(target_os = "macos")]
        {
            write_macos_concealed_clipboard(text)
        }
        #[cfg(not(any(target_os = "windows", target_os = "macos")))]
        {
            let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
            cb.set_text(text.to_string()).map_err(|e| e.to_string())
        }
    }

    fn clear(&self) -> Result<(), String> {
        let mut cb = arboard::Clipboard::new().map_err(|e| e.to_string())?;
        cb.clear().map_err(|e| e.to_string())
    }
}

#[cfg(target_os = "windows")]
fn write_windows_concealed_clipboard(text: &str) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};

    const CF_UNICODETEXT: u32 = 13;

    fn wide_null(s: &str) -> Vec<u16> {
        OsStr::new(s)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    unsafe fn alloc_bytes(bytes: &[u8]) -> Result<*mut core::ffi::c_void, String> {
        let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
        if hmem.is_null() {
            return Err("GlobalAlloc failed".into());
        }
        let ptr = unsafe { GlobalLock(hmem) } as *mut u8;
        if ptr.is_null() {
            return Err("GlobalLock failed".into());
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            GlobalUnlock(hmem);
        }
        Ok(hmem)
    }

    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("OpenClipboard failed".into());
        }
        let result = (|| -> Result<(), String> {
            if EmptyClipboard() == 0 {
                return Err("EmptyClipboard failed".into());
            }

            let utf16 = wide_null(text);
            let byte_slice = std::slice::from_raw_parts(
                utf16.as_ptr() as *const u8,
                utf16.len() * std::mem::size_of::<u16>(),
            );
            let text_mem = alloc_bytes(byte_slice)?;
            if SetClipboardData(CF_UNICODETEXT, text_mem).is_null() {
                return Err("SetClipboardData(CF_UNICODETEXT) failed".into());
            }

            let zero_dword = 0u32.to_ne_bytes();
            for fmt_name in [
                "ExcludeClipboardContentFromMonitorProcessing",
                "CanIncludeInClipboardHistory",
            ] {
                let wide_fmt = wide_null(fmt_name);
                let fmt_id = RegisterClipboardFormatW(wide_fmt.as_ptr());
                if fmt_id != 0 {
                    let flag_mem = alloc_bytes(&zero_dword)?;
                    let _ = SetClipboardData(fmt_id, flag_mem);
                }
            }
            Ok(())
        })();
        let _ = CloseClipboard();
        result
    }
}

#[cfg(target_os = "macos")]
fn write_macos_concealed_clipboard(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};

    // Pass secret via stdin pipe (never argv) and mark concealed + transient on NSPasteboard.
    const JXA_SCRIPT: &str = r#"
ObjC.import('AppKit');
ObjC.import('Foundation');
const data = $.NSFileHandle.fileHandleWithStandardInput.readDataToEndOfFile;
const str = $.NSString.alloc.initWithDataEncoding(data, $.NSUTF8StringEncoding);
const pb = $.NSPasteboard.generalPasteboard;
pb.clearContents;
pb.setStringForType(str, 'public.utf8-plain-text');
pb.setDataForType($.NSData.data, 'org.nspasteboard.ConcealedType');
pb.setDataForType($.NSData.data, 'org.nspasteboard.TransientType');
"#;

    let mut child = Command::new("osascript")
        .args(["-l", "JavaScript", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;

    if let Some(stdin) = child.stdin.as_mut() {
        stdin
            .write_all(text.as_bytes())
            .map_err(|e| e.to_string())?;
    }
    let output = child.wait_with_output().map_err(|e| e.to_string())?;
    if !output.status.success() {
        return Err(String::from_utf8_lossy(&output.stderr).to_string());
    }
    Ok(())
}
