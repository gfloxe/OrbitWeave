//! Ce que se disent la roue et les réglages : une ligne de JSON par message.
use crate::data::{Action, Settings};
use crate::edit::Op;
use serde::{Deserialize, Serialize};

/// Réglages → roue.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Ask {
    /// La fenêtre est prête (son identifiant Windows).
    Hello(isize),
    Settings(Settings),
    Op(Op, Option<String>),
    /// Section ou bouton choisi dans la liste.
    Select(String),
    NewSection,
    Test(String),
    Undo, Redo,
    Modify(bool),
    OpenWheel,
    /// Petite fenêtre → grande fenêtre.
    More,
    /// Le raccourci est rendu à Windows pendant qu'on en choisit un autre.
    Capture(bool),
    ResetLayout, ResetAll,
    /// Images à copier dans les données, puis celle à supprimer pour de bon.
    AddImages(Vec<String>), DeleteImage(String),
    Startup(bool),
    /// Vérifie, ou installe la version trouvée.
    Update,
    Export(String), Import(String),
    /// Profil à utiliser, à copier, à renommer, à supprimer.
    Profile(String), CopyProfile(String), RenameProfile(String, String), DeleteProfile(String),
}
/// Roue → réglages : tout l'état, à chaque changement.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub settings: Settings,
    pub actions: Vec<Action>,
    pub profile: String,
    /// Tous les profils, « Origine » en premier.
    pub profiles: Vec<String>,
    pub images: Vec<String>,
    /// Lancée avec Windows.
    pub startup: bool,
    /// Phrase et bouton de mise à jour, et si une version attend.
    pub update: (String, Option<String>),
    pub newer: bool,
    /// Dernière demande réussie, à annoncer.
    pub done: Option<String>,
    pub undo: bool,
    pub redo: bool,
    pub editing: bool,
    /// `wheel.card:…` ou `wheel.section:…`
    pub selected: Option<String>,
    /// Page à montrer tout de suite.
    pub page: Option<Page>,
    /// Dernière demande refusée.
    pub error: Option<String>,
    /// Raccourci refusé par Windows.
    pub hotkey_taken: bool,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum Page { Wheel, Buttons, Known }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn messages_fit_on_one_line_and_come_back() {
        let a = Ask::Op(Op::Name("x".into(), "deux\nlignes".into()), Some("n1".into()));
        let s = serde_json::to_string(&a).unwrap();
        assert!(!s.contains('\n') && serde_json::from_str::<Ask>(&s).unwrap() == a);
        let st = State { actions: crate::data::default_actions(), page: Some(Page::Known), ..Default::default() };
        assert_eq!(serde_json::from_str::<State>(&serde_json::to_string(&st).unwrap()).unwrap(), st);
    }
}
