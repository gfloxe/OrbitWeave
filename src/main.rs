#![windows_subsystem = "windows"]
use orbitweave::{data, icons, layout, render, update, window};

use std::io::Write;
use std::path::PathBuf;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_SHIFT};
use windows::core::HSTRING;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let option = |n: &str| args.iter().position(|a| a == n).and_then(|i| args.get(i + 1)).cloned();
    // Essais : un dossier de données à part, donc aussi un verrou à part.
    let test = option("--donnees").map(PathBuf::from);
    let dir = test.clone().unwrap_or_else(|| PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("OrbitWeave"));
    let log = dir.join("crash.log");
    std::panic::set_hook(Box::new(move |p| {
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&log) { let _ = writeln!(f, "version={} | {p}\n", env!("CARGO_PKG_VERSION")); }
    }));
    unsafe { let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2); }
    if let Some(out) = option("--image") { return image(&dir, &out, option("--section"), option("--echelle").and_then(|e| e.parse().ok()).unwrap_or(1.)) }
    // Le même verrou que l'ancienne app : jamais deux roues en même temps.
    let name = if test.is_some() { "Local\\OrbitWeave.Diagnostics" } else { "Local\\OrbitWeave.DesktopWidget" };
    let _lock = unsafe { CreateMutexW(None, true, &HSTRING::from(name)) };
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS { return }
    // Maj au lancement : interface d'origine, si un profil empêche de se servir de la roue.
    let safe = args.iter().any(|a| a == "--safe-mode") || unsafe { GetAsyncKeyState(VK_SHIFT.0 as i32) } < 0;
    let pretend = option("--version-simulee").and_then(|v| update::parse_version(&v)).filter(|_| test.is_some());
    if let Err(e) = window::run(dir, option("--mesure").map(PathBuf::from), test.is_some(), safe, pretend) { panic!("{e}") }
}

/// Contrôle du dessin, sans fenêtre : largeur, hauteur, puis pixels BGRA.
fn image(dir: &std::path::Path, out: &str, section: Option<String>, dpi: f64) {
    let gpu = render::Gpu::new().unwrap();
    let mut w = window::new_wheel(dir, &gpu);
    let (pw, ph) = (1920., 1080.);
    let work = layout::R::new(0., 0., pw / dpi, (ph - 40. * dpi) / dpi);
    w.arrange(layout::R::new(0., 0., pw / dpi, ph / dpi), work, pw as i32);
    w.open(0.);
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--arbre") { w.toggle_tree(0.) }
    if args.iter().any(|a| a == "--modifier") { w.set_edit(true, 0.); w.set_history(true, false) }
    if let Some(i) = section.and_then(|s| w.sections.iter().position(|x| data::same(&x.name, &s))) {
        w.expand(i, 0.);
        let card = w.sections[i].roots.get(1).map(|r| format!("wheel.card:{r}"));
        w.select(card, 0.);
    }
    let mut icons = icons::Icons::new();
    icons::load(window::icon_jobs(&w.actions, &w.profile, dir), |id, i| { if let Some(i) = i { icons.insert(id, i); } });
    let t = 60_000.;
    w.tick(t);
    let size = (pw as u32, (ph - 40. * dpi) as u32);
    let px = render::snapshot(gpu, &mut w, &icons, t, dpi, size, data::Pt::default()).unwrap();
    std::fs::write(out, [&size.0.to_le_bytes()[..], &size.1.to_le_bytes(), &px].concat()).unwrap();
}
