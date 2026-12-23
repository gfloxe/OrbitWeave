//! « Ajouter un bouton connu » : boutons d'origine, outils de Windows et applis installées.
use crate::data::{self, Action, Step, same};
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::*;
use windows::core::*;

#[derive(Clone, Debug, PartialEq)]
pub struct Known { pub name: String, pub icon: String, pub target: String }
fn known(name: &str, icon: &str, target: &str) -> Known { Known { name: name.into(), icon: icon.into(), target: target.into() } }

pub const SYMBOLS: [&str; 23] = ["✦", "▣", "◇", "◎", "▶", "⌗", "≡", "⚙", "▤", "↓", "□", "⌘", "▧", "♫", "♪", "◌", "✉", "★", "♥", "☀", "☾", "⚑", "✎"];

pub fn originals() -> Vec<Known> { data::default_actions().iter().map(|a| known(&a.name, &a.icon, a.target())).collect() }
pub fn tools() -> Vec<Known> {
    [("Gestionnaire des tâches", "▤", "taskmgr.exe"), ("Moniteur de ressources", "▥", "resmon.exe"), ("Paramètres", "⚙", "ms-settings:"),
        ("Windows Update", "↻", "ms-settings:windowsupdate"), ("Applications installées", "▦", "ms-settings:appsfeatures"), ("Affichage", "▭", "ms-settings:display"),
        ("Son", "♪", "ms-settings:sound"), ("Bluetooth", "✱", "ms-settings:bluetooth"), ("Réseau et Internet", "◎", "ms-settings:network"),
        ("Panneau de configuration", "▣", "control.exe"), ("Explorateur de fichiers", "▣", "explorer.exe"), ("Ce PC", "▢", "shell:MyComputerFolder"),
        ("Corbeille", "⌫", "shell:RecycleBinFolder"), ("Téléchargements", "↓", "shell:Downloads"), ("Invite de commandes", "›", "cmd.exe"),
        ("PowerShell", "»", "powershell.exe"), ("Bloc-notes", "≡", "notepad.exe"), ("Calculatrice", "⌗", "calc.exe"), ("Paint", "✎", "mspaint.exe"),
        ("Outil Capture d'écran", "✂", "snippingtool.exe"), ("Gestionnaire de périphériques", "⚙", "devmgmt.msc"), ("Gestion des disques", "◔", "diskmgmt.msc"),
        ("Services", "⚙", "services.msc"), ("Observateur d'événements", "☰", "eventvwr.msc"), ("Informations système", "ⓘ", "msinfo32.exe"),
        ("Éditeur du Registre", "▤", "regedit.exe")].map(|(n, i, t)| known(n, i, t)).to_vec()
}
pub fn is_in(list: &[Action], section: &str, target: &str) -> bool {
    list.iter().filter(|a| same(&a.group, section)).flat_map(|a| &a.steps).any(|s| matches!(s, Step::Open { target: t, .. } if same(t, target)))
}

/// Raccourcis du menu Démarrer, puis applis du Store. Lent : à appeler hors du fil de l'interface.
pub fn installed() -> Vec<Known> {
    let mut files = vec![];
    for (var, sub) in [("ProgramData", "Microsoft\\Windows\\Start Menu"), ("APPDATA", "Microsoft\\Windows\\Start Menu")] {
        if let Ok(d) = std::env::var(var) { scan(&Path::new(&d).join(sub), 0, &mut files) }
    }
    files.sort_by_key(|(depth, p)| (*depth, p.to_string_lossy().to_lowercase()));
    let mut names = HashSet::new();
    let mut out: Vec<Known> = files.iter().filter_map(|(_, p)| {
        let name = p.file_stem()?.to_string_lossy().into_owned();
        let low = name.to_lowercase();
        (!["uninstall", "désinstaller", "desinstaller"].iter().any(|w| low.contains(w)) && names.insert(low)).then(|| known(&name, "✦", &p.to_string_lossy()))
    }).collect();
    unsafe {
        let com = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        for (name, id) in store().unwrap_or_default() {
            if id.contains('!') && !name.trim().is_empty() && names.insert(name.to_lowercase()) { out.push(known(&name, "✦", &format!("shell:AppsFolder\\{id}"))) }
        }
        if com { CoUninitialize() }
    }
    out.sort_by_key(|a| a.name.to_lowercase());
    out
}
fn scan(dir: &Path, depth: usize, out: &mut Vec<(usize, PathBuf)>) {
    if depth > 8 { return }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let (p, Ok(t)) = (e.path(), e.file_type()) else { continue };
        if t.is_dir() { scan(&p, depth + 1, out) }
        else if p.extension().and_then(|e| e.to_str()).is_some_and(|e| ["lnk", "url", "appref-ms"].contains(&e.to_lowercase().as_str())) { out.push((depth, p)) }
    }
}
fn store() -> Result<Vec<(String, String)>> {
    unsafe {
        let folder: IShellItem = SHCreateItemFromParsingName(w!("shell:AppsFolder"), None)?;
        let items: IEnumShellItems = folder.BindToHandler(None, &BHID_EnumItems)?;
        let mut out = vec![];
        loop {
            let mut one = [None];
            let mut n = 0;
            if items.Next(&mut one, Some(&mut n)).is_err() || n == 0 { return Ok(out) }
            let Some(i) = &one[0] else { return Ok(out) };
            let text = |k| -> Result<String> { let p = i.GetDisplayName(k)?; let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0.cast())); Ok(s) };
            if let (Ok(a), Ok(b)) = (text(SIGDN_NORMALDISPLAY), text(SIGDN_PARENTRELATIVEPARSING)) { out.push((a, b)) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn installed_apps_are_listed_once_and_sorted() {
        let l = installed();
        assert!(l.len() > 10 && l.iter().all(|a| !a.target.is_empty()));
        assert!(l.iter().any(|a| a.target.starts_with("shell:AppsFolder\\") && a.target.contains('!')), "applis du Store absentes");
        let names: HashSet<String> = l.iter().map(|a| a.name.to_lowercase()).collect();
        assert_eq!(names.len(), l.len());
    }
    #[test]
    fn a_known_button_is_recognised_in_its_section() {
        let l = data::default_actions();
        assert!(is_in(&l, "windows", " TASKMGR.exe") && !is_in(&l, "Web", "taskmgr.exe"));
        assert_eq!(tools().len(), 26);
    }
}
