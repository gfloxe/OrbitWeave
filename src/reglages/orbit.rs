//! Habillage du panneau : fond, orbite des pages, lignes de réglage. Propre à OrbitWeave ; les couleurs viennent de `theme.rs`.
use super::theme::*;
use rust_glass::prelude::*;
use std::hash::Hash;

pub const WIDTH: f32 = 440.;
const HEAD: f32 = 206.;
const MARGIN: f32 = 22.;
/// Grand cercle dont seul le bas dépasse en haut du panneau : les pages y sont posées comme les sections de la roue.
const RADIUS: f32 = 300.;
const DOWN: f32 = 124.;
const STEP: f32 = 0.262;
fn middle(s: Rect) -> Vec2 { vec2(s.center().x, DOWN - RADIUS) }
fn at(s: Rect, turn: f32) -> Vec2 { middle(s) + vec2(turn.sin(), turn.cos()) * RADIUS }

pub fn backdrop(ctx: &mut Context, glow: ImageId, orbit: bool) {
    let s = ctx.screen;
    let mut p = ctx.background();
    p.gradient(s.expand(64.), 0., Color::hex(0x15121f), BG_BOTTOM, vec2(0., 1.));
    if !orbit { return p.stroke(s.shrink(0.5), 0., 1., Color::white(BORDER)) }
    let c = middle(s);
    p.image(Rect::from_center_size(vec2(s.center().x, 0.), vec2(s.width() * 1.7, 430.)), 0., glow, rect(0., 0., 1., 1.), GLOW.fade(0.34));
    for (n, r) in [RADIUS, RADIUS + 96.].into_iter().enumerate() {
        let a = 0.16 - 0.05 * n as f32;
        p.arc(c, r, 1.2, 0.0, std::f32::consts::PI, ACCENT.fade(a), ACCENT.fade(a));
    }
    // Bord gauche : la limite avec le bureau.
    p.line(vec2(0.5, 0.), vec2(0.5, s.height()), 1., ACCENT.fade(0.28));
}

/// Les cinq pages sur leur orbite ; un satellite va jusqu'à la page ouverte. `born` : ouverture du panneau.
pub fn orbit(ctx: &mut Context, items: &[(Icon, &str, bool)], selected: usize, born: f64) -> (Option<usize>, bool) {
    let t = if ctx.theme.reduce_motion { 1. } else { ((ctx.time - born) / 0.5).clamp(0., 1.) as f32 };
    if t < 1. { ctx.request_repaint() }
    let open = 1. - (1. - t).powi(3);
    let s = ctx.screen;
    let (mut go, mut close) = (None, false);
    region(ctx, "orbite", rect(0., 0., s.width(), HEAD), |ui| {
        text(ui, rect(MARGIN + 30., 12., 200., 26.), "OrbitWeave", TEXT_BODY, Weight::Semibold, MUTED);
        // À gauche : le coin droit de l'écran porte souvent un compteur d'images par seconde.
        close = icon(ui, "fermer", rect(12., 8., 34., 34.), Icon::Close, "Fermer les réglages", false).clicked;
        let turn = |n: f32| (n - (items.len() - 1) as f32 / 2.) * STEP * open;
        let id = ui.make_id("satellite");
        let moon = ui.ctx.animate(id, selected as f32, Tuning::SMOOTH);
        for (n, (i, label, badge)) in items.iter().enumerate() {
            let c = at(s, turn(n as f32));
            let b = Rect::from_center_size(c, vec2(54., 54.));
            let (r, h) = hit(ui, *label, b, label, 27.);
            let d = press(ui, &r);
            let on = ui.ctx.animate_bool(r.id.with("on"), n == selected, Tuning::SMOOTH).clamp(0., 1.);
            let b = b.expand(1.5 * h + 3. * on - 2. * d);
            let mut p = ui.painter();
            p.gradient(b, Corner::Capsule, Color::hex(0x2b2838).lerp(Color::hex(0x3d3358), h.max(on)), Color::hex(0x1b1926), vec2(0.2, 1.));
            p.stroke(b, Corner::Capsule, 1. + on, Color::white(0.13).lerp(ACCENT, on));
            p.icon(c, 22., *i, MUTED.lerp(WHITE, h).lerp(ACCENT, on));
            if *badge { p.fill(Rect::from_center_size(c + vec2(19., -19.), vec2(10., 10.)), Corner::Capsule, AMBER) }
            center(ui, rect(c.x - 42., c.y + 34., 84., 20.), label, TEXT_DETAIL, if n == selected { Weight::Semibold } else { Weight::Medium }, FAINT.lerp(WHITE, h.max(on)));
            if r.clicked { go = Some(n) }
        }
        // Le satellite passe au-dessus des pages, sur l'orbite voisine.
        let a = turn(moon);
        let m = middle(s) + vec2(a.sin(), a.cos()) * (RADIUS - 41.);
        let mut p = ui.painter();
        p.shadow(Rect::from_center_size(m, vec2(8., 8.)), Corner::Capsule, 9., ACCENT.fade(0.8));
        p.fill(Rect::from_center_size(m, vec2(7., 7.)), Corner::Capsule, ACCENT);
    });
    (go, close)
}

pub fn view(s: Rect) -> Rect { rect(MARGIN, HEAD, s.width() - MARGIN + 2., s.height() - HEAD) }
/// Page en une colonne, qui défile sous l'orbite.
pub fn page(ctx: &mut Context, id: impl Hash, since: f64, f: impl FnOnce(&mut Ui)) {
    let t = if ctx.theme.reduce_motion { 1. } else { ((ctx.time - since) / PAGE_TIME).clamp(0., 1.) as f32 };
    if t < 1. { ctx.request_repaint() }
    let ease = 1. - (1. - t).powi(3);
    let v = view(ctx.screen);
    region(ctx, ("page", id), v.translate(vec2(18. * (1. - ease), 0.)), |ui| {
        ui.opacity = ease;
        ScrollArea::new().fade(14., 30.).insets(6., 28.).show(ui, |ui| { ui.vertical(v.width() - 24., f); });
    });
}

pub fn heading(ui: &mut Ui, s: &str) { let a = row(ui, 32.); text(ui, a, s, 18., Weight::Semibold, WHITE) }
/// Réglage sans fond : un filet le sépare du suivant, et son explication passe à la ligne au lieu d'être coupée.
pub fn setting(ui: &mut Ui, label: &str, detail: &str, c: Color, control: f32, f: impl FnOnce(&mut Ui, Rect)) {
    let w = ui.available_width() - control - 16.;
    let l = (!detail.is_empty()).then(|| ui.layout_text(detail, &TextStyle::new(TEXT_DETAIL).wrap(w)));
    let a = row(ui, l.as_ref().map_or(50., |l| 48. + l.size.y));
    text(ui, sub(a, 0., if l.is_some() { 11. } else { 14. }, w, 22.), label, TEXT_LABEL, Weight::Medium, WHITE);
    let mut p = ui.painter();
    if let Some(l) = &l { p.text(vec2(a.left(), a.top() + 35.), l, c) }
    p.line(vec2(a.left(), a.bottom()), vec2(a.right(), a.bottom()), 1., Color::white(0.08));
    f(ui, rect(a.right() - control, a.center().y - CONTROL / 2., control, CONTROL));
}
pub fn setting_toggle(ui: &mut Ui, label: &str, detail: &str, on: &mut bool) -> bool {
    let mut changed = false;
    setting(ui, label, detail, FAINT, 60., |ui, a| {
        ui.in_rect((label, "toggle"), a.translate(vec2(0., 4.5)), |ui| {
            let r = ui.add(Toggle::new(on).tint(ACCENT.lerp(GLOW, 0.55)));
            ui.ctx.access_label(r.id, label);
            changed = r.changed;
        });
    });
    changed
}
/// Deux choix dans une même capsule ; le repère glisse de l'un à l'autre.
pub fn choice(ui: &mut Ui, label: &str, detail: &str, value: &mut String, items: [&str; 2]) -> bool {
    let w = items.map(|s| pill_width(ui, s, false) - 4.);
    let mut changed = false;
    setting(ui, label, detail, FAINT, w[0] + w[1], |ui, a| {
        let id = ui.make_id((label, "repere"));
        let t = ui.ctx.animate(id, if value == items[1] { 1. } else { 0. }, Tuning::SMOOTH).clamp(0., 1.);
        let mut p = ui.painter();
        p.fill(a, Corner::Capsule, Color::white(0.07));
        let thumb = sub(a, w[0] * t, 0., w[0] + (w[1] - w[0]) * t, CONTROL).shrink(3.);
        p.fill(thumb, Corner::Capsule, ACCENT.fade(0.24));
        p.stroke(thumb, Corner::Capsule, 1., ACCENT.fade(0.55));
        for (n, x) in [(0, 0.), (1, w[0])] {
            let b = sub(a, x, 0., w[n], CONTROL);
            let (r, h) = hit(ui, (label, n), b, items[n], 18.);
            let on = value == items[n];
            center(ui, b, items[n], TEXT_BODY, Weight::Semibold, if on { WHITE } else { FAINT.lerp(WHITE, h) });
            if r.clicked && !on { *value = items[n].into(); changed = true }
        }
    });
    changed
}
