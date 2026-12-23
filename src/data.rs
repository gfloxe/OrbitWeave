//! Données de l'app, au même format que l'ancienne version. Les champs inconnus sont conservés.
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

fn yes() -> bool { true }

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Action {
    pub group: String,
    pub group_icon: String,
    pub name: String,
    pub icon: String,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub use_symbol: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon_file: Option<String>,
    pub id: String,
    pub parent_id: Option<String>,
    pub steps: Vec<Step>,
    pub badge_count: i32,
    pub group_visible: bool,
    pub group_type: String,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for Action {
    fn default() -> Self {
        Action {
            group: "Raccourcis".into(), group_icon: "✦".into(), name: "Nouvelle action".into(), icon: "✦".into(),
            use_symbol: false, icon_file: None, id: new_id(), parent_id: None, steps: vec![], badge_count: 0,
            group_visible: true, group_type: "Ordinaire".into(), extra: Map::new(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(tag = "Kind")]
pub enum Step {
    #[serde(rename = "Ouvrir", rename_all = "PascalCase")]
    Open {
        #[serde(default)] target: String,
        #[serde(default)] arguments: String,
        #[serde(default = "yes")] reuse_existing: bool,
        #[serde(default = "new_id")] id: String,
        #[serde(default = "yes")] enabled: bool,
        #[serde(flatten)] extra: Map<String, Value>,
    },
    #[serde(rename = "Script", rename_all = "PascalCase")]
    Script {
        #[serde(default)] source: Source,
        #[serde(default)] path: String,
        #[serde(default)] code: String,
        #[serde(default)] shell: Shell,
        #[serde(default)] hidden: bool,
        #[serde(default)] admin: bool,
        #[serde(default)] wait_for_exit: bool,
        #[serde(default = "new_id")] id: String,
        #[serde(default = "yes")] enabled: bool,
        #[serde(flatten)] extra: Map<String, Value>,
    },
    #[serde(rename = "Attendre", rename_all = "PascalCase")]
    Wait {
        #[serde(default = "one")] seconds: f64,
        #[serde(default = "new_id")] id: String,
        #[serde(default = "yes")] enabled: bool,
        #[serde(flatten)] extra: Map<String, Value>,
    },
}
fn one() -> f64 { 1. }
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Source { #[default] Fichier, Commande }
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
pub enum Shell { #[default] Auto, PowerShell, Cmd }

impl Step {
    pub fn open(target: &str) -> Step {
        Step::Open { target: target.into(), arguments: String::new(), reuse_existing: true, id: new_id(), enabled: true, extra: Map::new() }
    }
    pub fn enabled(&self) -> bool {
        match self { Step::Open { enabled, .. } | Step::Script { enabled, .. } | Step::Wait { enabled, .. } => *enabled }
    }
}
impl Action {
    /// Cible de la première étape « Ouvrir ».
    pub fn target(&self) -> &str {
        self.steps.iter().find_map(|s| if let Step::Open { target, .. } = s { Some(target.as_str()) } else { None }).unwrap_or("")
    }
    /// Carte-dossier : rien à lancer, elle ne sert qu'à ouvrir ses sous-cartes.
    pub fn folder_only(&self) -> bool {
        self.steps.iter().all(|s| matches!(s, Step::Open { target, .. } if target.trim().is_empty()))
    }
}

pub fn new_id() -> String {
    let g = unsafe { windows::Win32::System::Com::CoCreateGuid() }.unwrap_or_default();
    format!("{g:?}").to_lowercase()
}
/// Comparaison de noms de section : sans casse ni espaces autour.
pub fn same(a: &str, b: &str) -> bool { a.trim().to_lowercase() == b.trim().to_lowercase() }

// --------------------------------------------------------------------------- arbre

pub fn children<'a>(list: &'a [Action], id: &str) -> Vec<&'a Action> {
    list.iter().filter(|a| a.parent_id.as_deref() == Some(id)).collect()
}
/// Nombre de parents. Une boucle s'arrête au premier déjà-vu.
pub fn depth(list: &[Action], id: &str) -> usize { ancestors(list, id).len() }
pub fn ancestors<'a>(list: &'a [Action], id: &str) -> Vec<&'a Action> {
    let find = |id: &str| list.iter().find(|a| a.id == id);
    let mut seen = HashSet::from([id.to_string()]);
    let mut out = vec![];
    let mut cur = find(id).and_then(|a| a.parent_id.clone());
    while let Some(p) = cur.as_deref().and_then(find) {
        if !seen.insert(p.id.clone()) { break }
        out.insert(0, p);
        cur = p.parent_id.clone();
    }
    out
}
/// Un parent disparu ou une boucle ne doit jamais faire disparaître une carte.
fn repair(list: &mut [Action]) -> bool {
    let mut changed = false;
    let ids: HashSet<String> = list.iter().map(|a| a.id.clone()).collect();
    for a in list.iter_mut() {
        if a.parent_id.as_ref().is_some_and(|p| *p == a.id || !ids.contains(p)) { a.parent_id = None; changed = true }
    }
    for i in 0..list.len() {
        let mut seen = HashSet::from([list[i].id.clone()]);
        let mut cur = list[i].parent_id.clone();
        while let Some(id) = cur {
            if !seen.insert(id.clone()) { list[i].parent_id = None; changed = true; break }
            cur = list.iter().find(|a| a.id == id).and_then(|a| a.parent_id.clone());
        }
    }
    // Une sous-carte appartient toujours à la section de sa racine.
    for i in 0..list.len() {
        let Some(root) = ancestors(list, &list[i].id).first().map(|r| (r.group.clone(), r.group_icon.clone(), r.group_visible, r.group_type.clone())) else { continue };
        let a = &mut list[i];
        if (&a.group, &a.group_icon, a.group_visible, &a.group_type) != (&root.0, &root.1, root.2, &root.3) {
            (a.group, a.group_icon, a.group_visible, a.group_type) = root;
            changed = true;
        }
    }
    changed
}

// --------------------------------------------------------------------------- fichiers

/// Écrit à côté puis remplace : une coupure ne laisse jamais un fichier tronqué.
pub fn write_atomic(path: &Path, text: &str) -> io::Result<()> {
    if let Some(d) = path.parent() { fs::create_dir_all(d)? }
    let tmp = PathBuf::from(format!("{}.tmp", path.display()));
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}
fn read(path: &Path) -> io::Result<String> {
    fs::read_to_string(path).map(|s| s.trim_start_matches('\u{feff}').to_string())
}
/// Un fichier illisible est mis de côté, jamais écrasé.
fn set_aside(path: &Path) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("{stem}.broken-{:04}{:02}{:02}-{:02}{:02}{:02}.json", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let _ = fs::copy(path, path.with_file_name(name));
}

pub fn parse_actions(json: &str) -> Result<(Vec<Action>, bool), String> {
    let Value::Array(items) = serde_json::from_str(json).map_err(|e| e.to_string())? else { return Err("pas une liste".into()) };
    let (mut out, mut changed) = (vec![], false);
    for v in items {
        let Value::Object(mut o) = v else { changed = true; continue };
        if !o.contains_key("Steps") {
            // Ancien format : une seule cible.
            let t = o.get("Target").and_then(Value::as_str).unwrap_or("").to_string();
            o.insert("Steps".into(), serde_json::to_value([Step::open(&t)]).unwrap());
            changed = true;
        }
        o.remove("Target");
        o.remove("Type");
        changed |= !o.contains_key("Id");
        if !o.contains_key("GroupType") {
            let g = o.get("Group").and_then(Value::as_str).unwrap_or("");
            let t = match g { "Fichiers" => "Fichiers", "Windows" | "Système" => "Système", _ => "Ordinaire" };
            o.insert("GroupType".into(), t.into());
            changed = true;
        }
        let mut a: Action = serde_json::from_value(Value::Object(o)).map_err(|e| e.to_string())?;
        a.id = a.id.to_lowercase();
        a.parent_id = a.parent_id.map(|p| p.to_lowercase());
        for s in &mut a.steps {
            if let Step::Wait { seconds, .. } = s { *seconds = seconds.clamp(0.1, 3600.) }
        }
        out.push(a);
    }
    changed |= repair(&mut out);
    Ok((out, changed))
}
pub fn load_actions(dir: &Path) -> Vec<Action> {
    let path = dir.join("actions.json");
    let Ok(text) = read(&path) else {
        if path.exists() { set_aside(&path) }
        return default_actions();
    };
    match parse_actions(&text) {
        Ok((list, changed)) => {
            if changed {
                let backup = dir.join("actions.backup.json");
                if backup.exists() || fs::copy(&path, &backup).is_ok() { let _ = save_actions(dir, &list); }
            }
            list
        }
        Err(_) => { set_aside(&path); default_actions() }
    }
}
pub fn save_actions(dir: &Path, list: &[Action]) -> io::Result<()> {
    write_atomic(&dir.join("actions.json"), &serde_json::to_string_pretty(list).map_err(io::Error::other)?)
}
pub fn default_actions() -> Vec<Action> {
    let a = |group: &str, gi: &str, name: &str, icon: &str, target: &str| Action {
        group: group.into(), group_icon: gi.into(), name: name.into(), icon: icon.into(), steps: vec![Step::open(target)],
        group_type: match group { "Fichiers" => "Fichiers", "Windows" => "Système", _ => "Ordinaire" }.into(), ..Default::default()
    };
    vec![
        a("Fichiers", "▣", "Explorateur", "▣", "explorer.exe"), a("Fichiers", "▣", "Documents", "◇", "shell:Personal"),
        a("Web", "◎", "Navigateur", "◎", "https://www.google.com"), a("Web", "◎", "YouTube", "▶", "https://www.youtube.com"),
        a("Outils", "⌗", "Calculatrice", "⌗", "calc.exe"), a("Outils", "⌗", "Bloc-notes", "≡", "notepad.exe"),
        a("Windows", "⚙", "Paramètres", "⚙", "ms-settings:"), a("Windows", "⚙", "Gestionnaire", "▤", "taskmgr.exe"),
        a("Accès", "↓", "Téléchargements", "↓", "shell:Downloads"), a("Accès", "↓", "Bureau", "□", "shell:Desktop"),
        a("Média", "♫", "Musique", "♪", "shell:My Music"), a("Social", "◌", "Courriel", "✉", "https://mail.google.com"),
    ]
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Settings {
    pub version: i32,
    pub control: bool,
    pub alt: bool,
    pub shift: bool,
    pub win: bool,
    pub key: String,
    pub theme: String,
    pub animation: String,
    pub hold_select: bool,
    pub idle: String,
    pub open_behavior: String,
    pub section_behavior: String,
    pub interface_profile: String,
    pub animation_scale: Option<f64>,
    pub idle_opacity: Option<f64>,
    pub glass_opacity: f64,
    pub branch_close_seconds: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for Settings {
    fn default() -> Self {
        Settings {
            version: 2, control: true, alt: true, shift: false, win: false, key: "Space".into(), theme: "Verre liquide".into(),
            animation: "Normal".into(), hold_select: true, idle: "Visible".into(), open_behavior: "Au clic".into(),
            section_behavior: "Au survol".into(), interface_profile: ORIGIN.into(), animation_scale: None, idle_opacity: None,
            glass_opacity: 1., branch_close_seconds: 4., extra: Map::new(),
        }
    }
}
impl Settings {
    pub fn motion(&self) -> f64 {
        self.animation_scale.unwrap_or(match self.animation.as_str() { "Rapide" => 0.6, "Lent" => 1.55, _ => 1. }).clamp(0.4, 2.5)
    }
    pub fn rest_opacity(&self) -> f64 {
        self.idle_opacity.unwrap_or(match self.idle.as_str() {
            "SemiTransparent" | "Semi-transparente" => 0.5, "PresqueInvisible" | "Presque invisible" => 0.15, _ => 1.,
        }).clamp(0.1, 1.)
    }
    /// L'ancien réglage par paliers suit, pour que l'ancienne app relise la même chose.
    pub fn set_motion(&mut self, scale: f64) {
        let v = scale.clamp(0.4, 2.5);
        self.animation_scale = Some(v);
        self.animation = nearest(v, &[("Rapide", 0.6), ("Normal", 1.), ("Lent", 1.55)]);
    }
    pub fn set_rest_opacity(&mut self, o: f64) {
        let v = o.clamp(0.1, 1.);
        self.idle_opacity = Some(v);
        self.idle = nearest(v, &[("Visible", 1.), ("SemiTransparent", 0.5), ("PresqueInvisible", 0.15)]);
    }
    /// Valeurs d'origine ; le profil, le thème enregistré et les champs inconnus restent.
    pub fn reset(&mut self) {
        let d = Settings { interface_profile: self.interface_profile.clone(), theme: self.theme.clone(), extra: self.extra.clone(), ..Default::default() };
        *self = d;
        self.set_motion(1.);
        self.set_rest_opacity(1.);
    }
    fn normalize(&mut self) {
        self.glass_opacity = self.glass_opacity.clamp(0.4, 1.4);
        self.branch_close_seconds = ((self.branch_close_seconds * 2.).round() / 2.).clamp(0.5, 20.);
    }
    pub fn save(&mut self, dir: &Path) -> io::Result<()> {
        self.version = 2;
        self.normalize();
        write_atomic(&dir.join("settings.json"), &serde_json::to_string_pretty(self).map_err(io::Error::other)?)
    }
    pub fn load(dir: &Path) -> Settings {
        let path = dir.join("settings.json");
        let mut s: Settings = match read(&path) {
            Ok(t) => serde_json::from_str(&t).unwrap_or_else(|_| { set_aside(&path); Settings::default() }),
            Err(_) => Settings::default(),
        };
        s.normalize();
        s
    }
}

fn nearest(v: f64, l: &[(&str, f64)]) -> String { l.iter().min_by(|a, b| (a.1 - v).abs().total_cmp(&(b.1 - v).abs())).unwrap().0.into() }

pub const ORIGIN: &str = "Origine";
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Pt { pub x: f64, pub y: f64 }
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Stack { pub x: f64, pub y: f64, pub side: i32 }
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct CardGroup { pub section: String, pub cards: Vec<String>, pub x: f64, pub y: f64 }
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct LayoutData {
    pub hub: Option<Pt>,
    pub sections: BTreeMap<String, Pt>,
    pub attachments: BTreeMap<String, Pt>,
    pub stacks: BTreeMap<String, Stack>,
    /// L'ordre alphabétique des clés compte : la première colonne qui réclame une carte l'obtient.
    pub card_groups: BTreeMap<String, CardGroup>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
pub type Styles = BTreeMap<String, BTreeMap<String, String>>;
/// Élément libre ajouté à la main : texte, image ou forme.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Custom {
    pub id: String,
    pub parent: String,
    pub kind: String,
    pub content: String,
    pub group: String,
    pub attach_to: String,
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for Custom {
    fn default() -> Self {
        Custom { id: String::new(), parent: "wheel".into(), kind: "Text".into(), content: "Texte".into(), group: String::new(), attach_to: String::new(), x: 0., y: 0., width: 120., height: 32., extra: Map::new() }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default, rename_all = "PascalCase")]
pub struct Profile {
    pub schema: i32,
    pub name: String,
    pub tokens: BTreeMap<String, String>,
    pub elements: Styles,
    /// Élément → état (Hover, Pressed, Disabled) → valeurs.
    pub states: BTreeMap<String, Styles>,
    pub animations: Styles,
    pub custom_elements: BTreeMap<String, Custom>,
    pub resolutions: BTreeMap<String, Styles>,
    pub layout: LayoutData,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}
impl Default for Profile {
    fn default() -> Self {
        Profile {
            schema: 6, name: ORIGIN.into(), tokens: BTreeMap::new(), elements: Styles::new(), states: BTreeMap::new(), animations: Styles::new(),
            custom_elements: BTreeMap::new(), resolutions: BTreeMap::new(), layout: LayoutData::default(), extra: Map::new(),
        }
    }
}
pub fn lookup<'a, T>(m: &'a BTreeMap<String, T>, name: &str) -> Option<&'a T> {
    m.get(name).or_else(|| m.iter().find(|(k, _)| same(k, name)).map(|(_, v)| v))
}
pub fn clean_name(name: &str) -> String {
    let kept: String = name.chars().filter(|c| !r#"<>:"/\|?*"#.contains(*c) && !c.is_control()).collect();
    let s: String = kept.split_whitespace().collect::<Vec<_>>().join(" ").trim_matches('.').chars().take(40).collect();
    if s.trim().is_empty() { "Profil".into() } else { s.trim().into() }
}
pub fn profile_path(dir: &Path, name: &str) -> PathBuf { dir.join("ui").join("profiles").join(format!("{}.json", clean_name(name))) }
/// Profils enregistrés, sans « Origine ».
pub fn profile_names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = fs::read_dir(dir.join("ui").join("profiles")).into_iter().flatten().flatten().map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("json")))
        .filter_map(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned())).filter(|n| !n.contains(".broken-") && !same(n, ORIGIN)).collect();
    v.sort_by_key(|n| n.to_lowercase());
    v
}
pub fn unique_name(dir: &Path, wanted: &str) -> String {
    let (base, taken) = (clean_name(wanted), profile_names(dir));
    let free = |n: &String| !same(n, ORIGIN) && !taken.iter().any(|t| same(t, n));
    std::iter::once(base.clone()).chain((2..).map(|i| format!("{base} ({i})"))).find(free).unwrap()
}
impl Profile {
    pub fn parse(json: &str) -> Result<Profile, String> {
        let p: Profile = serde_json::from_str(json).map_err(|e| e.to_string())?;
        if !(1..=6).contains(&p.schema) { return Err("version inconnue".into()) }
        if p.layout.stacks.values().any(|s| !(-1..=1).contains(&s.side)) { return Err("pile invalide".into()) }
        Ok(p)
    }
    /// Profil actif ; `Origine` s'il est absent ou illisible.
    pub fn load(dir: &Path, name: &str) -> Profile {
        if name == ORIGIN { return Profile::default() }
        let path = profile_path(dir, name);
        let Ok(text) = read(&path) else { return Profile::default() };
        match Profile::parse(&text) {
            Ok(p) => Profile { name: name.into(), ..p },
            Err(_) => { set_aside(&path); Profile::default() }
        }
    }
    /// « Origine » n'est jamais écrit.
    pub fn save(&self, dir: &Path) -> io::Result<()> {
        if same(&self.name, ORIGIN) { return Ok(()) }
        let p = Profile { schema: 6, ..self.clone() };
        write_atomic(&profile_path(dir, &self.name), &serde_json::to_string_pretty(&p).map_err(io::Error::other)?)
    }
    /// Range sous le nouveau nom tout ce qui portait celui de la section.
    pub fn rename_section(&mut self, old: &str, new: &str) {
        fn key<T>(m: &mut BTreeMap<String, T>, old: &str, new: &str) {
            if let Some(k) = m.keys().find(|k| same(k, old)).cloned() { let v = m.remove(&k).unwrap(); m.insert(new.into(), v); }
        }
        fn ids<T>(m: &mut BTreeMap<String, T>, old: &str, new: &str) {
            for k in m.keys().cloned().collect::<Vec<_>>() {
                let Some((part, name)) = k.split_once(':') else { continue };
                let of_section = ["wheel.section", "wheel.label", "wheel.badge", "wheel.spoke"].iter().any(|p| part.starts_with(p));
                if of_section && same(name, old) { let (n, v) = (format!("{part}:{new}"), m.remove(&k).unwrap()); m.insert(n, v); }
            }
        }
        key(&mut self.layout.sections, old, new);
        key(&mut self.layout.stacks, old, new);
        for g in self.layout.card_groups.values_mut().filter(|g| same(&g.section, old)) { g.section = new.into() }
        ids(&mut self.layout.attachments, old, new);
        ids(&mut self.elements, old, new);
        ids(&mut self.states, old, new);
        ids(&mut self.animations, old, new);
        for b in self.resolutions.values_mut() { ids(b, old, new) }
        for c in self.custom_elements.values_mut() {
            if c.attach_to.split_once(':').is_some_and(|(p, n)| p == "wheel.section" && same(n, old)) { c.attach_to = format!("wheel.section:{new}") }
        }
    }
    pub fn style(&self, id: &str, screen_width: i32) -> HashMap<&str, &str> { self.style_in(id, screen_width, None) }
    /// Animation d'un élément quand son état change : modèle, puis élément.
    pub fn animation(&self, id: &str) -> HashMap<&str, &str> {
        [id.split(':').next().unwrap_or(id), id].iter().filter_map(|k| self.animations.get(*k)).flatten().map(|(k, v)| (k.as_str(), v.as_str())).collect()
    }
    pub fn has_states(&self, id: &str) -> bool { self.states.contains_key(id) || self.states.contains_key(id.split(':').next().unwrap_or(id)) }
    /// Surcharges d'un élément : modèle, élément, taille d'écran, puis état.
    pub fn style_in(&self, id: &str, screen_width: i32, state: Option<&str>) -> HashMap<&str, &str> {
        let template = id.split(':').next().unwrap_or(id);
        let band = match screen_width { ..1366 => "Small", ..1920 => "Medium", ..2560 => "Large", _ => "ExtraLarge" };
        let mut out = HashMap::new();
        for m in [Some(&self.elements), self.resolutions.get(band)].into_iter().flatten() {
            for k in [template, id] {
                if let Some(v) = m.get(k) { out.extend(v.iter().map(|(k, v)| (k.as_str(), v.as_str()))) }
            }
        }
        for k in [template, id] {
            if let Some(v) = state.and_then(|s| self.states.get(k)?.get(s)) { out.extend(v.iter().map(|(k, v)| (k.as_str(), v.as_str()))) }
        }
        out
    }
    /// Avant le schéma 6, les déplacements étaient des décalages d'éléments. À refaire sans risque.
    pub fn migrate(&mut self, sections: &[(String, Pt)]) {
        let take = |e: &mut Styles, id: &str| -> Option<Pt> {
            let m = e.get_mut(id)?;
            let (x, y) = (m.remove("OffsetX"), m.remove("OffsetY"));
            if x.is_none() && y.is_none() { return None }
            let n = |v: Option<String>| v.and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(0.);
            Some(Pt { x: n(x), y: n(y) })
        };
        let add = |a: Pt, b: Pt| Pt { x: a.x + b.x, y: a.y + b.y };
        for (name, auto) in sections {
            if let Some(d) = take(&mut self.elements, &format!("wheel.section:{name}")) {
                let from = lookup(&self.layout.sections, name).copied().unwrap_or(*auto);
                self.layout.sections.insert(name.clone(), add(from, d));
            }
        }
        for id in self.elements.keys().cloned().collect::<Vec<_>>() {
            let t = id.split(':').next().unwrap();
            if !["wheel.hub", "wheel.search", "wheel.label", "wheel.label.title", "wheel.label.subtitle", "wheel.badge"].contains(&t) { continue }
            let Some(d) = take(&mut self.elements, &id) else { continue };
            if id == "wheel.hub" { self.layout.hub = Some(add(self.layout.hub.unwrap_or(Pt { x: 560., y: 560. }), d)) }
            else { let a = self.layout.attachments.entry(id).or_default(); *a = add(*a, d) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_round_trip_keeps_unknown_fields() {
        let json = r#"[{"Group":"Accès","GroupIcon":"↓","Name":"A","Icon":"x","Id":"ABCDEF","ParentId":null,"BadgeCount":3,"GroupVisible":true,"GroupType":"Ordinaire","Futur":[1,2],
          "Steps":[{"Id":"1","Kind":"Ouvrir","Enabled":true,"Target":"calc.exe","Arguments":"","ReuseExisting":true,"Plus":7},{"Kind":"Attendre","Seconds":9999,"Id":"2","Enabled":false},
          {"Kind":"Script","Source":"Commande","Code":"dir","Shell":"Cmd","Id":"3"}]}]"#;
        let (list, changed) = parse_actions(json).unwrap();
        assert!(!changed);
        assert_eq!((list[0].target(), list[0].id.as_str()), ("calc.exe", "abcdef"));
        assert!(matches!(list[0].steps[1], Step::Wait { seconds, enabled: false, .. } if seconds == 3600.));
        let text = serde_json::to_string(&list).unwrap();
        assert!(text.contains(r#""Futur":[1,2]"#) && text.contains(r#""Plus":7"#) && !text.contains("IconFile"));
        assert_eq!(parse_actions(&text).unwrap().0, list);
    }
    #[test]
    fn old_format_becomes_one_open_step() {
        let (list, changed) = parse_actions(r#"[{"Group":"Windows","Name":"P","Type":"Site","Target":"ms-settings:"}, 5]"#).unwrap();
        assert!(changed && list.len() == 1);
        assert_eq!((list[0].target(), list[0].group_type.as_str()), ("ms-settings:", "Système"));
    }
    #[test]
    fn repair_lifts_orphans_and_loops() {
        let a = |id: &str, p: Option<&str>, g: &str| Action { id: id.into(), parent_id: p.map(Into::into), group: g.into(), ..Default::default() };
        let mut l = vec![a("a", Some("b"), "X"), a("b", Some("a"), "X"), a("c", Some("zz"), "Y"), a("d", Some("c"), "Z"), a("e", Some("e"), "Z")];
        assert!(repair(&mut l));
        assert_eq!(l.iter().filter(|a| a.parent_id.is_none()).count(), 3);
        assert_eq!(l[3].group, "Y");
        assert!(!repair(&mut l));
    }
    #[test]
    fn broken_files_are_set_aside_not_lost() {
        let d = std::env::temp_dir().join(format!("orbit-test-{}", std::process::id()));
        fs::create_dir_all(&d).unwrap();
        for f in ["actions.json", "settings.json"] { fs::write(d.join(f), "{cassé").unwrap() }
        assert!(!load_actions(&d).is_empty());
        assert_eq!(Settings::load(&d).key, "Space");
        let kept = fs::read_dir(&d).unwrap().filter(|e| e.as_ref().unwrap().file_name().to_string_lossy().contains(".broken-")).count();
        assert_eq!((kept, fs::read_to_string(d.join("actions.json")).unwrap().as_str()), (2, "{cassé"));
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn a_profile_survives_a_save_and_origin_is_never_written() {
        let d = std::env::temp_dir().join(format!("orbit-profil-{}", std::process::id()));
        let json = r#"{"Schema":4,"Name":"x","Tokens":{},"Themes":{"Sombre":{"A":"1"}},"Elements":{"wheel.label:Web":{"Width":"90"}},"States":{"wheel.hub":{"Hover":{"Scale":"1.1"}}},
            "Animations":{"wheel.hub":{"Type":"Fade"}},"CustomElements":{"c1":{"Id":"c1","AttachTo":"wheel.section:web","Neuf":3}},"Resolutions":{},"Layout":{"Hub":null,"Sections":{"Web":{"X":1,"Y":2}},
            "Attachments":{"wheel.label.title:Web":{"X":3,"Y":0}},"Stacks":{"Web":{"X":1,"Y":1,"Side":-1}},"CardGroups":{"g001":{"Section":"WEB","Cards":["A"],"X":0,"Y":0}}},"Futur":true}"#;
        let mut p = Profile { name: "Mon interface".into(), ..Profile::parse(json).unwrap() };
        p.save(&d).unwrap();
        let mut back = Profile::load(&d, "Mon interface");
        p.schema = 6;
        assert_eq!(back, p);
        assert!(back.extra.contains_key("Futur") && back.extra.contains_key("Themes") && back.custom_elements["c1"].extra["Neuf"] == 3);
        back.rename_section("web", "Sites");
        let l = &back.layout;
        assert!(l.sections.contains_key("Sites") && l.stacks.contains_key("Sites") && l.card_groups["g001"].section == "Sites" && l.attachments.contains_key("wheel.label.title:Sites"));
        assert!(back.elements.contains_key("wheel.label:Sites") && back.custom_elements["c1"].attach_to == "wheel.section:Sites");
        assert_eq!((unique_name(&d, "Mon interface"), unique_name(&d, "origine"), clean_name(" a/b  : c. ")), ("Mon interface (2)".into(), "origine (2)".into(), "ab c".into()));
        Profile::default().save(&d).unwrap();
        assert_eq!(profile_names(&d), ["Mon interface"]);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn sliders_also_write_the_old_presets() {
        let mut s = Settings::default();
        s.set_motion(9.);
        s.set_rest_opacity(0.4);
        assert_eq!((s.motion(), s.animation.as_str(), s.rest_opacity(), s.idle.as_str()), (2.5, "Lent", 0.4, "SemiTransparent"));
        s.extra.insert("Language".into(), "x".into());
        s.reset();
        assert!(s.key == "Space" && s.motion() == 1. && s.extra.len() == 1);
    }
    #[test]
    fn offsets_from_old_profiles_move_into_the_layout_once() {
        let mut p = Profile::parse(r#"{"Schema":2,"Elements":{"wheel.section:Web":{"OffsetX":"10","Width":"61"},"wheel.hub":{"OffsetY":"-4"}}}"#).unwrap();
        for _ in 0..2 { p.migrate(&[("Web".into(), Pt { x: 100., y: 50. })]) }
        assert_eq!(p.layout.sections["Web"], Pt { x: 110., y: 50. });
        assert_eq!(p.layout.hub, Some(Pt { x: 560., y: 556. }));
        assert_eq!(p.style("wheel.section:Web", 1920)["Width"], "61");
    }
}
