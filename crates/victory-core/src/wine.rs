//! Whether this process runs under Wine (Proton on Linux, e.g. CachyOS).
//!
//! Wine's `ntdll.dll` exports `wine_get_version`; Windows' does not. A few
//! defaults differ there: Authenticode checks (`WinVerifyTrust`) usually
//! cannot build NVIDIA's certificate chain, and some newer D3D12 entry points
//! are not served by vkd3d-proton. `VICTORY_WINE=0/1` overrides the detection.

use std::sync::OnceLock;

/// Wine's version (`"10.0"`, or `"?"` when forced by `VICTORY_WINE=1`) when
/// running under Wine / Proton; `None` on Windows.
pub fn version() -> Option<&'static str> {
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    VERSION
        .get_or_init(|| match std::env::var("VICTORY_WINE").ok().as_deref().map(str::trim) {
            Some("0") => None,
            Some("1") => Some(detect().unwrap_or_else(|| "?".to_owned())),
            _ => detect(),
        })
        .as_deref()
}

/// Whether running under Wine / Proton.
pub fn active() -> bool {
    version().is_some()
}

#[cfg(windows)]
fn detect() -> Option<String> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let name: Vec<u16> = "ntdll.dll".encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name; ntdll is always loaded.
    let ntdll = unsafe { GetModuleHandleW(name.as_ptr()) };
    if ntdll.is_null() {
        return None;
    }
    // SAFETY: a loaded module and a NUL-terminated name.
    let f = unsafe { GetProcAddress(ntdll, c"wine_get_version".as_ptr().cast()) }?;
    // SAFETY: Wine's `const char *wine_get_version(void)`.
    let get: unsafe extern "C" fn() -> *const std::ffi::c_char = unsafe { std::mem::transmute(f) };
    // SAFETY: Wine returns a static NUL-terminated string.
    let text = unsafe { get() };
    if text.is_null() {
        return Some("?".to_owned());
    }
    // SAFETY: as above.
    Some(unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned())
}

#[cfg(not(windows))]
fn detect() -> Option<String> {
    None
}

#[cfg(test)]
mod tests {
    #[test]
    fn not_wine_on_a_plain_host() {
        // The test runner is not under Wine (CI: Windows or Linux), unless forced.
        if std::env::var_os("VICTORY_WINE").is_none() && cfg!(not(windows)) {
            assert!(!super::active());
        }
    }
}
