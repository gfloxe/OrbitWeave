//! Mode Modifier : sélection, glisser, aimants, outils posés sur la roue. Aucun appel à Windows ici.
//! Chaque geste rend un `Effect` ; la fenêtre l'enregistre dans l'historique puis rappelle `reload`.
use crate::data::{self, Action, LayoutData, Profile, Pt, Stack, same};
use crate::edit::{MAX_SECTIONS, Op, new_section};
use crate::layout::{self as lay, Mods, R};
use crate::wheel::{Command, Effect, Elt, Kind, Placed, Val, Wheel, tokens};

/// Nouvel état demandé par un geste.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Change {
    pub actions: Option<Vec<Action>>,
    pub profile: Option<Profile>,
    /// Même geste : une seule entrée d'historique.
    pub gesture: Option<String>,
    /// Geste en cours : la vue ne bouge pas encore.
    pub going: bool,
    pub select: Option<String>,
    /// Ouvre les réglages sur l'élément choisi.
    pub configure: bool,
}
#[derive(Clone, Debug, PartialEq)]
pub enum Tool {
    Add { section: String, parent: Option<String> }, Ring { after: String, at: Pt }, Column(String), Group { section: String, group: String },
    Cut { section: String, card: String }, Resize, Rotate, Undo, Redo, Done,
}
impl Tool {
    pub fn tip(&self) -> Option<&'static str> {
        Some(match self {
            Tool::Add { parent: None, .. } | Tool::Group { .. } => "Ajouter un bouton", Tool::Add { .. } => "Ajouter une sous-carte",
            Tool::Ring { .. } => "Ajouter une section ici", Tool::Column(_) => "Ajouter une colonne", Tool::Cut { .. } => "Couper la pile ici",
            Tool::Resize => "Redimensionner", Tool::Rotate => "Faire pivoter", Tool::Undo => "Annuler · Ctrl+Z", Tool::Redo => "Rétablir · Ctrl+Y", Tool::Done => return None,
        })
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Mark { Select, Magnet, Target }

#[derive(Default)]
pub struct Edit {
    pub selected: Option<String>,
    drag: Option<Drag>,
    /// Traits et contours montrés pendant un glisser.
    marks: Vec<(Kind, R)>,
    /// Dernier pas au clavier : élément et heure.
    step: Option<(String, f64)>,
    pub undo: bool,
    pub redo: bool,
}
struct Drag { id: String, from: Pt, center: Pt, rect: R, moved: bool, start: Profile, place: Option<Placed>, what: What }
#[derive(Clone)]
enum What { Move, Resize(f64, f64), Rotate { angle: f64, at: f64 }, Pile, Card { card: String, group: Option<String>, head: bool, off: Pt } }

fn add(a: Pt, b: Pt) -> Pt { Pt { x: a.x + b.x, y: a.y + b.y } }
fn sub(a: Pt, b: Pt) -> Pt { Pt { x: a.x - b.x, y: a.y - b.y } }
fn number(p: &Profile, id: &str, key: &str) -> Option<f64> { p.elements.get(id)?.get(key)?.parse().ok().filter(|v: &f64| v.is_finite()) }
fn put(p: &mut Profile, id: &str, key: &str, v: f64) { p.elements.entry(id.into()).or_default().insert(key.into(), v.to_string()); }
fn part(id: &str) -> (&str, &str) { id.split_once(':').unwrap_or((id, "")) }
fn attachment(id: &str) -> bool { id == "wheel.search" || matches!(part(id).0, "wheel.label" | "wheel.label.title" | "wheel.label.subtitle" | "wheel.badge") }

impl Wheel {
    pub fn editing(&self) -> bool { self.edit.is_some() }
    pub fn selected(&self) -> Option<&str> { self.edit.as_ref()?.selected.as_deref() }
    pub fn dragging(&self) -> bool { self.edit.as_ref().is_some_and(|e| e.drag.is_some()) }
    pub fn set_history(&mut self, undo: bool, redo: bool) { if let Some(e) = &mut self.edit { (e.undo, e.redo) = (undo, redo) } }

    /// Entre dans le mode (la roue se déplie, tout reste ouvert) ou en sort.
    pub fn set_edit(&mut self, on: bool, t: f64) {
        if on == self.edit.is_some() { return }
        self.edit = on.then(Edit::default);
        self.hold.clear();
        self.quick = false;
        (self.tree, self.folded, self.folding) = (false, false, None);
        self.root = Val::still(1.);
        self.reload(self.actions.clone(), self.profile.clone(), true, t);
    }

    /// Nouvel état : tout est reposé sans animation. Les images déjà dessinées resservent si rien n'a changé dessus.
    pub fn reload(&mut self, actions: Vec<Action>, profile: Profile, refit: bool, t: f64) {
        let before: Vec<(String, String, Elt)> = std::mem::take(&mut self.elts).into_iter().filter(|e| e.body.is_some() && !e.dying).map(|e| (e.id.clone(), self.look(&e), e)).collect();
        let (index, name) = (self.active, self.active.map(|i| self.sections[i].name.clone()));
        let (open, count) = (self.open.clone(), self.sections.len());
        (self.actions, self.profile) = (actions, profile);
        self.tokens = tokens(&self.profile);
        let entering = std::mem::replace(&mut self.instant, true);
        if refit {
            let (m, w) = self.screen;
            self.arrange(m, w, self.screen_width);
        } else {
            self.locate();
            self.base();
        }
        // Une section renommée garde son rang.
        let again = name.and_then(|n| self.sections.iter().position(|s| same(&s.name, &n)).or(index.filter(|_| self.sections.len() == count)));
        if let Some(i) = again { self.expand(i, t) }
        for id in open { self.expand_card(&id, t) }
        self.decorate(t, false);
        self.instant = entering;
        for i in 0..self.elts.len() {
            let Some(o) = before.iter().find(|o| o.0 == self.elts[i].id) else { continue };
            (self.elts[i].hover, self.elts[i].state) = (o.2.hover, o.2.state);
            if o.1 == self.look(&self.elts[i]) { self.elts[i].body = o.2.body.clone() } else { self.elts[i].state = None }
        }
        self.shape += 1;
    }
    /// Tout ce qui se voit dans l'image d'un élément, mais pas sa place.
    fn look(&self, e: &Elt) -> String {
        let id = e.style_id();
        let name = part(id).1;
        let parts: &[&str] = match e.kind { Kind::Node { .. } => &["wheel.section.icon"], Kind::Label { .. } => &["wheel.label.title", "wheel.label.subtitle"], Kind::Card { .. } => &["wheel.card.title", "wheel.card.subtitle"], _ => &[] };
        let mut out = match &e.kind { Kind::Tool { face, main, on, .. } => format!("{face}{main}{on}"), k => format!("{k:?}") };
        out += &format!("{:.2}×{:.2}×{}", e.rect.w(), e.rect.h(), self.view.scale);
        for id in std::iter::once(id.to_string()).chain(parts.iter().map(|p| format!("{p}:{name}"))) {
            let mut v: Vec<_> = self.profile.style_in(&id, self.screen_width, e.state).into_iter().filter(|(k, _)| !["OffsetX", "OffsetY", "Rotation", "Opacity", "ZIndex"].contains(k)).collect();
            v.sort();
            out += &format!("{v:?}{:?}", self.profile.layout.attachments.get(&id).filter(|_| id.starts_with("wheel.label.")));
        }
        out
    }

    /// Sélectionne, en ouvrant le chemin jusqu'à la carte.
    pub fn select(&mut self, id: Option<String>, t: f64) {
        if self.edit.is_none() { return }
        let instant = std::mem::replace(&mut self.instant, true);
        match id.as_deref().map(part) {
            Some(("wheel.card", card)) => if let Some(a) = self.action(card).cloned() {
                if let Some(i) = self.sections.iter().position(|s| same(&s.name, &a.group)) { self.expand(i, t) }
                let path: Vec<String> = data::ancestors(&self.actions, card).iter().map(|a| a.id.clone()).collect();
                for p in path { self.expand_card(&p, t) }
            },
            Some(("wheel.section", name)) => if let Some(i) = self.sections.iter().position(|s| same(&s.name, name)) { self.expand(i, t) },
            _ => {}
        }
        self.instant = instant;
        self.edit.as_mut().unwrap().selected = id;
        self.decorate(t, false);
    }
    /// L'élément choisi, ou la ligne visée d'une légende.
    fn rect_of(&self, id: &str) -> Option<R> {
        if let Some(e) = self.by_id(id) { return Some(e.rect) }
        let (p, name) = part(id);
        let (y, h) = match p { "wheel.label.title" => (3., 19.), "wheel.label.subtitle" => (20., 16.), _ => return None };
        let l = self.by_id(&format!("wheel.label:{name}"))?.rect;
        let o = self.profile.layout.attachments.get(id).copied().unwrap_or_default();
        Some(R::new(l.l + 2. + o.x, l.t + (l.h() - 40.) / 2. + y + o.y, l.w() - 4., h))
    }

    // ----------------------------------------------------------------- outils

    fn tool(&mut self, id: String, tool: Tool, face: &str, c: Pt, size: f64) {
        self.insert(Elt::new(format!("tool.{id}"), Kind::Tool { tool, face: face.into(), main: false, on: true }, R::new((c.x - size / 2.).round(), (c.y - size / 2.).round(), size, size), 60));
    }
    pub(crate) fn tools(&mut self) {
        let edit = self.edit.as_ref().unwrap();
        let (selected, going) = (edit.selected.clone(), edit.drag.as_ref().is_some_and(|d| d.moved));
        let (undo, redo) = (edit.undo, edit.redo);
        let marks: Vec<(Kind, R)> = edit.marks.iter().map(|(k, r)| (match k { Kind::Mark(m) => Kind::Mark(*m), Kind::Guide { from, to } => Kind::Guide { from: *from, to: *to }, _ => unreachable!() }, *r)).collect();
        for (i, (k, r)) in marks.into_iter().enumerate() { self.insert(Elt::new(format!("tool.mark:{i}"), k, r, 59)) }
        if let Some(r) = selected.as_deref().and_then(|s| self.rect_of(s)) {
            let id = selected.unwrap();
            self.insert(Elt::new("tool.select".into(), Kind::Mark(Mark::Select), r.grow(3.), 58));
            if !going {
                if !id.starts_with("wheel.label.") {
                    self.tool("resize".into(), Tool::Resize, "", Pt { x: r.r, y: r.b }, 14.);
                    self.tool("rotate".into(), Tool::Rotate, "", Pt { x: r.r, y: r.t }, 14.);
                }
                if let ("wheel.card", card) = part(&id) && let Some(a) = self.action(card) {
                    let (section, out) = (a.group.clone(), if r.center().x < self.hub().x { r.l - 22. } else { r.r + 22. });
                    self.tool("sub".into(), Tool::Add { section, parent: Some(card.into()) }, "+", Pt { x: out, y: r.center().y }, 24.);
                }
            }
        }
        if !going { self.pile_tools(); self.ring_tools() }
        // Bandeau, à la même taille quelle que soit la réduction de la roue.
        let (v, k) = (self.view, 1. / self.view.scale);
        let text = "Mode Modifier · Échap pour finir";
        let (tw, dw) = ((self.measure)(text, 13., true).ceil(), (self.measure)("Terminer", 13.5, true).ceil() + 32.);
        let w = 18. + tw + 14. + 34. + 6. + 34. + 10. + dw + 6.;
        let work = self.screen.1;
        let at = v.to_canvas(work.center().x - w / 2., work.t + 10.);
        let put = |x: f64, y: f64, w: f64, h: f64| R::new(at.x + x * k, at.y + y * k, w * k, h * k);
        self.insert(Elt::new("tool.banner".into(), Kind::Banner(text.into()), put(0., 0., w, 46.), 70));
        let mut x = 18. + tw + 14.;
        for (id, tool, face, on, w) in [("undo", Tool::Undo, "↶", undo, 34.), ("redo", Tool::Redo, "↷", redo, 34.), ("done", Tool::Done, "Terminer", true, dw)] {
            if id == "done" { x += 4. }
            self.insert(Elt::new(format!("tool.{id}"), Kind::Tool { tool, face: face.into(), main: id == "done", on }, put(x, 6., w, 34.), 71));
            x += w + 6.;
        }
    }
    /// Ciseaux entre deux cartes, + sous chaque pile, + de la prochaine colonne.
    fn pile_tools(&mut self) {
        let (Some(p), Some(i)) = (self.placed.clone(), self.active) else { return };
        let section = self.sections[i].name.clone();
        let middle = lay::CARD.0 / 2.;
        let piles = std::iter::once((None, p.left, p.y, p.main.clone())).chain(p.extra.iter().map(|(g, l, y, c)| (Some(g.clone()), *l, *y, c.clone())));
        for (group, left, y, cards) in piles {
            if cards.is_empty() { continue }
            for (k, card) in cards[..cards.len() - 1].iter().enumerate() {
                self.tool(format!("cut:{card}"), Tool::Cut { section: section.clone(), card: card.clone() }, "✂", Pt { x: left + middle, y: y + (k as f64 + 0.5) * lay::PITCH }, 18.);
            }
            // Au-dessus d'une pile qui monte depuis sa section, sinon en dessous.
            let upward = group.is_none() && p.side == 0 && p.y < p.node.y;
            let at = Pt { x: left + middle, y: if upward { y - 48. } else { y + (cards.len() as f64 - 1.) * lay::PITCH + 48. } };
            match group {
                None => self.tool("add".into(), Tool::Add { section: section.clone(), parent: None }, "+", at, 24.),
                Some(g) => self.tool(format!("group:{g}"), Tool::Group { section: section.clone(), group: g }, "+", at, 24.),
            }
        }
        if let Some((left, y)) = self.next_column(&p) { self.tool("column".into(), Tool::Column(section), "+", Pt { x: left + middle, y }, 24.) }
    }
    /// À côté de la colonne la plus à l'extérieur, alignée sur la pile principale.
    fn next_column(&self, p: &Placed) -> Option<(f64, f64)> {
        let lefts = (!p.main.is_empty()).then_some(p.left).into_iter().chain(p.extra.iter().map(|e| e.1));
        let left = if p.side < 0 { lefts.reduce(f64::min)? - 24. - lay::CARD.0 } else { lefts.reduce(f64::max)? + lay::CARD.0 + 24. };
        Some((left, p.y))
    }
    fn ring_tools(&mut self) {
        if self.sections.len() >= MAX_SECTIONS { return }
        let hub = self.hub();
        let mut s: Vec<(f64, f64, String)> = self.sections.iter().map(|s| { let d = sub(s.at, hub); (d.y.atan2(d.x), d.x.hypot(d.y), s.name.clone()) }).collect();
        s.sort_by(|a, b| a.0.total_cmp(&b.0));
        for i in 0..s.len() {
            let (from, to) = (&s[i], &s[(i + 1) % s.len()]);
            let end = if to.0 <= from.0 { to.0 + std::f64::consts::TAU } else { to.0 };
            let (a, r) = ((from.0 + end) / 2., (from.1 + to.1) / 2.);
            let at = Pt { x: hub.x + a.cos() * r, y: hub.y + a.sin() * r };
            if self.sections.iter().any(|o| (o.at.x - at.x).hypot(o.at.y - at.y) < lay::NODE * 0.9) { continue }
            self.tool(format!("ring:{i}"), Tool::Ring { after: from.2.clone(), at }, "+", at, 24.);
        }
    }
    fn change(&self, c: Change) -> Effect { Effect::Change(Box::new(c)) }
    fn with_layout(&self, f: impl FnOnce(&mut LayoutData)) -> Profile { let mut p = self.profile.clone(); f(&mut p.layout); p }
    /// Une pile qui perd ou gagne des cartes ne se replace pas toute seule.
    fn pin(p: &Placed, l: &mut LayoutData, section: &str) {
        if data::lookup(&l.stacks, section).is_none() && !p.main.is_empty() { l.stacks.insert(section.into(), Stack { x: p.left - p.node.x, y: p.y - p.node.y, side: p.side }); }
    }
    fn use_tool(&mut self, tool: &Tool, t: f64) -> Effect {
        let op = |o: Op| Effect::Command(Command::Op(o));
        match tool {
            Tool::Add { section, parent } => op(Op::New { section: section.clone(), parent: parent.clone() }),
            Tool::Ring { after, at } => {
                let (actions, name) = new_section(&self.actions, Some(after));
                // Les autres sections restent où elles sont : leur place automatique dépend de leur nombre.
                let places: Vec<(String, Pt)> = self.sections.iter().map(|s| (s.name.clone(), s.at)).collect();
                let new = lay::limit_section(*at, self.hub(), &self.bounds);
                let profile = self.with_layout(|l| {
                    for (n, p) in places { if data::lookup(&l.sections, &n).is_none() { l.sections.insert(n, p); } }
                    l.sections.insert(name.clone(), new);
                });
                self.change(Change { actions: Some(actions), profile: Some(profile), select: Some(format!("wheel.section:{name}")), configure: true, ..Default::default() })
            }
            Tool::Column(s) => self.command(&Command::Column(s.clone()), t).unwrap_or(Effect::None),
            Tool::Group { section, group } => self.add_card(section, |l, p, card| {
                Self::pin(p, l, section);
                if let Some(g) = l.card_groups.get_mut(group) { g.cards.push(card.into()) }
            }),
            Tool::Cut { section, card } => {
                let (Some(p), Some(i)) = (self.placed.clone(), self.active) else { return Effect::None };
                let roots: Vec<&str> = self.sections[i].roots.iter().map(String::as_str).collect();
                let next = std::iter::once((p.left, p.y, &p.main)).chain(p.extra.iter().map(|e| (e.1, e.2, &e.3))).find_map(|(l, y, c)| c.iter().position(|x| x == card).map(|k| (l, y + (k as f64 + 1.) * lay::PITCH)));
                let Some((left, y)) = next else { return Effect::None };
                // La partie coupée s'écarte un peu : on voit tout de suite qu'elle est libre.
                let away = if left + lay::CARD.0 / 2. < p.node.x { -28. } else { 28. };
                let profile = self.with_layout(|l| {
                    Self::pin(&p, l, section);
                    lay::cut_after(l, section, &roots, card, Pt { x: left - p.node.x + away, y: y - p.node.y + 20. });
                });
                self.change(Change { profile: Some(profile), ..Default::default() })
            }
            Tool::Undo => Effect::Command(Command::Undo),
            Tool::Redo => Effect::Command(Command::Redo),
            Tool::Done => Effect::Command(Command::Finish),
            Tool::Resize | Tool::Rotate => Effect::None,
        }
    }
    /// Nouveau bouton et sa place, en un seul geste.
    fn add_card(&self, section: &str, place: impl FnOnce(&mut LayoutData, &Placed, &str)) -> Effect {
        let (Some(p), Ok(d)) = (&self.placed, crate::edit::apply(&Op::New { section: section.into(), parent: None }, &self.actions)) else { return Effect::None };
        let Some(select) = d.select else { return Effect::None };
        let profile = self.with_layout(|l| place(l, p, part(&select).1));
        self.change(Change { actions: Some(d.actions), profile: Some(profile), select: Some(select), configure: true, ..Default::default() })
    }
    /// Commandes de menu qui touchent à la disposition ; les autres reviennent à la fenêtre.
    pub fn command(&mut self, c: &Command, t: f64) -> Option<Effect> {
        Some(match c {
            Command::Column(section) => {
                self.select(Some(format!("wheel.section:{section}")), t);
                let (left, y) = self.next_column(self.placed.as_ref()?)?;
                self.add_card(section, |l, p, card| {
                    Self::pin(p, l, section);
                    lay::detach(l, section, card, Pt { x: left - p.node.x, y: y - p.node.y });
                })
            }
            Command::Detach(card) => {
                let (p, r) = (self.placed.clone()?, self.by_id(&format!("wheel.card:{card}"))?.rect);
                let section = self.sections[self.active?].name.clone();
                let away = (lay::CARD.0 + 24.) * if p.side < 0 { -1. } else { 1. };
                let profile = self.with_layout(|l| {
                    Self::pin(&p, l, &section);
                    lay::detach(l, &section, card, Pt { x: r.l - p.node.x + away, y: r.center().y - p.node.y });
                });
                self.change(Change { profile: Some(profile), ..Default::default() })
            }
            Command::Reattach(group) => {
                let (p, section) = (self.placed.clone()?, self.sections[self.active?].name.clone());
                let profile = self.with_layout(|l| { Self::pin(&p, l, &section); lay::merge(l, group, None, true) });
                self.change(Change { profile: Some(profile), ..Default::default() })
            }
            _ => return None,
        })
    }
    /// Entrées du clic droit sur une carte ou une section, qui devient la sélection.
    pub(crate) fn edit_menu(&mut self, hit: usize, t: f64) -> Vec<(&'static str, Command)> {
        let id = self.elts[hit].style_id().to_string();
        match part(&id) {
            ("wheel.card", card) => {
                let Some(a) = self.action(card).cloned() else { return vec![] };
                self.select(Some(id.clone()), t);
                let id = a.id.clone();
                let mut v = vec![("Modifier ce bouton…", Command::Configure(format!("wheel.card:{id}"))), ("Tester", Command::Test(id.clone())), ("Dupliquer", Command::Op(Op::Duplicate(id.clone()))),
                    ("Ajouter une sous-carte", Command::Op(Op::New { section: a.group.clone(), parent: Some(id.clone()) }))];
                if let Some(p) = &self.placed {
                    if let Some(g) = p.extra.iter().find(|e| e.3.contains(&id)) { v.push(("Recoller à la pile", Command::Reattach(g.0.clone()))) }
                    else if p.main.iter().position(|c| *c == id).is_some_and(|k| k > 0) { v.push(("Détacher", Command::Detach(id.clone()))) }
                }
                v.push(("Supprimer", Command::Op(Op::Delete(id))));
                v
            }
            ("wheel.section" | "wheel.label", name) => {
                let name = name.to_string();
                self.select(Some(format!("wheel.section:{name}")), t);
                vec![("Ajouter un bouton", Command::Op(Op::New { section: name.clone(), parent: None })), ("Ajouter un bouton connu…", Command::Known(name.clone())),
                    ("Ajouter une colonne", Command::Column(name.clone())), ("Renommer…", Command::Configure(format!("wheel.section:{name}"))), ("Supprimer la section", Command::Op(Op::DeleteSection(name)))]
            }
            _ => vec![],
        }
    }

    // ----------------------------------------------------------------- gestes

    pub fn edit_down(&mut self, p: Pt, m: Mods, t: f64) {
        if self.menu_open() { self.down(p, t); return }
        self.moved(Some(p), t);
        self.pressed = None;
        let Some(mut i) = self.hit(p) else { return };
        // Un aperçu cliqué : sa branche s'ouvre, puis sa vraie carte est prise.
        if self.elts[i].preview.is_some() {
            let id = self.elts[i].style_id().to_string();
            self.select(Some(id.clone()), t);
            let Some(real) = self.elts.iter().position(|e| e.id == id) else { return };
            i = real;
        }
        let (mut id, rect) = (self.elts[i].id.clone(), self.elts[i].rect);
        let mut what = What::Move;
        match &self.elts[i].kind {
            Kind::Banner(_) => return,
            Kind::Tool { tool: tool @ (Tool::Resize | Tool::Rotate), .. } => {
                let resize = *tool == Tool::Resize;
                let Some((s, r)) = self.selected().and_then(|s| Some((s.to_string(), self.rect_of(s)?))) else { return };
                let c = r.center();
                what = if resize {
                    let k = number(&self.profile, &s, "Scale").filter(|k| *k > 0.).unwrap_or(1.);
                    What::Resize(r.w() / k, r.h() / k)
                } else { What::Rotate { angle: number(&self.profile, &s, "Rotation").unwrap_or(0.), at: (p.y - c.y).atan2(p.x - c.x) } };
                self.start_drag(s, p, r, what);
                return;
            }
            Kind::Tool { .. } => { self.pressed = Some(id); return }
            // Alt prend la ligne visée d'une légende.
            Kind::Label { .. } if m.alt => {
                let name = part(&id).1.to_string();
                let line = ["wheel.label.title", "wheel.label.subtitle"].map(|k| format!("{k}:{name}")).into_iter().find(|k| self.rect_of(k).is_some_and(|r| r.has(p.x, p.y)));
                if let Some(l) = line { id = l }
            }
            _ => {}
        }
        self.select(Some(id.clone()), t);
        if let ("wheel.card", card) = part(&id) {
            let card = card.to_string();
            let instant = std::mem::replace(&mut self.instant, true);
            if !data::children(&self.actions, &card).is_empty() { self.expand_card(&card, t) } else { self.close_cards(data::depth(&self.actions, &card), t) }
            self.instant = instant;
            if let Some(pl) = &self.placed {
                let off = Pt { x: rect.l - pl.node.x, y: rect.center().y - pl.node.y };
                let group = pl.extra.iter().find_map(|(g, _, _, c)| c.iter().position(|c| *c == card).map(|k| (g.clone(), k)));
                what = match (group, pl.main.iter().position(|c| *c == card)) {
                    (Some((g, k)), _) => What::Card { card, group: Some(g), head: k == 0, off },
                    (None, Some(k)) if k > 0 => What::Card { card, group: None, head: false, off },
                    // Première carte, ou sous-carte : toute la pile suit.
                    _ => What::Pile,
                };
            }
        }
        let r = self.rect_of(&id).unwrap_or(rect);
        self.start_drag(id, p, r, what);
    }
    fn start_drag(&mut self, id: String, from: Pt, rect: R, what: What) {
        let center = match part(&id) { ("wheel.section", n) => self.sections.iter().find(|s| same(&s.name, n)).map_or(rect.center(), |s| s.at), _ => rect.center() };
        // Les branches gardent leur place par rapport à leur section jusqu'au relâchement.
        self.hold.clear();
        let free: Vec<usize> = (0..self.sections.len()).filter(|i| data::lookup(&self.profile.layout.stacks, &self.sections[*i].name).is_none()).collect();
        for i in free {
            let p = if Some(i) == self.active { self.placed.clone() } else { Some(self.placement(i)) };
            if let Some(p) = p.filter(|p| !p.main.is_empty()) { self.hold.insert(self.sections[i].name.clone(), Stack { x: p.left - p.node.x, y: p.y - p.node.y, side: p.side }); }
        }
        let (start, place) = (self.profile.clone(), self.placed.clone());
        self.edit.as_mut().unwrap().drag = Some(Drag { id, from, center, rect, moved: false, start, place, what });
    }
    pub fn edit_move(&mut self, p: Pt, m: Mods, t: f64) -> Effect {
        let scale = self.view.scale;
        let Some(d) = self.edit.as_mut().and_then(|e| e.drag.as_mut()) else { self.moved(Some(p), t); return Effect::None };
        if !d.moved && (p.x - d.from.x).hypot(p.y - d.from.y) * scale < 3. { return Effect::None }
        d.moved = true;
        self.drag_to(p, m, false)
    }
    pub fn edit_up(&mut self, p: Pt, m: Mods, t: f64) -> Effect {
        if self.menu_open() { return self.up(p, t) }
        if let Some(d) = self.edit.as_ref().and_then(|e| e.drag.as_ref()) {
            let out = if d.moved { self.drag_to(p, m, true) } else { Effect::None };
            self.end_drag();
            return out;
        }
        let pressed = self.pressed.take();
        let Some(i) = self.hit(p).filter(|i| Some(&self.elts[*i].id) == pressed.as_ref()) else { return Effect::None };
        match &self.elts[i].kind { Kind::Tool { tool, on: true, .. } => { let tool = tool.clone(); self.use_tool(&tool, t) } _ => Effect::None }
    }
    fn end_drag(&mut self) {
        self.hold.clear();
        self.gesture += 1;
        if let Some(e) = &mut self.edit { e.drag = None; e.marks.clear() }
    }
    /// Geste interrompu : tout revient au départ.
    pub fn abandon(&mut self) -> Effect {
        let moved = self.edit.as_ref().and_then(|e| e.drag.as_ref()).is_some_and(|d| d.moved);
        if self.dragging() { self.end_drag() }
        if moved { Effect::Cancel } else { Effect::None }
    }
    /// Échap : ferme le menu, abandonne le geste, désélectionne, puis termine.
    pub fn escape(&mut self, t: f64) -> Effect {
        if self.menu_open() { self.close_menu(t); return Effect::None }
        if self.dragging() { return self.abandon() }
        if self.selected().is_some() { self.select(None, t); return Effect::None }
        Effect::Command(Command::Finish)
    }
    /// Décalage gardé dans l'écran pour le cadre donné.
    fn keep(&self, r: &R, d: Pt) -> Pt {
        let b = &self.bounds;
        Pt { x: d.x.min(b.r - r.r).max(b.l - r.l), y: d.y.min(b.b - r.b).max(b.t - r.t) }
    }
    fn everything(&self) -> R { self.elts.iter().filter(|e| matches!(e.kind, Kind::Hub | Kind::Search | Kind::Node { .. } | Kind::Label { .. })).map(|e| e.rect).reduce(|a, b| a.union(&b)).unwrap_or_default() }

    fn drag_to(&mut self, p: Pt, m: Mods, last: bool) -> Effect {
        let d = self.edit.as_ref().unwrap().drag.as_ref().unwrap();
        let (id, from, center, rect, what, mut q, place) = (d.id.clone(), d.from, d.center, d.rect, d.what.clone(), d.start.clone(), d.place.clone());
        let mut delta = sub(p, from);
        let mut marks = vec![];
        let gesture = Some(format!("drag{}", self.gesture));
        let hub = q.layout.hub.unwrap_or(Pt { x: 560., y: 560. });
        match &what {
            What::Resize(w, h) => {
                put(&mut q, &id, "Width", (w + delta.x).max(8.).round());
                put(&mut q, &id, "Height", (h + delta.y).max(8.).round());
            }
            What::Rotate { angle, at } => put(&mut q, &id, "Rotation", (angle + ((p.y - center.y).atan2(p.x - center.x) - at).to_degrees()).round().rem_euclid(360.)),
            _ => {
                if part(&id).0 == "wheel.section" {
                    let name = part(&id).1.to_string();
                    let others: Vec<Pt> = self.sections.iter().filter(|s| !same(&s.name, &name)).map(|s| s.at).collect();
                    let at = lay::limit_section(lay::snap_section(add(center, delta), center, hub, &others, self.sections.len(), &self.tokens, m), hub, &self.bounds);
                    if !m.alt {
                        marks.push((Kind::Guide { from: hub, to: at }, R::default()));
                        let r = (at.x - hub.x).hypot(at.y - hub.y);
                        if [self.tokens.inner, self.tokens.outer].iter().any(|o| (o - r).abs() < 0.01) { marks.push((Kind::Mark(Mark::Target), R::new(hub.x - r, hub.y - r, 2. * r, 2. * r))) }
                        for o in &others { if (o.x - at.x).abs() < 0.01 || (o.y - at.y).abs() < 0.01 { marks.push((Kind::Guide { from: *o, to: at }, R::default())) } }
                    }
                    let key = q.layout.sections.keys().find(|k| same(k, &name)).cloned().unwrap_or(name);
                    q.layout.sections.insert(key, at);
                } else {
                    if !m.alt {
                        // Aimants sur les deux axes du centre.
                        let at = add(center, delta);
                        if (at.x - hub.x).abs() < 6. { delta.x += hub.x - at.x; marks.push((Kind::Guide { from: Pt { x: hub.x, y: self.bounds.t }, to: Pt { x: hub.x, y: self.bounds.b } }, R::default())) }
                        if (at.y - hub.y).abs() < 6. { delta.y += hub.y - at.y; marks.push((Kind::Guide { from: Pt { x: self.bounds.l, y: hub.y }, to: Pt { x: self.bounds.r, y: hub.y } }, R::default())) }
                    }
                    if let ("wheel.card", card) = part(&id) {
                        let Some(pl) = place else { return Effect::None };
                        // Lâchée sur une autre section : la carte y part, et le reste du glisser est oublié.
                        if let Some(i) = self.section_under(p, card) {
                            if last {
                                self.edit.as_mut().unwrap().marks.clear();
                                let Ok(done) = crate::edit::apply(&Op::Move(card.into(), self.sections[i].name.clone()), &self.actions) else { return Effect::None };
                                return self.change(Change { actions: Some(done.actions), profile: Some(q), gesture, select: done.select, ..Default::default() });
                            }
                            let c = self.sections[i].at;
                            marks = vec![(Kind::Mark(Mark::Target), R::new(c.x - 37.5, c.y - 37.5, 75., 75.))];
                        }
                        let section = self.sections[self.active.unwrap_or(0)].name.clone();
                        if let Some(r) = self.drag_card(&mut q, &pl, &section, &what, delta, last) { marks.push((Kind::Mark(Mark::Magnet), r)) }
                    } else {
                        self.shift(&mut q, &id, &rect, delta, m.shift);
                    }
                }
            }
        }
        if last { marks.clear() }
        self.edit.as_mut().unwrap().marks = marks;
        self.change(Change { profile: Some(q), gesture, going: !last, ..Default::default() })
    }
    /// Déplace un élément qui n'est ni une section ni une carte.
    fn shift(&self, q: &mut Profile, id: &str, rect: &R, delta: Pt, whole: bool) {
        if id == "wheel.hub" {
            let d = self.keep(&if whole { self.start_extent(q) } else { *rect }, delta);
            q.layout.hub = Some(add(q.layout.hub.unwrap_or(Pt { x: 560., y: 560. }), d));
            if whole {
                let names: Vec<String> = self.sections.iter().map(|s| s.name.clone()).collect();
                let at = lay::sections(&names, &self.tokens, &q.layout);
                for (n, a) in names.into_iter().zip(at) { let key = q.layout.sections.keys().find(|k| same(k, &n)).cloned().unwrap_or(n); q.layout.sections.insert(key, add(a, d)); }
            }
            return;
        }
        let d = self.keep(rect, delta);
        if attachment(id) { let a = q.layout.attachments.entry(id.into()).or_default(); *a = add(*a, d); return }
        if let Some(c) = q.custom_elements.get(id).cloned() {
            // Les éléments libres groupés bougent ensemble.
            let group: Vec<(String, bool)> = q.custom_elements.values().filter(|o| o.id == id || !c.group.trim().is_empty() && o.group == c.group && o.parent == c.parent).map(|o| (o.id.clone(), !o.attach_to.is_empty())).collect();
            for (o, attached) in group {
                if attached { let a = q.layout.attachments.entry(o).or_default(); *a = add(*a, d) } else { Self::offset(q, &o, d) }
            }
            return;
        }
        Self::offset(q, id, d);
    }
    fn offset(q: &mut Profile, id: &str, d: Pt) {
        for (k, v) in [("OffsetX", d.x), ("OffsetY", d.y)] { if v != 0. { let n = number(q, id, k).unwrap_or(0.) + v; put(q, id, k, n.round()) } }
    }
    /// Étendue de la roue dans le profil de départ, même si elle a déjà bougé à l'écran.
    fn start_extent(&self, q: &Profile) -> R {
        let moved = sub(self.hub(), q.layout.hub.unwrap_or(Pt { x: 560., y: 560. }));
        let r = self.everything();
        R { l: r.l - moved.x, t: r.t - moved.y, r: r.r - moved.x, b: r.b - moved.y }
    }
    /// Section (nœud ou aperçu de ses cartes) sous la souris, si ce n'est pas déjà celle de la carte.
    fn section_under(&self, p: Pt, card: &str) -> Option<usize> {
        let a = self.action(card)?;
        let own = |i: usize| a.parent_id.is_none() && same(&self.sections[i].name, &a.group);
        (0..self.sections.len()).find(|i| !own(*i) && (self.sections[*i].at.x - p.x).hypot(self.sections[*i].at.y - p.y) <= lay::NODE / 2. + 10.)
            .or_else(|| self.elts.iter().filter(|e| matches!(e.kind, Kind::Card { .. }) && e.rect.has(p.x, p.y)).find_map(|e| e.preview).filter(|i| !own(*i)))
    }
    /// Pile entière, colonne prise par sa tête, ou carte seule. Rend le contour de la pile à laquelle elle va se coller.
    fn drag_card(&self, q: &mut Profile, p: &Placed, section: &str, what: &What, delta: Pt, last: bool) -> Option<R> {
        let l = &mut q.layout;
        let What::Card { card, group, head, off } = what else {
            let r = lay::column_rect(p.left, p.y, p.main.len());
            let d = self.keep(&r, delta);
            let (left, y) = (p.left + d.x, p.y + d.y);
            // Le lien suit : du côté où se trouve la pile, ou droit si elle passe au-dessus ou au-dessous.
            let side = if left < p.node.x && left + lay::CARD.0 > p.node.x { 0 } else if left > p.node.x { 1 } else { -1 };
            let key = l.stacks.keys().find(|k| same(k, section)).cloned().unwrap_or(section.into());
            l.stacks.insert(key, Stack { x: left - p.node.x, y: y - p.node.y, side });
            return None;
        };
        Self::pin(p, l, section);
        let at = add(*off, delta);
        let moving = match group.as_ref().filter(|_| *head) {
            Some(g) => { let o = l.card_groups.get_mut(g)?; (o.x, o.y) = (at.x, at.y); g.clone() }
            None => lay::detach(l, section, card, at),
        };
        let roots: Vec<&str> = p.main.iter().chain(p.extra.iter().flat_map(|e| &e.3)).map(String::as_str).collect();
        // L'ordre des boutons, pas celui des piles.
        let roots: Vec<&str> = self.actions.iter().map(|a| a.id.as_str()).filter(|a| roots.contains(a)).collect();
        let (main, extra) = lay::split(l, section, &roots);
        let size = extra.iter().find(|e| e.0 == moving)?.2.len();
        let source = l.card_groups[&moving].clone();
        let (left, y) = self.group_place(p.node, Pt { x: source.x, y: source.y }, size);
        let mut targets: Vec<(Option<String>, f64, f64, usize)> = extra.iter().filter(|e| e.0 != moving).map(|e| { let (a, b) = self.group_place(p.node, e.1, e.2.len()); (Some(e.0.clone()), a, b, e.2.len()) }).collect();
        if let Some(s) = data::lookup(&l.stacks, section) { targets.push((None, (p.node.x + s.x).round(), p.node.y + s.y, main.len())) }
        let mut best: Option<(f64, Option<String>, bool, R)> = None;
        for (target, tl, ty, n) in targets {
            if (left - tl).abs() > 48. { continue }
            // Sous la pile, ou au-dessus d'une autre colonne ; une pile vide reprend la carte à sa place.
            let above = (target.is_some() && n > 0).then_some((false, ty - size as f64 * lay::PITCH));
            for (append, yy) in std::iter::once((true, ty + n as f64 * lay::PITCH)).chain(above) {
                let score = (y - yy).abs() + (left - tl).abs() / 2.;
                if (y - yy).abs() > lay::PITCH * 0.6 || best.as_ref().is_some_and(|b| b.0 <= score) { continue }
                best = Some((score, target.clone(), append, lay::column_rect(tl, if append { ty } else { yy }, n + size).grow(4.)));
            }
        }
        let (_, target, append, guide) = best?;
        if last { lay::merge(l, &moving, target.as_deref(), append) }
        Some(guide)
    }

    /// Flèches : 1 ou 10 points. Les pas rapprochés ne font qu'une entrée d'historique.
    pub fn nudge(&mut self, dx: f64, dy: f64, t: f64) -> Effect {
        let Some(id) = self.selected().map(str::to_string).filter(|_| !self.dragging()) else { return Effect::None };
        let Some(rect) = self.rect_of(&id) else { return Effect::None };
        let e = self.edit.as_mut().unwrap();
        if e.step.as_ref().is_none_or(|(i, at)| *i != id || t - at > 700.) { self.gesture += 1 }
        e.step = Some((id.clone(), t));
        let (d, mut q) = (Pt { x: dx, y: dy }, self.profile.clone());
        match part(&id) {
            ("wheel.section", name) => {
                let Some(s) = self.sections.iter().find(|s| same(&s.name, name)) else { return Effect::None };
                let key = q.layout.sections.keys().find(|k| same(k, name)).cloned().unwrap_or(name.into());
                q.layout.sections.insert(key, lay::limit_section(add(s.at, d), self.hub(), &self.bounds));
            }
            ("wheel.card", card) => {
                let (Some(p), Some(i)) = (self.placed.clone(), self.active) else { return Effect::None };
                match p.extra.iter().find(|e| e.3.iter().any(|c| c == card)).and_then(|e| q.layout.card_groups.get_mut(&e.0)) {
                    Some(g) => (g.x, g.y) = (g.x + dx, g.y + dy),
                    None => { self.drag_card(&mut q, &p, &self.sections[i].name, &What::Pile, d, false); }
                }
            }
            _ => self.shift(&mut q, &id, &rect, d, false),
        }
        self.change(Change { profile: Some(q), gesture: Some(format!("pas{}", self.gesture)), ..Default::default() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Settings, Step};
    use crate::edit::{Session, apply};

    /// La roue et son historique, comme dans la fenêtre.
    struct Bench { w: Wheel, s: Session, dir: std::path::PathBuf, t: f64, asked: Option<String> }
    impl Bench {
        fn new(name: &str) -> Bench {
            let a = |id: &str, g: &str, p: Option<&str>| Action { id: id.into(), group: g.into(), parent_id: p.map(Into::into), name: id.into(), steps: vec![Step::open("x")], ..Default::default() };
            let list = vec![a("a1", "Web", None), a("a2", "Web", None), a("a3", "Web", None), a("k1", "Web", Some("a2")), a("b1", "Outils", None), a("c1", "Jeux", None), a("d1", "Audio", None)];
            let dir = std::env::temp_dir().join(format!("orbit-mod-{name}-{}", std::process::id()));
            let mut w = Wheel::new(list.clone(), Settings::default(), Profile { name: "Essai".into(), ..Default::default() }, Box::new(|s, z, _| s.chars().count() as f64 * z * 0.5));
            w.arrange(R::new(0., 0., 1920., 1080.), R::new(0., 0., 1920., 1040.), 1920);
            w.open(0.);
            w.set_edit(true, 1000.);
            let s = Session::new(dir.clone(), list, w.profile.clone());
            Bench { w, s, dir, t: 1000., asked: None }
        }
        fn run(&mut self, e: Effect) {
            self.t += 10.;
            let mut select = None;
            let going = matches!(&e, Effect::Change(c) if c.going);
            match e {
                Effect::Change(c) => { self.s.change(c.actions, c.profile, c.gesture.as_deref()); select = c.select }
                Effect::Command(Command::Op(op)) => { let d = apply(&op, &self.s.now.actions).unwrap(); self.s.change(Some(d.actions), None, None); select = d.select }
                Effect::Command(Command::Undo) => { self.s.undo(); }
                Effect::Command(c @ (Command::Column(_) | Command::Detach(_) | Command::Reattach(_))) => { let e = self.w.command(&c, self.t).unwrap(); return self.run(e) }
                Effect::Command(c) => { self.asked = Some(format!("{c:?}")); return }
                Effect::Cancel => { self.s.undo(); }
                _ => return,
            }
            self.w.set_history(self.s.can_undo(), self.s.can_redo());
            self.w.reload((*self.s.now.actions).clone(), (*self.s.now.profile).clone(), !going, self.t);
            if select.is_some() { self.w.select(select, self.t) }
        }
        fn at(&self, id: &str) -> Pt { self.w.by_id(id).unwrap_or_else(|| panic!("{id} absent")).rect.center() }
        fn click(&mut self, id: &str) { let p = self.at(id); self.w.edit_down(p, Mods::default(), self.t); let e = self.w.edit_up(p, Mods::default(), self.t); self.run(e) }
        fn drag(&mut self, id: &str, dx: f64, dy: f64, m: Mods) {
            let p = self.at(id);
            self.w.edit_down(p, m, self.t);
            for k in 1..=4 { let q = Pt { x: p.x + dx * k as f64 / 4., y: p.y + dy * k as f64 / 4. }; let e = self.w.edit_move(q, m, self.t); self.run(e) }
            let e = self.w.edit_up(Pt { x: p.x + dx, y: p.y + dy }, m, self.t);
            self.run(e);
        }
        fn menu(&mut self, id: &str, entry: &str) {
            let p = self.at(id);
            self.w.right_click(p, self.t);
            let m = self.w.by_id("wheel.menu").unwrap();
            let Kind::Menu(items) = &m.kind else { unreachable!() };
            let k = items.iter().position(|i| i.text.starts_with(entry)).unwrap_or_else(|| panic!("{entry} absent"));
            let q = Pt { x: m.rect.l + 30., y: m.rect.t + 27. + 40. * k as f64 };
            self.w.edit_down(q, Mods::default(), self.t);
            let e = self.w.edit_up(q, Mods::default(), self.t);
            self.run(e);
        }
        fn layout(&self) -> &LayoutData { &self.s.now.profile.layout }
        fn undo(&mut self) { self.run(Effect::Command(Command::Undo)) }
    }
    impl Drop for Bench { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.dir); } }
    const FREE: Mods = Mods { alt: true, shift: false, ctrl: false };

    #[test]
    fn a_whole_drag_is_one_step_back() {
        let mut b = Bench::new("glisser");
        let before = b.at("wheel.section:Web");
        b.drag("wheel.section:Web", 60., -40., FREE);
        let after = b.layout().sections["Web"];
        assert!((after.x - before.x - 60.).abs() < 1.5 && (after.y - before.y + 40.).abs() < 1.5, "{after:?} {before:?}");
        assert!(b.w.active == Some(0) && b.w.selected() == Some("wheel.section:Web"));
        b.undo();
        assert!(b.layout().sections.is_empty() && !b.s.can_undo() && b.at("wheel.section:Web") == before);
    }
    #[test]
    fn shift_moves_the_whole_wheel_and_nothing_leaves_the_screen() {
        let mut b = Bench::new("tout");
        let gap = |b: &Bench| sub(b.at("wheel.section:Jeux"), b.at("wheel.hub"));
        let g = gap(&b);
        b.drag("wheel.hub", 5000., 200., Mods { shift: true, ..FREE });
        assert!((gap(&b).x - g.x).abs() < 1.5 && (gap(&b).y - g.y).abs() < 1.5);
        assert!(b.w.everything().r <= b.w.bounds.r + 1.);
        let hub = b.at("wheel.hub");
        b.drag("wheel.hub", -100., 0., FREE);
        assert!((b.at("wheel.hub").x - hub.x + 100.).abs() < 1.5 && gap(&b).x > g.x + 90.);
    }
    #[test]
    fn cards_detach_stick_back_and_change_section() {
        let mut b = Bench::new("cartes");
        b.click("wheel.section:Web");
        let side = b.w.placed.as_ref().unwrap().side as f64;
        b.drag("wheel.card:a3", side * 230., 0., FREE);
        assert_eq!(b.layout().card_groups["g001"].cards, ["a3"]);
        assert!(b.layout().stacks.contains_key("Web"), "la pile garde sa place");
        b.drag("wheel.card:a3", side * -225., 5., FREE);
        assert!(b.layout().card_groups.is_empty(), "la carte se recolle");
        let to = sub(b.at("wheel.section:Outils"), b.at("wheel.card:a2"));
        b.drag("wheel.card:a2", to.x, to.y, FREE);
        let of = |b: &Bench, id: &str| b.s.now.actions.iter().find(|a| a.id == id).unwrap().group.clone();
        assert_eq!((of(&b, "a2"), of(&b, "k1"), of(&b, "a1")), ("Outils".into(), "Outils".into(), "Web".into()));
        assert_eq!(b.w.selected(), Some("wheel.card:a2"));
        b.undo();
        assert_eq!(of(&b, "k1"), "Web");
        b.click("wheel.section:Web");
        b.menu("wheel.card:a3", "Détacher");
        assert_eq!(b.layout().card_groups.len(), 1);
        b.menu("wheel.card:a3", "Recoller");
        assert!(b.layout().card_groups.is_empty());
    }
    #[test]
    fn tools_cut_add_and_place() {
        let mut b = Bench::new("outils");
        b.click("wheel.section:Web");
        b.click("tool.cut:a1");
        assert_eq!(b.layout().card_groups["g001"].cards, ["a2", "a3"]);
        b.click("tool.group:g001");
        assert_eq!(b.layout().card_groups["g001"].cards.len(), 3);
        b.click("tool.add");
        assert_eq!((b.s.now.actions.len(), b.layout().card_groups["g001"].cards.len()), (9, 3));
        b.click("tool.column");
        assert_eq!((b.s.now.actions.len(), b.layout().card_groups.len()), (10, 2));
        b.undo();
        assert_eq!((b.s.now.actions.len(), b.layout().card_groups.len()), (9, 1), "un seul retour retire le bouton et sa colonne");
        b.click("wheel.card:a1");
        b.click("tool.sub");
        assert_eq!(b.s.now.actions.iter().filter(|a| a.parent_id.as_deref() == Some("a1")).count(), 1);
        let n = b.w.sections.len();
        let ring = b.w.elts.iter().find(|e| e.id.starts_with("tool.ring:")).unwrap().id.clone();
        let old = b.at("wheel.section:Audio");
        b.click(&ring);
        assert_eq!((b.w.sections.len(), b.at("wheel.section:Audio")), (n + 1, old));
        assert_eq!(b.w.selected(), Some("wheel.section:Nouvelle section"));
    }
    #[test]
    fn previews_open_their_branch_and_a_sub_card_keeps_its_path() {
        let mut b = Bench::new("apercus");
        b.click("preview:wheel.card:b1");
        assert!(b.w.by_id("wheel.card:b1").is_some() && b.w.by_id("preview:wheel.card:a1").is_some());
        b.click("preview:wheel.card:a2");
        b.click("wheel.card:k1");
        b.menu("wheel.card:k1", "Dupliquer");
        assert!(b.w.by_id("wheel.card:k1").is_some() && b.w.selected() != Some("wheel.card:k1"));
        b.menu("wheel.card:k1", "Modifier");
        assert_eq!(b.asked.as_deref(), Some("Configure(\"wheel.card:k1\")"));
    }
    #[test]
    fn resize_rotate_nudge_and_label_lines() {
        let mut b = Bench::new("poignees");
        b.click("wheel.label:Web");
        let w = b.w.by_id("wheel.label:Web").unwrap().rect.w();
        b.drag("tool.resize", 20., 10., FREE);
        assert_eq!(number(&b.s.now.profile, "wheel.label:Web", "Width"), Some((w + 20.).round()));
        b.drag("tool.rotate", 60., 60., FREE);
        assert!(number(&b.s.now.profile, "wheel.label:Web", "Rotation").unwrap() > 20.);
        for _ in 0..3 { let e = b.w.nudge(1., 0., b.t); b.run(e) }
        assert_eq!(b.layout().attachments["wheel.label:Web"], Pt { x: 3., y: 0. });
        b.undo();
        assert!(b.layout().attachments.is_empty(), "les pas rapprochés ne font qu'un geste");
        let p = b.w.rect_of("wheel.label.title:Jeux").unwrap().center();
        b.w.edit_down(p, FREE, b.t);
        assert_eq!(b.w.selected(), Some("wheel.label.title:Jeux"));
    }
    #[test]
    fn escape_cancels_then_deselects_then_finishes() {
        let mut b = Bench::new("echap");
        let p = b.at("wheel.search");
        b.w.edit_down(p, FREE, b.t);
        let e = b.w.edit_move(Pt { x: p.x + 50., y: p.y }, FREE, b.t);
        b.run(e);
        assert!(!b.layout().attachments.is_empty());
        let e = b.w.escape(b.t);
        assert_eq!(e, Effect::Cancel);
        b.run(e);
        assert!(b.layout().attachments.is_empty() && b.at("wheel.search") == p);
        assert_eq!(b.w.escape(b.t), Effect::None);
        assert_eq!(b.w.escape(b.t), Effect::Command(Command::Finish));
        b.w.set_edit(false, b.t);
        assert!(!b.w.elts.iter().any(|e| e.preview.is_some() || e.id.starts_with("tool.")));
    }
    #[test]
    fn a_deleted_section_or_card_leaves_a_valid_wheel() {
        let mut b = Bench::new("supprimer");
        b.click("wheel.section:Web");
        b.menu("wheel.section:Web", "Supprimer");
        assert_eq!((b.w.sections.len(), b.w.active), (3, None));
        b.undo();
        b.menu("wheel.section:Web", "Ajouter une colonne");
        b.click("wheel.section:Outils");
        b.menu("wheel.card:b1", "Supprimer");
        assert!(b.w.sections.len() == 4 && b.w.selected() == Some("wheel.section:Outils"));
    }
}
