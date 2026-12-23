//! Mises à jour : la dernière version publiée sur GitHub, son contrôle SHA-256 et son installateur.
use serde_json::Value;
use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};

const REPOSITORY: &str = "gfloxe/OrbitWeave";
pub type Version = [u32; 3];
#[derive(Clone, Debug, PartialEq)]
pub struct Release { pub version: Version, pub url: String, pub sha: String }
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Update { #[default] Unknown, Checking, UpToDate, Available(Release), Downloading(Release), Failed }

pub fn parse_version(s: &str) -> Option<Version> {
    let mut v = [0; 3];
    let parts: Vec<&str> = s.trim().trim_start_matches(['v', 'V']).split('.').collect();
    if parts.len() < 2 || parts.len() > 4 { return None }
    for (a, p) in v.iter_mut().zip(parts) { *a = p.parse().ok()? }
    Some(v)
}
pub fn show(v: &Version) -> String { format!("{}.{}.{}", v[0], v[1], v[2]) }
pub fn current() -> Version { parse_version(env!("CARGO_PKG_VERSION")).unwrap_or_default() }
/// Sans empreinte, ou venant d'ailleurs, un installateur n'est jamais proposé.
fn parse(json: &str) -> Option<Release> {
    let v: Value = serde_json::from_str(json).ok()?;
    let version = parse_version(v["tag_name"].as_str()?)?;
    v["assets"].as_array()?.iter().find_map(|a| {
        let (name, url) = (a["name"].as_str()?, a["browser_download_url"].as_str()?);
        let sha = a["digest"].as_str()?.strip_prefix("sha256:")?.to_lowercase();
        (name.to_lowercase().ends_with("-setup.exe") && url.starts_with(&format!("https://github.com/{REPOSITORY}/")) && sha.len() == 64).then(|| Release { version, url: url.into(), sha })
    })
}
/// Bloquant.
pub fn check(mine: Version) -> Update {
    match crate::http::get(&format!("https://api.github.com/repos/{REPOSITORY}/releases/latest"), 4 << 20, 20000) {
        // Aucune version publiée.
        Ok((404, _)) => Update::UpToDate,
        Ok((200, b)) => match parse(&String::from_utf8_lossy(&b)) { Some(r) if r.version > mine => Update::Available(r), _ => Update::UpToDate },
        _ => Update::Failed,
    }
}
/// Seule la copie posée par l'installateur se remplace elle-même.
pub fn can_install() -> bool { std::env::current_exe().is_ok_and(|e| e.with_file_name("unins000.exe").is_file()) }
/// Télécharge, vérifie puis lance l'installateur, qui attend la fin de la roue et la relance. Bloquant.
pub fn install(r: &Release) -> Result<(), String> {
    let lost = "La mise à jour n'a pas pu être téléchargée. Vérifie la connexion et réessaie.";
    let Ok((200, bytes)) = crate::http::get(&r.url, 300 << 20, 60000) else { return Err(lost.into()) };
    if hash(&bytes).as_deref() != Some(&r.sha) { return Err("Le fichier téléchargé est abîmé. Réessaie plus tard.".into()) }
    let file = std::env::temp_dir().join(format!("OrbitWeave-{}-Setup.exe", show(&r.version)));
    std::fs::write(&file, bytes).map_err(|e| e.to_string())?;
    std::process::Command::new(&file).args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"]).spawn().map(drop).map_err(|e| e.to_string())
}
fn hash(b: &[u8]) -> Option<String> {
    let mut h = [0u8; 32];
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, b, &mut h) }.ok().ok()?;
    Some(h.iter().map(|b| format!("{b:02x}")).collect())
}
/// Phrase et bouton de la page Réglages.
pub fn text(u: &Update) -> (String, Option<String>) {
    let mine = format!("Version {}", show(&current()));
    match u {
        Update::Unknown => (mine, Some("Vérifier".into())),
        Update::Checking => (format!("{mine} · recherche d'une mise à jour…"), None),
        Update::UpToDate => (format!("{mine} · à jour"), Some("Vérifier".into())),
        Update::Available(r) if can_install() => (format!("{mine} · la version {} est disponible", show(&r.version)), Some("Mettre à jour".into())),
        Update::Available(r) => (format!("La version {} est disponible : installe-la avec son installateur", show(&r.version)), None),
        Update::Downloading(r) => (format!("Téléchargement de la version {}… OrbitWeave va se relancer", show(&r.version)), None),
        Update::Failed => (format!("{mine} · vérification impossible, pas de connexion ?"), Some("Réessayer".into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_newer_signed_release_from_our_repository_counts() {
        let sha = "a".repeat(64);
        let json = |url: &str, digest: &str| format!(r#"{{"tag_name":"v2.1.0","assets":[{{"name":"notes.txt"}},{{"name":"OrbitWeave-2.1.0-Setup.exe","browser_download_url":"{url}","digest":"{digest}"}}]}}"#);
        let good = "https://github.com/gfloxe/OrbitWeave/releases/download/v2.1.0/OrbitWeave-2.1.0-Setup.exe";
        assert_eq!(parse(&json(good, &format!("sha256:{sha}"))).unwrap().version, [2, 1, 0]);
        assert!(parse(&json("https://exemple.fr/OrbitWeave-Setup.exe", &format!("sha256:{sha}"))).is_none());
        assert!(parse(&json(good, "")).is_none() && parse("pas du json").is_none());
        assert!(parse_version("v1.10") > parse_version("1.9.9") && parse_version("x").is_none());
        assert_eq!(hash(b"abc").unwrap(), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    }
}
