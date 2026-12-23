//! Lancement des actions, étape par étape, hors du fil de la roue.
use crate::data::{Action, Shell, Source, Step};
use crate::icons::expand;
use std::collections::HashSet;
use std::path::Path;
use std::sync::Mutex;
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, Threading::*};
use windows::Win32::UI::{Shell::*, WindowsAndMessaging::*};
use windows::core::*;

static RUNNING: Mutex<Option<HashSet<String>>> = Mutex::new(None);

#[derive(Debug, PartialEq)]
enum Stop { Silent, Say(String) }
fn say<T>(s: impl Into<String>) -> std::result::Result<T, Stop> { Err(Stop::Say(s.into())) }

#[derive(Debug, PartialEq)]
struct Launch { file: String, args: String, dir: Option<String>, admin: bool, hidden: bool }

/// Lance l'action sur son propre fil. `failed` reçoit un message lisible ; un refus d'élévation reste muet.
pub fn start(a: Action, failed: impl FnOnce(String) + Send + 'static) {
    if !RUNNING.lock().unwrap().get_or_insert_default().insert(a.id.clone()) { return } // Déjà en cours.
    std::thread::spawn(move || {
        unsafe { let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE); }
        let r = run(&a);
        RUNNING.lock().unwrap().get_or_insert_default().remove(&a.id);
        if let Err(Stop::Say(m)) = r { failed(m) }
        unsafe { CoUninitialize() }
    });
}
fn run(a: &Action) -> std::result::Result<(), Stop> {
    if a.steps.is_empty() { return say("Cette action n'a aucune étape.") }
    for (i, s) in a.steps.iter().enumerate().filter(|(_, s)| s.enabled()) {
        step(s).map_err(|e| match e {
            Stop::Say(m) if a.steps.len() > 1 => Stop::Say(format!("Étape {} · {m}", i + 1)),
            e => e,
        })?;
    }
    Ok(())
}
fn step(s: &Step) -> std::result::Result<(), Stop> {
    match s {
        Step::Wait { seconds, .. } => std::thread::sleep(Duration::from_secs_f64(seconds.clamp(0.1, 3600.))),
        Step::Open { target, arguments, .. } => {
            let file = expand(target.trim());
            if file.is_empty() { return say("Aucune cible n'est définie pour ce bouton.") }
            launch(&Launch { file: file.clone(), args: expand(arguments), dir: None, admin: false, hidden: false }, &file, false)?;
        }
        Step::Script { path, source, wait_for_exit, .. } => {
            let l = script(s)?;
            let label = if *source == Source::Fichier { Path::new(path.trim()).file_name().unwrap_or_default().to_string_lossy().into() } else { "la commande".to_string() };
            let code = launch(&l, &label, *wait_for_exit)?;
            if code != 0 { return say(format!("Le script s'est terminé avec une erreur (code {}).", code as i32)) }
        }
    }
    Ok(())
}
/// Une fenêtre visible qu'on n'attend pas reste ouverte, pour lire le résultat.
fn script(s: &Step) -> std::result::Result<Launch, Stop> {
    let Step::Script { source, path, code, shell, hidden, admin, wait_for_exit, .. } = s else { unreachable!() };
    let keep = !hidden && !wait_for_exit;
    let (cmd, ps) = (if keep { "/k" } else { "/c" }, format!("-NoProfile -ExecutionPolicy Bypass{}", if keep { " -NoExit" } else { "" }));
    let mut l = Launch { file: "powershell.exe".into(), args: String::new(), dir: None, admin: *admin, hidden: *hidden };
    if *source == Source::Fichier {
        let p = expand(path.trim());
        if p.is_empty() { return say("Aucun script n'est choisi.") }
        if !Path::new(&p).is_file() { return say(format!("Le script « {p} » est introuvable.")) }
        l.dir = Path::new(&p).parent().map(|d| d.to_string_lossy().into());
        match Path::new(&p).extension().unwrap_or_default().to_string_lossy().to_lowercase().as_str() {
            "ps1" => l.args = format!("{ps} -File \"{p}\""),
            "bat" | "cmd" => (l.file, l.args) = ("cmd.exe".into(), format!("{cmd} \"\"{p}\"\"")),
            _ => l.file = p,
        }
    } else {
        if code.trim().is_empty() { return say("La commande est vide.") }
        if *shell == Shell::Cmd { (l.file, l.args) = ("cmd.exe".into(), format!("{cmd} {code}")) }
        else { l.args = format!("{ps} -EncodedCommand {}", base64(&code.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<_>>())) }
    }
    Ok(l)
}
fn base64(b: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    b.chunks(3).flat_map(|c| {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        (0..4).map(move |i| if i <= c.len() { T[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' })
    }).collect()
}
/// Renvoie le code de sortie si `wait`, sinon 0.
fn launch(l: &Launch, label: &str, wait: bool) -> std::result::Result<u32, Stop> {
    let (file, args, dir) = (HSTRING::from(&l.file), HSTRING::from(&l.args), l.dir.as_ref().map(HSTRING::from));
    let mut i = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32, fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
        lpVerb: if l.admin { w!("runas") } else { PCWSTR::null() }, lpFile: PCWSTR(file.as_ptr()), lpParameters: PCWSTR(args.as_ptr()),
        lpDirectory: dir.as_ref().map_or(PCWSTR::null(), |d| PCWSTR(d.as_ptr())), nShow: if l.hidden { SW_HIDE.0 } else { SW_SHOWNORMAL.0 }, ..Default::default()
    };
    unsafe {
        if ShellExecuteExW(&mut i).is_err() {
            return match GetLastError() {
                ERROR_CANCELLED => Err(Stop::Silent),
                ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND => say(format!("« {label} » est introuvable.")),
                ERROR_NO_ASSOCIATION => say(format!("Aucune application n'est associée à « {label} ».")),
                _ => say(format!("Windows n'a pas pu ouvrir « {label} ».")),
            };
        }
        let mut code = 0;
        if !i.hProcess.is_invalid() {
            if wait { WaitForSingleObject(i.hProcess, INFINITE); let _ = GetExitCodeProcess(i.hProcess, &mut code); }
            let _ = CloseHandle(i.hProcess);
        }
        Ok(code)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{from_value, json};
    fn st(v: serde_json::Value) -> Step { from_value(v).unwrap() }

    #[test]
    fn script_commands_match_the_old_app() {
        let l = script(&st(json!({"Kind":"Script","Source":"Commande","Code":"dir","Shell":"Cmd","Hidden":true}))).unwrap();
        assert_eq!((l.file.as_str(), l.args.as_str(), l.hidden), ("cmd.exe", "/c dir", true));
        let l = script(&st(json!({"Kind":"Script","Source":"Commande","Code":"dir","Admin":true}))).unwrap();
        assert_eq!((l.args.as_str(), l.admin), ("-NoProfile -ExecutionPolicy Bypass -NoExit -EncodedCommand ZABpAHIA", true));
        assert_eq!(script(&st(json!({"Kind":"Script"}))), say("Aucun script n'est choisi."));
        assert_eq!((base64(b"M"), base64(b"Ma"), base64(b"Man")), ("TQ==".into(), "TWE=".into(), "TWFu".into()));
    }
    #[test]
    fn steps_run_in_order_and_stop_at_the_first_failure() {
        let f = std::env::temp_dir().join(format!("orbit run {}.txt", std::process::id()));
        let echo = |t: &str| st(json!({"Kind":"Script","Source":"Commande","Shell":"Cmd","Code":format!("echo {t}>>\"{}\"", f.display()),"Hidden":true,"WaitForExit":true}));
        let mut off = echo("jamais");
        if let Step::Script { enabled, .. } = &mut off { *enabled = false }
        let bad = st(json!({"Kind":"Script","Source":"Commande","Shell":"Cmd","Code":"exit 3","Hidden":true,"WaitForExit":true}));
        let a = Action { steps: vec![echo("un"), off, st(json!({"Kind":"Attendre","Seconds":0.1})), echo("deux"), bad, echo("trois")], ..Default::default() };
        assert_eq!(run(&a), say("Étape 5 · Le script s'est terminé avec une erreur (code 3)."));
        let text = std::fs::read_to_string(&f).unwrap();
        std::fs::remove_file(f).unwrap();
        assert_eq!(text.split_whitespace().collect::<Vec<_>>(), ["un", "deux"]);
    }
    #[test]
    fn missing_targets_give_a_readable_message() {
        let a = |t: &str| Action { steps: vec![Step::open(t)], ..Default::default() };
        assert_eq!(run(&a("C:\\absent-xyz\\rien.exe")), say("« C:\\absent-xyz\\rien.exe » est introuvable."));
        assert!(matches!(run(&a(" ")), Err(Stop::Say(_))));
        assert!(matches!(run(&Action::default()), Err(Stop::Say(_))));
    }
}
