//! Vraies icônes des boutons, chargées sur un fil à part. Une icône illisible laisse le symbole.
use crate::data::{Action, Step};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use windows::Win32::Foundation::SIZE;
use windows::Win32::Graphics::{Gdi::*, Imaging::*};
use windows::Win32::Security::Cryptography::{BCRYPT_SHA1_ALG_HANDLE, BCryptHash};
use windows::Win32::System::{Com::*, Environment::ExpandEnvironmentStringsW, Registry::*};
use windows::Win32::UI::Shell::*;
use windows::core::*;

const SIZE_PX: u32 = 64;
pub struct Icon { pub w: u32, pub h: u32, pub pixels: Vec<u8> }
/// Par identifiant de bouton.
pub type Icons = HashMap<String, Icon>;

#[derive(Debug, PartialEq, Clone)]
pub enum Source { None, Shell(String), Site(String), Image(PathBuf), Photo(PathBuf) }

pub fn expand(s: &str) -> String {
    let h = HSTRING::from(s);
    unsafe {
        let n = ExpandEnvironmentStringsW(&h, None);
        let mut b = vec![0u16; n as usize + 1];
        let n = ExpandEnvironmentStringsW(&h, Some(&mut b)) as usize;
        if n == 0 { s.into() } else { String::from_utf16_lossy(&b[..n - 1]) }
    }
}
pub fn is_image(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["png", "jpg", "jpeg", "ico", "bmp", "gif"].contains(&e.to_lowercase().as_str()))
}
pub fn source(a: &Action, dir: &Path) -> Source {
    if a.use_symbol { return Source::None }
    if let Some(f) = a.icon_file.as_deref().filter(|f| !f.trim().is_empty()) {
        let p = dir.join(f); // Un chemin absolu remplace le dossier.
        return if !is_image(&p) { resolve(&p.to_string_lossy()) } else if p.is_file() { Source::Image(p) } else { Source::None };
    }
    a.steps.iter().find_map(|s| if let Step::Open { target, .. } = s { Some(resolve(target)) } else { None }).unwrap_or(Source::None)
}
fn resolve(target: &str) -> Source {
    let t = expand(target.trim());
    let low = t.to_lowercase();
    if t.is_empty() { return Source::None }
    if let Some(r) = low.strip_prefix("https://").or(low.strip_prefix("http://")) {
        let host = r.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("").split(':').next().unwrap_or("");
        return Source::Site(format!("https://{host}/"));
    }
    if low.starts_with("shell:") { return Source::Shell(t) }
    let separated = t.contains(['\\', '/']);
    if !separated && t.find(':').is_some_and(|i| i > 1) { return Source::None } // ms-settings:, mailto:…
    if t.get(1..3).is_some_and(|s| s == ":\\" || s == ":/") || t.starts_with("\\\\") {
        let p = if t.len() > 3 { t.trim_end_matches(['\\', '/']) } else { &t };
        return if Path::new(p).exists() { Source::Shell(p.replace('/', "\\")) } else { Source::None };
    }
    if separated { return Source::None }
    let name = if Path::new(&t).extension().is_some() { t } else { format!("{t}.exe") };
    program(&name).map_or(Source::None, Source::Shell)
}
/// Comme Windows : dossiers du système et du PATH, puis la clé « App Paths ».
fn program(name: &str) -> Option<String> {
    let path = std::env::var("PATH").unwrap_or_default();
    let found = [expand("%SystemRoot%\\System32"), expand("%SystemRoot%")].into_iter().chain(path.split(';').filter(|s| !s.is_empty()).map(|s| expand(s.trim().trim_matches('"'))))
        .map(|d| Path::new(&d).join(name)).find(|p| p.is_file());
    if let Some(p) = found { return Some(p.to_string_lossy().into()) }
    [HKEY_LOCAL_MACHINE, HKEY_CURRENT_USER].into_iter().find_map(|root| unsafe {
        let mut b = [0u16; 1024];
        let mut n = 2048u32;
        let key = HSTRING::from(format!("Software\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{name}"));
        RegGetValueW(root, &key, None, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr().cast()), Some(&mut n)).ok().ok()?;
        let v = expand(String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]).trim().trim_matches('"'));
        Path::new(&v).is_file().then_some(v)
    })
}

static CACHE: std::sync::OnceLock<PathBuf> = std::sync::OnceLock::new();
fn shared_cache() -> PathBuf { PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("OrbitWeave").join("IconCache") }
/// Icônes de sites : à côté des vraies données, ou dans le dossier d'essai pour ne pas toucher aux vraies.
pub fn set_cache(dir: &Path) {
    let real = PathBuf::from(std::env::var("APPDATA").unwrap_or_default()).join("OrbitWeave");
    let _ = CACHE.set(if dir == real { shared_cache() } else { dir.join("IconCache") });
}
/// Icône gardée, sinon téléchargée. Un site sans icône n'est redemandé qu'après 7 jours.
fn site_icon(site: &str) -> Option<Icon> {
    let mut h = [0u8; 20];
    unsafe { BCryptHash(BCRYPT_SHA1_ALG_HANDLE, None, format!("Site|{site}|0").as_bytes(), &mut h) }.ok().ok()?;
    let name: String = h.iter().map(|b| format!("{b:02x}")).collect();
    let mine = CACHE.get();
    for d in mine.into_iter().cloned().chain([shared_cache()]) { if let Ok(i) = decode(&d.join(format!("{name}.png")), SIZE_PX) { return Some(i) } }
    let dir = mine?;
    let none = dir.join(format!("{name}.none"));
    if none.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e.as_secs() < 7 * 86400)) { return None }
    let _ = std::fs::create_dir_all(dir);
    let (file, temp) = (dir.join(format!("{name}.png")), dir.join(format!("{name}.{}.tmp", std::process::id())));
    for f in ["favicon.ico", "apple-touch-icon.png"] {
        let Ok((200, bytes)) = crate::http::get(&format!("{site}{f}"), 4 << 20, 4000) else { continue };
        // Gardé tel quel : Windows reconnaît le format au contenu. Rien n'est gardé si ce n'est pas une image.
        if std::fs::write(&temp, bytes).is_ok() && let Ok(i) = decode(&temp, SIZE_PX) { let _ = std::fs::rename(&temp, &file); return Some(i) }
    }
    let _ = std::fs::remove_file(&temp);
    let _ = std::fs::write(&none, "");
    None
}
/// Copie une image dans les données ; rend son chemin relatif, celui qui est enregistré dans le bouton.
pub fn import(source: &Path, dir: &Path) -> std::io::Result<String> {
    if !is_image(source) { return Err(std::io::Error::other("ce n'est pas une image PNG, JPG, ICO, BMP ou GIF")) }
    std::fs::create_dir_all(dir.join("icons"))?;
    let ext = source.extension().unwrap_or_default().to_string_lossy().to_lowercase();
    let relative = format!("icons\\{}.{ext}", crate::data::new_id().replace('-', ""));
    std::fs::copy(source, dir.join(&relative))?;
    Ok(relative)
}
/// Images copiées, de la plus ancienne à la plus récente.
pub fn library(dir: &Path) -> Vec<String> {
    let mut v: Vec<_> = std::fs::read_dir(dir.join("icons")).into_iter().flatten().flatten().filter(|e| is_image(&e.path()))
        .map(|e| (e.metadata().and_then(|m| m.created()).ok(), format!("icons\\{}", e.file_name().to_string_lossy()))).collect();
    v.sort();
    v.into_iter().map(|e| e.1).collect()
}
pub fn same_file(a: &str, b: &str) -> bool { a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\")) }
/// La plus grande image du fichier, réduite à `max` pixels.
fn decode(path: &Path, max: u32) -> Result<Icon> {
    unsafe {
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let d = f.CreateDecoderFromFilename(&HSTRING::from(path), None, windows::Win32::Foundation::GENERIC_READ, WICDecodeMetadataCacheOnDemand)?;
        let size = |i: u32| -> Result<(u32, u32)> { let (mut w, mut h) = (0, 0); d.GetFrame(i)?.GetSize(&mut w, &mut h)?; Ok((w, h)) };
        let best = (0..d.GetFrameCount()?).max_by_key(|i| (size(*i).map_or(0, |s| s.0), std::cmp::Reverse(*i))).unwrap_or(0);
        let (w, h) = size(best)?;
        let k = (max as f64 / w.max(h).max(1) as f64).min(1.);
        let (nw, nh) = (((w as f64 * k).round() as u32).max(1), ((h as f64 * k).round() as u32).max(1));
        let conv = f.CreateFormatConverter()?;
        conv.Initialize(&d.GetFrame(best)?, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0., WICBitmapPaletteTypeCustom)?;
        let sc = f.CreateBitmapScaler()?;
        sc.Initialize(&conv, nw, nh, WICBitmapInterpolationModeFant)?;
        let mut pixels = vec![0; (nw * nh * 4) as usize];
        sc.CopyPixels(std::ptr::null(), nw * 4, &mut pixels)?;
        Ok(Icon { w: nw, h: nh, pixels })
    }
}
fn shell(path: &str) -> Result<Icon> {
    unsafe {
        let item: IShellItemImageFactory = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        let n = SIZE_PX as i32;
        let bmp = item.GetImage(SIZE { cx: n, cy: n }, SIIGBF_ICONONLY)?;
        let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: 40, biWidth: n, biHeight: -n, biPlanes: 1, biBitCount: 32, ..Default::default() }, ..Default::default() };
        let mut pixels = vec![0u8; (n * n * 4) as usize];
        let dc = GetDC(None);
        let lines = GetDIBits(dc, bmp, 0, n as u32, Some(pixels.as_mut_ptr().cast()), &mut bi, DIB_RGB_COLORS);
        ReleaseDC(None, dc);
        let _ = DeleteObject(bmp.into());
        if lines == 0 { return Err(Error::from_thread()) }
        // Vieilles icônes sans transparence : opaques plutôt qu'invisibles.
        if pixels.chunks_exact(4).all(|p| p[3] == 0) { pixels.chunks_exact_mut(4).for_each(|p| p[3] = 255) }
        Ok(Icon { w: SIZE_PX, h: SIZE_PX, pixels })
    }
}
/// Charge chaque icône et la remet à `done` ; `None` : garder le symbole. À appeler sur un fil à part.
pub fn load(jobs: Vec<(String, Source)>, mut done: impl FnMut(String, Option<Icon>)) {
    unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED); }
    // Les sites en dernier : une connexion lente ne retarde pas les autres.
    let (sites, files): (Vec<_>, Vec<_>) = jobs.into_iter().partition(|j| matches!(j.1, Source::Site(_)));
    for (id, s) in files.into_iter().chain(sites) {
        let i = match s { Source::None => None, Source::Shell(p) => shell(&p).ok(), Source::Site(u) => site_icon(&u), Source::Image(p) => decode(&p, SIZE_PX).ok(), Source::Photo(p) => decode(&p, 512).ok() };
        done(id, i)
    }
    unsafe { CoUninitialize() }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn targets_resolve_like_windows_does() {
        assert_eq!(resolve("https://www.Youtube.com/a?x"), Source::Site("https://www.youtube.com/".into()));
        for t in ["", "ms-settings:", "mailto:a@b.c", "C:\\rien\\ici.exe", "dossier\\relatif", "programme-absent-xyz"] { assert_eq!(resolve(t), Source::None, "{t}") }
        assert!(matches!(resolve("notepad"), Source::Shell(p) if p.to_lowercase().ends_with("notepad.exe")));
        assert!(matches!(resolve("%SystemRoot%\\"), Source::Shell(p) if !p.ends_with('\\')));
        assert_eq!(resolve("shell:Personal"), Source::Shell("shell:Personal".into()));
    }
    #[test]
    fn shell_icons_have_visible_pixels() {
        let mut n = 0;
        load(vec![("a".into(), resolve("explorer.exe")), ("b".into(), Source::Shell("C:\\absent".into()))], |id, i| {
            assert_eq!(id == "a", i.is_some());
            n += i.is_some_and(|i| i.pixels.chunks_exact(4).any(|p| p[3] > 0)) as i32;
        });
        assert_eq!(n, 1);
    }
}
