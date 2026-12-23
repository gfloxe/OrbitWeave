//! Modifications des boutons et de la disposition, avec un seul historique. Sans Windows.
use crate::data::{self, Action, LayoutData, ORIGIN, Profile, Step, new_id, same};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::path::PathBuf;
use std::rc::Rc;
use std::{fs, io};

pub const NEW_BUTTON: &str = "Nouveau bouton";
const NEW_SECTION: &str = "Nouvelle section";
/// La roue n'affiche pas plus de sections.
pub const MAX_SECTIONS: usize = 9;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Face { Auto, Symbol(String), File(String) }

/// Une modification demandée par la roue ou par les réglages. Une cible disparue ne change rien.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Op {
    Name(String, String),
    Face(String, Face),
    /// Étape à ajouter, et nom donné au bouton s'il n'en a pas encore de vrai.
    AddStep(String, Step, Option<String>),
    SetStep(String, usize, Step),
    MoveStep(String, usize, usize),
    RemoveStep(String, usize),
    New { section: String, parent: Option<String> },
    Known { section: String, name: String, icon: String, target: String },
    Duplicate(String),
    Delete(String),
    Move(String, String),
    RenameSection(String, String),
    SectionIcon(String, String),
    DeleteSection(String),
    /// Fichiers ou lien déposés : sur un bouton (à la place de ses étapes ou à la suite), ou nouveau bouton.
    Drop { card: Option<String>, section: String, replace: bool, steps: Vec<Step> },
}
#[derive(Debug, Default)]
pub struct Done {
    pub actions: Vec<Action>,
    /// Section à renommer aussi dans la disposition.
    pub renamed: Option<(String, String)>,
    /// Élément de la roue à sélectionner ensuite.
    pub select: Option<String>,
    /// Ce qui vient d'être supprimé, pour proposer d'annuler.
    pub removed: Option<String>,
}

pub fn members<'a>(l: &'a [Action], section: &str) -> Vec<&'a Action> { l.iter().filter(|a| same(&a.group, section)).collect() }
fn inside<'a>(l: &'a [Action], id: &str) -> Vec<&'a Action> { l.iter().filter(|a| data::ancestors(l, &a.id).iter().any(|p| p.id == id)).collect() }
fn blank(like: &Action) -> Action {
    Action { group: like.group.clone(), group_icon: like.group_icon.clone(), group_type: like.group_type.clone(), group_visible: like.group_visible, name: NEW_BUTTON.into(), ..Default::default() }
}
fn after(l: &[Action], id: &str) -> usize {
    let last = inside(l, id).last().map_or(id, |a| a.id.as_str()).to_string();
    l.iter().position(|a| a.id == last).map_or(l.len(), |i| i + 1)
}
/// Un bouton sans vrai nom prend celui de ce qu'il ouvre.
fn automatic_name(a: &Action) -> bool {
    a.name.trim().is_empty() || a.name == NEW_BUTTON || a.name == "Nouvelle action" || a.steps.iter().any(|s| matches!(s, Step::Open { .. }) && describe(s) == a.name)
}
fn name_after_target(a: &mut Action, given: Option<&str>) {
    let found = given.map(str::to_string).or_else(|| a.steps.iter().find(|s| matches!(s, Step::Open { .. })).map(describe));
    // Une adresse encore en cours de saisie (« https:// ») ne donne pas de nom.
    if let Some(n) = found.filter(|n| !n.trim().is_empty() && n != "(vide)" && !n.ends_with(':') && !n.contains("//")) { a.name = n.trim().into() }
}
/// Une section vidée garde sa place grâce à un bouton vide.
fn keep_section(l: &mut Vec<Action>, gone: &Action, at: usize) {
    if members(l, &gone.group).is_empty() { l.insert(at.min(l.len()), blank(gone)) }
}

pub fn apply(op: &Op, list: &[Action]) -> Result<Done, String> {
    let mut l = list.to_vec();
    let mut out = Done::default();
    let find = |l: &[Action], id: &str| l.iter().position(|a| a.id == id);
    let card = |id: &str| Some(format!("wheel.card:{id}"));
    let id = match op {
        Op::Name(i, _) | Op::Face(i, _) | Op::AddStep(i, ..) | Op::SetStep(i, ..) | Op::MoveStep(i, ..) | Op::RemoveStep(i, _) | Op::Duplicate(i) | Op::Delete(i) | Op::Move(i, _) | Op::Drop { card: Some(i), .. } => Some(i),
        _ => None,
    };
    let at = match id { Some(i) => match find(&l, i) { Some(n) => n, None => return Ok(Done { actions: l, ..out }) }, None => 0 };
    match op {
        Op::Name(_, n) => l[at].name = n.clone(),
        Op::Face(_, f) => {
            let a = &mut l[at];
            (a.use_symbol, a.icon_file) = (matches!(f, Face::Symbol(_)), if let Face::File(p) = f { Some(p.clone()) } else { None });
            if let Face::Symbol(s) = f { a.icon = s.clone() }
        }
        Op::AddStep(_, s, name) => {
            let auto = automatic_name(&l[at]);
            l[at].steps.push(s.clone());
            if auto { name_after_target(&mut l[at], name.as_deref()) }
        }
        Op::SetStep(_, i, s) => if *i < l[at].steps.len() {
            let auto = automatic_name(&l[at]);
            l[at].steps[*i] = s.clone();
            if auto { name_after_target(&mut l[at], None) }
        },
        Op::MoveStep(_, from, to) => if from.max(to) < &l[at].steps.len() { let s = l[at].steps.remove(*from); l[at].steps.insert(*to, s) },
        Op::RemoveStep(_, i) => if *i < l[at].steps.len() { l[at].steps.remove(*i); },
        Op::Drop { card: Some(_), replace, steps, .. } => if let Some(first) = steps.first() {
            let a = &mut l[at];
            let auto = automatic_name(a) || a.steps.first().is_some_and(|s| name_of(s) == a.name);
            if *replace || a.steps.is_empty() { (a.steps, a.use_symbol) = (steps.clone(), false); if auto { a.name = name_of(first) } }
            else {
                a.steps.extend(steps.iter().cloned());
                if auto && let Some(n) = a.steps.iter().map(name_of).find(|n| !n.is_empty() && n != "(vide)") { a.name = n }
            }
        },
        Op::Drop { card: None, section, steps, .. } => if let (Some(like), Some(first)) = (members(&l, section).last().copied(), steps.first()) {
            let a = Action { name: name_of(first), steps: steps.clone(), ..blank(like) };
            let i = after(&l, &like.id);
            out.select = card(&a.id);
            l.insert(i, a);
        },
        Op::New { section, parent } => {
            let Some(like) = parent.as_ref().map_or(members(&l, section).last().copied(), |p| l.iter().find(|a| a.id == *p)) else { return Ok(Done { actions: l, ..out }) };
            let mut a = blank(like);
            a.parent_id = parent.clone();
            let i = after(&l, &like.id);
            out.select = card(&a.id);
            l.insert(i, a);
        }
        Op::Known { section, name, icon, target } => {
            let mut d = apply(&Op::New { section: section.clone(), parent: None }, &l)?;
            if let Some(a) = d.select.as_deref().and_then(|s| s.strip_prefix("wheel.card:")).and_then(|i| find(&d.actions, i)) {
                let a = &mut d.actions[a];
                (a.name, a.icon, a.steps) = (name.clone(), icon.clone(), vec![Step::open(target)]);
            }
            return Ok(d);
        }
        Op::Duplicate(i) => {
            let mut a = l[at].clone();
            a.id = new_id();
            a.name = format!("{} (copie)", a.name);
            for s in &mut a.steps { match s { Step::Open { id, .. } | Step::Script { id, .. } | Step::Wait { id, .. } => *id = new_id() } }
            out.select = card(&a.id);
            let i = after(&l, i);
            l.insert(i, a);
        }
        Op::Delete(i) => {
            let gone = l[at].clone();
            let kids: Vec<String> = inside(&l, i).iter().map(|a| a.id.clone()).collect();
            out.removed = Some(match kids.len() { 0 => format!("« {} »", gone.name), 1 => format!("« {} » et sa sous-carte", gone.name), n => format!("« {} » et ses {n} sous-cartes", gone.name) });
            l.retain(|a| a.id != *i && !kids.contains(&a.id));
            keep_section(&mut l, &gone, at);
            out.select = Some(format!("wheel.section:{}", gone.group.trim()));
        }
        Op::Move(i, section) => {
            let Some(to) = members(&l, section).first().map(|a| (a.group.clone(), a.group_icon.clone(), a.group_type.clone(), a.group_visible)) else { return Ok(Done { actions: l, ..out }) };
            if l[at].parent_id.is_none() && same(&l[at].group, section) { return Ok(Done { actions: l, ..out }) }
            let gone = l[at].clone();
            let ids: Vec<String> = std::iter::once(i.clone()).chain(inside(&l, i).iter().map(|a| a.id.clone())).collect();
            let (mut moving, rest): (Vec<_>, Vec<_>) = l.into_iter().partition(|a| ids.contains(&a.id));
            l = rest;
            for a in &mut moving {
                (a.group, a.group_icon, a.group_type, a.group_visible) = to.clone();
                if a.id == *i { a.parent_id = None }
            }
            keep_section(&mut l, &gone, at);
            let end = l.iter().rposition(|a| same(&a.group, section)).map_or(l.len(), |n| n + 1);
            l.splice(end..end, moving);
            out.select = card(i);
        }
        Op::RenameSection(old, new) => {
            let new = new.trim();
            if new.is_empty() { return Err("Le nom de la section ne peut pas être vide.".into()) }
            if !same(old, new) && !members(&l, new).is_empty() { return Err(format!("Une section « {} » existe déjà.", members(&l, new)[0].group.trim())) }
            for a in l.iter_mut().filter(|a| same(&a.group, old)) { a.group = new.into() }
            out.renamed = Some((old.trim().into(), new.into()));
            out.select = Some(format!("wheel.section:{new}"));
        }
        Op::SectionIcon(s, icon) => for a in l.iter_mut().filter(|a| same(&a.group, s)) { a.group_icon = icon.clone() },
        Op::DeleteSection(s) => {
            let n = members(&l, s).len();
            if n == l.len() { return Err("C'est la dernière section : garde-la, ou crée-en une autre d'abord.".into()) }
            out.removed = Some(format!("La section « {} » et {}", s.trim(), if n == 1 { "son bouton".into() } else { format!("ses {n} boutons") }));
            l.retain(|a| !same(&a.group, s));
        }
    }
    out.actions = l;
    Ok(out)
}
/// Section neuve, avec un bouton vide, juste après celle donnée.
pub fn new_section(list: &[Action], previous: Option<&str>) -> (Vec<Action>, String) {
    let name = std::iter::once(NEW_SECTION.to_string()).chain((2..).map(|n| format!("{NEW_SECTION} {n}"))).find(|n| members(list, n).is_empty()).unwrap();
    let mut l = list.to_vec();
    let at = previous.and_then(|p| l.iter().rposition(|a| same(&a.group, p))).map_or(l.len(), |i| i + 1);
    l.insert(at, blank(&Action { group: name.clone(), ..Default::default() }));
    (l, name)
}

/// Nom tiré d'une étape déposée.
pub fn name_of(s: &Step) -> String {
    match s { Step::Script { path, .. } => std::path::Path::new(path).file_stem().map(|n| n.to_string_lossy().into()).unwrap_or_default(), s => describe(s) }
}
/// Ce que deviennent des fichiers ou un lien déposés, et ceux qui n'existent pas.
pub fn steps_for(items: &[String], exists: impl Fn(&str) -> bool) -> (Vec<Step>, Vec<String>) {
    let (mut steps, mut missing) = (vec![], vec![]);
    for i in items.iter().map(|i| i.trim()).filter(|i| !i.is_empty()) {
        if crate::drag::is_link(i) { steps.push(Step::open(i)) }
        else if !exists(i) { missing.push(i.into()) }
        else if i.to_lowercase().ends_with(".ps1") {
            steps.push(Step::Script { source: data::Source::Fichier, path: i.into(), code: String::new(), shell: Default::default(), hidden: false, admin: false, wait_for_exit: false, id: new_id(), enabled: true, extra: Default::default() })
        } else { steps.push(Step::open(i)) }
    }
    (steps, missing)
}
/// Une étape en une ligne : « Discord », « Attendre 2 s », « youtube.com ».
pub fn describe(s: &Step) -> String {
    let file = |p: &str| p.trim().rsplit(['\\', '/']).next().unwrap_or("").to_string();
    let or_empty = |s: String| if s.trim().is_empty() { "(vide)".into() } else { s };
    match s {
        Step::Wait { seconds, .. } => format!("Attendre {} s", number(*seconds)),
        Step::Script { source: data::Source::Commande, code, .. } => {
            let l = code.lines().next().unwrap_or("").trim();
            format!("Commande · {}", if l.chars().count() > 40 { l.chars().take(40).collect::<String>() + "…" } else { or_empty(l.into()) })
        }
        Step::Script { path, .. } => format!("Script · {}", or_empty(file(path))),
        Step::Open { target, .. } => {
            let t = target.trim();
            if t.is_empty() { return "(vide)".into() }
            let low = t.to_lowercase();
            if low.starts_with("shell:appsfolder\\") { return t[17..].split(['!', '_']).next().unwrap_or("").rsplit('.').next().unwrap_or("").into() }
            if let Some(r) = low.strip_prefix("https://").or(low.strip_prefix("http://")).filter(|r| !r.is_empty()) {
                let host = r.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("").split(':').next().unwrap_or("");
                return host.strip_prefix("www.").unwrap_or(host).into();
            }
            if t.contains(':') && !t.contains(['\\', '/']) { return t.into() }
            let cut = t.trim_end_matches(['\\', '/']);
            if cut.len() <= 2 || t.ends_with("//") { return t.into() }
            let mut n = file(cut);
            while let Some((stem, ext)) = n.rsplit_once('.') {
                if stem.is_empty() || !["exe", "lnk", "url", "bat", "cmd", "appref-ms"].contains(&ext.to_lowercase().as_str()) { break }
                n = stem.into();
            }
            n
        }
    }
}
/// Nombre à la française, sans zéro inutile.
pub fn number(v: f64) -> String { let s = format!("{v:.2}"); s.trim_end_matches('0').trim_end_matches('.').replace('.', ",") }

// --------------------------------------------------------------------------- historique

#[derive(Clone)]
pub struct Snap { pub actions: Rc<Vec<Action>>, pub profile: Rc<Profile> }
impl PartialEq for Snap { fn eq(&self, o: &Snap) -> bool { self.actions == o.actions && self.profile == o.profile } }

/// Boutons et disposition en cours. Chaque geste garde l'état d'avant ; ce qui n'a pas changé est partagé.
pub struct Session { dir: PathBuf, pub now: Snap, undo: VecDeque<(Snap, Option<String>)>, redo: Vec<(Snap, Option<String>)>, saved: Snap }
impl Session {
    pub fn new(dir: PathBuf, actions: Vec<Action>, profile: Profile) -> Session {
        let now = Snap { actions: Rc::new(actions), profile: Rc::new(profile) };
        Session { dir, saved: now.clone(), now, undo: VecDeque::new(), redo: vec![] }
    }
    pub fn can_undo(&self) -> bool { !self.undo.is_empty() }
    pub fn can_redo(&self) -> bool { !self.redo.is_empty() }
    pub fn dirty(&self) -> bool { !Rc::ptr_eq(&self.now.actions, &self.saved.actions) || !Rc::ptr_eq(&self.now.profile, &self.saved.profile) }
    /// Les changements d'un même geste ne font qu'une entrée. Renvoie le nom du profil créé s'il a fallu quitter « Origine ».
    pub fn change(&mut self, actions: Option<Vec<Action>>, layout: Option<Profile>, gesture: Option<&str>) -> Option<String> {
        let mut next = self.now.clone();
        if let Some(a) = actions.filter(|a| *a != *next.actions) { next.actions = Rc::new(a) }
        let mut created = None;
        if let Some(mut p) = layout.filter(|p| *p != *next.profile) {
            if same(&p.name, ORIGIN) {
                p.name = data::unique_name(&self.dir, "Mon interface");
                created = Some(p.name.clone());
            }
            next.profile = Rc::new(p);
        }
        if Rc::ptr_eq(&next.actions, &self.now.actions) && Rc::ptr_eq(&next.profile, &self.now.profile) { return None }
        self.redo.clear();
        let before = std::mem::replace(&mut self.now, next);
        if gesture.is_none() || self.undo.back().is_none_or(|e| e.1.as_deref() != gesture) {
            self.undo.push_back((before, gesture.map(Into::into)));
            if self.undo.len() > 500 { self.undo.pop_front(); }
        }
        created
    }
    pub fn undo(&mut self) -> bool {
        let Some((s, g)) = self.undo.pop_back() else { return false };
        self.redo.push((std::mem::replace(&mut self.now, s), g));
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some((s, g)) = self.redo.pop() else { return false };
        self.undo.push_back((std::mem::replace(&mut self.now, s), g));
        true
    }
    /// Autre profil choisi, ou données remplacées : l'historique repart de zéro.
    pub fn restart(&mut self, actions: Vec<Action>, profile: Profile) {
        self.now = Snap { actions: Rc::new(actions), profile: Rc::new(profile) };
        self.saved = self.now.clone();
        self.undo.clear();
        self.redo.clear();
    }
    /// En cas d'échec, rien n'est marqué comme enregistré : le prochain essai réécrit tout.
    pub fn save(&mut self) -> io::Result<()> {
        // Le nom change d'un coup dans les boutons : les autres profils suivent, à l'aller comme au retour.
        if let Some((old, new)) = renamed(&self.saved.actions, &self.now.actions) { rename_elsewhere(&self.dir, &old, &new, &self.now.profile.name)? }
        if !Rc::ptr_eq(&self.now.profile, &self.saved.profile) { self.now.profile.save(&self.dir)?; self.saved.profile = self.now.profile.clone() }
        if !Rc::ptr_eq(&self.now.actions, &self.saved.actions) { data::save_actions(&self.dir, &self.now.actions)?; self.saved.actions = self.now.actions.clone() }
        Ok(())
    }
}
/// Le seul nom de section parti et le seul arrivé, portés par les mêmes boutons.
fn renamed(before: &[Action], now: &[Action]) -> Option<(String, String)> {
    let mut pairs: Vec<(String, String)> = vec![];
    for a in before {
        let Some(b) = now.iter().find(|b| b.id == a.id).filter(|b| b.group.trim() != a.group.trim()) else { continue };
        let p = (a.group.trim().to_string(), b.group.trim().to_string());
        if members(now, &p.0).is_empty() && members(before, &p.1).is_empty() && !pairs.iter().any(|q| same(&q.0, &p.0) && same(&q.1, &p.1)) { pairs.push(p) }
    }
    if pairs.len() == 1 { pairs.pop() } else { None }
}
fn rename_elsewhere(dir: &std::path::Path, old: &str, new: &str, active: &str) -> io::Result<()> {
    for name in data::profile_names(dir).iter().filter(|n| !same(n, active)) {
        let path = dir.join("ui").join("profiles").join(format!("{name}.json"));
        // Un profil illisible n'est pas touché.
        let Ok(p) = Profile::parse(fs::read_to_string(&path)?.trim_start_matches('\u{feff}')) else { continue };
        let mut q = Profile { name: name.clone(), ..p.clone() };
        q.rename_section(old, new);
        if q.layout != p.layout || q.elements != p.elements || q.states != p.states || q.animations != p.animations || q.resolutions != p.resolutions || q.custom_elements != p.custom_elements { q.save(dir)? }
    }
    Ok(())
}
/// Oublie dans la disposition les positions, mais garde styles et éléments libres.
pub fn reset_layout(p: &Profile) -> Profile { Profile { layout: LayoutData::default(), ..p.clone() } }

#[cfg(test)]
mod tests {
    use super::*;
    fn a(id: &str, g: &str, p: Option<&str>) -> Action { Action { id: id.into(), group: g.into(), parent_id: p.map(Into::into), name: id.into(), ..Default::default() } }
    fn list() -> Vec<Action> { vec![a("a", "Web", None), a("k", "Web", Some("a")), a("b", "web ", None), a("c", "Outils", None)] }
    fn ids(l: &[Action]) -> String { l.iter().map(|a| if a.id.len() == 1 { a.id.clone() } else { "+".into() }).collect() }
    fn go(op: Op, l: &[Action]) -> Done { apply(&op, l).unwrap() }

    #[test]
    fn buttons_are_added_copied_and_removed_in_place() {
        let l = list();
        assert_eq!(ids(&go(Op::New { section: "WEB".into(), parent: None }, &l).actions), "akb+c");
        let d = go(Op::New { section: "Web".into(), parent: Some("a".into()) }, &l);
        assert_eq!((ids(&d.actions), d.actions[2].parent_id.as_deref()), ("ak+bc".into(), Some("a")));
        assert_eq!(ids(&go(Op::Duplicate("a".into()), &l).actions), "ak+bc");
        assert_eq!(ids(&go(Op::Delete("a".into()), &l).actions), "bc");
        let d = go(Op::Delete("c".into()), &l);
        assert_eq!((ids(&d.actions), d.actions[3].name.as_str(), d.actions[3].group.as_str()), ("akb+".into(), NEW_BUTTON, "Outils"));
        assert_eq!(go(Op::Delete("parti".into()), &l).actions, l, "une cible disparue ne change rien");
        assert!(apply(&Op::DeleteSection("outils".into()), &l[3..]).is_err());
    }
    #[test]
    fn a_card_moves_with_its_children_to_the_end_of_the_other_section() {
        let d = go(Op::Move("a".into(), "outils".into()), &list());
        assert_eq!(ids(&d.actions), "bcak");
        assert!(d.actions[2..].iter().all(|a| a.group == "Outils") && d.actions[3].parent_id.as_deref() == Some("a"));
        let d = go(Op::Move("k".into(), "Web".into()), &list());
        assert_eq!((ids(&d.actions), d.actions[2].parent_id.clone()), ("abkc".into(), None));
        assert_eq!(ids(&go(Op::Move("c".into(), "Web".into()), &list()).actions), "akbc+");
    }
    #[test]
    fn names_follow_the_target_until_the_user_chooses_one() {
        let mut l = vec![Action { id: "x".into(), name: NEW_BUTTON.into(), ..Default::default() }];
        l = go(Op::AddStep("x".into(), Step::open("https://"), None), &l).actions;
        assert_eq!(l[0].name, NEW_BUTTON);
        l = go(Op::SetStep("x".into(), 0, Step::open("https://www.youtube.com/a")), &l).actions;
        assert_eq!(l[0].name, "youtube.com");
        l = go(Op::SetStep("x".into(), 0, Step::open("C:\\Jeux\\chat.exe.lnk")), &l).actions;
        assert_eq!(l[0].name, "chat");
        l = go(Op::Name("x".into(), "À moi".into()), &l).actions;
        l = go(Op::SetStep("x".into(), 0, Step::open("calc.exe")), &l).actions;
        assert_eq!(l[0].name, "À moi");
        assert_eq!(describe(&Step::open("shell:AppsFolder\\Microsoft.WindowsCalculator_8wek!App")), "WindowsCalculator");
        assert_eq!((describe(&Step::open("C:\\")), describe(&Step::open("ms-settings:")), number(2.5)), ("C:\\".into(), "ms-settings:".into(), "2,5".into()));
    }
    #[test]
    fn one_gesture_is_one_step_back_and_origin_becomes_a_copy() {
        let d = std::env::temp_dir().join(format!("orbit-hist-{}", std::process::id()));
        let mut s = Session::new(d.clone(), list(), Profile::default());
        let moved = |s: &Session, x: f64| { let mut p = (*s.now.profile).clone(); p.layout.hub = Some(data::Pt { x, y: 1. }); p };
        let created = s.change(None, Some(moved(&s, 5.)), Some("g1"));
        assert_eq!(created.as_deref(), Some("Mon interface"));
        assert_eq!(s.change(None, Some(moved(&s, 6.)), Some("g1")), None);
        s.change(Some(go(Op::Name("a".into(), "Z".into()), &s.now.actions).actions), None, None);
        assert!(s.dirty());
        assert!(s.undo() && s.now.actions[0].name == "a" && s.now.profile.layout.hub.unwrap().x == 6.);
        assert!(s.undo() && s.now.profile.name == ORIGIN && !s.undo() && !s.dirty());
        assert!(s.redo() && s.redo() && !s.redo());
        s.save().unwrap();
        assert!(!s.dirty() && data::profile_names(&d) == ["Mon interface"] && data::load_actions(&d)[0].name == "Z");
        for i in 0..600 { s.change(None, Some(moved(&s, i as f64 + 10.)), None); }
        assert_eq!((0..).take_while(|_| s.undo()).count(), 500);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn renaming_a_section_follows_other_profiles_both_ways() {
        let d = std::env::temp_dir().join(format!("orbit-nom-{}", std::process::id()));
        let mut other = Profile { name: "Autre".into(), ..Default::default() };
        other.layout.sections.insert("Web".into(), data::Pt { x: 1., y: 2. });
        other.save(&d).unwrap();
        fs::write(d.join("ui/profiles/Cassé.json"), "{").unwrap();
        let mut s = Session::new(d.clone(), list(), Profile { name: "Actif".into(), ..Default::default() });
        let done = go(Op::RenameSection("web".into(), " Sites ".into()), &s.now.actions);
        assert_eq!(done.renamed, Some(("web".into(), "Sites".into())));
        s.change(Some(done.actions), None, None);
        s.save().unwrap();
        assert!(Profile::load(&d, "Autre").layout.sections.contains_key("Sites"));
        s.undo();
        s.save().unwrap();
        assert!(data::lookup(&Profile::load(&d, "Autre").layout.sections, "Web").is_some());
        assert_eq!(fs::read_to_string(d.join("ui/profiles/Cassé.json")).unwrap(), "{");
        assert!(apply(&Op::RenameSection("Web".into(), "OUTILS".into()), &list()).is_err() && apply(&Op::RenameSection("Web".into(), " ".into()), &list()).is_err());
        assert_eq!(new_section(&list(), Some("Web")).0[3].group, NEW_SECTION);
        fs::remove_dir_all(d).unwrap();
    }
    #[test]
    fn dropped_files_replace_add_or_create() {
        let a = |id: &str, name: &str, steps: Vec<Step>| Action { id: id.into(), group: "Web".into(), name: name.into(), use_symbol: true, steps, ..Default::default() };
        let l = vec![a("a", "Mon nom", vec![Step::open("x.exe")]), a("b", "x", vec![Step::open("x.exe")]), a("v", NEW_BUTTON, vec![])];
        let (steps, missing) = steps_for(&["C:\\d\\chatgpt.exe.lnk".into(), "https://www.a.fr/".into(), "C:\\s\\Mon script.ps1".into(), "C:\\absent".into()], |p| !p.ends_with("absent"));
        assert_eq!((steps.iter().map(name_of).collect::<Vec<_>>(), missing), (vec!["chatgpt".to_string(), "a.fr".into(), "Mon script".into()], vec!["C:\\absent".to_string()]));
        let go = |card: Option<&str>, replace| apply(&Op::Drop { card: card.map(Into::into), section: "web".into(), replace, steps: steps.clone() }, &l).unwrap().actions;
        let r = go(Some("a"), true);
        assert_eq!((r[0].name.as_str(), r[0].steps.len(), r[0].use_symbol), ("Mon nom", 3, false));
        assert_eq!(go(Some("b"), true)[1].name, "chatgpt");
        assert_eq!((go(Some("a"), false)[0].steps.len(), go(Some("v"), false)[2].name.clone()), (4, "chatgpt".into()));
        let r = go(None, false);
        assert_eq!((r.len(), r[3].name.as_str(), r[3].group.as_str()), (4, "chatgpt", "Web"));
    }
}
