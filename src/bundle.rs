//! Fichier `.orbitweave` : boutons, profil actif et réglages en un seul JSON, le même que celui de l'ancienne app.
use crate::data::{self, Action, ORIGIN, Profile, Settings, same};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::{fs, io};
use windows::Win32::System::SystemInformation::GetLocalTime;

const UNREADABLE: &str = "Ce fichier n'est pas une sauvegarde OrbitWeave lisible. Rien n'a été modifié.";

pub fn file_name() -> String { let t = unsafe { GetLocalTime() }; format!("OrbitWeave-{:04}-{:02}-{:02}.orbitweave", t.wYear, t.wMonth, t.wDay) }
pub fn export(actions: &[Action], profile: &Profile, settings: &Settings, path: &Path) -> io::Result<()> {
    let t = unsafe { GetLocalTime() };
    let origin = same(&profile.name, ORIGIN);
    let v = json!({
        "Kind": "OrbitWeave", "Format": 1,
        "Exported": format!("{:04}-{:02}-{:02}T{:02}:{:02}:{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond),
        "Actions": actions, "InterfaceName": profile.name, "Interface": if origin { Value::Null } else { json!(profile) }, "Settings": settings,
    });
    data::write_atomic(path, &serde_json::to_string_pretty(&v).map_err(io::Error::other)?)
}
/// Lit et vérifie tout sans rien écrire.
pub fn read(path: &Path) -> Result<(Vec<Action>, Profile, Settings), String> {
    let run = || {
        let v: Value = serde_json::from_str(fs::read_to_string(path).ok()?.trim_start_matches('\u{feff}')).ok()?;
        if v["Kind"] != "OrbitWeave" || !v["Actions"].is_array() || !v["Settings"].is_object() { return None }
        let actions = data::parse_actions(&v["Actions"].to_string()).ok()?.0;
        let settings: Settings = serde_json::from_value(v["Settings"].clone()).ok()?;
        let profile = if v["Interface"].is_object() {
            let name = v["InterfaceName"].as_str().filter(|n| !n.trim().is_empty() && !same(n, ORIGIN)).unwrap_or("Importé");
            Profile { name: data::clean_name(name), ..Profile::parse(&v["Interface"].to_string()).ok()? }
        } else { Profile::default() };
        Some((actions, profile, settings))
    };
    run().ok_or_else(|| UNREADABLE.into())
}
/// Copie de l'existant, puis remplacement. Rend le dossier de la copie.
pub fn import(dir: &Path, path: &Path) -> Result<PathBuf, String> {
    let (actions, profile, mut settings) = read(path)?;
    let mut run = || -> io::Result<PathBuf> {
        let t = unsafe { GetLocalTime() };
        let stamp = format!("avant-import-{:04}{:02}{:02}-{:02}{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
        let folder = std::iter::once(stamp.clone()).chain((2..).map(|n| format!("{stamp}-{n}"))).map(|n| dir.join("Sauvegardes").join(n)).find(|d| !d.exists()).unwrap();
        fs::create_dir_all(folder.join("ui").join("profiles"))?;
        for f in ["actions.json", "settings.json"] { if dir.join(f).exists() { fs::copy(dir.join(f), folder.join(f))?; } }
        for n in data::profile_names(dir) { let f = Path::new("ui").join("profiles").join(format!("{n}.json")); fs::copy(dir.join(&f), folder.join(&f))?; }
        profile.save(dir)?;
        settings.interface_profile = profile.name.clone();
        data::save_actions(dir, &actions)?;
        settings.save(dir)?;
        Ok(folder)
    };
    run().map_err(|e| format!("Import impossible : {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_backup_comes_back_whole_and_a_bad_file_changes_nothing() {
        let d = std::env::temp_dir().join(format!("orbit-sauvegarde-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        let (mut list, file) = (data::default_actions(), d.join("a.orbitweave"));
        list.truncate(3);
        let profile = Profile { name: "Jeux".into(), ..Default::default() };
        export(&list, &profile, &Settings { key: "F9".into(), ..Default::default() }, &file).unwrap();
        data::save_actions(&d, &data::default_actions()).unwrap();
        fs::write(d.join("faux"), "{\"Kind\":\"Autre\"}").unwrap();
        assert!(import(&d, &d.join("faux")).is_err() && !d.join("Sauvegardes").exists());
        let kept = import(&d, &file).unwrap();
        assert_eq!((data::load_actions(&d), data::load_actions(&kept).len()), (list, 12));
        let s = Settings::load(&d);
        assert_eq!((s.key.as_str(), s.interface_profile.as_str(), Profile::load(&d, "Jeux")), ("F9", "Jeux", profile));
        fs::remove_dir_all(&d).unwrap();
    }
}
