//! Démarrage avec Windows, mode de secours, icône près de l'horloge.
use std::path::Path;
use windows::Win32::Foundation::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::*;

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// Une copie d'essai a sa propre valeur : elle ne touche jamais à celle de la vraie app.
fn value(test: bool) -> PCWSTR { if test { w!("OrbitWeaveEssai") } else { w!("OrbitWeave") } }
fn exe() -> String { std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default() }
/// Seulement si Windows lance bien cette copie-ci.
pub fn starts_with_windows(test: bool) -> bool {
    let mut b = [0u16; 1024];
    let mut n = size_of_val(&b) as u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, value(test), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)) }.is_ok();
    ok && String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]).trim().trim_matches('"').eq_ignore_ascii_case(&exe())
}
pub fn start_with_windows(test: bool, on: bool) -> Result<()> {
    unsafe {
        if !on {
            let e = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, value(test));
            return if e == ERROR_FILE_NOT_FOUND { Ok(()) } else { e.ok() };
        }
        let command = HSTRING::from(format!("\"{}\"", exe()));
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, value(test), REG_SZ.0, Some(command.as_ptr().cast()), (command.len() as u32 + 1) * 2).ok()
    }
}

/// Trois démarrages inachevés de suite : le profil est peut-être en cause, on part de l'interface d'origine.
pub fn starting(dir: &Path) -> bool {
    let f = dir.join("ui").join("pending-starts.txt");
    let n: u32 = std::fs::read_to_string(&f).ok().and_then(|t| t.trim().parse().ok()).unwrap_or(0);
    // Ce compteur n'est qu'une aide : il ne doit jamais empêcher la roue de démarrer.
    let _ = std::fs::create_dir_all(dir.join("ui"));
    let _ = std::fs::write(&f, (n + 1).to_string());
    n >= 3
}
pub fn started(dir: &Path) { let _ = std::fs::remove_file(dir.join("ui").join("pending-starts.txt")); }

pub const M_TRAY: u32 = WM_APP + 40;
fn tray(h: HWND) -> NOTIFYICONDATAW {
    let mut d = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: h, uID: 1, uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP, uCallbackMessage: M_TRAY, ..Default::default() };
    for (a, b) in d.szTip.iter_mut().zip("OrbitWeave".encode_utf16()) { *a = b }
    d
}
pub fn show_tray(h: HWND) {
    unsafe {
        let mut d = tray(h);
        let (w, t) = (GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON));
        if let Ok(i) = LoadImageW(GetModuleHandleW(None).ok().map(Into::into), PCWSTR(1 as _), IMAGE_ICON, w, t, LR_SHARED) { d.hIcon = HICON(i.0) }
        let _ = Shell_NotifyIconW(NIM_ADD, &d);
    }
}
pub fn hide_tray(h: HWND) { unsafe { let _ = Shell_NotifyIconW(NIM_DELETE, &tray(h)); } }
/// Menu de l'icône ; vrai si « Quitter » est choisi.
pub fn tray_menu(h: HWND) -> bool {
    unsafe {
        let Ok(m) = CreatePopupMenu() else { return false };
        let _ = AppendMenuW(m, MF_STRING, 1, w!("Quitter OrbitWeave"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sans cela, le menu resterait ouvert après un clic ailleurs.
        let _ = SetForegroundWindow(h);
        let r = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
        r.0 == 1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn three_unfinished_starts_lead_to_safe_mode() {
        let d = std::env::temp_dir().join(format!("orbit-secours-{}", std::process::id()));
        assert_eq!([(); 4].map(|_| starting(&d)), [false, false, false, true]);
        started(&d);
        assert!(!starting(&d));
        let _ = std::fs::remove_dir_all(&d);
    }
}
