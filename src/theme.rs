//! Thème « verre sombre » de Rustify et Crosshair Nova, prêt à copier dans `src/theme.rs`.
//! Le guide complet est dans STYLE.md.
//!
//! Dépendances : `rust-glass` 0.4 et, sous Windows, `windows` 0.62 avec les fonctions
//! Win32_Foundation, Win32_Graphics_Dwm, Win32_UI_HiDpi, Win32_UI_Shell,
//! Win32_UI_WindowsAndMessaging. Édition Rust 2024.
//!
//! Composants dérivés de Rustify, sous licence MIT. Garder cette notice :
//! Copyright (c) 2026 Rustify contributors
//! Permission is hereby granted, free of charge, to any person obtaining a copy of this
//! software and associated documentation files (the "Software"), to deal in the Software
//! without restriction, including without limitation the rights to use, copy, modify, merge,
//! publish, distribute, sublicense, and/or sell copies of the Software, and to permit persons
//! to whom the Software is furnished to do so, subject to the following conditions:
//! The above copyright notice and this permission notice shall be included in all copies or
//! substantial portions of the Software.
//! THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED,
//! INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR
//! PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE
//! FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
//! OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
//! DEALINGS IN THE SOFTWARE.
#![allow(dead_code)]
use rust_glass::context::Cursor;
use rust_glass::prelude::*;
use std::hash::Hash;

// ---------------------------------------------------------------------------
// 1. À CHANGER d'une app à l'autre : l'accent et ses dérivés
// ---------------------------------------------------------------------------

/// Sélection, icône active, anneau de focus.
pub const ACCENT: Color = Color::hex(0xc0adff);
/// Bas du dégradé d'un bouton principal (le haut est `WHITE`).
pub const PRIMARY_END: Color = Color::hex(0xd8ceff);
/// Bas du dégradé du bouton rond.
pub const ROUND_END: Color = Color::hex(0xdacfff);
/// Texte et icônes sur bouton clair : l'accent, très assombri.
pub const INK: Color = Color::hex(0x1b1033);
/// Halo du fond quand l'app n'a pas de couleur de contenu.
pub const GLOW: Color = Color::hex(0x8056fa);

// ---------------------------------------------------------------------------
// 2. À GARDER : le reste de la palette
// ---------------------------------------------------------------------------

pub const WHITE: Color = Color::hex(0xfaf9ff);
pub const MUTED: Color = Color::hex(0xb9b7cb);
pub const FAINT: Color = Color::hex(0x9896af);
/// Erreur, action dangereuse dans un menu, favori.
pub const PINK: Color = Color::hex(0xff83ac);
/// Succès, interrupteur activé.
pub const GREEN: Color = Color::hex(0x34c759);
/// Avertissement, pastille de nouveauté.
pub const AMBER: Color = Color::hex(0xffc457);
/// Dégradé du fond, du haut vers le bas.
pub const BG_TOP: Color = Color::hex(0x211c38);
pub const BG_BOTTOM: Color = Color::hex(0x090911);
/// Fond d'un aperçu, d'une image ou d'une pochette.
pub const WELL: Color = Color::hex(0x0a0914);
/// Bouton rouge des actions définitives : haut, bas, puis les mêmes au survol.
pub const DANGER: [Color; 4] = [Color::hex(0xf74458), Color::hex(0xcc1d3d), Color::hex(0xff5869), Color::hex(0xe82948)];
/// Pastilles de la barre de titre.
pub const DOT_MINIMIZE: Color = Color::hex(0xffc457);
pub const DOT_MAXIMIZE: Color = Color::hex(0x58dc8e);
pub const DOT_CLOSE: Color = Color::hex(0xff6968);

// Voiles blancs posés sur le fond.
pub const FILL_ROW: f32 = 0.044;
pub const FILL_CHIP: f32 = 0.12;
pub const LINE: f32 = 0.10;
pub const BORDER: f32 = 0.105;

// Tailles de texte, en points.
pub const TEXT_TITLE: f32 = 33.;
pub const TEXT_HEADING: f32 = 22.;
pub const TEXT_DIALOG: f32 = 17.;
pub const TEXT_NAME: f32 = 16.;
pub const TEXT_ITEM: f32 = 15.5;
pub const TEXT_LABEL: f32 = 15.;
pub const TEXT_MENU: f32 = 14.5;
pub const TEXT_BODY: f32 = 14.;
pub const TEXT_FIELD_LABEL: f32 = 13.5;
pub const TEXT_DETAIL: f32 = 13.;
pub const TEXT_NOTE: f32 = 12.5;

// Arrondis.
pub const RADIUS_BAR: f32 = 33.;
pub const RADIUS_SIDE: f32 = 30.;
pub const RADIUS_PREVIEW: f32 = 28.;
pub const RADIUS_CARD: f32 = 23.;
pub const RADIUS_NAV: f32 = 16.;
pub const RADIUS_ROW: f32 = 13.;
pub const RADIUS_MENU_ITEM: f32 = 12.;
pub const RADIUS_CHIP: f32 = 10.;

// Hauteurs et espaces.
pub const CONTROL: f32 = 36.;
pub const DIALOG_CONTROL: f32 = 38.;
pub const GAP_PILLS: f32 = 8.;
pub const GAP_CARDS: f32 = 18.;
pub const CONTENT_MAX: f32 = 980.;
pub const WINDOW_SIZE: (f32, f32) = (1120., 800.);
pub const WINDOW_MIN: (f32, f32) = (760., 540.);

/// Durée de l'arrivée d'une page, en secondes.
pub const PAGE_TIME: f64 = 0.24;
/// Survol d'une carte.
pub const HOVER_CARD: Tuning = Tuning::new(0.28, 0.83);
/// Survol d'une ligne de liste.
pub const HOVER_ROW: Tuning = Tuning::new(0.26, 1.0);

const UV: Rect = rect(0., 0., 1., 1.);

// ---------------------------------------------------------------------------
// 3. Réglage du moteur et fond
// ---------------------------------------------------------------------------

/// À appeler dans `App::setup`. Garder l'image rendue pour `background`.
pub fn setup(ctx: &mut Context) -> ImageId {
    let t = &mut ctx.theme;
    t.dark = true;
    t.accent = ACCENT;
    t.body_size = 15.;
    t.glass_tint = 0.22;
    t.thick.blur = 32.;
    t.regular.blur = 24.;
    ctx.quality = Quality::Reduced;
    let mut pixels = Vec::with_capacity(256 * 256 * 4);
    for i in 0..65536 {
        let x = (i % 256) as f32 / 127.5 - 1.;
        let y = (i / 256) as f32 / 127.5 - 1.;
        let a = (1. - x * x - y * y).max(0.).powi(3);
        pixels.extend_from_slice(&[255, 255, 255, (255. * a) as u8]);
    }
    ctx.add_image(256, 256, pixels)
}

/// Fond sombre avec un halo de la couleur du contenu. `None` ou un gris : `GLOW`.
pub fn background(ctx: &mut Context, glow: ImageId, content: Option<Color>) {
    let s = ctx.screen;
    let (w, h) = (s.width(), s.height());
    let c = match content.map(Color::to_hsv) {
        Some((hue, sat, _)) if sat >= 0.1 => Color::from_hsv(hue, sat.clamp(0.52, 0.8), 0.84),
        _ => GLOW,
    };
    let mut p = ctx.background();
    p.gradient(s.expand(64.), 0., BG_TOP, BG_BOTTOM, vec2(0.25, 1.));
    p.image(Rect::from_center_size(vec2(w * 0.68, h * 0.04), vec2(w * 1.7, h * 1.6)), 0., glow, UV, c.fade(0.40));
}

// ---------------------------------------------------------------------------
// 4. Mise en page
// ---------------------------------------------------------------------------

pub struct Layout {
    pub side: Rect,
    pub view: Rect,
    pub bar: Rect,
    /// Menu latéral réduit aux icônes.
    pub narrow: bool,
}

/// Panneau latéral, zone de contenu et barre du bas.
pub fn layout(s: Rect) -> Layout {
    let narrow = s.width() < 1010.;
    let w = if narrow { 68. } else { (s.width() * 0.184).clamp(216., 284.) };
    let side = rect(16., 42., w, s.height() - 164.);
    let left = side.right() + 24.;
    Layout {
        side,
        view: rect(left, 42., s.width() - left - 14., s.height() - 42.),
        bar: rect(16., s.height() - 108., s.width() - 32., 94.),
        narrow,
    }
}

/// Page qui défile sous la barre du bas. `since` : `ctx.time` au changement de page.
pub fn page(ctx: &mut Context, id: impl Hash, view: Rect, since: f64, f: impl FnOnce(&mut Ui)) {
    let t = if ctx.theme.reduce_motion { 1. } else { ((ctx.time - since) / PAGE_TIME).clamp(0., 1.) as f32 };
    if t < 1. {
        ctx.request_repaint();
    }
    let ease = 1. - (1. - t).powi(3);
    region(ctx, ("page", id), view.translate(vec2(0., 10. * (1. - ease))), |ui| {
        ui.opacity = ease;
        let width = (ui.available_width() - 24.).min(CONTENT_MAX);
        ScrollArea::new().fade(14., 36.).insets(4., 136.).show(ui, |ui| {
            ui.vertical(width, f);
        });
    });
}

pub fn sub(a: Rect, x: f32, y: f32, w: f32, h: f32) -> Rect {
    rect(a.left() + x, a.top() + y, w, h)
}
pub fn row(ui: &mut Ui, h: f32) -> Rect {
    ui.allocate(vec2(ui.available_width(), h))
}

// ---------------------------------------------------------------------------
// 5. Texte : une ligne, coupée par « … » si elle dépasse
// ---------------------------------------------------------------------------

pub fn text(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    draw_text(ui, a, s, size, weight, c, 0.)
}
pub fn center(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    draw_text(ui, a, s, size, weight, c, 0.5)
}
pub fn right(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color) {
    draw_text(ui, a, s, size, weight, c, 1.)
}
fn draw_text(ui: &mut Ui, a: Rect, s: &str, size: f32, weight: Weight, c: Color, align: f32) {
    if s.is_empty() || a.width() < 4. || !a.intersects(&ui.clip) {
        return;
    }
    let style = TextStyle::new(size).weight(weight);
    let mut l = ui.layout_text(s, &style);
    if l.size.x > a.width() + 0.05 {
        let (mut low, mut high) = (0, s.chars().count());
        while low < high {
            let n = (low + high).div_ceil(2);
            let t: String = s.chars().take(n).chain(['…']).collect();
            if ui.layout_text(&t, &style).size.x <= a.width() { low = n } else { high = n - 1 }
        }
        let t: String = s.chars().take(low).chain(['…']).collect();
        l = ui.layout_text(&t, &style);
    }
    let x = a.left() + (a.width() - l.size.x).max(0.) * align;
    ui.painter().text(vec2(x.round(), (a.center().y - l.size.y * 0.5).round()), &l, c);
}

/// Titre de page.
pub fn title(ui: &mut Ui, s: &str) {
    let a = row(ui, 48.);
    text(ui, a, s, TEXT_TITLE, Weight::Bold, WHITE);
}
/// Titre de section.
pub fn heading(ui: &mut Ui, s: &str) {
    let a = row(ui, 35.);
    text(ui, a, s, TEXT_HEADING, Weight::Bold, WHITE);
}
/// Paragraphe, sur plusieurs lignes si besoin.
pub fn para(ui: &mut Ui, s: &str, c: Color) {
    ui.styled_text(s, TextStyle::new(TEXT_BODY).wrap(ui.available_width()), c);
}

// ---------------------------------------------------------------------------
// 6. Bases des composants
// ---------------------------------------------------------------------------

/// Zone cliquable avec nom lisible, focus clavier et valeur de survol de 0 à 1.
pub fn hit(ui: &mut Ui, key: impl Hash, a: Rect, label: &str, corner: f32) -> (Response, f32) {
    let id = ui.make_id(key);
    let r = ui.interact(id, a, Sense::Click);
    if r.hovered {
        ui.ctx.cursor = Cursor::Pointer;
    }
    ui.ctx.focusable(id);
    if let Some(n) = ui.access(id, rust_glass::accessibility::Role::Button, a) {
        n.label(label);
    }
    let t = ui.ctx.animate_bool(id.with("hover"), r.hovered, Tuning::SNAP);
    ui.focus_ring(id, a, corner);
    (r, t)
}
/// Enfoncement de 0 à 1, avec un léger rebond.
pub fn press(ui: &mut Ui, r: &Response) -> f32 {
    ui.ctx.animate_bool(r.id.with("down"), r.held, Tuning::PRESS)
}
/// Carte claire posée sur le fond. `hover` de 0 à 1.
pub fn surface(ui: &mut Ui, a: Rect, radius: f32, hover: f32) {
    let mut p = ui.painter();
    p.gradient(a, radius, Color::white(0.105 + hover * 0.082), Color::white(0.05 + hover * 0.07), vec2(0.4, 1.));
    p.stroke(a, radius, 1., Color::white(BORDER + hover * 0.10));
}

// ---------------------------------------------------------------------------
// 7. Boutons
// ---------------------------------------------------------------------------

/// Bouton icône. `on` : état activé, en accent.
pub fn icon(ui: &mut Ui, key: impl Hash, a: Rect, i: Icon, label: &str, on: bool) -> Response {
    let (r, h) = hit(ui, key, a, label, a.height() / 2.);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SMOOTH).clamp(0., 1.);
    let mut p = ui.painter();
    p.fill(a.shrink(d * 2.), Corner::Capsule, Color::white(h * 0.115 + t * 0.065));
    p.icon(a.center(), a.height() * (0.56 + 0.035 * h), i, MUTED.lerp(WHITE, h).lerp(ACCENT, t));
    if r.hovered {
        tooltip(ui.ctx, r.id, r.rect, label);
    }
    r
}

/// Bouton rond de l'action principale : un seul par écran, 50 × 50 dans la barre.
pub fn round(ui: &mut Ui, key: impl Hash, a: Rect, i: Icon, label: &str) -> bool {
    let (r, h) = hit(ui, key, a, label, a.height() / 2.);
    let d = press(ui, &r);
    let b = a.expand(1.45 * h - 2.8 * d);
    let mut p = ui.painter();
    p.shadow(b, Corner::Capsule, 12., Color::black(0.28));
    p.gradient(b, Corner::Capsule, WHITE, ROUND_END, vec2(0.25, 1.));
    p.icon(a.center(), b.width() * 0.55, i, INK);
    if r.hovered {
        tooltip(ui.ctx, r.id, r.rect, label);
    }
    r.clicked
}

/// Bouton pilule. `on` : bouton principal, ou choix sélectionné.
pub fn pill(ui: &mut Ui, key: impl Hash, a: Rect, s: &str, i: Option<Icon>, on: bool) -> bool {
    let (r, h) = hit(ui, key, a, s, a.height() / 2.);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("sel"), on, Tuning::SNAP).clamp(0., 1.);
    let b = a.shrink(1.7 * d - 0.7 * h);
    let c = WHITE.lerp(INK, t);
    let mut p = ui.painter();
    p.gradient(
        b,
        Corner::Capsule,
        Color::white(0.13 + h * 0.1).lerp(WHITE, t),
        Color::white(0.065 + h * 0.08).lerp(PRIMARY_END, t),
        vec2(0.1, 1.),
    );
    p.stroke(b, Corner::Capsule, 1., Color::white(0.13 + h * 0.09));
    let mut label = b.shrink2(vec2(8., 0.));
    if let Some(i) = i {
        let w = ui.ctx.measure(s, TEXT_BODY, Weight::Semibold).x.min(b.width() - 43.);
        ui.painter().icon(vec2(b.center().x - w * 0.5 - 5., b.center().y), 18., i, c);
        label.min.x += 23.;
    }
    center(ui, label, s, TEXT_BODY, Weight::Semibold, c);
    r.clicked
}
pub fn pill_width(ui: &mut Ui, s: &str, icon: bool) -> f32 {
    (ui.ctx.measure(s, TEXT_BODY, Weight::Semibold).x + if icon { 51. } else { 32. }).ceil()
}
/// Rangée de pilules qui passe à la ligne ; renvoie celle qui est cliquée.
pub fn pills(ui: &mut Ui, items: &[(&str, Option<Icon>, bool)]) -> Option<usize> {
    let full = ui.available_width();
    let widths: Vec<f32> = items.iter().map(|(s, i, _)| pill_width(ui, s, i.is_some())).collect();
    let (mut x, mut y, mut at) = (0., 0., Vec::new());
    for w in &widths {
        if x > 0. && x + w > full {
            (x, y) = (0., y + CONTROL + GAP_PILLS);
        }
        at.push((x, y));
        x += w + GAP_PILLS;
    }
    let a = row(ui, y + CONTROL);
    let mut out = None;
    for (n, (s, i, on)) in items.iter().enumerate() {
        if pill(ui, *s, sub(a, at[n].0, at[n].1, widths[n].min(full), CONTROL), s, *i, *on) {
            out = Some(n);
        }
    }
    out
}
/// Bouton rouge, seulement pour confirmer une action définitive.
pub fn danger(ui: &mut Ui, key: impl Hash, a: Rect, s: &str) -> bool {
    let (r, h) = hit(ui, key, a, s, a.height() / 2.);
    let b = a.shrink(press(ui, &r) * 1.5);
    let [top, bottom, top_hover, bottom_hover] = DANGER;
    let mut p = ui.painter();
    p.shadow(b, Corner::Capsule, 15., Color::hex(0xff485c).fade(0.2 + 0.12 * h));
    p.gradient(b, Corner::Capsule, top.lerp(top_hover, h), bottom.lerp(bottom_hover, h), vec2(0.12, 1.));
    p.stroke(b, Corner::Capsule, 1., Color::white(0.22));
    center(ui, b, s, TEXT_BODY, Weight::Semibold, Color::WHITE);
    r.clicked
}

// ---------------------------------------------------------------------------
// 8. Réglages, curseur, listes, cartes, menus
// ---------------------------------------------------------------------------

/// Ligne de réglage : libellé et description à gauche, contrôle de largeur `control` à droite.
pub fn setting(ui: &mut Ui, label: &str, detail: &str, detail_color: Color, control: f32, f: impl FnOnce(&mut Ui, Rect)) {
    let a = row(ui, if detail.is_empty() { 50. } else { 62. });
    ui.painter().fill(a, RADIUS_ROW, Color::white(FILL_ROW));
    let w = a.width() - control - 44.;
    if detail.is_empty() {
        text(ui, sub(a, 16., 0., w, a.height()), label, TEXT_LABEL, Weight::Medium, WHITE);
    } else {
        text(ui, sub(a, 16., 10., w, 22.), label, TEXT_LABEL, Weight::Medium, WHITE);
        text(ui, sub(a, 16., 32., w, 20.), detail, TEXT_DETAIL, Weight::Regular, detail_color);
    }
    f(ui, rect(a.right() - 14. - control, a.center().y - 18., control, CONTROL));
}
pub fn setting_toggle(ui: &mut Ui, label: &str, detail: &str, on: &mut bool) -> bool {
    let mut changed = false;
    setting(ui, label, detail, FAINT, 60., |ui, a| {
        ui.in_rect((label, "toggle"), a.translate(vec2(0., 2.5)), |ui| {
            let r = ui.add(Toggle::new(on).tint(GREEN));
            ui.ctx.access_label(r.id, label);
            changed = r.changed;
        });
    });
    changed
}

/// Curseur avec libellé à gauche et `shown` (valeur et unité) à droite. Hauteur : 54.
pub fn slider(ui: &mut Ui, a: Rect, label: &str, shown: &str, v: &mut f32, range: std::ops::RangeInclusive<f32>, step: f32) -> bool {
    text(ui, sub(a, 0., 0., a.width() - 80., 20.), label, TEXT_FIELD_LABEL, Weight::Medium, MUTED);
    right(ui, sub(a, a.width() - 90., 0., 90., 20.), shown, TEXT_FIELD_LABEL, Weight::Semibold, WHITE);
    let mut changed = false;
    ui.in_rect((label, "slider"), sub(a, 0., 20., a.width(), 32.), |ui| {
        let s = ui.add(Slider::new(v, range).step(step).width(a.width()).tint(WHITE).track_color(Color::white(0.18)));
        ui.ctx.access_label(s.id, label);
        changed = s.changed;
    });
    changed
}

/// Champ avec son libellé au-dessus. Hauteur : 60.
pub fn field(ui: &mut Ui, a: Rect, label: &str, hint: &str, value: &mut String) -> bool {
    text(ui, sub(a, 0., 0., a.width(), 20.), label, TEXT_FIELD_LABEL, Weight::Medium, MUTED);
    let mut changed = false;
    ui.in_rect((label, "field"), sub(a, 0., 24., a.width(), CONTROL), |ui| {
        let r = ui.add(TextEdit::new(value).hint(hint).width(a.width()));
        ui.ctx.access_label(r.id, label);
        changed = r.changed;
    });
    changed
}

/// Fond d'une ligne de liste (58 de haut, une ligne tous les 60) ; `on` : ligne active.
/// Dessiner ensuite le contenu par-dessus.
pub fn list_row(ui: &mut Ui, key: impl Hash, b: Rect, label: &str, on: bool) -> Response {
    let (r, _) = hit(ui, key, b, label, RADIUS_ROW);
    let h = ui.ctx.animate_bool(r.id.with("row-hover"), r.hovered, HOVER_ROW);
    let t = ui.ctx.animate_bool(r.id.with("row-active"), on, Tuning::new(0.34, 1.0));
    ui.painter().fill(b, RADIUS_ROW, Color::white(0.075 * h).lerp(ACCENT.fade(0.115), t));
    r
}

/// Fond d'une carte cliquable. Renvoie le rectangle soulevé, où dessiner le contenu.
pub fn card(ui: &mut Ui, key: impl Hash, b: Rect, label: &str, on: bool) -> (Response, Rect) {
    let (r, _) = hit(ui, key, b, label, RADIUS_CARD);
    let h = ui.ctx.animate_bool(r.id.with("inside"), r.hovered || r.held, HOVER_CARD).clamp(0., 1.);
    let d = press(ui, &r);
    let t = ui.ctx.animate_bool(r.id.with("on"), on, Tuning::SMOOTH).clamp(0., 1.);
    let lift = b.translate(vec2(0., -4. * h)).shrink(2. * d);
    surface(ui, lift, RADIUS_CARD, h);
    ui.painter().stroke(lift, RADIUS_CARD, 2., ACCENT.fade(t));
    (r, lift)
}

/// Ligne de menu, à utiliser dans `context_menu(ctx, &reponse, 220., |ui| …)`.
pub fn menu_item(ui: &mut Ui, i: Icon, label: &str, danger: bool) -> bool {
    let b = row(ui, 38.);
    let (r, h) = hit(ui, ("menu", label), b, label, RADIUS_MENU_ITEM);
    let item = b.shrink(press(ui, &r) * 1.5);
    let mut p = ui.painter();
    p.fill(item, RADIUS_MENU_ITEM, Color::white(0.105 * h));
    p.stroke(item, RADIUS_MENU_ITEM, 1., Color::white(0.075 * h));
    p.icon(vec2(item.left() + 20., item.center().y), 18., i, if danger { PINK } else { MUTED.lerp(WHITE, h) });
    text(ui, sub(item, 42., 0., item.width() - 48., item.height()), label, TEXT_MENU, Weight::Medium, if danger { PINK } else { WHITE });
    r.clicked
}

/// Bandeau d'annulation, affiché après une suppression.
pub fn undo_banner(ui: &mut Ui, message: &str, button: &str) -> bool {
    let a = row(ui, 50.);
    ui.painter().fill(a, 16., ACCENT.fade(0.14));
    text(ui, sub(a, 16., 0., a.width() - 140., 50.), message, TEXT_MENU, Weight::Medium, WHITE);
    pill(ui, "undo", rect(a.right() - 112., a.top() + 7., 100., CONTROL), button, None, true)
}

/// Étiquette courte, par exemple une touche. Renvoie sa largeur.
pub fn chip(ui: &mut Ui, x: f32, y: f32, s: &str) -> f32 {
    let w = (ui.ctx.measure(s, TEXT_BODY, Weight::Semibold).x + 26.).clamp(44., 150.);
    let a = rect(x, y, w, 30.);
    ui.painter().fill(a, RADIUS_CHIP, Color::white(FILL_CHIP));
    center(ui, a, s, TEXT_BODY, Weight::Semibold, WHITE);
    w
}

/// Page ou liste vide.
pub fn empty(ui: &mut Ui, i: Icon, s: &str, detail: &str) {
    let a = row(ui, 144.);
    ui.painter().icon(a.center() - vec2(0., 38.), 32., i, ACCENT);
    center(ui, a, s, 19., Weight::Semibold, WHITE);
    center(ui, a.translate(vec2(0., 30.)), detail, TEXT_BODY, Weight::Regular, MUTED);
}

// ---------------------------------------------------------------------------
// 9. Navigation et fenêtre
// ---------------------------------------------------------------------------

/// Panneau latéral. Renvoie la page cliquée. `badge` : pastille de nouveauté.
pub fn side(ctx: &mut Context, l: &Layout, items: &[(Icon, &str, bool)], selected: usize) -> Option<usize> {
    let mut go = None;
    Panel::new("side", l.side).corner(RADIUS_SIDE).padding(11.).show(ctx, |ui| {
        let b = ui.available();
        for (n, (i, label, badge)) in items.iter().enumerate() {
            let a = rect(b.left(), b.top() + 4. + 48. * n as f32, b.width(), 44.);
            let (r, h) = hit(ui, *label, a, label, 15.);
            let d = press(ui, &r);
            let on = ui.ctx.animate_bool(r.id.with("on"), n == selected, Tuning::SMOOTH).clamp(0., 1.);
            let base = MUTED.lerp(WHITE, h);
            let mut p = ui.painter();
            p.fill(a.shrink(d * 2.), 15., Color::white(h * 0.08));
            p.gradient(a.shrink(d * 2.), RADIUS_NAV, WHITE.fade(on * 0.20), ACCENT.fade(on * 0.14), vec2(0.2, 1.));
            p.icon(vec2(a.left() + 23., a.center().y), 21., *i, base.lerp(ACCENT, on));
            if *badge {
                p.fill(Rect::from_center_size(vec2(a.left() + 33., a.top() + 13.), vec2(9., 9.)), Corner::Capsule, AMBER);
            }
            if !l.narrow {
                text(ui, sub(a, 46., 0., a.width() - 50., a.height()), label, TEXT_ITEM, Weight::Semibold, base.lerp(WHITE, on));
            } else if r.hovered {
                tooltip(ui.ctx, r.id, a, label);
            }
            if r.clicked {
                go = Some(n);
            }
        }
    });
    go
}

#[cfg(windows)]
pub use chrome::{frame, title_bar};

/// Fenêtre sans cadre : bords, déplacement et pastilles.
#[cfg(windows)]
mod chrome {
    use super::*;
    use rust_glass::context::HostCommand;
    use rust_glass::winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use rust_glass::winit::window::Window as Host;
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    use windows::Win32::UI::HiDpi::GetDpiForWindow;
    use windows::Win32::UI::Shell::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    /// À appeler dans `App::host_window`, avec `App::decorations` à `false`.
    pub fn frame(w: &Host) {
        if let Ok(h) = w.window_handle()
            && let RawWindowHandle::Win32(raw) = h.as_raw()
        {
            let h = HWND(raw.hwnd.get() as _);
            unsafe {
                let _ = SetWindowSubclass(h, Some(hit_test), 1, 0);
                // Coins arrondis de Windows 11 ; sans effet sur Windows 10.
                let corner = DWMWCP_ROUND;
                let _ = DwmSetWindowAttribute(h, DWMWA_WINDOW_CORNER_PREFERENCE, (&raw const corner).cast(), size_of_val(&corner) as u32);
            }
        }
    }

    unsafe extern "system" fn hit_test(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM, id: usize, _: usize) -> LRESULT {
        unsafe {
            if msg == WM_NCDESTROY {
                let _ = RemoveWindowSubclass(h, Some(hit_test), id);
            }
            let mut r = RECT::default();
            if msg == WM_NCHITTEST && GetWindowRect(h, &mut r).is_ok() {
                let scale = GetDpiForWindow(h).max(96) as f32 / 96.;
                let x = (lp.0 as i16 as i32 - r.left) as f32 / scale;
                let y = ((lp.0 >> 16) as i16 as i32 - r.top) as f32 / scale;
                let (w, height) = ((r.right - r.left) as f32 / scale, (r.bottom - r.top) as f32 / scale);
                if !IsZoomed(h).as_bool() {
                    let edge = match (x < 7., x > w - 7., y < 7., y > height - 7.) {
                        (true, _, true, _) => Some(HTTOPLEFT),
                        (true, _, _, true) => Some(HTBOTTOMLEFT),
                        (_, true, true, _) => Some(HTTOPRIGHT),
                        (_, true, _, true) => Some(HTBOTTOMRIGHT),
                        (true, ..) => Some(HTLEFT),
                        (_, true, ..) => Some(HTRIGHT),
                        (_, _, true, _) => Some(HTTOP),
                        (_, _, _, true) => Some(HTBOTTOM),
                        _ => None,
                    };
                    if let Some(code) = edge {
                        return LRESULT(code as isize);
                    }
                }
                if y < 36. && x < w - 105. {
                    return LRESULT(HTCAPTION as isize);
                }
            }
            DefSubclassProc(h, msg, wp, lp)
        }
    }

    /// À dessiner en dernier. Nom de l'app en deux parties : `name` en blanc, `tail` en accent.
    pub fn title_bar(ctx: &mut Context, w: Option<&Host>, name: &str, tail: &str) {
        let a = ctx.screen;
        let id = Id::new("chrome");
        let layer = ctx.layer(id, Order::Bar);
        let mut ui = Ui::new(ctx, layer, id, sub(a, 6., 6., a.width() - 12., 29.));
        let first = ui.ctx.measure(&format!("{name} "), 13., Weight::Bold).x;
        text(&mut ui, rect(24., 7., first + 4., 26.), name, 13., Weight::Bold, WHITE);
        text(&mut ui, rect(24. + first, 7., 200., 26.), tail, 13., Weight::Bold, ACCENT);
        let dots = [(DOT_MINIMIZE, "Réduire", Icon::Minus), (DOT_MAXIMIZE, "Agrandir", Icon::Expand), (DOT_CLOSE, "Fermer", Icon::Close)];
        for (n, (color, label, i)) in dots.into_iter().enumerate() {
            let b = rect(a.right() - 100. + n as f32 * 29., 7., 26., 26.);
            let (r, t) = hit(&mut ui, label, b, label, 13.);
            let d = press(&mut ui, &r);
            let mut p = ui.painter();
            p.fill(b.shrink(6.5 - 2. * t + d), Corner::Capsule, color);
            if t > 0.02 {
                p.icon(b.center(), 12., i, INK.fade(t));
            }
            if r.clicked {
                match (n, w) {
                    (0, Some(w)) => w.set_minimized(true),
                    (1, Some(w)) => w.set_maximized(!w.is_maximized()),
                    _ => ui.ctx.host_commands.push(HostCommand::Close),
                }
            }
        }
    }
}
