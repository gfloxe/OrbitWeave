//! Géométrie de la roue, sans Windows. Unité : le point de la toile (1120 × 1120, centre 560,560).
use crate::data::{CardGroup, LayoutData, Pt, lookup, same};

pub const NODE: f64 = 59.;
pub const HUB: f64 = 76.;
pub const CARD: (f64, f64) = (160., 56.);
pub const PITCH: f64 = 68.;
pub const LABEL_H: f64 = 40.;
pub const MARGIN: f64 = 24.;

/// Mesures qu'un profil peut changer.
#[derive(Clone, Copy, Debug)]
pub struct Tokens { pub inner: f64, pub outer: f64, pub gap: f64, pub search: f64 }
impl Default for Tokens {
    fn default() -> Self { Tokens { inner: 150., outer: 254., gap: 92., search: 62. } }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct R { pub l: f64, pub t: f64, pub r: f64, pub b: f64 }
impl R {
    pub fn new(l: f64, t: f64, w: f64, h: f64) -> R { R { l, t, r: l + w, b: t + h } }
    pub fn w(&self) -> f64 { self.r - self.l }
    pub fn h(&self) -> f64 { self.b - self.t }
    pub fn grow(&self, v: f64) -> R { R { l: self.l - v, t: self.t - v, r: self.r + v, b: self.b + v } }
    /// Bords compris, comme l'ancienne app.
    pub fn hits(&self, o: &R) -> bool { self.l <= o.r && o.l <= self.r && self.t <= o.b && o.t <= self.b }
    pub fn has(&self, x: f64, y: f64) -> bool { x >= self.l && x <= self.r && y >= self.t && y <= self.b }
    pub fn union(&self, o: &R) -> R { R { l: self.l.min(o.l), t: self.t.min(o.t), r: self.r.max(o.r), b: self.b.max(o.b) } }
    pub fn center(&self) -> Pt { Pt { x: (self.l + self.r) / 2., y: (self.t + self.b) / 2. } }
    /// Déplace (et réduit au besoin) pour tenir dans `s`.
    pub fn inside(&self, s: &R) -> R {
        let (w, h) = (self.w().min(s.w()), self.h().min(s.h()));
        R::new(self.l.min(s.r - w).max(s.l), self.t.min(s.b - h).max(s.t), w, h)
    }
}
fn dist(a: Pt, b: Pt) -> f64 { (a.x - b.x).hypot(a.y - b.y) }

/// Place automatique de chaque section : deux orbites alternées.
pub fn automatic(i: usize, n: usize, t: &Tokens) -> Pt {
    let a = -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / n.max(1) as f64;
    // Nombre impair : la dernière passe dehors, sinon elle toucherait la première.
    let r = if i % 2 == 1 || (n > 1 && n % 2 == 1 && i == n - 1) { t.outer } else { t.inner };
    Pt { x: 560. + a.cos() * r, y: 560. + a.sin() * r }
}
pub fn sections(names: &[String], t: &Tokens, l: &LayoutData) -> Vec<Pt> {
    names.iter().enumerate().map(|(i, n)| {
        lookup(&l.sections, n).copied().filter(|p| p.x.is_finite() && p.y.is_finite()).unwrap_or_else(|| automatic(i, names.len(), t))
    }).collect()
}

pub type Curve = [Pt; 4];
fn sample(c: &Curve, t: f64) -> Pt {
    let u = 1. - t;
    let k = [u * u * u, 3. * u * u * t, 3. * u * t * t, t * t * t];
    Pt { x: (0..4).map(|i| k[i] * c[i].x).sum(), y: (0..4).map(|i| k[i] * c[i].y).sum() }
}
/// Lien horizontal : du bord du nœud au bord de la carte.
pub fn link(from: Pt, to: Pt, side: f64) -> Curve {
    let bend = (side * (to.x - from.x)).max(0.).min(80.) / 2.;
    [from, Pt { x: from.x + side * bend, y: from.y }, Pt { x: to.x - side * bend, y: to.y }, to]
}

/// Ce que les cartes ne doivent pas recouvrir.
pub struct Scene<'a> { pub hub: Pt, pub nodes: &'a [R], pub labels: &'a [R], pub bounds: R, pub gap: f64 }

#[derive(Clone, Copy, Debug, PartialEq)]
/// `y` : centre de la première carte. `side` 0 : pile verticale.
pub struct Column { pub left: f64, pub y: f64, pub side: i32, pub fallback: bool }

impl Scene<'_> {
    fn covered(&self, card: &R) -> impl Iterator<Item = usize> {
        let c = *card;
        self.nodes.iter().chain(self.labels).enumerate().filter(move |(_, r)| c.hits(&r.grow(4.))).map(|(i, _)| i)
    }
    fn curves(node: Pt, c: &Column, n: usize) -> Vec<Curve> {
        if c.side == 0 { return vec![] }
        let s = c.side as f64;
        (0..n).map(|i| link(Pt { x: node.x + s * NODE / 2., y: node.y },
            Pt { x: if c.side < 0 { c.left + CARD.0 } else { c.left }, y: c.y + i as f64 * PITCH }, s)).collect()
    }
    fn fits(&self, node: Pt, c: &Column, n: usize) -> bool {
        let b = self.bounds.grow(-4.);
        if c.left < b.l || c.left + CARD.0 > b.r || c.y - CARD.1 / 2. < b.t || c.y + (n as f64 - 1.) * PITCH + CARD.1 / 2. > b.b { return false }
        let hub = R::new(self.hub.x - 50., self.hub.y - 50., 100., 100.);
        (0..n).all(|i| {
            let card = R::new(c.left, c.y + i as f64 * PITCH - CARD.1 / 2., CARD.0, CARD.1);
            !card.hits(&hub) && self.covered(&card).next().is_none()
        }) && Self::curves(node, c, n).iter().all(|k| (0..=32).all(|i| dist(sample(k, i as f64 / 32.), self.hub) >= 50.))
    }
    fn crosses(&self, node: Pt, c: &Column, n: usize) -> bool {
        let own = node.y + NODE / 2. + 8.;
        let obstacles: Vec<&R> = self.nodes.iter().filter(|r| !r.has(node.x, node.y)).chain(self.labels.iter().filter(|r| !r.has(node.x, own))).collect();
        Self::curves(node, c, n).iter().any(|k| (1..32).any(|i| { let p = sample(k, i as f64 / 32.); obstacles.iter().any(|r| r.has(p.x, p.y)) }))
    }
    /// La place la plus proche qui ne recouvre rien, de préférence sans croiser une autre section.
    pub fn place(&self, node: Pt, n: usize) -> Column {
        let first = node.y - (n as f64 - 1.) * PITCH / 2.;
        let outside = if node.x < self.hub.x - 1e-9 { -1 } else { 1 };
        let at = |side: i32, off: f64| if side < 0 { node.x - off - CARD.0 } else { node.x + off };
        let mut all = vec![];
        for side in [outside, -outside] {
            let mut off = self.gap;
            while off <= 320. {
                for k in -12..=12 {
                    let shift = k as f64 * PITCH / 4.;
                    let cost = off - self.gap + shift.abs() * 0.9 + if side == outside { 0. } else { 40. };
                    all.push((cost, Column { left: at(side, off), y: first + shift, side, fallback: false }));
                }
                off += 12.;
            }
        }
        let out = node.y - self.hub.y;
        if out != 0. {
            let y = if out > 0. { node.y + NODE / 2. + 4. + LABEL_H + 14. + CARD.1 / 2. }
                else { node.y - NODE / 2. - 14. - CARD.1 / 2. - (n as f64 - 1.) * PITCH };
            all.push((60., Column { left: node.x - CARD.0 / 2., y, side: 0, fallback: false }));
        }
        all.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut nearest = None;
        for (_, c) in all {
            if !self.fits(node, &c, n) { continue }
            nearest = nearest.or(Some(c));
            if !self.crosses(node, &c, n) { return c }
        }
        nearest.unwrap_or(Column { left: at(outside, self.gap), y: first, side: outside, fallback: true })
    }
    /// Nœuds puis légendes recouverts par la colonne.
    pub fn under(&self, c: &Column, n: usize) -> Vec<usize> {
        let mut v: Vec<usize> = (0..n).flat_map(|i| self.covered(&R::new(c.left, c.y + i as f64 * PITCH - CARD.1 / 2., CARD.0, CARD.1)).collect::<Vec<_>>()).collect();
        v.sort();
        v.dedup();
        v
    }
}
pub fn column_rect(left: f64, y: f64, n: usize) -> R { R::new(left, y - CARD.1 / 2., CARD.0, (n as f64 - 1.) * PITCH + CARD.1) }

/// Cartes de la pile principale, puis colonnes détachées (nom, décalage et cartes).
pub fn split<'a>(l: &LayoutData, section: &str, roots: &[&'a str]) -> (Vec<&'a str>, Vec<(String, Pt, Vec<&'a str>)>) {
    let mut taken: Vec<&str> = vec![];
    let mut extra = vec![];
    for (name, g) in l.card_groups.iter().filter(|(_, g)| same(&g.section, section) && g.x.is_finite() && g.y.is_finite()) {
        let mut cards = vec![];
        for id in &g.cards {
            if let Some(r) = roots.iter().find(|r| r.eq_ignore_ascii_case(id)).filter(|r| !taken.contains(*r)) { taken.push(r); cards.push(*r) }
        }
        if !cards.is_empty() { extra.push((name.clone(), Pt { x: g.x, y: g.y }, cards)) }
    }
    (roots.iter().copied().filter(|r| !taken.contains(r)).collect(), extra)
}
// ----------------------------------------------------------------- modifications

fn add_group(l: &mut LayoutData, section: &str, cards: Vec<String>, at: Pt) -> String {
    let id = (l.card_groups.len() + 1..).map(|i| format!("g{i:03}")).find(|k| !l.card_groups.contains_key(k)).unwrap();
    l.card_groups.insert(id.clone(), CardGroup { section: section.into(), cards, x: at.x, y: at.y });
    id
}
/// La carte quitte sa pile et devient une colonne à elle seule.
pub fn detach(l: &mut LayoutData, section: &str, card: &str, at: Pt) -> String {
    l.card_groups.retain(|_, g| {
        if !same(&g.section, section) { return true }
        let n = g.cards.len();
        g.cards.retain(|c| !c.eq_ignore_ascii_case(card));
        n == g.cards.len() || !g.cards.is_empty()
    });
    add_group(l, section, vec![card.into()], at)
}
/// Coupe juste après la carte ; rien si elle est la dernière de sa pile.
pub fn cut_after(l: &mut LayoutData, section: &str, roots: &[&str], card: &str, at: Pt) -> bool {
    let (main, extra) = split(l, section, roots);
    let owner = extra.iter().find(|e| e.2.contains(&card));
    let cards = owner.map_or(&main, |o| &o.2);
    let Some(i) = cards.iter().position(|c| *c == card).filter(|i| i + 1 < cards.len()) else { return false };
    let moved: Vec<String> = cards[i + 1..].iter().map(|s| s.to_string()).collect();
    if let Some(g) = owner.and_then(|o| l.card_groups.get_mut(&o.0)) { g.cards.retain(|c| !moved.iter().any(|m| m.eq_ignore_ascii_case(c))) }
    add_group(l, section, moved, at);
    true
}
/// Recolle une colonne à une autre (au début ou à la fin), ou à la pile principale (`None`).
pub fn merge(l: &mut LayoutData, source: &str, target: Option<&str>, append: bool) {
    let Some(s) = l.card_groups.remove(source) else { return };
    let Some(t) = target.and_then(|t| l.card_groups.get_mut(t)) else { return };
    if append { t.cards.extend(s.cards) } else { (t.x, t.y) = (s.x, s.y); t.cards.splice(0..0, s.cards); }
}
/// Une section reste dans l'écran et ne touche jamais le centre.
pub fn limit_section(p: Pt, hub: Pt, b: &R) -> Pt {
    let m = NODE / 2. + 4.;
    let clamp = |p: Pt| Pt { x: p.x.min(b.r - m).max(b.l + m), y: p.y.min(b.b - LABEL_H - 4. - m).max(b.t + m) };
    let q = clamp(p);
    let (dx, dy, min) = (q.x - hub.x, q.y - hub.y, (NODE + HUB) / 2. + 8.);
    let d = dx.hypot(dy);
    if d >= min { return q }
    let (ux, uy) = if d < 0.001 { (0., -1.) } else { (dx / d, dy / d) };
    clamp(Pt { x: hub.x + ux * min, y: hub.y + uy * min })
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mods { pub shift: bool, pub ctrl: bool, pub alt: bool }
/// Place d'une section glissée. Majuscule garde la distance au centre, Ctrl garde la direction, Alt coupe les aimants.
pub fn snap_section(want: Pt, from: Pt, hub: Pt, others: &[Pt], count: usize, t: &Tokens, m: Mods) -> Pt {
    let polar = |p: Pt| ((p.x - hub.x).hypot(p.y - hub.y), (p.y - hub.y).atan2(p.x - hub.x));
    let (mut r, mut a) = polar(want);
    if m.shift { r = polar(from).0 } else if m.ctrl { a = polar(from).1 }
    if !m.alt {
        if !m.shift && let Some(o) = [t.inner, t.outer].into_iter().find(|o| (r - o).abs() < 6.) { r = o }
        if !m.ctrl {
            let regular = |i: usize| -std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::TAU / count.max(1) as f64;
            if let Some(g) = (0..count).map(regular).find(|g| ((a - g).sin().atan2((a - g).cos()) * r).abs() < 6.) { a = g }
        }
    }
    let mut p = Pt { x: hub.x + a.cos() * r, y: hub.y + a.sin() * r };
    if !m.alt && !m.shift && !m.ctrl {
        for o in std::iter::once(&hub).chain(others) {
            if (p.x - o.x).abs() < 6. { p.x = o.x }
            if (p.y - o.y).abs() < 6. { p.y = o.y }
        }
    }
    p
}
/// Lien d'une carte `i` d'une colonne détachée ; `None` si la carte n'a pas de lien.
pub fn group_link(node: Pt, left: f64, y: f64, n: usize, i: usize) -> Option<Curve> {
    let radius = NODE / 2.;
    let (cy, side) = ((y + i as f64 * PITCH).round(), if left + CARD.0 / 2. < node.x { -1. } else { 1. });
    if left < node.x + radius && left + CARD.0 > node.x - radius {
        // Au-dessus ou au-dessous du nœud : un seul lien vertical, vers la carte la plus proche.
        let below = y > node.y;
        if i != if below { 0 } else { n - 1 } { return None }
        let (d, top) = (if below { 1. } else { -1. }, (cy - CARD.1 / 2.).round());
        let from = Pt { x: node.x, y: if below { node.y + radius + 4. + LABEL_H } else { node.y - radius } };
        let to = Pt { x: (left + CARD.0 / 2.).round(), y: if below { top } else { top + CARD.1 } };
        let bend = ((to.y - from.y).abs() / 2.).min(40.);
        return Some([from, Pt { x: from.x, y: from.y + d * bend }, Pt { x: to.x, y: to.y - d * bend }, to]);
    }
    Some(link(Pt { x: node.x + side * radius, y: node.y }, Pt { x: if side < 0. { left + CARD.0 } else { left }, y: cy }, side))
}
/// Sous-branche : du côté qui ne sort pas de l'écran et ne recouvre rien.
pub fn sub_branch(parent: &R, n: usize, gap: f64, prefer: i32, bounds: &R, busy: &[R]) -> Column {
    let span = (n as f64 - 1.) * PITCH;
    let y = parent.center().y - span / 2.;
    let left = |s: i32| if s > 0 { parent.r + gap } else { parent.l - gap - CARD.0 };
    let over = |s: i32| (bounds.l - left(s)).max(0.) + (left(s) + CARD.0 - bounds.r).max(0.);
    let fits = |s: i32| { let c = column_rect(left(s), y, n).grow(-1e-6); over(s) == 0. && !busy.iter().any(|b| b.hits(&c)) };
    let s = if fits(prefer) { prefer } else if fits(-prefer) { -prefer } else if over(prefer) <= over(-prefer) { prefer } else { -prefer };
    let top = (y - CARD.1 / 2.).min(bounds.b - span - CARD.1).max(bounds.t);
    Column { left: left(s), y: top + CARD.1 / 2., side: s, fallback: false }
}

/// Toile → écran, en points : `écran = origine + toile × échelle`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View { pub ox: f64, pub oy: f64, pub scale: f64 }
impl View {
    /// Roue d'origine, centrée sur l'écran principal.
    pub fn centered(monitor: &R) -> View {
        let scale = ((monitor.w() - 32.) / 1060.).min((monitor.h() - 32.) / 880.).clamp(0.4, 1.);
        let c = monitor.center();
        View { ox: c.x - 560. * scale, oy: c.y - 560. * scale, scale }
    }
    /// Disposition personnelle : réduite si besoin, puis gardée dans la zone de travail.
    pub fn fit(self, content: &R, work: &R) -> View {
        let scale = (work.w() / (content.w() + 2. * MARGIN)).min(work.h() / (content.h() + 2. * MARGIN)).min(1.);
        let at = R::new(self.ox + content.l * self.scale, self.oy + content.t * self.scale, content.w() * scale, content.h() * scale).inside(work);
        View { ox: at.l - content.l * scale, oy: at.t - content.t * scale, scale }
    }
    pub fn to_canvas(&self, x: f64, y: f64) -> Pt { Pt { x: (x - self.ox) / self.scale, y: (y - self.oy) / self.scale } }
    pub fn rect_to_canvas(&self, r: &R) -> R {
        let (a, b) = (self.to_canvas(r.l, r.t), self.to_canvas(r.r, r.b));
        R { l: a.x, t: a.y, r: b.x, b: b.y }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::CardGroup;

    fn wheel(n: usize) -> (Vec<Pt>, Vec<R>, Vec<R>) {
        let c: Vec<Pt> = (0..n).map(|i| automatic(i, n, &Tokens::default())).collect();
        (c.clone(), c.iter().map(|p| R::new((p.x - 29.5).round(), (p.y - 29.5).round(), NODE, NODE)).collect(),
            c.iter().map(|p| R::new((p.x - 40.).round(), (p.y + 33.5).round(), 80., LABEL_H)).collect())
    }
    #[test]
    fn branches_never_cover_anything_on_the_default_wheel() {
        for n in 1..=9 {
            let (c, nodes, labels) = wheel(n);
            let s = Scene { hub: Pt { x: 560., y: 560. }, nodes: &nodes, labels: &labels, bounds: R::new(30., 120., 1060., 880.), gap: 92. };
            for p in &c {
                for cards in 1..=5 {
                    let b = s.place(*p, cards);
                    assert!(!b.fallback && s.under(&b, cards).is_empty(), "{n} sections, {cards} cartes");
                }
            }
        }
    }
    #[test]
    fn odd_count_keeps_last_and_first_apart() {
        let t = Tokens::default();
        assert!(dist(automatic(6, 7, &t), automatic(0, 7, &t)) > 100.);
    }
    #[test]
    fn groups_take_each_card_once_and_skip_missing_ones() {
        let mut l = LayoutData::default();
        let g = |c: &[&str]| CardGroup { section: "fichiers ".into(), cards: c.iter().map(|s| s.to_string()).collect(), x: 1., y: 2. };
        l.card_groups.insert("g002".into(), g(&["b", "c"]));
        l.card_groups.insert("g001".into(), g(&["B", "parti"]));
        l.card_groups.insert("g003".into(), g(&["parti"]));
        let (main, extra) = split(&l, "Fichiers", &["a", "b", "c"]);
        assert_eq!(main, ["a"]);
        assert_eq!(extra.iter().map(|e| e.2.clone()).collect::<Vec<_>>(), [vec!["b"], vec!["c"]]);
    }
    #[test]
    fn cutting_detaching_and_sticking_back() {
        let roots = ["a", "b", "c", "d"];
        let mut l = LayoutData::default();
        assert!(!cut_after(&mut l, "Web", &roots, "d", Pt::default()), "rien après la dernière");
        assert!(cut_after(&mut l, "Web", &roots, "b", Pt { x: 10., y: 20. }));
        assert_eq!(split(&l, "web", &roots).0, ["a", "b"]);
        assert_eq!(detach(&mut l, "Web", "c", Pt::default()), "g002");
        assert_eq!(l.card_groups["g001"].cards, ["d"]);
        merge(&mut l, "g002", Some("g001"), false);
        assert_eq!((l.card_groups.len(), l.card_groups["g001"].cards.join("")), (1, "cd".into()));
        merge(&mut l, "g001", None, true);
        assert!(l.card_groups.is_empty() && split(&l, "Web", &roots).0 == roots);
    }
    #[test]
    fn dragged_sections_stick_to_orbits_and_stay_clear_of_the_hub() {
        let (hub, t, b) = (Pt { x: 560., y: 560. }, Tokens::default(), R::new(0., 0., 1920., 1040.));
        let free = Mods { alt: true, ..Default::default() };
        assert_eq!(snap_section(Pt { x: 713., y: 563. }, hub, hub, &[], 4, &t, Mods::default()), Pt { x: 710., y: 560. });
        assert_eq!(snap_section(Pt { x: 713., y: 563. }, hub, hub, &[], 4, &t, free).x.round(), 713.);
        let kept = snap_section(Pt { x: 900., y: 900. }, Pt { x: 660., y: 560. }, hub, &[], 4, &t, Mods { shift: true, ..Default::default() });
        assert!((dist(kept, hub) - 100.).abs() < 1e-9);
        assert!((dist(limit_section(hub, hub, &b), hub) - 75.5).abs() < 1e-9);
        assert_eq!(limit_section(Pt { x: -90., y: 2000. }, hub, &b), Pt { x: 33.5, y: 962.5 });
    }
    #[test]
    fn sub_branch_flips_at_the_edge_and_stays_in_height() {
        let b = R::new(0., 0., 1000., 600.);
        let c = sub_branch(&R::new(800., 10., 160., 56.), 4, 92., 1, &b, &[]);
        assert_eq!((c.side, c.left, c.y), (-1, 548., 28.));
    }
    #[test]
    fn a_layout_too_wide_shrinks_and_stays_on_the_main_screen() {
        let work = R::new(0., 0., 1920., 1040.);
        let content = R::new(-900., 100., 2800., 700.);
        let v = View::centered(&R::new(0., 0., 1920., 1080.)).fit(&content, &work);
        assert!(v.scale < 1. && v.ox + content.l * v.scale >= -1e-9 && v.ox + content.r * v.scale <= 1920.001);
        assert_eq!(View::centered(&R::new(0., 0., 1920., 1080.)), View { ox: 400., oy: -20., scale: 1. });
    }
    #[test]
    fn a_vertical_group_has_a_single_link() {
        let n = Pt { x: 500., y: 500. };
        let linked: Vec<bool> = (0..3).map(|i| group_link(n, 420., 200., 3, i).is_some()).collect();
        assert_eq!(linked, [false, false, true]);
    }
}
