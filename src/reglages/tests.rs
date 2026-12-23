use super::*;
use rust_glass::{App as _, headless::Headless, input::Event};

struct Bench { x: Headless, a: App }
impl Bench {
    fn new(small: bool, w: u32, h: u32, scale: f32) -> Bench {
        let mut x = Headless::new(w, h, scale).unwrap();
        x.ctx.set_accessibility(true);
        // Dossier de vraies données de test s'il est donné, sinon les boutons d'origine.
        let dir = std::env::var("ORBIT_DONNEES").map(PathBuf::from).unwrap_or_default();
        let mut a = App::new(small, dir.clone());
        a.setup(&mut x.ctx);
        let actions = if dir.as_os_str().is_empty() { data::default_actions() } else { data::load_actions(&dir) };
        let _ = a.send.send(News::State(Box::new(State { settings: if dir.as_os_str().is_empty() { Settings::default() } else { Settings::load(&dir) }, actions, undo: true, newer: true, update: ("Version 2.0.0 · la version 2.1.0 est disponible".into(), Some("Mettre à jour".into())), profile: "Mon interface".into(), profiles: vec![data::ORIGIN.into(), "Mon interface".into(), "Jeux".into()], images: icons::library(&dir), ..Default::default() })));
        let mut b = Bench { x, a };
        b.wait();
        b
    }
    fn wait(&mut self) { self.x.settle(&mut self.a, 1.5) }
    fn find(&self, label: &str) -> Vec2 { self.x.ctx.access_nodes().iter().find(|n| n.label == label).unwrap_or_else(|| panic!("{label} absent")).rect.center() }
    fn click(&mut self, label: &str) -> Vec<Ask> {
        let p = self.find(label);
        self.a.out.clear();
        for e in [Event::PointerMoved(p), Event::PointerDown, Event::PointerUp] { self.x.step(&mut self.a, 1. / 60., &[e]) }
        self.wait();
        std::mem::take(&mut self.a.out)
    }
    fn save(&mut self, name: &str) {
        let Ok(d) = std::env::var("ORBIT_IMAGES") else { return };
        // Les icônes arrivent d'un autre fil.
        for _ in 0..15 { std::thread::sleep(std::time::Duration::from_millis(100)); self.x.step(&mut self.a, 0.02, &[]) }
        self.wait();
        let s = self.x.ctx.screen;
        let k = (self.x.pixels().len() as f32 / 4. / s.width() / s.height()).sqrt();
        let (w, h) = ((s.width() * k).round() as u32, (s.height() * k).round() as u32);
        let mut o = [w.to_le_bytes(), h.to_le_bytes()].concat();
        o.extend(self.x.pixels());
        std::fs::write(PathBuf::from(d).join(format!("{name}.rgba")), o).unwrap();
    }
}
#[test]
fn small_window_asks_the_wheel() {
    let mut b = Bench::new(true, 380, 348, 1.);
    b.save("petite");
    assert_eq!(b.click("Plus de réglages · mise à jour"), [Ask::More]);
    assert_eq!(b.click("Modifier la roue"), [Ask::Modify(true)]);
}
#[test]
fn big_window_changes_settings_and_buttons() {
    let mut b = Bench::new(false, 440, 1040, 1.);
    b.save("roue");
    let asked = b.click("Lancement rapide");
    assert!(matches!(&asked[..], [Ask::Settings(s)] if !s.hold_select), "{asked:?}");
    assert_eq!(b.click("Boutons"), []);
    let first = b.a.s.actions[0].clone();
    let asked = b.click(&first.name);
    assert_eq!(asked, [Ask::Select(format!("wheel.card:{}", first.id))]);
    b.save("bouton");
    b.click("Site web");
    b.save("etape");
    let asked = b.click("Ajouter");
    assert!(matches!(&asked[..], [Ask::Op(Op::AddStep(i, Step::Open { target, .. }, None), None)] if *i == first.id && target == "https://"), "{asked:?}");
    b.click("Tous les boutons");
    b.save("liste");
    b.click(&format!("Modifier la section {}", first.group.trim()));
    b.save("section");
    b.click("Bouton connu");
    b.save("connus");
    b.click("Fermer");
    b.click("Réglages");
    b.save("reglages");
    assert_eq!(b.click("Mettre à jour"), [Ask::Update]);
    b.click("Remettre");
    b.click("Roue");
    assert_eq!(b.click("Démarrer avec Windows"), [Ask::Startup(true)]);
}
#[test]
fn a_section_name_is_sent_once_when_leaving_the_field() {
    let mut b = Bench::new(false, 440, 1040, 1.);
    b.click("Boutons");
    let group = b.a.s.actions[0].group.trim().to_string();
    b.click(&format!("Modifier la section {group}"));
    assert_eq!(b.click("Nom"), []);
    b.x.step(&mut b.a, 0.02, &[Event::Text("AB".into())]);
    b.wait();
    assert_eq!(b.a.out, []);
    let asked = b.click("Réglages");
    assert!(matches!(&asked[..], [Ask::Op(Op::RenameSection(_, n), None)] if n.contains("AB")), "{asked:?}");
}
#[test]
fn narrow_and_scaled_windows() {
    for (name, w, h, k) in [("basse", 440, 640, 1.), ("150", 660, 1560, 1.5)] {
        let mut b = Bench::new(false, w, h, k);
        b.save(&format!("roue-{name}"));
        b.click("Boutons");
        let n = b.a.s.actions[0].name.clone();
        b.click(&n);
        b.save(&format!("bouton-{name}"));
    }
}
#[test]
fn profiles_and_images() {
    let mut b = Bench::new(false, 440, 1040, 1.);
    b.click("Profils");
    b.save("profils");
    assert_eq!(b.click("Jeux"), [Ask::Profile("Jeux".into())]);
    assert_eq!(b.click("Copier Origine"), [Ask::CopyProfile("Origine".into())]);
    b.click("Renommer Jeux");
    b.save("renommer");
    b.click("Nouveau nom");
    b.x.step(&mut b.a, 0.02, &[Event::Text("2".into())]);
    let asked = b.click("Renommer");
    assert!(matches!(&asked[..], [Ask::RenameProfile(o, n)] if o == "Jeux" && n.contains('2')), "{asked:?}");
    assert_eq!(b.click("Supprimer Jeux"), []);
    b.save("supprimer");
    assert_eq!(b.click("Oui, supprimer"), [Ask::DeleteProfile("Jeux".into())]);
    b.click("Icônes");
    b.save("icones");
}
#[test]
fn moved_steps_keep_their_ranks() {
    assert_eq!(travel(&[1, 2, 3], &[2, 3, 1]), Some((0, 2)));
    assert_eq!(travel(&[1, 2, 3], &[3, 1, 2]), Some((2, 0)));
    assert_eq!(travel(&[1, 2], &[1, 2]), None);
}
