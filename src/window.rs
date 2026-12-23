//! Fenêtre de la roue : messages de Windows, souris, raccourci, affichage.
use crate::bundle;
use crate::data::{self, Action, Profile, Pt, Settings};
use crate::drag::{self, Drag, Zone};
use crate::edit::{self, Op, Session};
use crate::icons::{self, Icon, Icons};
use crate::layout::{Mods, R};
use crate::link::{Ask, Page, State};
use crate::system;
use crate::update::{self, Update};
use crate::render::{Gpu, Surface, measure, toast_size, undo_button};
use crate::run;
use crate::wheel::{Command, Ease, Effect, Val, Wheel};
use std::collections::{HashMap, VecDeque};
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command as Process, Stdio};
use std::rc::Rc;
use std::sync::{Mutex, mpsc};
use std::sync::atomic::{AtomicU32, AtomicBool, AtomicIsize, Ordering::SeqCst};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::{Com::*, LibraryLoader::GetModuleHandleW, SystemInformation::*, Threading::*, Variant::VARIANT};
use windows::Win32::UI::{Accessibility::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*};
use windows::core::*;

const CLASS: PCWSTR = w!("OrbitWeaveRoue");
const TOAST: PCWSTR = w!("OrbitWeaveNotification");
/// Le crochet demande de laisser passer (1) ou de recevoir (0) les clics.
const M_THROUGH: u32 = WM_APP + 1;
const WM_MOUSELEAVE: u32 = 0x02A3;

enum Event {
    Move(i32, i32), Down(i32, i32), Up(i32, i32), Right(i32, i32), Leave, Cancel, Escape, Hotkey, Inactive,
    Relayout, Lost, Icon(String, Option<Icon>), Failed(String, String), Double(i32, i32), Collapse, ToastClick(i32, i32),
    /// Touche, avec Ctrl et Maj tels qu'ils étaient à cet instant.
    Key(u32, Mods), End,
    /// Demande des réglages, puis fin de leur fenêtre. Le numéro écarte les messages d'une fenêtre déjà remplacée.
    Ask(u32, Ask), Gone(u32),
    Drag(Drag),
    /// Clic sur l'icône près de l'horloge, à droite ou à gauche ; retour de l'Explorateur.
    Tray(bool), TrayLost,
    Update(Update), UpdateFailed(String),
}
/// Les messages de Windows ne font que déposer un événement ici ; la boucle les traite hors de tout rappel.
static EVENTS: Mutex<VecDeque<Event>> = Mutex::new(VecDeque::new());
static TASKBAR: AtomicU32 = AtomicU32::new(0);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
static THROUGH: AtomicBool = AtomicBool::new(true);
static HELD: AtomicBool = AtomicBool::new(false);
static SHOWN: AtomicBool = AtomicBool::new(false);
/// Dernière position vue par le crochet. GetCursorPos est en retard d'un déplacement quand le crochet nous appelle.
static MOUSE: Mutex<POINT> = Mutex::new(POINT { x: i32::MIN, y: 0 });
/// Zones cliquables, en pixels de l'écran.
static ZONES: Mutex<Vec<(R, bool)>> = Mutex::new(Vec::new());

/// Bouton enfoncé hors de la roue, et glisser en cours à lui montrer : même son vide doit alors être une cible.
static AWAY: Mutex<Option<POINT>> = Mutex::new(None);
static CATCH: AtomicBool = AtomicBool::new(false);

fn window() -> HWND { HWND(WINDOW.load(SeqCst) as _) }
fn mouse() -> POINT { *MOUSE.lock().unwrap() }
fn push(e: Event) { EVENTS.lock().unwrap().push_back(e) }
/// Depuis un autre fil : dépose puis réveille la boucle.
fn post(e: Event) { push(e); unsafe { let _ = PostMessageW(Some(window()), WM_NULL, WPARAM(0), LPARAM(0)); } }
fn on_wheel(x: i32, y: i32) -> bool {
    let (x, y) = (x as f64 + 0.5, y as f64 + 0.5);
    ZONES.lock().unwrap().iter().any(|(r, round)| if *round {
        let c = r.center();
        ((x - c.x) / (r.w() / 2.)).hypot((y - c.y) / (r.h() / 2.)) <= 1.
    } else { r.has(x, y) })
}
fn set_through(h: HWND, on: bool) {
    if THROUGH.load(SeqCst) == on { return }
    unsafe {
        let (s, t) = (GetWindowLongPtrW(h, GWL_EXSTYLE), WS_EX_TRANSPARENT.0 as isize);
        SetWindowLongPtrW(h, GWL_EXSTYLE, if on { s | t } else { s & !t });
    }
    // Seulement maintenant : le crochet lit cette valeur avant de laisser partir un clic.
    THROUGH.store(on, SeqCst);
    if on { push(Event::Leave) }
}
/// Windows ne redonne pas le déplacement qui vient de rendre la fenêtre cliquable : sans ceci,
/// une souris qui s'arrête juste en arrivant sur un élément ne le survolerait pas.
/// Le crochet suit la souris partout : rien si une autre fenêtre est devant la roue à cet endroit.
fn push_move(h: HWND, mut p: POINT) {
    if unsafe { WindowFromPoint(p) } != h { return }
    // Sans cette demande, une fenêtre venue devant une souris arrêtée laisserait la branche ouverte dessous.
    watch_leave(h);
    unsafe { let _ = ScreenToClient(h, &mut p); }
    push(Event::Move(p.x, p.y));
}
/// Windows préviendra quand la souris ne sera plus sur la roue.
fn watch_leave(h: HWND) {
    let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: h, dwHoverTime: 0 };
    unsafe { let _ = TrackMouseEvent(&mut t); }
}

unsafe extern "system" fn procedure(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let (x, y) = (lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32);
    unsafe {
        match m {
            M_THROUGH => {
                set_through(h, wp.0 != 0);
                if wp.0 == 0 { push_move(h, POINT { x, y }) }
            }
            system::M_TRAY => match lp.0 as u32 & 0xffff { WM_LBUTTONUP => push(Event::Tray(false)), WM_RBUTTONUP => push(Event::Tray(true)), _ => {} },
            _ if m != 0 && m == TASKBAR.load(SeqCst) => push(Event::TrayLost),
            WM_NCHITTEST => {
                if HELD.load(SeqCst) || CATCH.load(SeqCst) || on_wheel(x, y) { return LRESULT(HTCLIENT as isize) }
                // HTTRANSPARENT seul ferait redemander Windows en boucle, souris immobile : la fenêtre se retire.
                let p = mouse(); // La question peut porter sur une position déjà quittée.
                if !on_wheel(p.x, p.y) { set_through(h, true) }
                return LRESULT(HTTRANSPARENT as isize);
            }
            WM_MOUSEMOVE => {
                watch_leave(h);
                push(Event::Move(x, y));
            }
            WM_MOUSELEAVE => if !HELD.load(SeqCst) { push(Event::Leave) },
            WM_LBUTTONDOWN => { HELD.store(true, SeqCst); SetCapture(h); push(Event::Down(x, y)) }
            WM_LBUTTONUP => { push(Event::Up(x, y)); let _ = ReleaseCapture(); }
            WM_CAPTURECHANGED => { HELD.store(false, SeqCst); push(Event::Cancel) }
            WM_RBUTTONUP => push(Event::Right(x, y)),
            WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
            WM_KEYDOWN if wp.0 == VK_ESCAPE.0 as usize => push(Event::Escape),
            WM_KEYDOWN | WM_SYSKEYDOWN => { let on = |k: VIRTUAL_KEY| GetKeyState(k.0 as i32) < 0; push(Event::Key(wp.0 as u32, Mods { shift: on(VK_SHIFT), ctrl: on(VK_CONTROL), alt: on(VK_MENU) })); if m == WM_SYSKEYDOWN { return DefWindowProcW(h, m, wp, lp) } }
            WM_HOTKEY => push(Event::Hotkey),
            WM_ACTIVATE => if wp.0 & 0xffff == 0 { push(Event::Inactive) },
            WM_DISPLAYCHANGE | WM_DPICHANGED => push(Event::Relayout),
            WM_SETTINGCHANGE if wp.0 == SPI_SETWORKAREA.0 as usize => push(Event::Relayout),
            // L'Explorateur emporte la roue s'il redémarre : la boucle la recrée.
            WM_DESTROY => push(Event::Lost),
            WM_CLOSE => {}
            WM_ENDSESSION if wp.0 != 0 => push(Event::End),
            _ => return DefWindowProcW(h, m, wp, lp),
        }
    }
    LRESULT(0)
}
unsafe extern "system" fn toast_procedure(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match m {
        WM_LBUTTONUP => { push(Event::ToastClick(lp.0 as i16 as i32, (lp.0 >> 16) as i16 as i32)); LRESULT(0) }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => unsafe { DefWindowProcW(h, m, wp, lp) },
    }
}

/// Deux appuis proches dans le temps et sur place, avec les seuils de Windows.
#[derive(Default)]
struct DoubleClick { last: Option<(u32, i32, i32)> }
impl DoubleClick {
    fn press(&mut self, time: u32, x: i32, y: i32, (delay, dx, dy): (u32, i32, i32)) -> bool {
        let double = self.last.is_some_and(|(t, a, b)| time.wrapping_sub(t) <= delay && (x - a).abs() <= dx / 2 && (y - b).abs() <= dy / 2);
        self.last = (!double).then_some((time, x, y));
        double
    }
}
static DOUBLE: Mutex<DoubleClick> = Mutex::new(DoubleClick { last: None });

/// Crochet souris, sur son propre fil : il ne fait que comparer la position aux zones.
unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    unsafe {
        let i = &*(lp.0 as *const MSLLHOOKSTRUCT);
        if code >= 0 { *MOUSE.lock().unwrap() = i.pt }
        if code >= 0 { watch_drag(wp.0 as u32, i.pt) }
        if code >= 0 && SHOWN.load(SeqCst) {
            let over = CATCH.load(SeqCst) || on_wheel(i.pt.x, i.pt.y);
            // Dès le déplacement : basculer pendant le clic ferait perdre le clic.
            if !HELD.load(SeqCst) && over == THROUGH.load(SeqCst) {
                SendMessageTimeoutW(window(), M_THROUGH, WPARAM(!over as usize), LPARAM(((i.pt.y as u16 as u32) << 16 | i.pt.x as u16 as u32) as isize), SMTO_ABORTIFHUNG, 30, None);
            }
            if wp.0 as u32 == WM_LBUTTONDOWN {
                let limits = (GetDoubleClickTime(), GetSystemMetrics(SM_CXDOUBLECLK), GetSystemMetrics(SM_CYDOUBLECLK));
                if DOUBLE.lock().unwrap().press(i.time, i.pt.x, i.pt.y, limits) && !over { post(Event::Double(i.pt.x, i.pt.y)) }
            }
        }
        CallNextHookEx(None, code, wp, lp)
    }
}
fn watch_drag(m: u32, p: POINT) {
    let mut away = AWAY.lock().unwrap();
    match m {
        WM_LBUTTONDOWN => *away = (!on_wheel(p.x, p.y) || !SHOWN.load(SeqCst)).then_some(p),
        // Un dépôt arrive juste après : c'est lui qui rend le vide.
        WM_LBUTTONUP => { *away = None; if !drag::OVER.load(SeqCst) { CATCH.store(false, SeqCst) } }
        _ => if let Some(a) = *away && ((p.x - a.x).abs() > 8 || (p.y - a.y).abs() > 8) { CATCH.store(true, SeqCst) },
    }
}
fn start_hook() {
    std::thread::spawn(|| unsafe {
        let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_HIGHEST);
        let Ok(h) = SetWindowsHookExW(WH_MOUSE_LL, Some(hook), GetModuleHandleW(None).ok().map(Into::into), 0) else { return };
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {}
        let _ = UnhookWindowsHookEx(h);
    });
}

fn class_of(h: HWND) -> String {
    let mut b = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut b) };
    String::from_utf16_lossy(&b[..n as usize])
}
fn is_desktop(h: HWND) -> bool { matches!(class_of(unsafe { GetAncestor(h, GA_ROOT) }).as_str(), "Progman" | "WorkerW") }
/// Le bureau, là où il n'y a pas d'icône. Peut attendre l'Explorateur : à appeler hors du fil de la roue.
fn empty_desktop(x: i32, y: i32) -> bool {
    unsafe {
        let p = POINT { x, y };
        let h = WindowFromPoint(p);
        if !is_desktop(h) { return false }
        if class_of(h) != "SysListView32" { return true }
        let (mut a, mut child) = (None, VARIANT::default());
        if AccessibleObjectFromPoint(p, &mut a, &mut child).is_err() { return false }
        a.and_then(|a| a.get_accRole(&child).ok()).and_then(|r| i32::try_from(&r).ok()) != Some(ROLE_SYSTEM_LISTITEM as i32)
    }
}

/// Nom de touche enregistré par l'ancienne app → code de Windows.
pub fn key_code(name: &str) -> Option<u32> {
    let b = name.as_bytes();
    let num = |p: &str| name.strip_prefix(p).and_then(|n| n.parse::<u32>().ok());
    Some(match name {
        _ if b.len() == 1 && b[0].is_ascii_uppercase() => b[0] as u32,
        _ if b.len() == 2 && b[0] == b'D' && b[1].is_ascii_digit() => b[1] as u32,
        "Apps" => 0x5D, "Space" => 0x20, "Tab" => 0x09, "Return" | "Enter" => 0x0D, "Escape" => 0x1B, "Back" => 0x08,
        "Pause" => 0x13, "Capital" | "CapsLock" => 0x14, "Prior" | "PageUp" => 0x21, "Next" | "PageDown" => 0x22, "End" => 0x23, "Home" => 0x24,
        "Left" => 0x25, "Up" => 0x26, "Right" => 0x27, "Down" => 0x28, "Snapshot" | "PrintScreen" => 0x2C, "Insert" => 0x2D, "Delete" => 0x2E,
        "LWin" => 0x5B, "RWin" => 0x5C, "Multiply" => 0x6A, "Add" => 0x6B, "Subtract" => 0x6D, "Decimal" => 0x6E, "Divide" => 0x6F,
        "NumLock" => 0x90, "Scroll" => 0x91, "Oem1" | "OemSemicolon" => 0xBA, "OemPlus" => 0xBB, "OemComma" => 0xBC, "OemMinus" => 0xBD, "OemPeriod" => 0xBE,
        "Oem2" | "OemQuestion" => 0xBF, "Oem3" | "OemTilde" => 0xC0, "Oem4" | "OemOpenBrackets" => 0xDB, "Oem5" | "OemPipe" => 0xDC,
        "Oem6" | "OemCloseBrackets" => 0xDD, "Oem7" | "OemQuotes" => 0xDE, "Oem8" => 0xDF, "Oem102" | "OemBackslash" => 0xE2,
        "BrowserBack" => 0xA6, "BrowserForward" => 0xA7, "BrowserHome" => 0xAC, "VolumeMute" => 0xAD, "VolumeDown" => 0xAE, "VolumeUp" => 0xAF,
        "MediaNextTrack" => 0xB0, "MediaPreviousTrack" => 0xB1, "MediaStop" => 0xB2, "MediaPlayPause" => 0xB3,
        _ => match (num("NumPad"), num("F")) { (Some(n @ 0..=9), _) => 0x60 + n, (_, Some(n @ 1..=24)) => 0x6F + n, _ => return None },
    })
}

const KEYS: [&str; 58] = ["Apps", "Space", "Tab", "Return", "Escape", "Back", "Pause", "Capital", "PageUp", "Next", "End", "Home", "Left", "Up", "Right", "Down", "Snapshot", "Insert", "Delete",
    "Multiply", "Add", "Subtract", "Decimal", "Divide", "NumLock", "Scroll", "Oem1", "OemPlus", "OemComma", "OemMinus", "OemPeriod", "OemQuestion", "Oem3", "OemOpenBrackets", "Oem5", "Oem6", "OemQuotes",
    "Oem8", "OemBackslash", "BrowserBack", "BrowserForward", "BrowserHome", "VolumeMute", "VolumeDown", "VolumeUp", "MediaNextTrack", "MediaPreviousTrack", "MediaStop", "MediaPlayPause",
    "D0", "D1", "D2", "D3", "D4", "D5", "D6", "D7", "D8"];
/// Code de Windows → nom enregistré, lisible aussi par l'ancienne app.
pub fn key_name(code: u32) -> Option<String> {
    let made = (b'A'..=b'Z').map(|c| (c as char).to_string()).chain(["D9".into()]).chain((1..=24).map(|n| format!("F{n}"))).chain((0..=9).map(|n| format!("NumPad{n}")));
    KEYS.iter().map(|k| k.to_string()).chain(made).find(|n| key_code(n) == Some(code))
}
/// Raccourci tel qu'on le lit : « Ctrl + Alt + W ».
pub fn hotkey_text(s: &Settings) -> String {
    let k = s.key.as_str();
    let key = match k {
        "Apps" => "Touche Menu", "Space" => "Espace", "Return" | "Enter" => "Entrée", "Back" => "Retour arrière", "Delete" => "Suppr", "Insert" => "Inser", "Escape" => "Échap",
        "Left" => "←", "Right" => "→", "Up" => "↑", "Down" => "↓", "Prior" | "PageUp" => "Page préc.", "Next" | "PageDown" => "Page suiv.", "Home" => "Début", "End" => "Fin",
        "Snapshot" => "Impr. écran", "Capital" => "Verr. Maj", "OemComma" => ",", "OemPeriod" => ";", "OemPlus" => "=", "OemMinus" => "-", _ => k,
    };
    let key = if k.len() == 2 && k.starts_with('D') { k[1..].to_string() } else if let Some(n) = k.strip_prefix("NumPad") { format!("Pavé {n}") } else { key.to_string() };
    [(s.control, "Ctrl"), (s.alt, "Alt"), (s.shift, "Maj"), (s.win, "Win")].iter().filter(|m| m.0).map(|m| m.1.to_string()).chain([key]).collect::<Vec<_>>().join(" + ")
}
/// Touche seule qui sert à écrire : elle ne s'écrira plus ailleurs.
pub fn blocks_typing(s: &Settings) -> bool {
    let k = s.key.as_str();
    let function = k.strip_prefix('F').is_some_and(|n| n.parse::<u32>().is_ok());
    !s.control && !s.alt && !s.win && !function && !["Pause", "Scroll", "Snapshot", "Apps"].contains(&k) && !["Media", "Browser", "Volume"].iter().any(|p| k.starts_with(p))
}

/// Écran principal : zone de travail en pixels, taille complète et pixels par point.
fn screen() -> (RECT, RECT, f64) {
    unsafe {
        let m = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut i = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(m, &mut i);
        let (mut dx, mut dy) = (96, 96);
        let _ = GetDpiForMonitor(m, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        (i.rcWork, i.rcMonitor, dx.max(48) as f64 / 96.)
    }
}
fn points(r: &RECT, dpi: f64) -> R { R { l: r.left as f64 / dpi, t: r.top as f64 / dpi, r: r.right as f64 / dpi, b: r.bottom as f64 / dpi } }

struct Toast { hwnd: HWND, surface: Surface, title: String, message: String, size: (f32, f32), opacity: Val, until: f64, dirty: bool, undo: bool }
impl Drop for Toast { fn drop(&mut self) { unsafe { let _ = DestroyWindow(self.hwnd); } } }

/// Fenêtre de réglages, dans son propre programme. La fermer ferme son entrée, ce qui l'arrête.
struct Panel { small: bool, number: u32, hwnd: isize, send: mpsc::Sender<String> }

pub struct App {
    dir: PathBuf,
    session: Session,
    /// Prochain enregistrement, et réglages modifiés depuis le dernier.
    save_at: Option<f64>,
    settings_dirty: bool,
    panel: Option<Panel>,
    panels: u32,
    /// Bouton ou section montré dans les réglages.
    picked: Option<String>,
    page: Option<Page>,
    error: Option<String>,
    hotkey_taken: bool,
    /// Copie d'essai : rien n'est écrit chez Windows sous le vrai nom, rien n'est demandé à Internet pour les mises à jour.
    test: bool,
    /// Numéro que l'on fait semblant d'avoir, pour essayer la mise à jour.
    version: update::Version,
    update: Update,
    update_at: Option<f64>,
    done: Option<String>,
    /// Fermeture de la petite fenêtre : le clic sur l'icône qui l'a fermée ne doit pas la rouvrir.
    gone_at: f64,
    /// Démarrage réussi après quelques secondes.
    started_at: Option<f64>,
    profile_name: String,
    /// Ce qui a servi à charger chaque icône.
    icon_keys: HashMap<String, String>,
    start: Instant,
    wheel: Wheel,
    icons: Icons,
    surface: Surface,
    gpu: Rc<Gpu>,
    dpi: f64,
    work: RECT,
    visible: bool,
    /// Devant les autres fenêtres (raccourci), sinon posée sur le bureau.
    raised: bool,
    hiding: Option<f64>,
    close_branch: Option<f64>,
    next_live: f64,
    cpu: Option<(u64, u64)>,
    toast: Option<Toast>,
    dirty: bool,
    shape: u64,
    /// Intervalles entre images, si la mesure est demandée.
    frames: Option<(PathBuf, Vec<f64>, f64)>,
}

fn create_window(work: &RECT) -> Result<HWND> {
    unsafe {
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TRANSPARENT;
        // Propriété du bureau : « Afficher le bureau » ne la masque pas.
        let desktop = FindWindowW(w!("Progman"), None).ok();
        let h = CreateWindowExW(ex, CLASS, w!("OrbitWeave"), WS_POPUP, work.left, work.top, work.right - work.left, work.bottom - work.top, desktop, None, Some(GetModuleHandleW(None)?.into()), None)?;
        SetLayeredWindowAttributes(h, COLORREF(0), 255, LWA_ALPHA)?;
        THROUGH.store(true, SeqCst);
        HELD.store(false, SeqCst);
        WINDOW.store(h.0 as isize, SeqCst);
        Ok(h)
    }
}
fn build(work: &RECT) -> Result<(Rc<Gpu>, Surface)> {
    let h = create_window(work)?;
    let gpu = Gpu::new()?;
    let s = Surface::new(gpu.clone(), h, (work.right - work.left) as u32, (work.bottom - work.top) as u32)?;
    Ok((gpu, s))
}
pub fn new_wheel(dir: &std::path::Path, gpu: &Rc<Gpu>) -> Wheel {
    let settings = Settings::load(dir);
    let profile = Profile::load(dir, &settings.interface_profile);
    let dw = gpu.dw.clone();
    Wheel::new(data::load_actions(dir), settings, profile, Box::new(move |s, z, b| measure(&dw, s, z, b)))
}

/// `test` : copie d'essai. `safe` : interface d'origine, demandée ou après trois démarrages ratés.
pub fn run(dir: PathBuf, frames: Option<PathBuf>, test: bool, safe: bool, pretend: Option<update::Version>) -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::Ole::OleInitialize(None);
        let instance = GetModuleHandleW(None)?.into();
        for (name, f) in [(CLASS, procedure as unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT), (TOAST, toast_procedure)] {
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(f), hInstance: instance, lpszClassName: name, hCursor: LoadCursorW(None, IDC_HAND)?, ..Default::default() });
        }
    }
    let (work, monitor, dpi) = screen();
    let (gpu, surface) = build(&work)?;
    let mut wheel = new_wheel(&dir, &gpu);
    let safe = system::starting(&dir) || safe;
    if safe { wheel.set_profile(Profile::default()) }
    wheel.arrange(points(&monitor, dpi), points(&work, dpi), monitor.right - monitor.left);
    let session = Session::new(dir.clone(), wheel.actions.clone(), wheel.profile.clone());
    let mut app = App {
        session, save_at: None, settings_dirty: false, panel: None, panels: 0, picked: None, page: None, error: None, hotkey_taken: false, test, version: pretend.unwrap_or_else(update::current), update: Update::Unknown,
        update_at: (!test || pretend.is_some()).then_some(8000.), done: None, gone_at: -1e9, started_at: Some(10000.), profile_name: wheel.profile.name.clone(), icon_keys: HashMap::new(),
        dir, start: Instant::now(), wheel, icons: Icons::new(), surface, gpu, dpi, work, visible: false, raised: false, hiding: None, close_branch: None,
        next_live: 0., cpu: None, toast: None, dirty: true, shape: u64::MAX, frames: frames.map(|p| (p, vec![], 0.)),
    };
    icons::set_cache(&app.dir);
    app.load_icons();
    app.register();
    accept_drops();
    TASKBAR.store(unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) }, SeqCst);
    system::show_tray(window());
    if safe { app.notify("Mode de secours".into(), "L'interface d'origine est utilisée. Ton profil n'a pas été modifié.".into(), false) }
    unsafe { let _ = GetCursorPos(&mut *MOUSE.lock().unwrap()); }
    start_hook();
    app.show(false);
    let r = app.pump();
    system::hide_tray(window());
    app.save();
    system::started(&app.dir);
    r
}
/// Images des boutons et des éléments libres.
pub fn icon_jobs(actions: &[Action], profile: &Profile, dir: &Path) -> Vec<(String, icons::Source)> {
    actions.iter().map(|a| (a.id.clone(), icons::source(a, dir)))
        .chain(profile.custom_elements.values().filter(|c| c.kind == "Image").map(|c| (c.id.clone(), icons::Source::Photo(dir.join(&c.content))))).collect()
}
fn accept_drops() {
    let target: windows::Win32::System::Ole::IDropTarget = drag::Target(|d| push(Event::Drag(d))).into();
    unsafe { let _ = windows::Win32::System::Ole::RegisterDragDrop(window(), &target); }
}
fn mods() -> Mods {
    let on = |k: VIRTUAL_KEY| unsafe { GetAsyncKeyState(k.0 as i32) } < 0;
    Mods { shift: on(VK_SHIFT), ctrl: on(VK_CONTROL), alt: on(VK_MENU) }
}

impl App {
    fn now(&self) -> f64 { self.start.elapsed().as_secs_f64() * 1000. }
    fn canvas(&self, x: i32, y: i32) -> Pt { self.wheel.view.to_canvas((x + self.work.left) as f64 / self.dpi, (y + self.work.top) as f64 / self.dpi) }
    /// Recharge seulement les icônes dont la source a changé.
    fn load_icons(&mut self) {
        let key = |a: &Action| format!("{}{:?}{:?}", a.use_symbol, a.icon_file, a.steps.iter().filter_map(|s| if let data::Step::Open { target, .. } = s { Some(target) } else { None }).next());
        let mut changed: Vec<Action> = vec![];
        for a in &self.wheel.actions { if self.icon_keys.insert(a.id.clone(), key(a)) != Some(key(a)) { changed.push(a.clone()) } }
        let mut free = Profile::default();
        for c in self.wheel.profile.custom_elements.values() { if self.icon_keys.insert(c.id.clone(), c.content.clone()).as_ref() != Some(&c.content) { free.custom_elements.insert(c.id.clone(), c.clone()); } }
        if changed.is_empty() && free.custom_elements.is_empty() { return }
        let dir = self.dir.clone();
        std::thread::spawn(move || icons::load(icon_jobs(&changed, &free, &dir), |id, i| post(Event::Icon(id, i))));
    }
    fn try_hotkey(&self) -> bool {
        let s = &self.wheel.settings;
        let mut m = MOD_NOREPEAT;
        for (on, k) in [(s.control, MOD_CONTROL), (s.alt, MOD_ALT), (s.shift, MOD_SHIFT), (s.win, MOD_WIN)] { if on { m |= k } }
        unsafe {
            let _ = UnregisterHotKey(Some(window()), 1);
            RegisterHotKey(Some(window()), 1, m, key_code(&s.key).unwrap_or(VK_SPACE.0 as u32)).is_ok()
        }
    }
    fn register(&mut self) {
        if !self.try_hotkey() { self.notify("Raccourci indisponible".into(), "Une autre application utilise déjà ce raccourci.".into(), false) }
    }

    // ----------------------------------------------------------------- données

    /// Après un changement de l'historique : la roue, le profil actif, les icônes, l'enregistrement et les réglages suivent.
    fn refresh(&mut self, refit: bool) {
        let t = self.now();
        let s = self.session.now.clone();
        self.wheel.set_history(self.session.can_undo(), self.session.can_redo());
        self.wheel.reload((*s.actions).clone(), (*s.profile).clone(), refit, t);
        if self.profile_name != s.profile.name { self.profile_name = s.profile.name.clone(); self.wheel.settings.interface_profile = s.profile.name.clone(); self.settings_dirty = true }
        self.dirty = true;
        if !refit { return }
        self.load_icons();
        self.save_at = Some(t + 400.);
        self.tell();
    }
    fn change(&mut self, actions: Option<Vec<Action>>, profile: Option<Profile>, gesture: Option<&str>, going: bool) {
        // Un ancien « Annuler » ne doit pas défaire autre chose que ce qu'il annonce.
        if let Some(n) = self.toast.as_mut().filter(|n| n.undo) { n.until = 0. }
        let created = self.session.change(actions, profile, gesture);
        self.refresh(!going);
        if let Some(name) = created { self.notify("Nouveau profil".into(), format!("Tes changements vont dans « {name} ». « Origine » reste intact."), false) }
    }
    fn op(&mut self, op: &Op, gesture: Option<&str>) -> std::result::Result<Option<String>, String> {
        let d = edit::apply(op, &self.session.now.actions)?;
        let profile = d.renamed.map(|(old, new)| { let mut p = (*self.session.now.profile).clone(); p.rename_section(&old, &new); p });
        if d.select.is_some() { self.picked = d.select.clone() }
        self.change(Some(d.actions), profile, gesture, false);
        if d.select.is_some() { let t = self.now(); self.wheel.select(d.select.clone(), t) }
        if let Some(what) = d.removed { self.notify("Supprimé".into(), what, true) }
        Ok(d.select)
    }
    fn step_history(&mut self, back: bool) {
        if if back { self.session.undo() } else { self.session.redo() } { self.refresh(true) }
    }
    /// En cas d'échec, tout reste à enregistrer et sera retenté au prochain changement.
    fn save(&mut self) {
        self.save_at = None;
        let mut r = if self.session.dirty() { self.session.save() } else { Ok(()) };
        if r.is_ok() && self.settings_dirty { r = self.wheel.settings.save(&self.dir); self.settings_dirty = r.is_err() }
        if let Err(e) = r { self.notify("Enregistrement impossible".into(), e.to_string(), false) }
    }
    fn set_settings(&mut self, s: Settings) {
        let old = std::mem::replace(&mut self.wheel.settings, s);
        self.wheel.settings.interface_profile = old.interface_profile.clone();
        let now = &self.wheel.settings;
        let keys = |s: &Settings| (s.control, s.alt, s.shift, s.win, s.key.clone());
        let (glass, rest) = (old.glass_opacity != now.glass_opacity, old.rest_opacity() != now.rest_opacity());
        if keys(&old) != keys(now) {
            self.hotkey_taken = !self.try_hotkey();
            if self.hotkey_taken {
                // Refusé par Windows : l'ancien raccourci reste.
                let s = &mut self.wheel.settings;
                (s.control, s.alt, s.shift, s.win, s.key) = keys(&old);
                self.try_hotkey();
            }
        }
        if glass { for e in &mut self.wheel.elts { e.body = None } }
        // Aperçu en direct de l'opacité au repos, puis retour normal au prochain survol.
        if rest && !self.wheel.editing() { let (t, o) = (self.now(), self.wheel.settings.rest_opacity()); self.wake_opacity(t, o) }
        (self.settings_dirty, self.save_at, self.dirty) = (true, Some(self.now() + 400.), true);
        self.tell();
    }

    // ----------------------------------------------------------------- fenêtre de réglages

    fn tell(&mut self) {
        let Some(p) = &self.panel else { return };
        let s = State {
            profiles: std::iter::once(data::ORIGIN.to_string()).chain(data::profile_names(&self.dir)).collect(), images: icons::library(&self.dir),
            settings: self.wheel.settings.clone(), actions: (*self.session.now.actions).clone(), profile: self.session.now.profile.name.clone(), undo: self.session.can_undo(), redo: self.session.can_redo(),
            startup: system::starts_with_windows(self.test), update: update::text(&self.update), newer: matches!(self.update, Update::Available(_)), done: self.done.take(),
            editing: self.wheel.editing(), selected: self.picked.clone(), page: self.page.take(), error: self.error.take(), hotkey_taken: self.hotkey_taken,
        };
        if let Ok(line) = serde_json::to_string(&s) { let _ = p.send.send(line); }
    }
    fn open_panel(&mut self, small: bool, page: Option<Page>) {
        self.page = page;
        if let Some(p) = self.panel.as_ref().filter(|p| p.small == small || small) {
            let h = HWND(p.hwnd as _);
            unsafe { if IsIconic(h).as_bool() { let _ = ShowWindow(h, SW_RESTORE); } let _ = SetForegroundWindow(h); }
            self.tell();
            return;
        }
        self.panel = None;
        self.panels += 1;
        let number = self.panels;
        let dir = self.dir.clone();
        // Sur leurs propres fils : lancer un programme prend 0,2 s, et une fenêtre bloquée ne doit jamais bloquer la roue.
        let (send, receive) = mpsc::channel::<String>();
        std::thread::spawn(move || {
            let start = || {
                let mut c = Process::new(std::env::current_exe()?.with_file_name("OrbitWeaveReglages.exe"));
                c.arg("--dossier").arg(&dir).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null());
                if small { c.arg("--petite"); }
                c.spawn()
            };
            match start() {
                Ok(mut child) => {
                    unsafe { let _ = AllowSetForegroundWindow(child.id()); }
                    let (mut input, output) = (child.stdin.take().unwrap(), child.stdout.take().unwrap());
                    std::thread::spawn(move || for l in receive { if writeln!(input, "{l}").and_then(|_| input.flush()).is_err() { break } });
                    for l in std::io::BufReader::new(output).lines().map_while(std::result::Result::ok) { if let Ok(a) = serde_json::from_str(&l) { post(Event::Ask(number, a)) } }
                    let _ = child.wait();
                }
                Err(_) => post(Event::Failed("Réglages introuvables".into(), "Le fichier « OrbitWeaveReglages.exe » manque à côté d'OrbitWeave.".into())),
            }
            post(Event::Gone(number));
        });
        self.panel = Some(Panel { small, number, hwnd: 0, send });
        self.tell();
    }
    fn ask(&mut self, a: Ask) {
        let t = self.now();
        match a {
            Ask::Hello(h) => { if let Some(p) = &mut self.panel { p.hwnd = h } self.under_panel() }
            Ask::Settings(s) => self.set_settings(s),
            Ask::Op(Op::Face(id, edit::Face::File(p)), g) if Path::new(&p).is_absolute() && icons::is_image(Path::new(&p)) => match icons::import(Path::new(&p), &self.dir) {
                // Copiée : le bouton garde son image même si l'original disparaît.
                Ok(p) => { let _ = self.op(&Op::Face(id, edit::Face::File(p)), g.as_deref()); }
                Err(e) => self.refuse(format!("Image impossible à copier : {e}")),
            },
            Ask::Op(op, g) => if let Err(e) = self.op(&op, g.as_deref()) { self.error = Some(e); self.tell() },
            Ask::Select(id) => { self.picked = Some(id.clone()); self.wheel.select(Some(id), t); self.dirty = true; self.tell() }
            Ask::AddImages(l) => {
                let bad: Vec<String> = l.iter().map(Path::new).filter(|p| icons::import(p, &self.dir).is_err()).filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into())).collect();
                if bad.is_empty() { self.tell() } else { self.refuse(format!("Impossible d'ajouter : {}", bad.join(", "))) }
            }
            Ask::DeleteImage(p) => {
                // Seulement une image de la bibliothèque, jamais un chemin quelconque.
                if !icons::library(&self.dir).iter().any(|i| *i == p) { return }
                let mut l = (*self.session.now.actions).clone();
                let used = l.iter_mut().filter(|a| a.icon_file.as_deref().is_some_and(|f| icons::same_file(f, &p))).map(|a| a.icon_file = None).count();
                if let Err(e) = std::fs::remove_file(self.dir.join(&p)) { return self.refuse(format!("Suppression impossible : {e}")) }
                if used > 0 { self.change(Some(l), None, None, false) } else { self.tell() }
            }
            Ask::Profile(n) => self.use_profile(&n),
            Ask::Startup(on) => match system::start_with_windows(self.test, on) { Ok(()) => self.tell(), Err(e) => self.refuse(format!("Réglage impossible : {}", e.message())) },
            Ask::Update => match self.update.clone() {
                Update::Available(r) if update::can_install() => {
                    self.update = Update::Downloading(r.clone());
                    self.tell();
                    std::thread::spawn(move || match update::install(&r) { Ok(()) => post(Event::End), Err(e) => post(Event::UpdateFailed(e)) });
                }
                Update::Checking | Update::Downloading(_) => {}
                _ => self.check_update(),
            },
            Ask::Export(p) => {
                let s = self.session.now.clone();
                match bundle::export(&s.actions, &s.profile, &self.wheel.settings, Path::new(&p)) { Ok(()) => { self.done = Some("Données exportées".into()); self.tell() } Err(e) => self.refuse(format!("Export impossible : {e}")) }
            }
            Ask::Import(p) => {
                if self.wheel.editing() { self.modify(false) }
                self.save();
                match bundle::import(&self.dir, Path::new(&p)) {
                    Err(e) => self.refuse(e),
                    Ok(_) => {
                        self.wheel.settings = Settings::load(&self.dir);
                        for e in &mut self.wheel.elts { e.body = None }
                        self.register();
                        self.session.restart(data::load_actions(&self.dir), Profile::load(&self.dir, &self.wheel.settings.interface_profile));
                        self.done = Some("Données importées, l'ancienne version est dans Sauvegardes".into());
                        self.refresh(true);
                    }
                }
            }
            Ask::CopyProfile(n) => {
                self.save();
                let p = if data::same(&n, &self.session.now.profile.name) { (*self.session.now.profile).clone() } else { Profile::load(&self.dir, &n) };
                let name = data::unique_name(&self.dir, if data::same(&n, data::ORIGIN) { "Mon interface" } else { &n });
                match (Profile { name: name.clone(), ..p }).save(&self.dir) { Ok(()) => self.use_profile(&name), Err(e) => self.refuse(format!("Copie impossible : {e}")) }
            }
            Ask::RenameProfile(old, new) => {
                let new = data::clean_name(&new);
                let taken = data::same(&new, data::ORIGIN) || !data::same(&old, &new) && data::profile_names(&self.dir).iter().any(|n| data::same(n, &new));
                if taken { return self.refuse(format!("Un profil « {new} » existe déjà.")) }
                if data::same(&old, data::ORIGIN) { return }
                self.save();
                let active = data::same(&old, &self.session.now.profile.name);
                let p = Profile { name: new.clone(), ..Profile::load(&self.dir, &old) };
                let done = std::fs::rename(data::profile_path(&self.dir, &old), data::profile_path(&self.dir, &new)).and_then(|_| p.save(&self.dir));
                match done { Err(e) => self.refuse(format!("Impossible de renommer : {e}")), Ok(()) if active => self.use_profile(&new), Ok(()) => self.tell() }
            }
            Ask::DeleteProfile(n) => {
                if data::same(&n, data::ORIGIN) { return }
                if data::same(&n, &self.session.now.profile.name) { self.use_profile(data::ORIGIN) }
                match std::fs::remove_file(data::profile_path(&self.dir, &n)) { Err(e) => self.refuse(format!("Suppression impossible : {e}")), Ok(()) => self.tell() }
            }
            Ask::NewSection => {
                // Sans place enregistrée, la section prend sa place automatique ; les autres gardent la leur.
                let (actions, name) = edit::new_section(&self.session.now.actions, None);
                let mut p = (*self.session.now.profile).clone();
                if !p.layout.sections.is_empty() { for s in &self.wheel.sections { p.layout.sections.entry(s.name.clone()).or_insert(s.at); } }
                self.picked = Some(format!("wheel.section:{name}"));
                self.change(Some(actions), Some(p), None, false);
            }
            Ask::Test(id) => self.launch(&id),
            Ask::Undo => self.step_history(true),
            Ask::Redo => self.step_history(false),
            Ask::Modify(on) => self.modify(on),
            Ask::OpenWheel => self.show(true),
            Ask::More => self.open_panel(false, None),
            Ask::Capture(on) => if on { unsafe { let _ = UnregisterHotKey(Some(window()), 1); } } else { self.try_hotkey(); },
            Ask::ResetLayout => { let p = edit::reset_layout(&self.session.now.profile); self.change(None, Some(p), None, false) }
            Ask::ResetAll => {
                let mut s = self.wheel.settings.clone();
                s.reset();
                self.change(None, Some(Profile::default()), None, false);
                self.set_settings(s);
            }
        }
    }
    fn check_update(&mut self) {
        self.update = Update::Checking;
        self.tell();
        let mine = self.version;
        std::thread::spawn(move || post(Event::Update(update::check(mine))));
    }
    fn refuse(&mut self, why: String) { self.error = Some(why); self.tell() }
    /// Change de profil : l'historique repart de zéro, il parlait de l'ancien.
    fn use_profile(&mut self, name: &str) {
        self.save();
        if self.wheel.editing() { let _ = self.wheel.abandon(); }
        let p = Profile::load(&self.dir, name);
        if !data::same(&p.name, name) { return self.refuse(format!("Le profil « {name} » est illisible ou introuvable.")) }
        self.session.restart((*self.session.now.actions).clone(), p);
        self.refresh(true);
    }
    fn modify(&mut self, on: bool) {
        let t = self.now();
        if on {
            if !self.visible || self.hiding.is_some() { self.show(true) } else { self.place(true) }
            self.close_branch = None;
            self.wheel.set_edit(true, t);
            self.wheel.set_history(self.session.can_undo(), self.session.can_redo());
            self.wheel.decorate(t, false);
            self.under_panel();
        } else if self.wheel.editing() {
            if self.wheel.abandon() == Effect::Cancel { self.session.undo(); self.refresh(true) }
            self.wheel.set_edit(false, t);
            self.place(false);
            if let Some(p) = self.panel.as_ref().filter(|p| p.hwnd != 0 && !p.small) { unsafe { let _ = SetWindowPos(HWND(p.hwnd as _), Some(HWND_NOTOPMOST), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS); } }
            self.save();
        }
        self.dirty = true;
        self.tell();
    }
    /// En mode Modifier, la roue est devant tout, sauf la fenêtre de réglages.
    fn under_panel(&self) {
        let Some(p) = self.panel.as_ref().filter(|p| p.hwnd != 0 && self.wheel.editing()) else { return };
        unsafe {
            let (h, f) = (HWND(p.hwnd as _), SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_ASYNCWINDOWPOS);
            let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, f);
            let _ = SetWindowPos(window(), Some(h), 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }

    // ----------------------------------------------------------------- affichage

    fn place(&mut self, raised: bool) {
        self.raised = raised;
        let h = window();
        unsafe {
            let f = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            if raised {
                let _ = SetWindowPos(h, Some(HWND_TOPMOST), 0, 0, 0, 0, f);
                let _ = SetForegroundWindow(h);
            } else {
                let _ = SetWindowPos(h, Some(HWND_NOTOPMOST), 0, 0, 0, 0, f);
                let _ = SetWindowPos(h, Some(HWND_BOTTOM), 0, 0, 0, 0, f);
            }
        }
    }
    fn show(&mut self, raised: bool) {
        self.hiding = None;
        self.visible = true;
        self.next_live = 0.;
        if let Some(f) = &mut self.frames { f.2 = 0. }
        unsafe { let _ = ShowWindow(window(), SW_SHOWNOACTIVATE); }
        self.place(raised);
        let t = self.now();
        self.wheel.open(t);
        SHOWN.store(true, SeqCst);
        self.dirty = true;
    }
    fn hide(&mut self) {
        if !self.visible || self.hiding.is_some() { return }
        if self.wheel.editing() { self.modify(false) }
        let t = self.now();
        self.wheel.root.go(0., t, 120., Ease::Linear);
        self.hiding = Some(t + 130.);
        SHOWN.store(false, SeqCst);
        set_through(window(), true);
    }
    fn finish_hide(&mut self) {
        let t = self.now();
        (self.hiding, self.visible, self.close_branch) = (None, false, None);
        self.wheel.close_menu(t);
        self.wheel.collapse(t);
        unsafe { let _ = ShowWindow(window(), SW_HIDE); }
        self.raised = false;
        self.gpu.trim();
    }
    fn hotkey(&mut self) {
        // Posée sur le bureau et vraiment visible : aucune fenêtre ne couvre son centre.
        let (c, v) = (self.wheel.hub(), self.wheel.view);
        let p = POINT { x: ((v.ox + c.x * v.scale) * self.dpi) as i32, y: ((v.oy + c.y * v.scale) * self.dpi) as i32 };
        let top = unsafe { WindowFromPoint(p) };
        let resting_in_view = top == window() || is_desktop(top);
        if self.visible && self.hiding.is_none() && (self.raised || resting_in_view) { self.hide() } else { self.show(true) }
    }
    /// Écran, échelle, Explorateur ou carte graphique changés : tout est refait, l'état de la roue est gardé.
    fn rebuild(&mut self) -> Result<()> {
        let old = window();
        WINDOW.store(0, SeqCst);
        unsafe {
            let _ = UnregisterHotKey(Some(old), 1);
            system::hide_tray(old);
            let _ = windows::Win32::System::Ole::RevokeDragDrop(old);
            let _ = DestroyWindow(old);
        }
        EVENTS.lock().unwrap().retain(|e| !matches!(e, Event::Lost | Event::Relayout));
        self.toast = None;
        let (work, monitor, dpi) = screen();
        (self.gpu, self.surface) = build(&work)?;
        (self.work, self.dpi) = (work, dpi);
        let dw = self.gpu.dw.clone();
        self.wheel.set_measure(Box::new(move |s, z, b| measure(&dw, s, z, b)));
        self.wheel.arrange(points(&monitor, dpi), points(&work, dpi), monitor.right - monitor.left);
        self.register();
        accept_drops();
        system::show_tray(window());
        self.shape = u64::MAX;
        if self.visible { let r = self.raised; self.show(r) }
        Ok(())
    }
    fn notify(&mut self, title: String, message: String, undo: bool) {
        let make = || -> Result<Toast> {
            let size = toast_size(&self.gpu, &message, undo)?;
            let (w, h) = ((size.0 as f64 * self.dpi).ceil() as i32, (size.1 as f64 * self.dpi).ceil() as i32);
            unsafe {
                let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP | WS_EX_TOPMOST;
                let hwnd = CreateWindowExW(ex, TOAST, w!("OrbitWeave"), WS_POPUP, self.work.right - w, self.work.bottom - h, w, h, None, None, Some(GetModuleHandleW(None)?.into()), None)?;
                SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA)?;
                let surface = Surface::new(self.gpu.clone(), hwnd, w as u32, h as u32)?;
                let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                let t = self.now();
                Ok(Toast { hwnd, surface, title: title.clone(), message: message.clone(), size, opacity: Val::new(0., 1., t, 160., Ease::Linear), until: t + 7000., dirty: true, undo })
            }
        };
        // shortcut: une seule notification à la fois, la dernière remplace la précédente.
        self.toast = make().ok();
    }

    // ----------------------------------------------------------------- événements

    fn handle(&mut self, e: Event) -> Result<bool> {
        let t = self.now();
        self.trace(t, &e);
        match e {
            Event::Move(x, y) => {
                if !HELD.load(SeqCst) && !on_wheel(x + self.work.left, y + self.work.top) { return Ok(true) }
                self.close_branch = None;
                self.wake_opacity(t, 1.);
                let p = self.canvas(x, y);
                if self.wheel.editing() { let e = self.wheel.edit_move(p, mods(), t); return self.effect(e) }
                self.wheel.moved(Some(p), t);
            }
            Event::Leave => {
                // Avis en retard : la souris est déjà revenue sur un élément.
                let p = mouse();
                if unsafe { WindowFromPoint(p) } == window() && on_wheel(p.x, p.y) { return Ok(true) }
                self.wheel.moved(None, t);
                if !self.wheel.quick && !self.wheel.editing() {
                    if self.wheel.active.is_some() { self.close_branch.get_or_insert(t + self.wheel.settings.branch_close_seconds * 1000.); }
                    self.wake_opacity(t, self.wheel.settings.rest_opacity());
                }
            }
            Event::Down(x, y) if self.wheel.editing() => {
                // Le clavier va à la roue : flèches, Ctrl+Z, Échap.
                unsafe { let _ = SetForegroundWindow(window()); }
                self.under_panel();
                let p = self.canvas(x, y);
                self.wheel.edit_down(p, mods(), t);
                self.follow();
            }
            Event::Down(x, y) => { self.close_branch = None; let p = self.canvas(x, y); self.wheel.down(p, t); }
            Event::Up(x, y) => {
                let p = self.canvas(x, y);
                let e = if self.wheel.editing() { self.wheel.edit_up(p, mods(), t) } else { self.wheel.up(p, t) };
                self.shape = u64::MAX; // La souris a pu finir dans le vide.
                return self.effect(e);
            }
            Event::Right(x, y) => { let p = self.canvas(x, y); self.wheel.right_click(p, t); self.follow() }
            Event::Cancel => { self.wheel.cancel(); let e = self.wheel.abandon(); return self.effect(e) }
            Event::Escape if self.wheel.editing() => { let e = self.wheel.escape(t); self.follow(); return self.effect(e) }
            Event::Key(k, m) => if self.wheel.editing() {
                let k = VIRTUAL_KEY(k as u16);
                let step = if m.shift { 10. } else { 1. };
                let e = match k {
                    VK_Z if m.ctrl => Effect::Command(if m.shift { Command::Redo } else { Command::Undo }),
                    VK_Y if m.ctrl => Effect::Command(Command::Redo),
                    VK_LEFT => self.wheel.nudge(-step, 0., t), VK_RIGHT => self.wheel.nudge(step, 0., t),
                    VK_UP => self.wheel.nudge(0., -step, t), VK_DOWN => self.wheel.nudge(0., step, t),
                    _ => Effect::None,
                };
                return self.effect(e);
            },
            Event::End => return Ok(false),
            Event::Drag(d) => self.drag(d),
            Event::Ask(n, a) => if self.panel.as_ref().is_some_and(|p| p.number == n) { self.ask(a) },
            Event::Gone(n) => if self.panel.as_ref().is_some_and(|p| p.number == n) { self.panel = None; self.gone_at = t },
            Event::TrayLost => system::show_tray(window()),
            Event::Tray(true) => return Ok(!system::tray_menu(window())),
            Event::Tray(false) => match &self.panel {
                Some(p) if p.small => { self.panel = None; self.gone_at = t }
                _ => if t - self.gone_at > 400. { self.open_panel(true, None) },
            },
            Event::Update(u) => { self.update = u; self.tell() }
            Event::UpdateFailed(why) => { if let Update::Downloading(r) = &self.update { self.update = Update::Available(r.clone()) } self.refuse(why) }
            Event::Escape => if self.wheel.menu_open() { self.wheel.close_menu(t) } else { self.hide() },
            Event::Hotkey => self.hotkey(),
            Event::Inactive => {
                self.wheel.close_menu(t);
                // L'avis peut venir d'une ancienne fenêtre, alors que la roue est bien au premier plan.
                if self.raised && self.visible && self.hiding.is_none() && !self.wheel.editing() && unsafe { GetForegroundWindow() } != window() { self.place(false) }
            }
            Event::Relayout | Event::Lost => self.rebuild()?,
            Event::Icon(id, i) => {
                match i { Some(i) => { self.icons.insert(id.clone(), i); } None => { self.icons.remove(&id); } }
                let card = format!("wheel.card:{id}");
                for e in self.wheel.elts.iter_mut().filter(|e| e.style_id() == card || e.id == id) { e.body = None }
            }
            Event::Failed(title, message) => self.notify(title, message, false),
            Event::Double(x, y) => if !self.wheel.editing() && self.wheel.active.is_some() {
                std::thread::spawn(move || unsafe {
                    let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
                    if empty_desktop(x, y) { post(Event::Collapse) }
                    CoUninitialize();
                });
            },
            Event::Collapse => { self.close_branch = None; self.wheel.collapse(t) }
            Event::ToastClick(x, y) => if let Some(n) = &mut self.toast {
                n.until = 0.;
                let (b, x, y) = (undo_button(n.size.0, n.size.1), x as f32 / self.dpi as f32, y as f32 / self.dpi as f32);
                if n.undo && x >= b.left && x <= b.right && y >= b.top && y <= b.bottom { self.step_history(true) }
            },
        }
        Ok(true)
    }
    /// Journal des gestes, seulement avec `--mesure`.
    fn trace(&self, t: f64, e: &Event) {
        let Some((path, ..)) = &self.frames else { return };
        let what = match e {
            Event::Move(..) | Event::Icon(..) | Event::Drag(Drag::Over(..)) => return,
            Event::Down(x, y) => format!("appui {x},{y}"), Event::Up(x, y) => format!("relâche {x},{y}"),
            Event::Leave => "sortie".into(), Event::Cancel => "capture finie".into(), Event::Inactive => "inactive".into(),
            Event::Hotkey => "raccourci".into(), Event::Failed(a, b) => format!("échec {a} {b}"), _ => "autre".into(),
        };
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
            let _ = writeln!(f, "geste {t:.0} {what} | rapide {} branche {:?} survol {:?}", self.wheel.quick, self.wheel.active, self.wheel.over);
        }
    }
    fn drag(&mut self, d: Drag) {
        let t = self.now();
        if let Drag::Over(x, y) = d {
            self.close_branch = None;
            self.wake_opacity(t, 1.);
            let p = self.canvas(x - self.work.left, y - self.work.top);
            return drag::ACCEPTED.store(self.wheel.drag_over(p, t), SeqCst);
        }
        let zone = self.wheel.drag_end();
        if AWAY.lock().unwrap().is_none() { CATCH.store(false, SeqCst) }
        let p = mouse();
        if !CATCH.load(SeqCst) && !on_wheel(p.x, p.y) { set_through(window(), true); push(Event::Leave) }
        let (Drag::Drop(_, _, items), Some(zone)) = (d, zone) else { return };
        let (steps, missing) = edit::steps_for(&items, |p| Path::new(p).exists());
        if let Some(m) = missing.first() { return self.notify("Impossible d'ajouter".into(), format!("« {} » est introuvable. Rien n'a été modifié.", m.trim_end_matches('\\').rsplit('\\').next().unwrap_or(m)), false) }
        let Some(first) = steps.first() else { return };
        let what = if steps.len() == 1 { format!("« {} »", edit::name_of(first)) } else { format!("{} éléments", steps.len()) };
        let name = |id: &str| self.wheel.action(id).map_or("le bouton".into(), |a| format!("« {} »", a.name));
        let (card, section, replace, message) = match zone {
            Zone::Replace(id) => { let m = format!("{} lance maintenant {what}", name(&id)); (Some(id), String::new(), true, m) }
            Zone::Add(id) => { let m = format!("{what} ajouté à {}", name(&id)); (Some(id), String::new(), false, m) }
            Zone::Create(s) => { let m = format!("Nouveau bouton {what} dans « {s} »"); (None, s, false, m) }
        };
        match self.op(&Op::Drop { card, section, replace, steps }, None) { Ok(_) => self.notify("Bouton modifié".into(), message, true), Err(e) => self.notify("Impossible d'ajouter".into(), e, false) }
    }
    /// La fenêtre de réglages montre ce qui est sélectionné sur la roue.
    fn follow(&mut self) {
        let s = self.wheel.selected().map(str::to_string);
        if s.is_some() && s != self.picked { self.picked = s; self.tell() }
    }
    fn configure(&mut self, id: Option<String>) {
        if id.is_some() { self.picked = id }
        self.open_panel(false, Some(Page::Buttons));
    }
    fn launch(&mut self, id: &str) {
        let Some(a) = self.wheel.action(id).cloned() else { return };
        let verb = if a.steps.iter().any(|s| !matches!(s, data::Step::Open { .. })) { "d'exécuter" } else { "d'ouvrir" };
        let title = format!("Impossible {verb} « {} »", a.name);
        run::start(a, move |m| post(Event::Failed(title, m)));
    }
    fn wake_opacity(&mut self, t: f64, to: f64) {
        if self.hiding.is_none() && self.wheel.root.to != to { let d = 200. * self.wheel.settings.motion(); self.wheel.root.go(to, t, d, Ease::Linear) }
    }
    fn effect(&mut self, e: Effect) -> Result<bool> {
        match e {
            Effect::None => {}
            Effect::Command(c) => {
                let t = self.now();
                match c {
                    Command::Quit => return Ok(false),
                    Command::Settings => self.open_panel(true, None),
                    Command::Modify => self.modify(true),
                    Command::Finish => self.modify(false),
                    Command::Tree => self.wheel.toggle_tree(t),
                    Command::Undo => self.step_history(true),
                    Command::Redo => self.step_history(false),
                    Command::Test(id) => self.launch(&id),
                    Command::Configure(id) => self.configure(Some(id)),
                    Command::Known(section) => { self.picked = Some(format!("wheel.section:{section}")); self.open_panel(false, Some(Page::Known)) }
                    Command::Op(op) => match self.op(&op, None) {
                        // Un bouton neuf est vide : on ouvre tout de suite de quoi le remplir.
                        Ok(id) => if matches!(op, Op::New { .. }) { self.configure(id) },
                        Err(e) => self.notify("Impossible".into(), e, false),
                    },
                    c => if let Some(e) = self.wheel.command(&c, t) { return self.effect(e) },
                }
            }
            Effect::Search => {
                let key = |k: VIRTUAL_KEY, up| INPUT { r#type: INPUT_KEYBOARD, Anonymous: INPUT_0 { ki: KEYBDINPUT { wVk: k, dwFlags: if up { KEYEVENTF_KEYUP } else { KEYBD_EVENT_FLAGS(0) }, ..Default::default() } } };
                unsafe { SendInput(&[key(VK_LWIN, false), key(VK_S, false), key(VK_S, true), key(VK_LWIN, true)], size_of::<INPUT>() as i32); }
            }
            Effect::Run(id) => self.launch(&id),
            Effect::Cancel => { self.session.undo(); self.refresh(true) }
            Effect::Change(c) => {
                if c.select.is_some() { self.picked = c.select.clone() }
                self.change(c.actions, c.profile, c.gesture.as_deref(), c.going);
                if c.select.is_some() { let t = self.now(); self.wheel.select(c.select, t) }
                if c.configure { self.configure(None) }
            }
        }
        Ok(true)
    }
    fn live(&mut self) {
        let mut ft = [FILETIME::default(); 3];
        let [idle, kernel, user] = &mut ft;
        let n = |f: &FILETIME| (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64;
        let mut cpu = String::new();
        if unsafe { GetSystemTimes(Some(idle), Some(kernel), Some(user)) }.is_ok() {
            let now = (n(&ft[0]), n(&ft[1]) + n(&ft[2]));
            if let Some(old) = self.cpu.filter(|o| now.1 > o.1) { cpu = format!("CPU {}% · ", (100. * (1. - (now.0 - old.0) as f64 / (now.1 - old.1) as f64)).round().clamp(0., 100.)) }
            self.cpu = Some(now);
        }
        let mut m = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if unsafe { GlobalMemoryStatusEx(&mut m) }.is_ok() { self.wheel.live("Système", &format!("{cpu}RAM {}%", m.dwMemoryLoad)); }
        let mut free = 0;
        if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), Some(&mut free), None, None) }.is_ok() {
            self.wheel.live("Fichiers", &format!("C: libre {} Go", (free as f64 / (1u64 << 30) as f64).round()));
        }
    }

    // ----------------------------------------------------------------- boucle

    /// Publie les zones cliquables, puis remet la fenêtre d'accord avec la souris, même immobile.
    fn sync(&mut self) {
        if self.shape == self.wheel.shape { return }
        self.shape = self.wheel.shape;
        let d = self.dpi;
        *ZONES.lock().unwrap() = self.wheel.zones().into_iter().map(|(r, o)| (R { l: r.l * d, t: r.t * d, r: r.r * d, b: r.b * d }, o)).collect();
        if !self.visible || self.hiding.is_some() || HELD.load(SeqCst) { return }
        let p = mouse();
        let over = on_wheel(p.x, p.y);
        set_through(window(), !(over || CATCH.load(SeqCst)));
        if over { push_move(window(), p) }
    }
    fn draw(&mut self) -> Result<()> {
        let t = self.now();
        let origin = Pt { x: self.work.left as f64, y: self.work.top as f64 };
        self.surface.canvas.wheel(&mut self.wheel, &self.icons, t, self.dpi, origin)?;
        self.surface.present()?;
        self.dirty = self.wheel.moving(t);
        let now = self.now();
        if let Some((path, list, last)) = &mut self.frames {
            if *last > 0. { list.push(now - *last) }
            *last = if self.dirty { now } else { 0. };
            if !self.dirty && list.len() > 5 { log_frames(path, list) }
        }
        Ok(())
    }
    fn draw_toast(&mut self) -> Result<()> {
        let t = self.now();
        let Some(n) = &mut self.toast else { return Ok(()) };
        if t >= n.until && n.opacity.to != 0. { n.opacity.go(0., t, 160., Ease::Linear) }
        if n.opacity.to == 0. && n.opacity.done(t) { self.toast = None; return Ok(()) }
        if n.dirty || !n.opacity.done(t) {
            n.dirty = !n.opacity.done(t);
            n.surface.canvas.toast(&n.title, &n.message, n.undo, n.opacity.at(t) as f32, self.dpi as f32, n.size.0, n.size.1)?;
            n.surface.present()?;
        }
        Ok(())
    }
    fn pump(&mut self) -> Result<()> {
        let mut m = MSG::default();
        loop {
            while unsafe { PeekMessageW(&mut m, None, 0, 0, PM_REMOVE) }.as_bool() {
                if m.message == WM_QUIT { return Ok(()) }
                unsafe { DispatchMessageW(&m); }
            }
            loop {
                let e = {
                    let mut q = EVENTS.lock().unwrap();
                    let Some(e) = q.pop_front() else { break };
                    // Seule la dernière position compte : un glisser ne prend jamais de retard.
                    if matches!((&e, q.front()), (Event::Move(..), Some(Event::Move(..))) | (Event::Drag(Drag::Over(..)), Some(Event::Drag(_)))) { continue }
                    e
                };
                self.dirty = true;
                if !self.handle(e)? { return Ok(()) }
            }
            let t = self.now();
            if self.hiding.is_some_and(|h| t >= h) { self.finish_hide() }
            if self.close_branch.is_some_and(|c| t >= c) { self.close_branch = None; self.wheel.collapse(t); self.dirty = true }
            if self.started_at.is_some_and(|s| t >= s) { self.started_at = None; system::started(&self.dir) }
            if self.update_at.is_some_and(|u| t >= u) { self.update_at = Some(t + 6. * 3600e3); if !matches!(self.update, Update::Downloading(_)) { self.check_update() } }
            if self.save_at.is_some_and(|s| t >= s) && !self.wheel.dragging() { self.save() }
            if self.visible && t >= self.next_live { self.next_live = t + 2000.; let s = self.wheel.shape; self.live(); self.dirty |= s != self.wheel.shape }
            self.dirty |= self.wheel.tick(t);
            self.sync();
            let toast_moving = self.toast.as_ref().is_some_and(|n| n.dirty || !n.opacity.done(t) || t >= n.until);
            if self.visible && self.dirty {
                // Une image par rafraîchissement ; un message arrivé entre-temps passe d'abord.
                if unsafe { MsgWaitForMultipleObjects(Some(&[self.surface.ready]), false, 100, QS_ALLINPUT) } != WAIT_OBJECT_0 { continue }
                if self.draw().is_err() { self.recover()? }
            }
            if toast_moving {
                if !(self.visible && self.dirty) { unsafe { WaitForSingleObject(self.toast.as_ref().unwrap().surface.ready, 100); } }
                if self.draw_toast().is_err() { self.toast = None }
            }
            if (self.visible && self.dirty) || toast_moving || !EVENTS.lock().unwrap().is_empty() { continue }
            // Rien ne bouge : dormir jusqu'au prochain message ou à la prochaine échéance.
            let next = [self.close_branch, self.hiding, self.started_at, self.update_at, self.save_at.filter(|_| !self.wheel.dragging()), self.wheel.wake().filter(|_| self.visible), self.visible.then_some(self.next_live), self.toast.as_ref().map(|n| n.until)]
                .into_iter().flatten().reduce(f64::min);
            let wait = next.map_or(INFINITE, |n| (n - self.now()).max(0.).ceil() as u32);
            unsafe { MsgWaitForMultipleObjects(None, false, wait, QS_ALLINPUT); }
        }
    }
    /// Carte graphique perdue (veille, pilote mis à jour) : quelques essais espacés.
    fn recover(&mut self) -> Result<()> {
        for _ in 0..20 {
            if self.rebuild().is_ok() { return Ok(()) }
            std::thread::sleep(Duration::from_millis(500));
        }
        self.rebuild()
    }
}
fn log_frames(path: &std::path::Path, list: &mut Vec<f64>) {
    use std::io::Write;
    let mut v = std::mem::take(list);
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "images {n} médiane {:.2} p99 {:.2} max {:.2} >50ms {}", v[n / 2], v[n * 99 / 100], v[n - 1], v.iter().filter(|x| **x > 50.).count());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn saved_key_names_are_understood() {
        for (n, c) in [("Apps", 0x5D), ("W", 0x57), ("D7", 0x37), ("F13", 0x7C), ("NumPad3", 0x63), ("Space", 0x20), ("Oem3", 0xC0)] { assert_eq!(key_code(n), Some(c), "{n}") }
        for n in ["", "F25", "Inconnue", "NumPad12"] { assert_eq!(key_code(n), None, "{n}") }
    }
    #[test]
    fn every_key_name_comes_back_to_the_same_key() {
        for c in 0..256 { if let Some(n) = key_name(c) { assert_eq!(key_code(&n), Some(c)) } }
        assert_eq!([0x5D, 0x39, 0x57, 0x7C, 0x63, 0x10].map(key_name), [Some("Apps".into()), Some("D9".into()), Some("W".into()), Some("F13".into()), Some("NumPad3".into()), None]);
        let mut s = Settings { key: "D7".into(), ..Default::default() };
        assert_eq!((hotkey_text(&s), blocks_typing(&s)), ("Ctrl + Alt + 7".into(), false));
        (s.control, s.alt) = (false, false);
        assert!(blocks_typing(&s) && !blocks_typing(&Settings { key: "Apps".into(), ..s.clone() }));
    }
    #[test]
    fn three_presses_make_one_double_click() {
        let (mut d, l) = (DoubleClick::default(), (500, 4, 4));
        assert_eq!([0, 100, 200, 900].map(|t| d.press(t, 5, 5, l)), [false, true, false, false]);
        assert!(!d.press(950, 9, 5, l), "trop loin du premier appui");
    }
}
