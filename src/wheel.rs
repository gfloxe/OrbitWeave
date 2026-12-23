//! État de la roue : éléments, animations et réactions à la souris. Aucun appel à Windows ici.
use crate::data::{self, Action, Profile, Pt, Settings, Stack, same};
use crate::edit::Op;
use crate::layout::{self as lay, Column, Curve, R, Scene, Tokens, View};
use crate::modify::{Change, Edit, Mark, Tool};
use std::collections::BTreeMap;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap1;

#[derive(Clone, Copy, PartialEq)]
pub enum Ease { Linear, Out, In, CubicIn, InOut }
/// Valeur animée ; les temps sont en millisecondes.
#[derive(Clone, Copy)]
pub struct Val { from: f64, pub to: f64, start: f64, dur: f64, ease: Ease }
impl Val {
    pub fn still(v: f64) -> Val { Val { from: v, to: v, start: 0., dur: 0., ease: Ease::Linear } }
    pub fn new(from: f64, to: f64, start: f64, dur: f64, ease: Ease) -> Val { Val { from, to, start, dur, ease } }
    pub fn at(&self, t: f64) -> f64 {
        if self.done(t) { return self.to }
        let k = ((t - self.start) / self.dur).clamp(0., 1.);
        let k = match self.ease { Ease::Linear => k, Ease::Out => 1. - (1. - k).powi(3), Ease::In => k * k, Ease::CubicIn => k * k * k, Ease::InOut => if k < 0.5 { 4. * k * k * k } else { 1. - (2. - 2. * k).powi(3) / 2. } };
        self.from + (self.to - self.from) * k
    }
    pub fn done(&self, t: f64) -> bool { t >= self.start + self.dur || self.from == self.to }
    pub fn go(&mut self, to: f64, t: f64, dur: f64, ease: Ease) { *self = Val::new(self.at(t), to, t, dur, ease) }
}

#[derive(Debug)]
pub enum Kind {
    Disk, Halo, Hub, Search,
    Spoke { from: Pt, to: Pt, active: bool },
    Link(Curve),
    Node { section: usize, icon: String, active: bool },
    Label { section: usize, title: String, sub: String },
    Badge(String),
    Card { id: String, title: String, sub: String, icon: String, chevron: bool },
    Menu(Vec<Entry>),
    Tip(String),
    /// Élément libre d'un profil.
    Custom { kind: String, content: String },
    // Mode Modifier.
    Banner(String),
    Tool { tool: Tool, face: String, main: bool, on: bool },
    Mark(Mark),
    Guide { from: Pt, to: Pt },
    /// Zone de dépôt d'un fichier glissé.
    Zone { text: String, on: bool },
}
#[derive(Clone, PartialEq, Debug)]
pub enum Command {
    Quit, Settings, Modify, Finish, Tree, Undo, Redo,
    Test(String), Configure(String), Known(String), Op(Op),
    Column(String), Detach(String), Reattach(String),
}
#[derive(Clone, Debug)]
pub struct Entry { pub text: String, pub command: Command, pub danger: bool }

pub struct Elt {
    pub id: String,
    pub kind: Kind,
    pub rect: R,
    pub z: i32,
    pub angle: f64,
    pub opacity: Val,
    /// Opacité voulue par le profil, une fois l'élément apparu.
    pub full: f64,
    pub dx: Val,
    pub dy: Val,
    /// Taille d'un disque, ou longueur dessinée d'un rayon.
    pub size: Val,
    pub hover: Val,
    pub dying: bool,
    pub body: Option<ID2D1Bitmap1>,
    /// Cadre avant les surcharges du profil.
    raw: R,
    /// Hover ou Pressed, si le profil prévoit quelque chose pour cet état.
    pub state: Option<&'static str>,
    /// Carte ou lien d'une branche qui n'est pas la branche ouverte.
    pub preview: Option<usize>,
}
impl Elt {
    pub fn new(id: String, kind: Kind, rect: R, z: i32) -> Elt {
        let v = Val::still;
        Elt { id, kind, rect, z, angle: 0., opacity: v(1.), full: 1., dx: v(0.), dy: v(0.), size: v(1.), hover: v(0.), dying: false, body: None, raw: rect, state: None, preview: None }
    }
    fn moving(&self, t: f64) -> bool { [self.opacity, self.dx, self.dy, self.size, self.hover].iter().any(|v| !v.done(t)) }
    pub fn round(&self) -> bool { matches!(self.kind, Kind::Hub | Kind::Search | Kind::Node { .. }) || matches!(self.kind, Kind::Tool { .. }) && self.rect.w() == self.rect.h() }
    fn solid(&self, edit: bool) -> bool {
        !self.dying && match self.kind {
            Kind::Disk | Kind::Halo | Kind::Spoke { .. } | Kind::Link(_) | Kind::Tip(_) | Kind::Mark(_) | Kind::Guide { .. } | Kind::Zone { .. } => false,
            Kind::Badge(_) | Kind::Custom { .. } => edit,
            _ => true,
        }
    }
    /// Identifiant d'interface, le même pour une carte et pour son aperçu.
    pub fn style_id(&self) -> &str { self.id.strip_prefix("preview:").unwrap_or(&self.id) }
    fn has(&self, p: Pt) -> bool {
        let c = self.rect.center();
        if self.round() { ((p.x - c.x) / (self.rect.w() / 2.)).hypot((p.y - c.y) / (self.rect.h() / 2.)) <= 1. } else { self.rect.has(p.x, p.y) }
    }
}

pub struct Section { pub name: String, pub icon: String, pub at: Pt, pub roots: Vec<String>, pub badge: i32, pub kind: String }

/// Ce que la fenêtre doit faire après un geste.
#[derive(Debug, PartialEq)]
pub enum Effect { None, Run(String), Search, Command(Command), Change(Box<Change>), Cancel }

/// Où sont les cartes de la branche ouverte.
#[derive(Clone, Debug)]
pub struct Placed { pub left: f64, pub y: f64, pub side: i32, pub node: Pt, pub main: Vec<String>, pub extra: Vec<(String, f64, f64, Vec<String>)> }
struct Piece { elt: Elt, delay: f64, side: i32, vertical: f64 }

pub type Measure = Box<dyn Fn(&str, f64, bool) -> f64>;

pub struct Wheel {
    pub actions: Vec<Action>,
    pub settings: Settings,
    pub profile: Profile,
    pub(crate) tokens: Tokens,
    pub sections: Vec<Section>,
    pub elts: Vec<Elt>,
    pub view: View,
    /// Zone de travail de l'écran, en points de la toile.
    pub(crate) bounds: R,
    pub(crate) screen: (R, R),
    pub screen_width: i32,
    pub active: Option<usize>,
    pub(crate) open: Vec<String>,
    pub(crate) placed: Option<Placed>,
    /// Places gardées pendant un glisser, pour que les branches ne sautent pas d'un côté à l'autre.
    pub(crate) hold: BTreeMap<String, Stack>,
    pub(crate) edit: Option<Edit>,
    /// Numéro du prochain geste ; ne repart jamais de zéro.
    pub(crate) gesture: u64,
    /// Toutes les branches affichées en même temps.
    pub tree: bool,
    pub(crate) instant: bool,
    pub folded: bool,
    pub(crate) folding: Option<f64>,
    pub quick: bool,
    pub over: Option<String>,
    pub(crate) pressed: Option<String>,
    tip_at: Option<f64>,
    pub root: Val,
    pub(crate) measure: Measure,
    pub(crate) dropping: crate::drag::Dropping,
    /// Sous-titres vivants, par type de section.
    subs: BTreeMap<String, String>,
    /// Changé à chaque fois que les zones cliquables changent.
    pub shape: u64,
}

const HOVER: f64 = 120.;

impl Wheel {
    pub fn new(actions: Vec<Action>, settings: Settings, profile: Profile, measure: Measure) -> Wheel {
        Wheel {
            tokens: tokens(&profile), actions, settings, profile, sections: vec![], elts: vec![], view: View { ox: 0., oy: 0., scale: 1. }, bounds: R::default(), screen: (R::default(), R::default()),
            screen_width: 1920, active: None, open: vec![], placed: None, hold: BTreeMap::new(), edit: None, gesture: 0, tree: false, instant: false, folded: false, folding: None, quick: false, over: None, pressed: None, tip_at: None,
            root: Val::still(1.), measure, dropping: Default::default(), subs: BTreeMap::new(), shape: 0,
        }
    }
    pub(crate) fn ms(&self, v: f64) -> f64 { v * self.settings.motion() }
    pub fn set_measure(&mut self, m: Measure) { self.measure = m }
    pub fn action(&self, id: &str) -> Option<&Action> { self.actions.iter().find(|a| a.id == id) }
    pub fn hub(&self) -> Pt { self.profile.layout.hub.filter(|p| p.x.is_finite() && p.y.is_finite()).unwrap_or(Pt { x: 560., y: 560. }) }

    // ----------------------------------------------------------------- construction

    /// Calcule la disposition pour l'écran donné (points), puis pose les éléments de base.
    pub fn arrange(&mut self, monitor: R, work: R, pixels: i32) {
        self.screen_width = pixels;
        self.screen = (monitor, work);
        self.locate();
        self.view = View::centered(&monitor);
        self.bounds = R::new(30., 120., 1060., 880.);
        let folded = std::mem::replace(&mut self.folded, false);
        self.base();
        let l = &self.profile.layout;
        let custom = self.edit.is_some() || l.hub.is_some() || !l.sections.is_empty() || !l.attachments.is_empty() || !l.stacks.is_empty() || !l.card_groups.is_empty()
            || !self.profile.elements.is_empty() || !self.profile.tokens.is_empty() || !self.profile.custom_elements.is_empty();
        if custom {
            let content = self.elts.iter().filter(|e| !matches!(e.kind, Kind::Spoke { .. })).map(|e| e.rect).reduce(|a, b| a.union(&b)).unwrap();
            self.view = self.view.fit(&content, &work);
            self.bounds = self.view.rect_to_canvas(&work);
        }
        self.folded = folded;
        if folded { self.base() }
    }
    /// Sections et leur place, d'après les boutons et le profil.
    pub(crate) fn locate(&mut self) {
        let mut names: Vec<String> = vec![];
        for a in self.actions.iter().filter(|a| a.group_visible) {
            if !names.iter().any(|n| same(n, &a.group)) { names.push(a.group.trim().to_string()) }
        }
        names.truncate(9);
        let auto: Vec<(String, Pt)> = names.iter().enumerate().map(|(i, n)| (n.clone(), lay::automatic(i, names.len(), &self.tokens))).collect();
        self.profile.migrate(&auto);
        let places = lay::sections(&names, &self.tokens, &self.profile.layout);
        self.sections = names.iter().zip(places).map(|(n, at)| {
            let all: Vec<&Action> = self.actions.iter().filter(|a| a.group_visible && same(&a.group, n)).collect();
            Section {
                name: n.clone(), at, icon: all.iter().map(|a| a.group_icon.as_str()).find(|i| !i.trim().is_empty()).unwrap_or("✦").into(),
                roots: all.iter().filter(|a| a.parent_id.is_none()).map(|a| a.id.clone()).collect(),
                badge: all.iter().map(|a| a.badge_count).max().unwrap_or(0), kind: all[0].group_type.clone(),
            }
        }).collect();
    }

    /// Applique les surcharges du profil (et de l'état) à un élément placé.
    pub(crate) fn styled(&self, mut e: Elt) -> Option<Elt> {
        let id = e.style_id().to_string();
        let s = self.profile.style_in(&id, self.screen_width, e.state);
        let n = |k: &str| s.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite());
        let safe = id == "wheel.hub";
        let hidden = s.get("Visible") == Some(&"false");
        // En mode Modifier, un élément masqué par le profil reste masqué, comme avant.
        if hidden && !safe { return None }
        e.full = n("Opacity").filter(|_| !safe).map_or(1., |o| o.clamp(0., 1.));
        if hidden { e.full = 0.01 } // Centre masqué : il garde sa zone cliquable.
        e.opacity = Val::still(e.full);
        let (w, h) = (n("Width").filter(|v| *v >= 0.).unwrap_or(e.raw.w()), n("Height").filter(|v| *v >= 0.).unwrap_or(e.raw.h()));
        let k = n("Scale").filter(|v| *v > 0.).unwrap_or(1.);
        e.angle = n("Rotation").unwrap_or(0.);
        // Un élément tourné est posé par le coin de son cadre, comme dans l'ancienne app.
        // shortcut: le clic ignore la rotation, à revoir si de grands angles deviennent courants.
        let (s1, c1) = e.angle.to_radians().sin_cos();
        let (bw, bh) = ((w * c1).abs() + (h * s1).abs(), (w * s1).abs() + (h * c1).abs());
        let (x, y) = (e.raw.l + n("OffsetX").unwrap_or(0.) + bw * k / 2., e.raw.t + n("OffsetY").unwrap_or(0.) + bh * k / 2.);
        e.rect = R::new(x - w * k / 2., y - h * k / 2., w * k, h * k);
        if let Some(z) = n("ZIndex") { e.z = z as i32 }
        if let (Kind::Node { icon, .. }, Some(t)) = (&mut e.kind, s.get("Text")) { *icon = t.to_string() }
        Some(e)
    }
    /// Survol ou appui : le profil peut changer l'aspect d'un élément et animer le passage.
    fn set_state(&mut self, id: &str, state: Option<&'static str>, t: f64) {
        if self.profile.states.is_empty() || !self.profile.has_states(id) { return }
        let Some(i) = self.elts.iter().position(|e| e.id == id && !e.dying && e.state != state) else { return };
        let (now, z) = (self.elts[i].opacity.at(t), self.elts[i].z);
        let old = std::mem::replace(&mut self.elts[i], Elt::new(String::new(), Kind::Disk, R::default(), z));
        let Some(mut e) = self.styled(Elt { state, ..old }) else { self.elts.remove(i); self.shape += 1; return };
        (e.z, e.body) = (z, None);
        let a = self.profile.animation(id);
        let ms = |k: &str, d: f64| a.get(k).and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite()).unwrap_or(d).clamp(0., 2000.);
        let (dur, start) = (ms("DurationMs", 160.), t + ms("DelayMs", 0.));
        let ease = match a.get("Easing").copied() { Some("Linear") => Ease::Linear, Some("EaseIn") => Ease::CubicIn, Some("EaseInOut") => Ease::InOut, _ => Ease::Out };
        match a.get("Type").copied() {
            Some("Fade") => e.opacity = Val::new(if (now - e.full).abs() > 0.01 { now } else { e.full * 0.72 }, e.full, start, dur, ease),
            Some("Scale") => e.size = Val::new(0.9, 1., start, dur, ease),
            Some("Slide") => e.dy = Val::new(10., 0., start, dur, ease),
            _ => {}
        }
        self.elts[i] = e;
        self.shape += 1;
    }
    fn push(&mut self, e: Elt) -> bool {
        let Some(e) = self.styled(e) else { return false };
        self.insert(e);
        true
    }
    pub fn set_profile(&mut self, p: Profile) { self.tokens = tokens(&p); self.profile = p }
    pub(crate) fn insert(&mut self, e: Elt) {
        // Dessin du fond vers l'avant, dans l'ordre d'ajout à niveau égal.
        let at = self.elts.iter().position(|o| o.z > e.z).unwrap_or(self.elts.len());
        self.elts.insert(at, e);
        self.shape += 1;
    }
    fn attached(&self, id: &str) -> Pt { self.profile.layout.attachments.get(id).copied().unwrap_or_default() }
    fn label_rect(&self, i: usize, title: &str, sub: &str) -> R {
        let s = &self.sections[i];
        let w = ((self.measure)(title, 13., true).min(130.).max((self.measure)(sub, 11., false)).ceil() + 20.).max(75.);
        let a = self.attached(&format!("wheel.label:{}", s.name));
        R::new((s.at.x + a.x - w / 2.).round(), (s.at.y + lay::NODE / 2. + 4. + a.y).round(), w, lay::LABEL_H)
    }
    pub(crate) fn base(&mut self) {
        self.elts.clear();
        self.active = None;
        self.placed = None;
        self.open.clear();
        self.over = None;
        self.shape += 1;
        let c = self.hub();
        let disc = |c: Pt, d: f64| R::new((c.x - d / 2.).round(), (c.y - d / 2.).round(), d, d);
        self.push(Elt::new("wheel.hub".into(), Kind::Hub, disc(c, lay::HUB), 0));
        if self.folded { return }
        self.push(Elt::new("wheel.hub.disk".into(), Kind::Disk, disc(c, 130.), -2));
        self.push(Elt::new("wheel.halo".into(), Kind::Halo, disc(c, 96.), 0));
        for i in 0..self.sections.len() {
            let s = &self.sections[i];
            let (name, at, badge) = (s.name.clone(), s.at, s.badge);
            let r = R { l: c.x.min(at.x), t: c.y.min(at.y), r: c.x.max(at.x), b: c.y.max(at.y) };
            let node = Kind::Node { section: i, icon: s.icon.clone(), active: false };
            let sub = self.subs.get(&s.kind).cloned().unwrap_or(if s.roots.len() == 1 { "1 point".to_string() } else { format!("{} points", s.roots.len()) });
            self.push(Elt::new(format!("wheel.spoke:{name}"), Kind::Spoke { from: c, to: at, active: false }, r, -1));
            self.push(Elt::new(format!("wheel.section:{name}"), node, disc(at, lay::NODE), 0));
            let r = self.label_rect(i, &name, &sub);
            self.push(Elt::new(format!("wheel.label:{name}"), Kind::Label { section: i, title: name.clone(), sub }, r, 0));
            if badge > 0 {
                let text = if badge > 99 { "99+".to_string() } else { badge.to_string() };
                let w = ((self.measure)(&text, 9., true).ceil() + 6.).max(16.);
                let a = self.attached(&format!("wheel.badge:{name}"));
                self.push(Elt::new(format!("wheel.badge:{name}"), Kind::Badge(text), R::new((at.x + 22. + a.x - w / 2.).round(), (at.y - 30. + a.y).round(), w, 16.), 0));
            }
        }
        let a = self.attached("wheel.search");
        self.push(Elt::new("wheel.search".into(), Kind::Search, disc(Pt { x: c.x + a.x, y: c.y + self.tokens.search + a.y }, 27.), 0));
        for u in self.profile.custom_elements.values().filter(|u| u.parent == "wheel").cloned().collect::<Vec<_>>() {
            let anchor = match u.attach_to.split_once(':') {
                Some(("wheel.section", n)) => self.sections.iter().find(|s| same(&s.name, n)).map_or(Pt::default(), |s| s.at),
                _ if u.attach_to == "wheel.hub" => c,
                _ => Pt::default(),
            };
            let a = self.attached(&u.id);
            let r = R::new(u.x + anchor.x + a.x, u.y + anchor.y + a.y, u.width.max(8.), u.height.max(1.));
            self.push(Elt::new(u.id, Kind::Custom { kind: u.kind, content: u.content }, r, 0));
        }
    }

    // ----------------------------------------------------------------- mouvements

    /// Ouverture : tout sort du centre, avec un petit décalage entre les sections.
    pub fn open(&mut self, t: f64) {
        self.folding = None;
        self.base();
        self.root = Val::still(1.);
        let (c, ms) = (self.hub(), self.settings.motion());
        let (dur, fade) = (330. * ms, 120. * ms);
        let mut index = 0.;
        for e in &mut self.elts {
            let p = e.rect.center();
            match &e.kind {
                Kind::Spoke { .. } => {}
                Kind::Node { section, .. } | Kind::Label { section, .. } => index = *section as f64,
                _ => {}
            }
            let start = t + index * 12. * ms;
            match e.kind {
                Kind::Node { .. } => {
                    e.opacity = Val::new(0., e.full, start, fade, Ease::Linear);
                    e.size = Val::new(0.6, 1., start, dur, Ease::Out);
                    e.dx = Val::new(c.x - p.x, 0., start, dur, Ease::Out);
                    e.dy = Val::new(c.y - p.y, 0., start, dur, Ease::Out);
                }
                Kind::Label { .. } => e.opacity = Val::new(0., e.full, start + 200. * ms, 130. * ms, Ease::Linear),
                Kind::Badge(_) => e.opacity = Val::new(0., e.full, start + 200. * ms, fade, Ease::Linear),
                Kind::Search => {
                    let start = t + 108. * ms;
                    e.opacity = Val::new(0., e.full, start, fade, Ease::Linear);
                    e.size = Val::new(0.6, 1., start, dur, Ease::Out);
                    e.dy = Val::new(c.y - p.y, 0., start, dur, Ease::Out);
                }
                _ => {}
            }
        }
        let names: Vec<String> = self.sections.iter().map(|s| format!("wheel.spoke:{}", s.name)).collect();
        for e in &mut self.elts {
            if let Some(i) = names.iter().position(|n| *n == e.id) { e.size = Val::new(0., 1., t + i as f64 * 12. * ms, dur, Ease::Out) }
        }
        self.decorate(t, self.tree);
    }
    /// Repli : l'inverse de l'ouverture.
    pub fn fold(&mut self, t: f64) {
        if self.folding.is_some() || self.folded { return }
        if std::mem::take(&mut self.tree) { self.vanish(t, |e| e.preview.is_some()) }
        self.collapse(t);
        let (c, ms) = (self.hub(), self.settings.motion());
        let (dur, fade) = (240. * ms, 120. * ms);
        for e in self.elts.iter_mut().filter(|e| e.id != "wheel.hub") {
            let p = e.rect.center();
            if let Kind::Node { .. } = e.kind {
                e.size.go(0.6, t, dur, Ease::In);
                e.dx.go(c.x - p.x, t, dur, Ease::In);
                e.dy.go(c.y - p.y, t, dur, Ease::In);
                e.opacity = Val::new(e.opacity.at(t), 0., t + 100. * ms, fade, Ease::Linear);
                continue;
            }
            if let Kind::Spoke { .. } = e.kind { e.size.go(0., t, dur, Ease::In) }
            e.opacity.go(0., t, fade, Ease::Linear);
        }
        self.folding = Some(t + dur + 20.);
        self.shape += 1;
    }
    pub fn toggle_fold(&mut self, t: f64) {
        if self.folding.is_some() { return }
        if self.folded { self.folded = false; self.open(t) } else { self.fold(t) }
    }
    /// « Ouvrir tout l'arbre » : jusqu'au repli de la roue, ou jusqu'à « Refermer l'arbre ».
    pub fn toggle_tree(&mut self, t: f64) {
        self.tree = !self.tree;
        if self.tree && self.folded { self.toggle_fold(t); return }
        if !self.tree { self.vanish(t, |e| e.preview.is_some()) }
        self.decorate(t, self.tree);
    }
    fn vanish(&mut self, t: f64, which: impl Fn(&Elt) -> bool) {
        let quick = self.ms(80.);
        for e in self.elts.iter_mut().filter(|e| !e.dying && which(e)) { e.dying = true; e.opacity.go(0., t, quick, Ease::Linear) }
        self.shape += 1;
    }
    fn is_branch(e: &Elt) -> bool { e.preview.is_none() && matches!(e.kind, Kind::Card { .. } | Kind::Link(_)) }
    pub fn collapse(&mut self, t: f64) {
        self.vanish(t, Self::is_branch);
        self.active = None;
        self.placed = None;
        self.open.clear();
        self.highlight();
        self.uncover(t);
        self.decorate(t, false);
    }
    fn uncover(&mut self, t: f64) {
        let quick = self.ms(80.);
        for e in self.elts.iter_mut().filter(|e| !e.dying && e.opacity.to == 0.06) { e.opacity.go(e.full, t, quick, Ease::Linear) }
    }
    pub(crate) fn highlight(&mut self) {
        let on = self.active.map(|i| format!("wheel.spoke:{}", self.sections[i].name));
        let active_section = self.active;
        for e in &mut self.elts {
            match &mut e.kind {
                Kind::Spoke { active, .. } => *active = Some(&e.id) == on.as_ref(),
                Kind::Node { section, active, .. } => {
                    let on = Some(*section) == active_section;
                    if on != *active { *active = on; e.body = None }
                }
                _ => {}
            }
        }
    }
    fn card(&self, id: &str, left: f64, y: f64, z: i32) -> Option<Elt> {
        let a = self.action(id)?;
        let kind = Kind::Card { id: id.into(), title: a.name.clone(), sub: subtitle(a.target()), icon: a.icon.clone(), chevron: !data::children(&self.actions, id).is_empty() };
        Some(Elt::new(format!("wheel.card:{id}"), kind, R::new(left.round(), (y.round() - 28.).round(), lay::CARD.0, lay::CARD.1), z))
    }
    /// Pose une carte (ou un lien) qui apparaît en glissant depuis sa section.
    fn appear(&mut self, mut e: Elt, t: f64, delay: f64, side: i32, vertical: f64) {
        let Some(s) = self.styled(e) else { return };
        e = s;
        let (start, dur) = (t + self.ms(delay), self.ms(130.));
        if !self.instant {
            e.opacity = Val::new(0., e.full, start, dur, Ease::Out);
        }
        if let (Kind::Card { .. }, false) = (&e.kind, self.instant) {
            if side == 0 { e.dy = Val::new(-vertical * 16., 0., start, dur, Ease::Out) }
            else { e.dx = Val::new(-side as f64 * 24., 0., start, dur, Ease::Out) }
        }
        self.insert(e);
    }
    fn curve(id: &str, c: Curve) -> Elt {
        let r = c.iter().fold(R { l: c[0].x, t: c[0].y, r: c[0].x, b: c[0].y }, |r, p| r.union(&R::new(p.x, p.y, 0., 0.)));
        Elt::new(format!("wheel.link:{id}"), Kind::Link(c), r, -1)
    }

    pub fn expand(&mut self, i: usize, t: f64) {
        if self.folding.is_some() || self.folded || self.active == Some(i) { return }
        self.vanish(t, Self::is_branch);
        self.uncover(t);
        self.open.clear();
        self.active = Some(i);
        self.highlight();
        let (pieces, placed, under) = self.branch(i);
        self.placed = Some(placed);
        let quick = if self.instant { 0. } else { self.ms(80.) };
        for e in self.elts.iter_mut().filter(|e| !e.dying && under.contains(&e.id)) { e.opacity.go(0.06, t, quick, Ease::Linear) }
        for p in pieces { self.appear(p.elt, t, p.delay, p.side, p.vertical) }
        self.decorate(t, false);
    }
    /// Cartes et liens d'une section, leur place, et ce qu'ils recouvrent.
    fn branch(&self, i: usize) -> (Vec<Piece>, Placed, Vec<String>) {
        let (node, name) = (self.sections[i].at, &self.sections[i].name);
        let refs: Vec<&str> = self.sections[i].roots.iter().map(String::as_str).collect();
        let (main, extra) = lay::split(&self.profile.layout, name, &refs);
        let n = main.len();
        let (mut out, mut under) = (vec![], vec![]);
        let mut c = Column { left: node.x + self.tokens.gap, y: node.y, side: 1, fallback: false };
        if n > 0 {
            let of = |f: fn(&Kind) -> bool| self.elts.iter().filter(|e| !e.dying && f(&e.kind)).map(|e| (e.id.clone(), e.rect)).collect::<Vec<_>>();
            let (nodes, labels) = (of(|k| matches!(k, Kind::Node { .. })), of(|k| matches!(k, Kind::Label { .. })));
            let rects = |v: &[(String, R)]| v.iter().map(|x| x.1).collect::<Vec<_>>();
            let (nr, lr) = (rects(&nodes), rects(&labels));
            let scene = Scene { hub: self.hub(), nodes: &nr, labels: &lr, bounds: self.bounds, gap: self.tokens.gap };
            c = match self.hold.get(name).or_else(|| data::lookup(&self.profile.layout.stacks, name)).filter(|s| s.x.is_finite() && s.y.is_finite()) {
                Some(s) => Column { left: node.x + s.x, y: node.y + s.y, side: s.side, fallback: true },
                None => scene.place(node, n),
            };
            let r = lay::column_rect(c.left, c.y, n).inside(&self.bounds);
            (c.left, c.y) = (r.l.round(), r.t + 28.);
            if c.fallback { under = scene.under(&c, n).into_iter().map(|k| nodes.iter().chain(&labels).nth(k).unwrap().0.clone()).collect() }
        }
        let below = if c.y > node.y { 1. } else { -1. };
        if c.side == 0 && n > 0 {
            let (from, to) = if below > 0. { (node.y + lay::NODE / 2. + 4. + lay::LABEL_H, c.y - 28.) } else { (node.y - lay::NODE / 2., c.y + (n as f64 - 1.) * lay::PITCH + 28.) };
            let (a, b) = (Pt { x: node.x.round() + 0.5, y: from }, Pt { x: (c.left + lay::CARD.0 / 2.).round() + 0.5, y: to });
            out.push(Piece { elt: Self::curve(name, [a, a, b, b]), delay: 0., side: 0, vertical: 0. });
        }
        for (k, id) in main.iter().enumerate() {
            let y = (c.y + k as f64 * lay::PITCH).round();
            let order = if c.side == 0 && below < 0. { n - 1 - k } else { k };
            if c.side != 0 {
                let s = c.side as f64;
                let to = Pt { x: if c.side < 0 { c.left + lay::CARD.0 } else { c.left }, y };
                out.push(Piece { elt: Self::curve(id, lay::link(Pt { x: node.x + s * lay::NODE / 2., y: node.y }, to, s)), delay: k as f64 * 25., side: c.side, vertical: 0. });
            }
            if let Some(elt) = self.card(id, c.left, y, if c.fallback { 5 } else { 0 }) { out.push(Piece { elt, delay: order as f64 * 25., side: c.side, vertical: below }) }
        }
        let mut columns = vec![];
        for (group, off, cards) in &extra {
            let (left, y) = self.group_place(node, *off, cards.len());
            let side = if left + lay::CARD.0 / 2. < node.x { -1 } else { 1 };
            for (k, id) in cards.iter().enumerate() {
                let delay = k as f64 * 25.;
                if let Some(q) = lay::group_link(node, left, y, cards.len(), k) { out.push(Piece { elt: Self::curve(id, q), delay, side, vertical: 0. }) }
                if let Some(elt) = self.card(id, left, y + k as f64 * lay::PITCH, 0) { out.push(Piece { elt, delay, side, vertical: 0. }) }
            }
            columns.push((group.clone(), left, y, cards.iter().map(|c| c.to_string()).collect()));
        }
        (out, Placed { left: c.left, y: c.y, side: c.side, node, main: main.iter().map(|c| c.to_string()).collect(), extra: columns }, under)
    }
    pub(crate) fn placement(&self, i: usize) -> Placed { self.branch(i).1 }
    /// Bord gauche et centre de la première carte d'une colonne détachée, gardée à l'écran.
    pub(crate) fn group_place(&self, node: Pt, off: Pt, n: usize) -> (f64, f64) {
        let r = lay::column_rect((node.x + off.x).round(), node.y + off.y, n).inside(&self.bounds);
        (r.l, r.t + 28.)
    }
    /// Refait ce qui dépend du mode : aperçus des autres branches (Modifier, arbre ouvert) et outils.
    pub(crate) fn decorate(&mut self, t: f64, enter: bool) {
        let n = self.elts.len();
        self.elts.retain(|e| e.dying || e.preview.is_none() && !matches!(e.kind, Kind::Banner(_) | Kind::Tool { .. } | Kind::Mark(_) | Kind::Guide { .. }));
        self.shape += (n != self.elts.len()) as u64;
        if self.folded || self.folding.is_some() || !(self.tree || self.edit.is_some()) { return }
        let faded = if self.edit.is_some() { 0.45 } else { 1. };
        for i in 0..self.sections.len() {
            if Some(i) == self.active { continue }
            for p in self.branch(i).0 {
                let Some(mut e) = self.styled(p.elt) else { continue };
                (e.z, e.preview, e.full) = (if matches!(e.kind, Kind::Card { .. }) { -3 } else { -4 }, Some(i), e.full * faded);
                e.opacity = Val::still(e.full);
                if enter {
                    let (start, dur) = (t + self.ms(p.delay), self.ms(130.));
                    e.opacity = Val::new(0., e.full, start, dur, Ease::Out);
                    if let Kind::Card { .. } = e.kind {
                        if p.side == 0 { e.dy = Val::new(-p.vertical * 16., 0., start, dur, Ease::Out) } else { e.dx = Val::new(-p.side as f64 * 24., 0., start, dur, Ease::Out) }
                    }
                }
                e.id = format!("preview:{}", e.id);
                self.insert(e);
            }
        }
        if self.edit.is_some() { self.tools() }
    }

    pub(crate) fn close_cards(&mut self, level: usize, t: f64) {
        if level >= self.open.len() { return }
        let gone: Vec<String> = self.open.drain(level..).collect();
        let ids: Vec<String> = gone.iter().flat_map(|p| data::children(&self.actions, p)).flat_map(|a| [format!("wheel.card:{}", a.id), format!("wheel.link:{}", a.id)]).collect();
        self.vanish(t, |e| ids.contains(&e.id));
    }
    pub(crate) fn expand_card(&mut self, id: &str, t: f64) {
        let level = data::depth(&self.actions, id);
        if self.open.get(level).is_some_and(|o| o == id) { return }
        self.close_cards(level, t);
        let kids: Vec<String> = data::children(&self.actions, id).iter().map(|a| a.id.clone()).collect();
        let Some(card) = self.elts.iter().find(|e| !e.dying && e.id == format!("wheel.card:{id}")).map(|e| e.rect) else { return };
        if kids.is_empty() { return }
        let busy: Vec<R> = self.elts.iter().filter(|e| !e.dying && e.preview.is_none() && matches!(e.kind, Kind::Card { .. }) && e.rect != card).map(|e| e.rect).collect();
        let node = self.active.map_or(560., |i| self.sections[i].at.x);
        let prefer = if card.center().x - node < -card.w() / 2. { -1 } else { 1 };
        let c = lay::sub_branch(&card, kids.len(), self.tokens.gap, prefer, &self.bounds.grow(-4.), &busy);
        let s = c.side as f64;
        let from = Pt { x: if c.side > 0 { card.r } else { card.l }, y: card.center().y };
        for (k, kid) in kids.iter().enumerate() {
            let y = (c.y + k as f64 * lay::PITCH).round();
            let to = Pt { x: if c.side > 0 { c.left } else { c.left + lay::CARD.0 }, y };
            self.appear(Self::curve(kid, lay::link(from, to, s)), t, k as f64 * 25., c.side, 0.);
            if let Some(e) = self.card(kid, c.left, y, 6) { self.appear(e, t, k as f64 * 25., c.side, 0.) }
        }
        self.open.push(id.into());
        self.decorate(t, false);
    }

    // ----------------------------------------------------------------- souris

    pub fn hit(&self, p: Pt) -> Option<usize> {
        let locked = self.folding.is_some();
        self.elts.iter().rposition(|e| e.solid(self.edit.is_some()) && e.has(p) && (!locked || e.id == "wheel.hub"))
    }
    /// Zones cliquables, en points de l'écran, avec leur forme (disque ou rectangle).
    pub fn zones(&self) -> Vec<(R, bool)> {
        let v = self.view;
        self.elts.iter().filter(|e| e.solid(self.edit.is_some()) && (self.folding.is_none() || e.id == "wheel.hub")).map(|e| {
            let r = e.rect;
            (R { l: v.ox + r.l * v.scale, t: v.oy + r.t * v.scale, r: v.ox + r.r * v.scale, b: v.oy + r.b * v.scale }, e.round())
        }).collect()
    }
    pub(crate) fn by_id(&self, id: &str) -> Option<&Elt> { self.elts.iter().find(|e| !e.dying && e.id == id) }

    pub fn moved(&mut self, p: Option<Pt>, t: f64) {
        let hit = p.and_then(|p| self.hit(p)).map(|i| self.elts[i].id.clone());
        if let (Some(p), Some(m)) = (p, self.elts.iter_mut().find(|e| matches!(e.kind, Kind::Menu(_)) && !e.dying)) {
            // Une seule valeur suffit : le rang de l'entrée survolée.
            let row = if m.rect.has(p.x, p.y) { ((p.y - m.rect.t - 8.) / 40.).floor() } else { -1. };
            if m.hover.to != row { m.hover = Val::still(row); m.body = None }
        }
        if hit == self.over { return }
        for e in self.elts.iter_mut().filter(|e| !matches!(e.kind, Kind::Menu(_))) {
            let on = Some(&e.id) == hit.as_ref() && !e.dying;
            if (e.hover.to == 1.) != on { e.hover.go(on as i32 as f64, t, HOVER, Ease::Linear) }
        }
        if let Some(old) = std::mem::replace(&mut self.over, hit.clone()) { self.set_state(&old, None, t) }
        if let Some(id) = &hit { self.set_state(id, Some("Hover"), t) }
        self.elts.retain(|e| !matches!(e.kind, Kind::Tip(_)));
        self.tip_at = (self.tip().is_some() && !self.menu_open()).then_some(t + 450.);
        if self.edit.is_some() { return }
        let Some(e) = hit.as_deref().and_then(|id| self.by_id(id)) else { return };
        let on_hover = self.settings.section_behavior == "Au survol";
        match &e.kind {
            Kind::Hub if self.folded && self.settings.open_behavior == "Au survol" => self.toggle_fold(t),
            Kind::Node { section, .. } if on_hover && !self.quick => { let i = *section; self.expand(i, t) }
            Kind::Card { id, .. } if (on_hover || self.quick) && e.preview.is_none() => {
                let id = id.clone();
                if data::children(&self.actions, &id).is_empty() { self.close_cards(data::depth(&self.actions, &id), t) } else { self.expand_card(&id, t) }
            }
            _ => {}
        }
    }
    /// Renvoie vrai quand la fenêtre doit garder la souris jusqu'au relâchement.
    pub fn down(&mut self, p: Pt, t: f64) -> bool {
        self.moved(Some(p), t);
        let hit = self.hit(p);
        if !hit.is_some_and(|i| matches!(self.elts[i].kind, Kind::Menu(_))) { self.close_menu(t) }
        self.pressed = hit.map(|i| self.elts[i].id.clone());
        if let Some(id) = self.pressed.clone() { self.set_state(&id, Some("Pressed"), t) }
        if let Some(Kind::Node { section, .. }) = hit.map(|i| &self.elts[i].kind) {
            let i = *section;
            if self.settings.hold_select { self.expand(i, t); self.quick = true }
        }
        hit.is_some()
    }
    pub fn up(&mut self, p: Pt, t: f64) -> Effect {
        let pressed = self.pressed.take();
        let quick = std::mem::replace(&mut self.quick, false);
        if let Some(id) = &pressed { let s = (self.over.as_ref() == Some(id)).then_some("Hover"); self.set_state(id, s, t) }
        let Some(i) = self.hit(p) else { return Effect::None };
        let e = &self.elts[i];
        // Arbre ouvert : une carte d'une autre branche se lance, ou ouvre sa branche si elle a des sous-cartes.
        if let (Kind::Card { id, .. }, Some(section)) = (&e.kind, e.preview) {
            let id = id.clone();
            if !quick && pressed.as_ref() != Some(&e.id) { return Effect::None }
            if !self.opens_only(&id) { return self.launch(id, t) }
            self.expand(section, t);
            self.expand_card(&id, t);
            return Effect::None;
        }
        if quick {
            // Lancement rapide : relâcher sur une carte la lance ; une carte-dossier reste ouverte.
            let Kind::Card { id, .. } = &e.kind else { return Effect::None };
            let id = id.clone();
            return if self.opens_only(&id) { Effect::None } else { self.launch(id, t) };
        }
        if pressed.as_ref() != Some(&e.id) { return Effect::None }
        match &e.kind {
            Kind::Hub => { self.toggle_fold(t); Effect::None }
            Kind::Search => { self.fold(t); Effect::Search }
            Kind::Node { section, .. } => { let i = *section; self.expand(i, t); Effect::None }
            Kind::Card { id, .. } => {
                let id = id.clone();
                let parent = !data::children(&self.actions, &id).is_empty();
                if self.opens_only(&id) || (parent && self.settings.section_behavior == "Au clic") { self.expand_card(&id, t); return Effect::None }
                self.launch(id, t)
            }
            Kind::Menu(items) => {
                let row = ((p.y - e.rect.t - 8.) / 40.).floor();
                let c = (row >= 0.).then(|| items.get(row as usize)).flatten().map(|i| i.command.clone());
                self.close_menu(t);
                c.map_or(Effect::None, Effect::Command)
            }
            _ => Effect::None,
        }
    }
    fn opens_only(&self, id: &str) -> bool { !data::children(&self.actions, id).is_empty() && self.action(id).is_some_and(Action::folder_only) }
    fn launch(&mut self, id: String, t: f64) -> Effect { self.collapse(t); Effect::Run(id) }
    /// Geste interrompu (Alt+Tab, autre fenêtre) : rien ne reste coincé.
    pub fn cancel(&mut self) { self.quick = false; self.pressed = None }

    pub fn menu_open(&self) -> bool { self.elts.iter().any(|e| !e.dying && matches!(e.kind, Kind::Menu(_))) }
    pub fn close_menu(&mut self, t: f64) { if self.menu_open() { self.vanish(t, |e| matches!(e.kind, Kind::Menu(_))) } }
    pub fn right_click(&mut self, p: Pt, t: f64) {
        self.close_menu(t);
        let Some(i) = self.hit(p) else { return };
        let items: Vec<(&str, Command)> = if self.elts[i].id == "wheel.hub" {
            let modify = if self.edit.is_some() { ("Terminer les modifications", Command::Finish) } else { ("Modifier la roue", Command::Modify) };
            let mut v = vec![modify, ("Réglages", Command::Settings)];
            if self.edit.is_none() { v.push((if self.tree { "Refermer l'arbre" } else { "Ouvrir tout l'arbre" }, Command::Tree)) }
            v.push(("Quitter OrbitWeave", Command::Quit));
            v
        } else if self.edit.is_some() { self.edit_menu(i, t) } else { return };
        if items.is_empty() { return }
        let danger = |c: &Command| matches!(c, Command::Quit | Command::Op(Op::Delete(_) | Op::DeleteSection(_)));
        let items: Vec<Entry> = items.into_iter().map(|(text, command)| Entry { text: text.into(), danger: danger(&command), command }).collect();
        let w = items.iter().map(|i| (self.measure)(&i.text, 14.5, true)).fold(0., f64::max).ceil() + 84.;
        let r = R::new(p.x.round(), p.y.round(), w.max(220.), items.len() as f64 * 40. + 14.).inside(&self.bounds);
        let mut e = Elt::new("wheel.menu".into(), Kind::Menu(items), r, 90);
        e.hover = Val::still(-1.);
        e.opacity = Val::new(0., 1., t, 120., Ease::Out);
        e.size = Val::new(0.94, 1., t, 200., Ease::Out);
        self.elts.retain(|e| !matches!(e.kind, Kind::Tip(_)));
        self.tip_at = None;
        self.elts.push(e);
        self.shape += 1;
    }

    // ----------------------------------------------------------------- temps

    pub fn moving(&self, t: f64) -> bool { self.folding.is_some() || !self.root.done(t) || self.elts.iter().any(|e| e.dying || e.moving(t)) }
    fn tip(&self) -> Option<(&'static str, R)> {
        let e = self.by_id(self.over.as_deref()?)?;
        let text = match (&e.kind, self.edit.is_some()) {
            (Kind::Hub, true) => "Glisse le centre · avec Majuscule, toute la roue suit",
            (Kind::Hub, false) if self.folded => "Afficher la roue · clic droit pour les options",
            (Kind::Hub, false) => "Replier la roue · clic droit pour les options",
            (Kind::Tool { tool, .. }, _) => tool.tip()?,
            (Kind::Card { .. }, true) if e.preview.is_some() => "Clique pour modifier cette branche",
            _ => return None,
        };
        Some((text, e.rect))
    }
    /// Prochain réveil utile, quand rien ne bouge.
    pub fn wake(&self) -> Option<f64> { self.tip_at }
    /// À appeler avant chaque image. Vrai si quelque chose a changé d'un coup.
    pub fn tick(&mut self, t: f64) -> bool {
        let n = self.elts.len();
        self.elts.retain(|e| !(e.dying && e.opacity.done(t)));
        let mut changed = n != self.elts.len();
        if self.folding.is_some_and(|end| t >= end) {
            self.folding = None;
            self.folded = true;
            self.base();
            changed = true;
        }
        if self.tip_at.is_some_and(|at| t >= at) && let Some((text, over)) = { self.tip_at = None; self.tip() } {
            let (c, w) = (over.center(), (self.measure)(text, 12., false).ceil() + 22.);
            let above = over.t - 37.;
            let r = R::new((c.x - w / 2.).round(), (if above < self.bounds.t { over.b + 8. } else { above }).round(), w, 29.).inside(&self.bounds);
            let mut e = Elt::new("wheel.tip".into(), Kind::Tip(text.into()), r, 95);
            e.opacity = Val::new(0., 1., t, 160., Ease::Out);
            self.elts.push(e);
            changed = true;
        }
        changed
    }
    /// Sous-titre vivant d'une section ; la légende reste centrée quand sa largeur change.
    pub fn live(&mut self, kind: &str, text: &str) -> bool {
        let mut changed = false;
        self.subs.insert(kind.into(), text.into());
        for i in 0..self.sections.len() {
            if self.sections[i].kind != kind { continue }
            let r = self.label_rect(i, &self.sections[i].name, text);
            for e in &mut self.elts {
                if let Kind::Label { section, sub, .. } = &mut e.kind && *section == i && *sub != text {
                    *sub = text.into();
                    let w = r.w().max(75.);
                    let c = e.rect.center().x;
                    e.rect = R::new((c - w / 2.).round(), e.rect.t, w, e.rect.h());
                    e.body = None;
                    changed = true;
                }
            }
        }
        self.shape += changed as u64;
        changed
    }
}

pub(crate) fn tokens(p: &Profile) -> Tokens {
    let num = |k: &str, d: f64| p.tokens.get(k).and_then(|v| v.parse().ok()).filter(|v: &f64| v.is_finite() && *v > 0.).unwrap_or(d);
    Tokens { inner: num("InnerOrbitRadius", 150.), outer: num("OuterOrbitRadius", 254.), gap: num("CardGap", 92.), search: num("SearchOffset", 62.) }
}
/// Sous-titre d'une carte : le site, le nom du fichier, ou la cible telle quelle.
fn subtitle(target: &str) -> String {
    if let Some(rest) = target.split_once("://").filter(|(s, _)| s.eq_ignore_ascii_case("http") || s.eq_ignore_ascii_case("https")).map(|x| x.1) {
        let host = rest.split(['/', '?', '#']).next().unwrap_or("").split('@').next_back().unwrap_or("").split(':').next().unwrap_or("");
        return host.strip_prefix("www.").unwrap_or(host).to_string();
    }
    if target.get(1..2) == Some(":") || target.starts_with(['\\', '/']) {
        let t = target.trim_end_matches(['\\', '/']);
        return t.rsplit(['\\', '/']).next().unwrap_or(t).to_string();
    }
    target.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::Step;

    fn wheel(settings: Settings) -> Wheel {
        let a = |id: &str, g: &str, p: Option<&str>, target: &str| Action { id: id.into(), group: g.into(), parent_id: p.map(Into::into), name: id.into(), steps: vec![Step::open(target)], ..Default::default() };
        let list = vec![a("a1", "Web", None, "https://www.x.fr/y"), a("a2", "web ", None, ""), a("k1", "Web", Some("a2"), "calc.exe"), a("b1", "Outils", None, "C:\\dir\\b.exe"), a("c1", "Jeux", None, "x")];
        let mut w = Wheel::new(list, settings, Profile::default(), Box::new(|s, z, _| s.chars().count() as f64 * z * 0.5));
        w.arrange(R::new(0., 0., 1920., 1080.), R::new(0., 0., 1920., 1040.), 1920);
        w.open(0.);
        w
    }
    fn at(w: &Wheel, id: &str) -> Pt { w.by_id(id).unwrap_or_else(|| panic!("{id} absent")).rect.center() }

    #[test]
    fn hovering_opens_one_branch_and_clicking_runs() {
        let mut w = wheel(Settings::default());
        assert_eq!(w.sections.len(), 3, "« web » et « Web » sont la même section");
        w.moved(Some(at(&w, "wheel.section:Web")), 1000.);
        w.moved(Some(at(&w, "wheel.section:Outils")), 2000.);
        assert!(w.by_id("wheel.card:a1").is_none() && w.by_id("wheel.card:b1").is_some());
        let p = at(&w, "wheel.card:b1");
        assert!(w.down(p, 3000.));
        assert_eq!(w.up(p, 3010.), Effect::Run("b1".into()));
        assert_eq!(w.active, None);
        assert!(w.tick(5000.) && !w.elts.iter().any(Wheel::is_branch) && !w.moving(5000.));
    }
    #[test]
    fn releasing_elsewhere_runs_nothing() {
        let mut w = wheel(Settings { hold_select: false, ..Default::default() });
        w.moved(Some(at(&w, "wheel.section:Outils")), 1000.);
        w.down(at(&w, "wheel.card:b1"), 2000.);
        assert_eq!(w.up(at(&w, "wheel.search"), 2100.), Effect::None);
    }
    #[test]
    fn quick_launch_slides_from_section_to_sub_card() {
        let mut w = wheel(Settings { section_behavior: "Au clic".into(), ..Default::default() });
        w.moved(Some(at(&w, "wheel.section:Web")), 900.);
        assert_eq!(w.active, None);
        w.down(at(&w, "wheel.section:Web"), 1000.);
        let folder = at(&w, "wheel.card:a2");
        w.moved(Some(folder), 1200.);
        let kid = at(&w, "wheel.card:k1");
        assert_eq!(w.up(folder, 1300.), Effect::None, "une carte-dossier reste ouverte");
        w.down(at(&w, "wheel.section:Web"), 1400.);
        w.moved(Some(kid), 1500.);
        assert_eq!(w.up(kid, 1600.), Effect::Run("k1".into()));
    }
    #[test]
    fn a_lost_gesture_leaves_nothing_stuck() {
        let mut w = wheel(Settings::default());
        w.down(at(&w, "wheel.section:Web"), 1000.);
        w.cancel();
        let p = at(&w, "wheel.card:a1");
        assert_eq!(w.up(p, 1100.), Effect::None);
        w.down(p, 1200.);
        assert_eq!(w.up(p, 1250.), Effect::Run("a1".into()));
    }
    #[test]
    fn folding_keeps_only_the_hub_and_search_folds() {
        let mut w = wheel(Settings::default());
        let p = at(&w, "wheel.search");
        w.down(p, 1000.);
        assert_eq!(w.up(p, 1001.), Effect::Search);
        assert_eq!(w.zones().len(), 1, "pendant le repli, seul le centre répond");
        w.tick(9000.);
        assert!(w.folded && w.elts.len() == 1);
        let hub = at(&w, "wheel.hub");
        w.down(hub, 9100.);
        w.up(hub, 9101.);
        assert!(!w.folded && w.zones().len() == 8);
    }
    #[test]
    fn menu_opens_on_the_hub_only_and_quits() {
        let mut w = wheel(Settings::default());
        w.right_click(at(&w, "wheel.search"), 1000.);
        assert!(!w.menu_open());
        w.right_click(at(&w, "wheel.hub"), 1000.);
        let m = w.by_id("wheel.menu").unwrap().rect;
        let p = Pt { x: m.l + 30., y: m.b - 20. };
        w.down(p, 1100.);
        assert_eq!(w.up(p, 1110.), Effect::Command(Command::Quit));
    }
    #[test]
    fn subtitles() {
        assert_eq!(subtitle("https://www.youtube.com/a?b"), "youtube.com");
        assert_eq!(subtitle("C:\\Users\\x\\Docs\\"), "Docs");
        assert_eq!(subtitle("ms-settings:"), "ms-settings:");
        assert_eq!(subtitle(""), "");
    }
}
