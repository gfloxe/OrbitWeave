//! Fenêtre de réglages. Lancée par la roue, qui garde les données : ici on montre et on demande.
#![windows_subsystem = "windows"]
#[allow(dead_code, unused_imports)]
#[path = "../theme.rs"]
mod theme;
mod host;
mod orbit;
use host::Want;
use orbitweave::bundle;
use orbitweave::catalog::{self, Known, SYMBOLS};
use orbitweave::data::{self, Action, Settings, Shell, Source, Step, new_id, same};
use orbitweave::edit::{Face, MAX_SECTIONS, Op, describe, members, number};
use orbitweave::icons::{self, Icon as Picture};
use orbitweave::link::{Ask, Page, State};
use orbitweave::window::{blocks_typing, hotkey_text, key_name};
use rust_glass::context::{HostCommand, Waker};
use rust_glass::{input::Key, prelude::*, winit::window::Window as Host};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Write};
use std::path::PathBuf;
use std::sync::{Arc, mpsc};
use theme::*;
use orbit::{choice, heading, page, setting, setting_toggle};

/// Ce qui arrive des autres fils.
enum News { State(Box<State>), Picture(String, Option<Picture>), Apps(Vec<Known>), File(Pick, Vec<String>) }
#[derive(Clone, Debug, PartialEq)]
enum Pick { Face(String), Step(String), Dialog, Images, Export, Import }
/// Où va ce qu'on choisit dans la liste des boutons connus.
#[derive(Clone, PartialEq)]
enum Goal { Button(String), Step(String) }

/// Ce qui ne pourra pas être annulé.
#[derive(Clone, PartialEq)]
enum Confirm { Everything, Import(String), Profile(String), Image(String, String) }
#[derive(Clone, Copy, Default, PartialEq)]
enum Grid { #[default] Closed, Symbols, Images }

struct App {
    small: bool,
    dir: PathBuf,
    s: State,
    page: usize,
    /// Page Boutons : la fiche remplace la liste.
    form: bool,
    /// Première image, pour le déploiement de l'orbite.
    born: Option<f64>,
    since: f64,
    glow: Option<ImageId>,
    window: Option<Arc<Host>>,
    send: mpsc::Sender<News>,
    receive: mpsc::Receiver<News>,
    waker: Option<Waker>,
    out: Vec<Ask>,
    /// Un réglage touché ici n'est pas remplacé tout de suite par une réponse plus ancienne.
    settings_until: f64,
    capture: bool,
    had_focus: bool,
    /// Texte en cours de saisie, par champ.
    drafts: HashMap<String, String>,
    /// Nouveau nom de section, demandé quand on quitte le champ.
    rename: Option<(String, String)>,
    typing: bool,
    grid: Grid,
    pictures: HashMap<String, (String, Option<ImageId>)>,
    step: Option<(String, Option<usize>, Step)>,
    step_open: bool,
    seconds: String,
    known: Option<Goal>,
    known_open: bool,
    search: String,
    apps: Option<Vec<Known>>,
    confirm: Option<Confirm>,
    confirm_open: bool,
    /// Profil à renommer et son nouveau nom.
    profile: Option<(String, String)>,
    profile_open: bool,
}

/// Curseur d'un réglage. La valeur enregistrée ne bouge que si on y touche.
fn dial(ui: &mut Ui, a: Rect, n: usize, s: &mut Settings) -> bool {
    let (label, mut v, range, step) = match n {
        0 => ("Vitesse", (100. / s.motion()) as f32, 50.0..=200., 1.),
        1 => ("Fermeture d'une branche", s.branch_close_seconds as f32, 0.5..=20., 0.5),
        2 => ("Opacité au repos", (s.rest_opacity() * 100.) as f32, 10.0..=100., 1.),
        _ => ("Opacité du verre", (s.glass_opacity * 100.) as f32, 40.0..=130., 1.),
    };
    let shown = if n == 1 { format!("{} s", number(v as f64)) } else { format!("{v:.0} %") };
    if !slider(ui, a, label, &shown, &mut v, range, step) { return false }
    let v = v as f64;
    match n { 0 => s.set_motion(100. / v), 1 => s.branch_close_seconds = v, 2 => s.set_rest_opacity(v / 100.), _ => s.glass_opacity = v / 100. }
    true
}
/// Symbole dessiné comme sur la roue, sans émoji en couleur.
fn symbol(ui: &mut Ui, a: Rect, s: &str, size: f32, c: Color) {
    let l = ui.layout_text(s, &TextStyle::new(size).mono());
    ui.painter().text(vec2((a.center().x - l.size.x * 0.5).round(), (a.center().y - l.size.y * 0.5).round()), &l, c);
}
/// Grille des symboles ; rend celui qu'on clique.
fn symbols(ui: &mut Ui, current: &str) -> Option<&'static str> {
    let (w, mut picked) = (ui.available_width(), None);
    let per = ((w + 6.) / 44.).floor().max(1.) as usize;
    let a = row(ui, SYMBOLS.len().div_ceil(per) as f32 * 44. - 6.);
    for (n, s) in SYMBOLS.iter().enumerate() {
        let b = sub(a, (n % per) as f32 * 44., (n / per) as f32 * 44., 38., 38.);
        let (r, h) = hit(ui, ("symbole", n), b, &format!("Symbole {s}"), RADIUS_CHIP);
        ui.painter().fill(b, RADIUS_CHIP, if *s == current { ACCENT.fade(0.30) } else { Color::white(0.06 + 0.08 * h) });
        symbol(ui, b, s, 17., WHITE);
        if r.clicked { picked = Some(*s) }
    }
    picked
}

impl App {
    fn new(small: bool, dir: PathBuf) -> App {
        let (send, receive) = mpsc::channel();
        App {
            small, dir, s: State::default(), page: 0, form: false, born: None, since: -1., glow: None, window: None, send, receive, waker: None, out: vec![], settings_until: 0., capture: false, had_focus: false, drafts: HashMap::new(), rename: None, typing: false,
            grid: Grid::Closed, pictures: HashMap::new(), step: None, step_open: false, seconds: String::new(), known: None, known_open: false, search: String::new(), apps: None, confirm: None, confirm_open: false, profile: None, profile_open: false,
        }
    }
    fn ask(&mut self, a: Ask) { self.out.push(a) }
    fn settings_changed(&mut self, t: f64) { self.settings_until = t + 0.4; self.ask(Ask::Settings(self.s.settings.clone())) }
    fn go(&mut self, ctx: &mut Context, page: usize) {
        if self.page != page { (self.page, self.since) = (page, ctx.time); self.stop_capture(); ctx.request_relayout() }
    }
    fn stop_capture(&mut self) { if std::mem::take(&mut self.capture) { host::capture(false); self.ask(Ask::Capture(false)) } }
    fn background(&self, f: impl FnOnce(&mpsc::Sender<News>) + Send + 'static) {
        let (send, waker) = (self.send.clone(), self.waker.clone());
        std::thread::spawn(move || { f(&send); if let Some(w) = waker { w.wake() } });
    }
    fn news(&mut self, ctx: &mut Context) {
        while let Ok(n) = self.receive.try_recv() {
            match n {
                News::State(s) => {
                    let mine = (ctx.time < self.settings_until).then(|| self.s.settings.clone());
                    let was = self.s.selected.take();
                    self.s = *s;
                    // Choisi sur la roue, ou tout juste créé : sa fiche s'ouvre.
                    if self.s.selected != was { self.form = self.s.selected.is_some(); if self.form { self.since = ctx.time } }
                    if let Some(m) = mine { self.s.settings = m; ctx.request_repaint_after(std::time::Duration::from_millis(400)); }
                    if let Some(d) = self.s.done.take() { ctx.toast(Some(Icon::Check), d) }
                    if let Some(e) = self.s.error.take() { ctx.toast(Some(Icon::Warning), e) }
                    match self.s.page.take() {
                        Some(Page::Wheel) => self.go(ctx, 0),
                        Some(Page::Buttons) => { self.go(ctx, 1); self.form |= self.s.selected.is_some(); self.known_open = false }
                        Some(Page::Known) => { self.go(ctx, 1); if let Some(s) = self.section() { self.open_known(Goal::Button(s)) } }
                        None => {}
                    }
                    self.load_pictures();
                }
                News::Picture(id, p) => {
                    let image = p.map(|p| {
                        // Le moteur attend des couleurs non multipliées, dans l'ordre RVBA.
                        let px = p.pixels.chunks_exact(4).flat_map(|c| { let u = |v: u8| if c[3] == 0 { 0 } else { (v as u32 * 255 / c[3] as u32).min(255) as u8 }; [u(c[2]), u(c[1]), u(c[0]), c[3]] }).collect();
                        ctx.add_image(p.w, p.h, px)
                    });
                    if let Some(e) = self.pictures.get_mut(&id) { if let Some(old) = std::mem::replace(&mut e.1, image) { ctx.remove_image(old) } }
                }
                News::Apps(a) => self.apps = Some(a),
                News::File(Pick::Images, l) => self.ask(Ask::AddImages(l)),
                News::File(what, l) => if let Some(p) = l.into_iter().next() { match what {
                Pick::Face(id) => self.ask(Ask::Op(Op::Face(id, Face::File(p)), None)),
                Pick::Step(id) => self.ask(Ask::Op(Op::AddStep(id, Step::open(&p), None), None)),
                Pick::Dialog => match self.step.as_mut().map(|s| &mut s.2) { Some(Step::Open { target, .. }) => *target = p, Some(Step::Script { path, .. }) => *path = p, _ => {} },
                Pick::Export => self.ask(Ask::Export(p)),
                // Un fichier illisible est signalé tout de suite, sans faire confirmer un import impossible.
                Pick::Import => match bundle::read(std::path::Path::new(&p)) { Ok(_) => self.sure(Confirm::Import(p)), Err(e) => ctx.toast(Some(Icon::Warning), e) },
                Pick::Images => {}
                } },
            }
        }
    }
    fn load_pictures(&mut self) {
        if self.small { return }
        let all = self.s.actions.iter().map(|a| (a.id.clone(), icons::source(a, &self.dir))).chain(self.s.images.iter().map(|i| (i.clone(), icons::Source::Image(self.dir.join(i)))));
        let jobs: Vec<_> = all.collect::<Vec<_>>().into_iter().filter(|(id, source)| {
            let key = format!("{source:?}");
            if self.pictures.get(id).is_some_and(|p| p.0 == key) { return false }
            self.pictures.entry(id.clone()).or_insert((String::new(), None)).0 = key;
            true
        }).collect();
        if jobs.is_empty() { return }
        let waker = self.waker.clone();
        self.background(move |s| icons::load(jobs, |id, p| { let _ = s.send(News::Picture(id, p)); if let Some(w) = &waker { w.wake() } }));
    }
    fn pick(&self, what: Pick, want: Want) {
        let owner = self.window.as_deref().map_or(0, host::handle);
        self.background(move |s| { let l = host::choose(owner, want); if !l.is_empty() { let _ = s.send(News::File(what, l)); } });
    }
    fn open_known(&mut self, g: Goal) {
        (self.known, self.known_open) = (Some(g), true);
        self.search.clear();
        if self.apps.is_none() { self.background(|s| { let _ = s.send(News::Apps(catalog::installed())); }) }
    }
    fn open_step(&mut self, id: &str, at: Option<usize>, s: Step) {
        if let Step::Wait { seconds, .. } = &s { self.seconds = number(*seconds) }
        (self.step, self.step_open) = (Some((id.into(), at, s)), true);
    }
    /// Bouton choisi, s'il existe encore.
    fn button(&self) -> Option<&Action> { let id = self.s.selected.as_deref()?.strip_prefix("wheel.card:")?; self.s.actions.iter().find(|a| a.id == id) }
    fn section(&self) -> Option<String> {
        if let Some(a) = self.button() { return Some(a.group.trim().into()) }
        let named = self.s.selected.as_deref().and_then(|s| s.strip_prefix("wheel.section:")).filter(|n| !members(&self.s.actions, n).is_empty());
        named.map(|n| n.trim().to_string()).or_else(|| self.s.actions.first().map(|a| a.group.trim().into()))
    }
    fn select(&mut self, id: String) { self.grid = Grid::Closed; self.s.selected = Some(id.clone()); self.ask(Ask::Select(id)) }

    // ----------------------------------------------------------------- petite fenêtre

    fn panel(&mut self, ui: &mut Ui) {
        let mut close = false;
        let a = row(ui, 30.);
        text(ui, a, "OrbitWeave", TEXT_DIALOG, Weight::Semibold, WHITE);
        close |= icon(ui, "x", rect(a.right() - 32., a.top() - 1., 34., 34.), Icon::Close, "Fermer", false).clicked;
        let a = row(ui, 40.);
        let w = (a.width() - 10.) / 2.;
        if pill(ui, "m", sub(a, 0., 0., w, 38.), if self.s.editing { "Terminer" } else { "Modifier la roue" }, None, true) { self.ask(Ask::Modify(!self.s.editing)); close = true }
        if pill(ui, "o", sub(a, w + 10., 0., w, 38.), "Ouvrir la roue", None, false) { self.ask(Ask::OpenWheel); close = true }
        for n in [0, 2, 3] {
            let a = row(ui, 54.);
            if dial(ui, a, n, &mut self.s.settings) { self.settings_changed(ui.ctx.time) }
        }
        let a = row(ui, 38.);
        // La roue ferme elle-même cette fenêtre en ouvrant la grande.
        if pill(ui, "p", sub(a, 0., 0., a.width(), CONTROL), if self.s.newer { "Plus de réglages · mise à jour" } else { "Plus de réglages" }, Some(Icon::Gear), false) { self.ask(Ask::More) }
        let focus = ui.ctx.input.focused;
        if close || self.had_focus && !focus && self.window.is_some() || ui.ctx.input.take_key(Key::Escape) { ui.ctx.host_commands.push(HostCommand::Close) }
        self.had_focus |= focus;
    }

    // ----------------------------------------------------------------- pages

    fn wheel_page(&mut self, ui: &mut Ui) {
        heading(ui, "Ouverture");
        let shown = if self.capture { "Appuie sur une touche".to_string() } else { hotkey_text(&self.s.settings) };
        let (detail, color) = if self.capture { ("Échap pour garder l'ancien", FAINT) }
            else if self.s.hotkey_taken { ("Déjà utilisé par une autre application : l'ancien raccourci reste", PINK) }
            else if blocks_typing(&self.s.settings) { ("Attention : cette touche ne s'écrira plus dans tes autres applis", AMBER) }
            else { ("Clique, puis appuie sur la touche ou la combinaison de ton choix", FAINT) };
        let w = pill_width(ui, &shown, false).max(120.);
        let mut clicked = false;
        setting(ui, "Raccourci", detail, color, w, |ui, a| clicked = pill(ui, "k", a, &shown, None, self.capture));
        if clicked {
            if self.capture { self.stop_capture() } else { self.capture = true; host::capture(true); self.ask(Ask::Capture(true)) }
        }
        let s = &mut self.s.settings;
        let mut changed = choice(ui, "Ouvrir la roue", "En touchant le centre", &mut s.open_behavior, ["Au clic", "Au survol"]);
        changed |= choice(ui, "Ouvrir une section", "", &mut s.section_behavior, ["Au clic", "Au survol"]);
        changed |= setting_toggle(ui, "Lancement rapide", "Appuie sur une section, glisse sur une carte, relâche", &mut s.hold_select);
        let mut startup = self.s.startup;
        let start = setting_toggle(ui, "Démarrer avec Windows", "", &mut startup);
        ui.space(8.);
        heading(ui, "Animation et transparence");
        for n in 0..4 { let a = row(ui, 54.); changed |= dial(ui, a, n, s) }
        if changed { self.settings_changed(ui.ctx.time) }
        if start { self.s.startup = startup; self.ask(Ask::Startup(startup)) }
    }
    fn hotkey(&mut self, ctx: &mut Context) {
        if !self.capture { return }
        if !ctx.input.focused && self.window.is_some() { return self.stop_capture() }
        let Some((code, m)) = host::pressed() else { return };
        // Une touche inconnue ou une touche de combinaison seule : on attend la suite.
        let Some(key) = key_name(code) else { return };
        let bare = !m[0] && !m[1] && !m[2] && !m[3];
        self.stop_capture();
        if key == "Escape" && bare { return }
        let s = &mut self.s.settings;
        (s.control, s.alt, s.shift, s.win, s.key) = (m[0], m[1], m[2], m[3], key);
        self.settings_until = 0.; // La réponse dit si Windows l'accepte.
        self.ask(Ask::Settings(self.s.settings.clone()));
    }
    fn reset_page(&mut self, ui: &mut Ui) {
        heading(ui, "Mise à jour");
        let (message, button) = self.s.update.clone();
        let w = button.as_ref().map_or(0., |b| pill_width(ui, b, false));
        let mut go = [false; 3];
        setting(ui, "OrbitWeave", &message, if self.s.newer { AMBER } else { FAINT }, w, |ui, a| if let Some(b) = &button { go[0] = pill(ui, "maj", a, b, None, self.s.newer) });
        ui.space(8.);
        heading(ui, "Sauvegarde");
        let w = pill_width(ui, "Exporter…", false).max(pill_width(ui, "Importer…", false));
        setting(ui, "Exporter", "Boutons, profil et réglages dans un seul fichier", FAINT, w, |ui, a| go[1] = pill(ui, "exporter", a, "Exporter…", None, false));
        setting(ui, "Importer", "Remplace l'existant, après une copie de sécurité", FAINT, w, |ui, a| go[2] = pill(ui, "importer", a, "Importer…", None, false));
        if go[0] { self.ask(Ask::Update) }
        if go[1] {
            let owner = self.window.as_deref().map_or(0, host::handle);
            self.background(move |s| if let Some(p) = host::save_as(owner, &bundle::file_name()) { let _ = s.send(News::File(Pick::Export, vec![p])); });
        }
        if go[2] { self.pick(Pick::Import, Want::Backup) }
        ui.space(8.);
        heading(ui, "Remettre à zéro");
        let mut go = [false; 2];
        for (n, (label, detail)) in [("Disposition", "Sections et cartes reprennent leur place d'origine ; tes boutons restent"), ("Tous les réglages", "Raccourci, animations et disposition d'origine ; tes boutons restent")].into_iter().enumerate() {
            let w = pill_width(ui, "Remettre", false);
            setting(ui, label, detail, FAINT, w, |ui, a| go[n] = pill(ui, ("remettre", n), a, "Remettre", None, false));
        }
        if go[0] { self.ask(Ask::ResetLayout); ui.ctx.toast(Some(Icon::Check), "Disposition remise") }
        if go[1] { self.sure(Confirm::Everything) }
    }
    fn sure(&mut self, c: Confirm) { (self.confirm, self.confirm_open) = (Some(c), true) }
    fn picture(&self, ui: &mut Ui, a: Rect, id: &str) -> bool {
        let Some(i) = self.pictures.get(id).and_then(|p| p.1) else { return false };
        ui.painter().image(a, 4., i, rect(0., 0., 1., 1.), Color::white(1.));
        true
    }
    fn users(&self, image: &str) -> Vec<String> { self.s.actions.iter().filter(|a| a.icon_file.as_deref().is_some_and(|f| icons::same_file(f, image))).map(|a| a.name.clone()).collect() }
    fn icons_page(&mut self, ui: &mut Ui) {
        para(ui, "Tes images, copiées dans les données d'OrbitWeave. Pour en mettre une sur un bouton : page Boutons, « Mes images ».", MUTED);
        let a = row(ui, CONTROL);
        let w = pill_width(ui, "Ajouter des images…", true);
        if pill(ui, "ajouter", sub(a, 0., 0., w, CONTROL), "Ajouter des images…", Some(Icon::Plus), true) { self.pick(Pick::Images, Want::Images) }
        ui.space(8.);
        if self.s.images.is_empty() { return empty(ui, Icon::Photo, "Aucune image pour l'instant", "PNG, JPG, ICO, BMP ou GIF") }
        let images = self.s.images.clone();
        let (per, t) = (3, (ui.available_width() - 24.) / 3.);
        let all = row(ui, images.len().div_ceil(per) as f32 * (t + 12.) - 12.);
        for (n, i) in images.iter().enumerate() {
            let b = sub(all, (n % per) as f32 * (t + 12.), (n / per) as f32 * (t + 12.), t, t);
            if !b.intersects(&ui.clip) { continue }
            surface(ui, b, RADIUS_CARD, 0.);
            self.picture(ui, Rect::from_center_size(b.center() - vec2(0., 12.), vec2(52., 52.)), i);
            let users = self.users(i).join(", ");
            center(ui, sub(b, 8., t - 32., t - 16., 20.), if users.is_empty() { "Pas encore utilisée" } else { &users }, TEXT_NOTE, Weight::Regular, if users.is_empty() { FAINT } else { MUTED });
            if icon(ui, ("supprimer", n), rect(b.right() - 36., b.top() + 6., 30., 30.), Icon::Trash, "Supprimer l'image", false).clicked { self.sure(Confirm::Image(i.clone(), users)) }
        }
    }
    fn profiles_page(&mut self, ui: &mut Ui) {
        para(ui, "Un profil garde la place et l'aspect de la roue. Tes boutons sont les mêmes dans tous les profils.", MUTED);
        ui.space(8.);
        ui.spacing = 2.;
        for (n, name) in self.s.profiles.clone().iter().enumerate() {
            let (on, origin) = (same(name, &self.s.profile), same(name, data::ORIGIN));
            let a = row(ui, 58.);
            let r = list_row(ui, ("profil", n), a, name, on);
            let w = a.width() - if origin { 66. } else { 146. };
            text(ui, sub(a, 14., 8., w, 24.), name, TEXT_NAME, Weight::Semibold, if on { ACCENT } else { WHITE });
            text(ui, sub(a, 14., 31., w, 18.), match (on, origin) { (true, true) => "Utilisé · copié si tu modifies la roue", (true, _) => "Utilisé", (_, true) => "Disposition d'origine", _ => "Clique pour l'utiliser" }, TEXT_NOTE, Weight::Regular, FAINT);
            let mut act = None;
            for (k, (i, label)) in [(Icon::Trash, "Supprimer"), (Icon::Pencil, "Renommer"), (Icon::Copy, "Copier")].into_iter().enumerate() {
                if origin && k < 2 { continue }
                if icon(ui, (label, n), rect(a.right() - 44. - 40. * k as f32, a.top() + 12., 34., 34.), i, &format!("{label} {name}"), false).clicked { act = Some(k) }
            }
            match act {
                Some(0) => self.sure(Confirm::Profile(name.clone())),
                Some(1) => (self.profile, self.profile_open) = (Some((name.clone(), name.clone())), true),
                Some(_) => self.ask(Ask::CopyProfile(name.clone())),
                None => if r.clicked && !on { self.ask(Ask::Profile(name.clone())) },
            }
        }
    }
    fn profile_dialog(&mut self, ctx: &mut Context) {
        let Some((old, mut new)) = self.profile.clone() else { return };
        let (mut open, mut go) = (self.profile_open, false);
        modal(ctx, Id::new("profil"), &mut open, 380., |ui| {
            let a = row(ui, 26.);
            text(ui, a, "Renommer le profil", TEXT_DIALOG, Weight::Semibold, WHITE);
            let a = row(ui, 60.);
            field(ui, a, "Nouveau nom", "", &mut new);
            ui.space(4.);
            let a = row(ui, DIALOG_CONTROL);
            let w = (a.width() - 10.) / 2.;
            if pill(ui, "non", sub(a, 0., 0., w, DIALOG_CONTROL), "Annuler", None, false) { self.profile_open = false }
            go = pill(ui, "oui", sub(a, w + 10., 0., w, DIALOG_CONTROL), "Renommer", None, true) || ui.ctx.input.take_key(Key::Enter);
        });
        self.profile_open &= open;
        self.profile = Some((old.clone(), new.clone()));
        if go && self.profile_open && !new.trim().is_empty() {
            self.profile_open = false;
            if new.trim() != old { self.ask(Ask::RenameProfile(old, new)) }
        }
    }
    /// Image du bouton, ou son symbole.
    fn face(&self, ui: &mut Ui, a: Rect, b: &Action) {
        ui.painter().fill(a, RADIUS_CHIP, Color::white(FILL_CHIP));
        if !self.picture(ui, a.shrink(a.width() * 0.16), &b.id) { symbol(ui, a, &b.icon, a.height() * 0.48, WHITE) }
    }
    fn buttons_page(&mut self, ui: &mut Ui) {
        let (a, mut back) = (row(ui, CONTROL), None);
        if self.form {
            let w = pill_width(ui, "Tous les boutons", true);
            if pill(ui, "retour", sub(a, 0., 0., w, CONTROL), "Tous les boutons", Some(Icon::ChevronLeft), false) { self.form = false; self.since = ui.ctx.time }
        } else { text(ui, a, "Choisis un bouton à modifier", TEXT_BODY, Weight::Regular, MUTED) }
        let mut x = a.right();
        for (label, on, what) in [("Rétablir", self.s.redo, Ask::Redo), ("Annuler", self.s.undo, Ask::Undo)] {
            if !on { continue }
            let w = pill_width(ui, label, false);
            x -= w;
            if pill(ui, label, rect(x, a.top(), w, CONTROL), label, None, false) { back = Some(what) }
            x -= GAP_PILLS;
        }
        if let Some(b) = back { self.ask(b) }
        ui.space(6.);
        if !self.form { self.list(ui) } else if self.button().is_some() { self.button_form(ui) } else { self.section_form(ui) }
    }
    fn list(&mut self, ui: &mut Ui) {
        ui.spacing = 2.;
        let open = self.section();
        let mut seen = HashSet::new();
        let sections: Vec<(String, String)> = self.s.actions.iter().filter(|a| seen.insert(a.group.trim().to_lowercase())).map(|a| (a.group.trim().to_string(), a.group_icon.clone())).collect();
        let (mut picked, mut form) = (None, false);
        for (name, face) in &sections {
            let here = open.as_deref().is_some_and(|o| same(o, name));
            let a = row(ui, 44.);
            let edit = icon(ui, ("fiche", name), rect(a.right() - 38., a.top() + 5., 34., 34.), Icon::Pencil, &format!("Modifier la section {name}"), false).clicked;
            let r = list_row(ui, ("section", name), sub(a, 0., 0., a.width() - 42., 44.), name, false);
            symbol(ui, sub(a, 6., 0., 32., 44.), face, 17., if here { ACCENT } else { MUTED });
            text(ui, sub(a, 44., 0., a.width() - 136., 44.), name, TEXT_LABEL, Weight::Semibold, WHITE);
            right(ui, sub(a, a.width() - 92., 0., 36., 44.), &members(&self.s.actions, name).len().to_string(), TEXT_DETAIL, Weight::Regular, FAINT);
            if r.clicked || edit { picked = Some(format!("wheel.section:{name}")); form = edit }
            if !here { continue }
            // Chaque sous-carte sous sa carte.
            let list = members(&self.s.actions, name);
            for b in &list {
                let deep = data::depth(&self.s.actions, &b.id) as f32 * 16.;
                let a = row(ui, 40.);
                let on = self.button().is_some_and(|c| c.id == b.id);
                let r = list_row(ui, ("bouton", &b.id), a, &b.name, on);
                self.face(ui, sub(a, 18. + deep, 6., 28., 28.), b);
                text(ui, sub(a, 56. + deep, 0., a.width() - 64. - deep, 40.), &b.name, TEXT_BODY, Weight::Medium, if on { ACCENT } else { WHITE });
                if r.clicked { picked = Some(format!("wheel.card:{}", b.id)); form = true }
            }
        }
        if let Some(p) = picked { self.select(p); self.form = form; if form { self.since = ui.ctx.time } }
        ui.space(8.);
        let a = row(ui, CONTROL);
        if sections.len() < MAX_SECTIONS && pill(ui, "nouvelle", a, "Ajouter une section", Some(Icon::Plus), false) { self.ask(Ask::NewSection) }
    }
    /// Champ dont le texte vient de la roue, sauf pendant qu'on y écrit. Rend le nouveau texte et si on y est encore.
    fn text_field(&mut self, ui: &mut Ui, key: &str, label: &str, current: &str) -> (Option<String>, bool) {
        let a = row(ui, 60.);
        text(ui, sub(a, 0., 0., a.width(), 20.), label, TEXT_FIELD_LABEL, Weight::Medium, MUTED);
        let mut v = self.drafts.remove(key).unwrap_or_else(|| current.into());
        let r = ui.in_rect((key, "champ"), sub(a, 0., 24., a.width(), CONTROL), |ui| { let r = ui.add(TextEdit::new(&mut v).width(a.width())); ui.ctx.access_label(r.id, label); r });
        let changed = r.changed.then(|| v.clone());
        if r.focused { self.drafts.insert(key.into(), v); }
        (changed, r.focused)
    }
    fn section_form(&mut self, ui: &mut Ui) {
        let Some(name) = self.section() else { return };
        let icon = members(&self.s.actions, &name).first().map(|a| a.group_icon.clone()).unwrap_or_default();
        heading(ui, "Section");
        let (changed, focused) = self.text_field(ui, &format!("section:{name}"), "Nom", &name);
        if let Some(n) = changed { self.rename = Some((name.clone(), n)) }
        if focused && !ui.ctx.input.take_key(Key::Enter) { self.typing = true }
        let a = row(ui, 20.);
        text(ui, a, "Symbole", TEXT_FIELD_LABEL, Weight::Medium, MUTED);
        if let Some(s) = symbols(ui, &icon) { self.ask(Ask::Op(Op::SectionIcon(name.clone(), s.into()), None)) }
        ui.space(8.);
        match pills(ui, &[("Ajouter un bouton", Some(Icon::Plus), true), ("Bouton connu", Some(Icon::Search), false), ("Supprimer la section", Some(Icon::Trash), false)]) {
            Some(0) => self.ask(Ask::Op(Op::New { section: name, parent: None }, None)),
            Some(1) => self.open_known(Goal::Button(name)),
            Some(_) => self.ask(Ask::Op(Op::DeleteSection(name), None)),
            None => {}
        }
    }
    fn button_form(&mut self, ui: &mut Ui) {
        let Some(b) = self.button().cloned() else { return };
        let id = b.id.clone();
        heading(ui, "Bouton");
        if let (Some(n), _) = self.text_field(ui, &format!("nom:{id}"), "Nom", &b.name) { self.ask(Ask::Op(Op::Name(id.clone(), n), Some(format!("nom:{id}")))) }
        let a = row(ui, 20.);
        text(ui, a, "Icône", TEXT_FIELD_LABEL, Weight::Medium, MUTED);
        let file = b.icon_file.clone().filter(|f| !f.trim().is_empty());
        let mut choices = vec![("Automatique", None, !b.use_symbol && file.is_none()), ("Symbole", None, b.use_symbol), ("Image ou fichier…", None, file.is_some())];
        if !self.s.images.is_empty() { choices.push(("Mes images", None, false)) }
        let toggle = |g: Grid, to: Grid| if g == to { Grid::Closed } else { to };
        match pills(ui, &choices) {
            Some(0) => { self.grid = Grid::Closed; self.ask(Ask::Op(Op::Face(id.clone(), Face::Auto), None)) }
            Some(1) => self.grid = toggle(self.grid, Grid::Symbols),
            Some(2) => { self.grid = Grid::Closed; self.pick(Pick::Face(id.clone()), Want::File) }
            Some(_) => self.grid = toggle(self.grid, Grid::Images),
            None => {}
        }
        if self.grid == Grid::Symbols && let Some(s) = symbols(ui, if b.use_symbol { &b.icon } else { "" }) { self.ask(Ask::Op(Op::Face(id.clone(), Face::Symbol(s.into())), None)) }
        if self.grid == Grid::Images {
            let images = self.s.images.clone();
            let per = ((ui.available_width() + 8.) / 56.).floor().max(1.) as usize;
            let a = row(ui, images.len().div_ceil(per) as f32 * 56. - 8.);
            for (n, i) in images.iter().enumerate() {
                let c = sub(a, (n % per) as f32 * 56., (n / per) as f32 * 56., 48., 48.);
                let (r, h) = hit(ui, ("image", n), c, &format!("Image {}", n + 1), RADIUS_CHIP);
                let on = file.as_deref().is_some_and(|f| icons::same_file(f, i));
                ui.painter().fill(c, RADIUS_CHIP, if on { ACCENT.fade(0.30) } else { Color::white(0.06 + 0.08 * h) });
                self.picture(ui, c.shrink(8.), i);
                if r.clicked { self.ask(Ask::Op(Op::Face(id.clone(), Face::File(i.clone())), None)) }
            }
        }
        ui.space(8.);
        heading(ui, "Au clic");
        if b.steps.is_empty() { para(ui, "Rien pour l'instant : ce bouton ouvre seulement ses sous-cartes.", MUTED) }
        let old: Vec<(usize, String)> = b.steps.iter().enumerate().map(|(n, s)| (n, match s { Step::Open { id, .. } | Step::Script { id, .. } | Step::Wait { id, .. } => id.clone() })).collect();
        let (mut order, mut act) = (old.clone(), None);
        let moved = ui.reorder(("etapes", &id), &mut order, |ui, (n, _)| {
            let (s, a) = (&b.steps[*n], row(ui, 50.));
            ui.painter().fill(a, RADIUS_ROW, Color::white(FILL_ROW));
            let name = describe(s);
            text(ui, sub(a, 16., 0., a.width() - 176., 50.), &name, TEXT_LABEL, Weight::Medium, if s.enabled() { WHITE } else { FAINT });
            let mut on = s.enabled();
            ui.in_rect(("actif", n), rect(a.right() - 150., a.center().y - 13.5, 60., 27.), |ui| {
                let r = ui.add(Toggle::new(&mut on).tint(ACCENT.lerp(GLOW, 0.55)));
                ui.ctx.access_label(r.id, format!("Activer {name}"));
                if r.changed {
                    let mut s = s.clone();
                    match &mut s { Step::Open { enabled, .. } | Step::Script { enabled, .. } | Step::Wait { enabled, .. } => *enabled = on }
                    act = Some((*n, Some(s)));
                }
            });
            if icon(ui, ("modifier", n), rect(a.right() - 80., a.top() + 8., 34., 34.), Icon::Pencil, "Modifier l'étape", false).clicked { act = Some((usize::MAX - n, None)) }
            if icon(ui, ("retirer", n), rect(a.right() - 42., a.top() + 8., 34., 34.), Icon::Close, "Retirer l'étape", false).clicked { act = Some((*n, None)) }
        });
        if moved && let Some((from, to)) = travel(&old, &order) { self.ask(Ask::Op(Op::MoveStep(id.clone(), from, to), None)) }
        match act {
            Some((n, Some(s))) => self.ask(Ask::Op(Op::SetStep(id.clone(), n, s), None)),
            Some((n, None)) if n < b.steps.len() => self.ask(Ask::Op(Op::RemoveStep(id.clone(), n), None)),
            Some((n, None)) => { let n = usize::MAX - n; self.open_step(&id, Some(n), b.steps[n].clone()) }
            None => {}
        }
        let a = row(ui, 20.);
        text(ui, a, "Ajouter", TEXT_FIELD_LABEL, Weight::Medium, MUTED);
        match pills(ui, &[("Appli installée", None, false), ("Fichier", None, false), ("Dossier", None, false), ("Site web", None, false), ("Attendre", None, false), ("Script", None, false)]) {
            Some(0) => self.open_known(Goal::Step(id.clone())),
            Some(n @ 1..=2) => self.pick(Pick::Step(id.clone()), if n == 2 { Want::Folder } else { Want::File }),
            Some(3) => self.open_step(&id, None, Step::open("https://")),
            Some(4) => self.open_step(&id, None, Step::Wait { seconds: 1., id: new_id(), enabled: true, extra: Default::default() }),
            Some(_) => self.open_step(&id, None, Step::Script { source: Source::Fichier, path: String::new(), code: String::new(), shell: Shell::Auto, hidden: false, admin: false, wait_for_exit: false, id: new_id(), enabled: true, extra: Default::default() }),
            None => {}
        }
        ui.space(12.);
        match pills(ui, &[("Tester", Some(Icon::Play), true), ("Dupliquer", Some(Icon::Copy), false), ("Sous-carte", Some(Icon::Plus), false), ("Supprimer", Some(Icon::Trash), false)]) {
            Some(0) => self.ask(Ask::Test(id)),
            Some(1) => self.ask(Ask::Op(Op::Duplicate(id), None)),
            Some(2) => self.ask(Ask::Op(Op::New { section: b.group.clone(), parent: Some(id) }, None)),
            Some(_) => self.ask(Ask::Op(Op::Delete(id), None)),
            None => {}
        }
    }

    // ----------------------------------------------------------------- dialogues

    fn dialogs(&mut self, ctx: &mut Context) {
        let mut open = self.step_open;
        if let Some((id, at, mut s)) = self.step.clone() {
            let (mut save, mut browse) = (false, None);
            modal(ctx, Id::new("etape"), &mut open, 396., |ui| {
                let a = row(ui, 26.);
                text(ui, a, match (&s, at) { (_, Some(_)) => "Modifier l'étape", (Step::Wait { .. }, _) => "Attendre", (Step::Script { .. }, _) => "Ajouter un script", _ => "Ouvrir un site web" }, TEXT_DIALOG, Weight::Semibold, WHITE);
                match &mut s {
                    Step::Open { target, arguments, reuse_existing, .. } => {
                        let a = row(ui, 60.);
                        field(ui, a, if at.is_some() { "Adresse, fichier ou appli" } else { "Adresse" }, "https://", target);
                        if at.is_some() {
                            match pills(ui, &[("Fichier…", Some(Icon::Folder), false), ("Dossier…", Some(Icon::Folder), false)]) { Some(n) => browse = Some(n == 1), None => {} }
                            let a = row(ui, 60.);
                            field(ui, a, "Options de lancement", "", arguments);
                            setting_toggle(ui, "Réutiliser la fenêtre ouverte", "", reuse_existing);
                        }
                    }
                    Step::Wait { seconds, .. } => {
                        let a = row(ui, 60.);
                        if field(ui, a, "Durée en secondes", "1", &mut self.seconds) && let Ok(v) = self.seconds.trim().replace(',', ".").parse::<f64>() && v.is_finite() { *seconds = v.clamp(0.1, 3600.) }
                    }
                    Step::Script { source, path, code, shell, hidden, admin, wait_for_exit, .. } => {
                        if let Some(n) = pills(ui, &[("Fichier", None, *source == Source::Fichier), ("Commande", None, *source == Source::Commande)]) { *source = if n == 0 { Source::Fichier } else { Source::Commande } }
                        if *source == Source::Fichier {
                            let a = row(ui, 60.);
                            field(ui, sub(a, 0., 0., a.width() - 112., 60.), "Fichier du script", "", path);
                            if pill(ui, "choisir", rect(a.right() - 104., a.top() + 24., 104., CONTROL), "Choisir…", None, false) { browse = Some(false) }
                        } else {
                            let a = row(ui, 20.);
                            text(ui, a, "Commande", TEXT_FIELD_LABEL, Weight::Medium, MUTED);
                            let r = ui.add(TextEdit::new(code).rows(4).width(a.width()));
                            ui.ctx.access_label(r.id, "Commande");
                        }
                        if let Some(n) = pills(ui, &[("Automatique", None, *shell == Shell::Auto), ("PowerShell", None, *shell == Shell::PowerShell), ("Cmd", None, *shell == Shell::Cmd)]) { *shell = [Shell::Auto, Shell::PowerShell, Shell::Cmd][n] }
                        setting_toggle(ui, "Fenêtre cachée", "", hidden);
                        setting_toggle(ui, "En administrateur", "", admin);
                        setting_toggle(ui, "Attendre la fin", "", wait_for_exit);
                    }
                }
                ui.space(4.);
                let a = row(ui, DIALOG_CONTROL);
                let w = (a.width() - 10.) / 2.;
                if pill(ui, "annuler", sub(a, 0., 0., w, DIALOG_CONTROL), "Annuler", None, false) { self.step_open = false }
                save = pill(ui, "ok", sub(a, w + 10., 0., w, DIALOG_CONTROL), if at.is_some() { "Enregistrer" } else { "Ajouter" }, None, true);
            });
            self.step_open &= open;
            self.step = Some((id.clone(), at, s.clone()));
            if let Some(folder) = browse { self.pick(Pick::Dialog, if folder { Want::Folder } else { Want::File }) }
            if save && self.step_open {
                self.step_open = false;
                self.ask(Ask::Op(match at { Some(n) => Op::SetStep(id, n, s), None => Op::AddStep(id, s, None) }, None));
            }
        }
        self.known_dialog(ctx);
        self.profile_dialog(ctx);
        let Some(c) = self.confirm.clone() else { return };
        let (head, body, button) = match &c {
            Confirm::Everything => ("Tout remettre à zéro ?".to_string(), "Ton raccourci, tes animations et ta disposition seront remplacés. Tes boutons restent.".to_string(), "Oui, tout remettre"),
            Confirm::Import(_) => ("Importer ces données ?".into(), "Tes boutons, ton profil et tes réglages seront remplacés. Une copie de l'existant est faite avant, dans le dossier Sauvegardes.".into(), "Oui, importer"),
            Confirm::Profile(n) => (format!("Supprimer « {n} » ?"), "Ce profil sera effacé pour de bon. Tes boutons restent.".into(), "Oui, supprimer"),
            Confirm::Image(_, u) => ("Supprimer cette image ?".into(), if u.is_empty() { "Elle sera effacée pour de bon.".into() } else { format!("Elle sera effacée pour de bon. Reprendront leur icône automatique : {u}.") }, "Oui, supprimer"),
        };
        let (mut open, mut yes) = (self.confirm_open, false);
        modal(ctx, Id::new("tout"), &mut open, 380., |ui| {
            let a = row(ui, 26.);
            text(ui, a, &head, TEXT_DIALOG, Weight::Semibold, WHITE);
            para(ui, &body, MUTED);
            ui.space(4.);
            let a = row(ui, DIALOG_CONTROL);
            let w = (a.width() - 10.) / 2.;
            if pill(ui, "non", sub(a, 0., 0., w, DIALOG_CONTROL), "Annuler", None, false) { self.confirm_open = false }
            yes = danger(ui, "oui", sub(a, w + 10., 0., w, DIALOG_CONTROL), button);
        });
        self.confirm_open &= open;
        if yes && self.confirm_open {
            self.confirm_open = false;
            self.settings_until = 0.;
            self.ask(match c { Confirm::Everything => Ask::ResetAll, Confirm::Import(p) => Ask::Import(p), Confirm::Profile(n) => Ask::DeleteProfile(n), Confirm::Image(i, _) => Ask::DeleteImage(i) });
        }
    }
    fn known_dialog(&mut self, ctx: &mut Context) {
        let Some(goal) = self.known.clone() else { return };
        let wanted = self.search.trim().to_lowercase();
        let of = |kind: &'static str, l: Vec<Known>| l.into_iter().map(move |k| (kind, k)).collect::<Vec<_>>();
        let mut items = vec![];
        if matches!(goal, Goal::Button(_)) { items.extend(of("D'origine", catalog::originals())); items.extend(of("Windows", catalog::tools())) }
        items.extend(of("Appli", self.apps.clone().unwrap_or_default()));
        items.retain(|(_, k)| k.name.to_lowercase().contains(&wanted));
        let (mut open, mut picked) = (self.known_open, None);
        modal(ctx, Id::new("connus"), &mut open, 396., |ui| {
            let a = row(ui, 30.);
            text(ui, a, if matches!(goal, Goal::Button(_)) { "Ajouter un bouton connu" } else { "Choisir une appli" }, TEXT_DIALOG, Weight::Semibold, WHITE);
            if icon(ui, "fermer", rect(a.right() - 32., a.top() - 2., 34., 34.), Icon::Close, "Fermer", false).clicked { self.known_open = false }
            let w = ui.available_width();
            let r = ui.add(TextEdit::new(&mut self.search).hint("Rechercher").icon(Icon::Search).width(w));
            ui.ctx.access_label(r.id, "Rechercher");
            let height = (ui.ctx.screen.height() - 220.).clamp(180., 380.);
            if items.is_empty() {
                let wait = self.apps.is_none();
                return empty(ui, Icon::Search, if wait { "Recherche des applis…" } else { "Aucun résultat" }, if wait { "" } else { "Essaie un autre nom" });
            }
            ScrollArea::new().id("connus").height(height).fade(8., 16.).show_rows(ui, 46., items.len(), |ui, range| {
                ui.spacing = 0.;
                for n in range {
                    let (kind, k) = &items[n];
                    let a = row(ui, 46.);
                    let r = list_row(ui, ("connu", n), a.shrink2(vec2(0., 1.)), &k.name, false);
                    let there = matches!(&goal, Goal::Button(s) if catalog::is_in(&self.s.actions, s, &k.target));
                    symbol(ui, sub(a, 6., 0., 34., 46.), &k.icon, 17., MUTED);
                    text(ui, sub(a, 48., 0., a.width() - 140., 46.), &k.name, TEXT_BODY, Weight::Medium, WHITE);
                    right(ui, sub(a, a.width() - 92., 0., 78., 46.), if there { "Déjà là" } else { kind }, TEXT_NOTE, Weight::Regular, if there { ACCENT } else { FAINT });
                    if r.clicked { picked = Some(k.clone()) }
                }
            });
        });
        self.known_open &= open;
        let Some(k) = picked.filter(|_| self.known_open) else { return };
        self.known_open = false;
        self.ask(Ask::Op(match goal { Goal::Button(section) => Op::Known { section, name: k.name, icon: k.icon, target: k.target }, Goal::Step(id) => Op::AddStep(id, Step::open(&k.target), Some(k.name)) }, None));
    }
    /// Le nom d'une section part quand on quitte son champ : à chaque lettre, deux sections pourraient se confondre.
    fn finish_rename(&mut self) {
        if let Some((old, new)) = self.rename.take() && old != new.trim() { self.ask(Ask::Op(Op::RenameSection(old, new), None)) }
    }
    fn flush(&mut self) {
        if self.window.is_none() { return }
        let mut o = std::io::stdout().lock();
        for a in self.out.drain(..) { if let Ok(l) = serde_json::to_string(&a) { let _ = writeln!(o, "{l}"); } }
        let _ = o.flush();
    }
}
/// Étape déplacée : ancien et nouveau rang.
fn travel<T: PartialEq>(old: &[T], new: &[T]) -> Option<(usize, usize)> {
    let i = (0..old.len()).find(|i| old[*i] != new[*i])?;
    let to = new.iter().position(|x| *x == old[i])?;
    let from = old.iter().position(|x| *x == new[i])?;
    Some(if to > i && old.get(i + 1) == Some(&new[i]) { (i, to) } else { (from, i) })
}

impl rust_glass::App for App {
    fn decorations(&self) -> bool { false }
    fn host_window(&mut self, w: Arc<Host>) {
        let h = host::prepare(&w, self.small);
        self.window = Some(w);
        self.ask(Ask::Hello(h));
        self.flush();
    }
    fn setup(&mut self, ctx: &mut Context) {
        self.glow = Some(setup(ctx));
        // Police « à chasse fixe » du moteur, inutilisée ailleurs : elle sert aux symboles.
        ctx.text.mono = "Segoe UI Symbol".into();
        self.waker = ctx.waker();
        host::set_waker(ctx.waker());
        if let Some(w) = ctx.waker() { let _ = WAKER.set(w); }
    }
    fn close_requested(&mut self, _: &mut Context) -> bool { self.stop_capture(); self.finish_rename(); self.flush(); true }
    fn update(&mut self, ctx: &mut Context, _: &FrameInfo) {
        self.news(ctx);
        self.hotkey(ctx);
        orbit::backdrop(ctx, self.glow.unwrap(), !self.small);
        self.typing = false;
        let s = ctx.screen;
        if self.small {
            region(ctx, "petit", s.shrink2(vec2(20., 18.)), |ui| self.panel(ui));
            return self.flush();
        }
        let (since, born) = (self.since, *self.born.get_or_insert(ctx.time));
        match self.page {
            0 => page(ctx, "roue", since, |ui| self.wheel_page(ui)),
            1 => page(ctx, ("boutons", self.form), since, |ui| self.buttons_page(ui)),
            2 => page(ctx, "icones", since, |ui| self.icons_page(ui)),
            3 => page(ctx, "profils", since, |ui| self.profiles_page(ui)),
            _ => page(ctx, "reglages", since, |ui| self.reset_page(ui)),
        }
        if !self.typing { self.finish_rename() }
        let (to, close) = orbit::orbit(ctx, &[(Icon::Grid, "Roue", false), (Icon::Pencil, "Boutons", false), (Icon::Photo, "Icônes", false), (Icon::Layers, "Profils", false), (Icon::Gear, "Réglages", self.s.newer)], self.page, born);
        if let Some(n) = to { if n == 1 && self.page == 1 { self.form = false } self.go(ctx, n) }
        if close { ctx.host_commands.push(HostCommand::Close) }
        self.dialogs(ctx);
        self.flush();
    }
}
static WAKER: std::sync::OnceLock<Waker> = std::sync::OnceLock::new();

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let small = args.iter().any(|a| a == "--petite");
    let dir = args.iter().position(|a| a == "--dossier").and_then(|i| args.get(i + 1)).map(PathBuf::from).unwrap_or_default();
    icons::set_cache(&dir);
    let app = App::new(small, dir);
    let send = app.send.clone();
    std::thread::spawn(move || {
        for l in std::io::stdin().lock().lines().map_while(Result::ok) {
            if let Ok(s) = serde_json::from_str(&l) { let _ = send.send(News::State(Box::new(s))); if let Some(w) = WAKER.get() { w.wake() } }
        }
        // La roue est partie ou ouvre une autre fenêtre.
        std::process::exit(0);
    });
    let (size, min_size) = if small { ((380., 348.), (380., 348.)) } else { ((orbit::WIDTH, 800.), (orbit::WIDTH, 480.)) };
    if rust_glass::run(Options { title: "Réglages d'OrbitWeave".into(), size, min_size, ..Default::default() }, app).is_err() { std::process::exit(1) }
}

#[cfg(test)]
mod tests;
