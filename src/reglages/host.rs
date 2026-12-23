//! Ce que le moteur ne fait pas : place de la fenêtre, touche brute, choix d'un fichier.
use rust_glass::context::Waker;
use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use rust_glass::winit::window::Window;
use std::sync::{Mutex, OnceLock, atomic::{AtomicBool, Ordering::Relaxed}};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::{Common::COMDLG_FILTERSPEC, *};
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::w;

static CAPTURE: AtomicBool = AtomicBool::new(false);
static PRESSED: Mutex<Option<(u32, [bool; 4])>> = Mutex::new(None);
static WAKER: OnceLock<Waker> = OnceLock::new();

pub fn handle(w: &Window) -> isize { match w.window_handle().map(|h| h.as_raw()) { Ok(RawWindowHandle::Win32(r)) => r.hwnd.get(), _ => 0 } }
pub fn set_waker(w: Option<Waker>) { if let Some(w) = w { let _ = WAKER.set(w); } }
/// Toujours sur l'écran principal : près de l'horloge pour la petite fenêtre, sinon tout le bord droit.
pub fn prepare(w: &Window, small: bool) -> isize {
    let h = HWND(handle(w) as _);
    unsafe {
        let _ = SetWindowSubclass(h, Some(keys), 2, 0);
        w.set_resizable(false);
        if small {
            SetWindowLongPtrW(h, GWL_EXSTYLE, (GetWindowLongPtrW(h, GWL_EXSTYLE) & !(WS_EX_APPWINDOW.0 as isize)) | WS_EX_TOOLWINDOW.0 as isize);
            let (work, mut r) = (work(), RECT::default());
            let _ = GetWindowRect(h, &mut r);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), (work.right - (r.right - r.left) - 12).max(work.left), (work.bottom - (r.bottom - r.top) - 12).max(work.top), 0, 0, SWP_NOSIZE | SWP_NOACTIVATE | SWP_FRAMECHANGED);
        } else { DOCKED.store(true, Relaxed); dock(h) }
    }
    h.0 as isize
}
static DOCKED: AtomicBool = AtomicBool::new(false);
fn work() -> RECT { let mut r = RECT::default(); unsafe { let _ = SystemParametersInfoW(SPI_GETWORKAREA, 0, Some((&raw mut r).cast()), Default::default()); } r }
/// Colle le panneau au bord droit, sur toute la hauteur libre au-dessus de la barre des tâches.
fn dock(h: HWND) {
    unsafe {
        let r = work();
        let w = ((super::orbit::WIDTH * GetDpiForWindow(h).max(96) as f32 / 96.).round() as i32).min(r.right - r.left);
        let _ = SetWindowPos(h, None, r.right - w, r.top, w, r.bottom - r.top, SWP_NOACTIVATE | SWP_NOZORDER);
    }
}
pub fn capture(on: bool) { *PRESSED.lock().unwrap() = None; CAPTURE.store(on, Relaxed) }
/// Touche appuyée pendant la capture, avec Ctrl, Alt, Maj et Win.
pub fn pressed() -> Option<(u32, [bool; 4])> { PRESSED.lock().unwrap().take() }

unsafe extern "system" fn keys(h: HWND, m: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
    unsafe {
        if m == WM_NCDESTROY { let _ = RemoveWindowSubclass(h, Some(keys), id); }
        // Barre des tâches déplacée ou résolution changée.
        if DOCKED.load(Relaxed) && (m == WM_DISPLAYCHANGE || m == WM_SETTINGCHANGE && wp.0 as u32 == SPI_SETWORKAREA.0) { dock(h) }
        if CAPTURE.load(Relaxed) && (matches!(m, WM_KEYDOWN | WM_SYSKEYDOWN) || m == WM_KEYUP && wp.0 as u16 == VK_SNAPSHOT.0) {
            // État au moment de l'appui : une combinaison tapée vite est déjà relâchée.
            let on = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0;
            *PRESSED.lock().unwrap() = Some((wp.0 as u32, [on(VK_CONTROL), on(VK_MENU), on(VK_SHIFT), on(VK_LWIN) || on(VK_RWIN)]));
            if let Some(w) = WAKER.get() { w.wake() }
            return LRESULT(0);
        }
        DefSubclassProc(h, m, wp, lp)
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Want { File, Folder, Images, Backup }
/// Rien si l'utilisateur annule. Bloquant : à appeler sur un fil à part.
pub fn choose(owner: isize, want: Want) -> Vec<String> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let run = || -> windows::core::Result<Vec<String>> {
            let d: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
            // Un raccourci choisi reste un raccourci : il porte ses options et son icône.
            d.SetOptions(d.GetOptions()? | FOS_NODEREFERENCELINKS | FOS_FORCEFILESYSTEM | match want { Want::Folder => FOS_PICKFOLDERS, Want::File | Want::Backup => FOS_FILEMUSTEXIST, Want::Images => FOS_FILEMUSTEXIST | FOS_ALLOWMULTISELECT })?;
            if want == Want::Images { d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Images"), pszSpec: w!("*.png;*.jpg;*.jpeg;*.ico;*.bmp;*.gif") }])? }
            if want == Want::Backup { d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Sauvegarde OrbitWeave"), pszSpec: w!("*.orbitweave") }, COMDLG_FILTERSPEC { pszName: w!("Tous les fichiers"), pszSpec: w!("*.*") }])? }
            d.Show(Some(HWND(owner as _)))?;
            let l = d.GetResults()?;
            (0..l.GetCount()?).map(|i| path_of(&l.GetItemAt(i)?)).collect()
        };
        let r = run().unwrap_or_default();
        if com { CoUninitialize() }
        r
    }
}
/// Où enregistrer, avec un nom proposé. Bloquant.
pub fn save_as(owner: isize, name: &str) -> Option<String> {
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let run = || -> windows::core::Result<String> {
            let d: IFileSaveDialog = CoCreateInstance(&FileSaveDialog, None, CLSCTX_INPROC_SERVER)?;
            d.SetOptions(d.GetOptions()? | FOS_FORCEFILESYSTEM | FOS_OVERWRITEPROMPT)?;
            d.SetFileTypes(&[COMDLG_FILTERSPEC { pszName: w!("Sauvegarde OrbitWeave"), pszSpec: w!("*.orbitweave") }])?;
            d.SetDefaultExtension(w!("orbitweave"))?;
            d.SetFileName(&windows::core::HSTRING::from(name))?;
            d.Show(Some(HWND(owner as _)))?;
            path_of(&d.GetResult()?)
        };
        let r = run().ok();
        if com { CoUninitialize() }
        r
    }
}
unsafe fn path_of(i: &IShellItem) -> windows::core::Result<String> {
    unsafe {
        let p = i.GetDisplayName(SIGDN_FILESYSPATH)?;
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0.cast()));
        Ok(s)
    }
}
