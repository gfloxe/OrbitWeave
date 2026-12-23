//! Fichiers, applis ou liens glissés sur la roue : lecture de ce qui arrive, zones de dépôt.
use crate::data::Pt;
use crate::layout::R;
use crate::modify::Mark;
use crate::wheel::{Elt, Kind, Wheel};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use windows::Win32::Foundation::*;
use windows::Win32::System::{Com::*, DataExchange::RegisterClipboardFormatW, Memory::*, Ole::*, SystemServices::MODIFIERKEYS_FLAGS};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::*;

/// Un glisser utilisable est au-dessus de la roue.
pub static OVER: AtomicBool = AtomicBool::new(false);
/// Il peut être lâché là où il est.
pub static ACCEPTED: AtomicBool = AtomicBool::new(false);
pub enum Drag { Over(i32, i32), Leave, Drop(i32, i32, Vec<String>) }

#[implement(IDropTarget)]
pub struct Target(pub fn(Drag));
fn effect() -> DROPEFFECT { if OVER.load(SeqCst) && ACCEPTED.load(SeqCst) { DROPEFFECT_COPY } else { DROPEFFECT_NONE } }
impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        ACCEPTED.store(false, SeqCst);
        OVER.store(data.as_ref().is_some_and(|d| !items(d).is_empty()), SeqCst);
        if OVER.load(SeqCst) { (self.0)(Drag::Over(p.x, p.y)) }
        unsafe { *out = effect() }
        Ok(())
    }
    fn DragOver(&self, _: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        if OVER.load(SeqCst) { (self.0)(Drag::Over(p.x, p.y)) }
        unsafe { *out = effect() }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> { OVER.store(false, SeqCst); (self.0)(Drag::Leave); Ok(()) }
    fn Drop(&self, data: Ref<IDataObject>, _: MODIFIERKEYS_FLAGS, p: &POINTL, out: *mut DROPEFFECT) -> Result<()> {
        unsafe { *out = effect() }
        OVER.store(false, SeqCst);
        (self.0)(Drag::Drop(p.x, p.y, data.as_ref().map(items).unwrap_or_default()));
        Ok(())
    }
}
/// Chemins de fichiers, sinon la première ligne si c'est une adresse web.
fn items(d: &IDataObject) -> Vec<String> {
    unsafe {
        let read = |format: u16| {
            let f = FORMATETC { cfFormat: format, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            d.GetData(&f).ok()
        };
        if let Some(mut m) = read(CF_HDROP.0) {
            let h = HDROP(m.u.hGlobal.0);
            let out: Vec<String> = (0..DragQueryFileW(h, u32::MAX, None)).map(|i| {
                let mut b = vec![0u16; DragQueryFileW(h, i, None) as usize + 1];
                let n = DragQueryFileW(h, i, Some(&mut b)) as usize;
                String::from_utf16_lossy(&b[..n])
            }).filter(|s| !s.is_empty()).collect();
            ReleaseStgMedium(&mut m);
            // Une liste vide peut accompagner un lien.
            if !out.is_empty() { return out }
        }
        for format in [RegisterClipboardFormatW(w!("UniformResourceLocatorW")) as u16, CF_UNICODETEXT.0] {
            let Some(mut m) = read(format) else { continue };
            let p = GlobalLock(m.u.hGlobal) as *const u16;
            let text = if p.is_null() { String::new() } else { String::from_utf16_lossy(std::slice::from_raw_parts(p, GlobalSize(m.u.hGlobal) / 2)) };
            let _ = GlobalUnlock(m.u.hGlobal);
            ReleaseStgMedium(&mut m);
            let line = text.split(['\0', '\n', '\r']).next().unwrap_or("").trim();
            if is_link(line) { return vec![line.into()] }
        }
        vec![]
    }
}
pub fn is_link(s: &str) -> bool {
    let low = s.to_lowercase();
    low.strip_prefix("https://").or(low.strip_prefix("http://")).is_some_and(|r| !r.is_empty() && !r.starts_with('/') && !r.contains(char::is_whitespace))
}

#[derive(Clone, Debug, PartialEq)]
pub enum Zone { Replace(String), Add(String), Create(String) }
#[derive(Default)]
pub struct Dropping { zone: Option<Zone>, hover: Option<(String, f64)> }

impl Wheel {
    /// Glisser au-dessus du point donné : montre ce qui se passerait, ouvre une section après une demi-seconde.
    pub fn drag_over(&mut self, p: Pt, t: f64) -> bool {
        let hit = self.hit(p).filter(|i| !matches!(self.elts[*i].kind, Kind::Zone { .. } | Kind::Tool { .. }));
        let opener = hit.filter(|i| matches!(self.elts[*i].kind, Kind::Hub | Kind::Node { .. })).map(|i| self.elts[i].id.clone());
        let since = match (&self.dropping.hover, &opener) { (Some((a, s)), Some(b)) if a == b => *s, _ => t };
        self.dropping.hover = opener.clone().map(|o| (o, since));
        if let Some(id) = opener.filter(|_| t - since >= 500.) {
            if let Some(i) = self.sections.iter().position(|s| id == format!("wheel.section:{}", s.name)) { self.expand(i, t) }
            else if self.folded { self.toggle_fold(t) }
        }
        self.clear_zones();
        let hub = self.hub();
        let r = self.sections.iter().map(|s| (s.at.x - hub.x).hypot(s.at.y - hub.y)).fold(37.5, f64::max) + 53.5;
        self.zone(Kind::Mark(Mark::Target), R::new(hub.x - r, hub.y - r, 2. * r, 2. * r));
        let card = hit.and_then(|i| if let Kind::Card { id, .. } = &self.elts[i].kind { Some((id.clone(), self.elts[i].rect)) } else { None });
        self.dropping.zone = if let Some((id, c)) = card {
            if self.action(&id).is_some_and(|a| a.steps.is_empty()) {
                self.zone(Kind::Zone { text: "Ouvrir ceci".into(), on: true }, c);
                Some(Zone::Add(id))
            } else {
                let (half, left) = (c.w() / 2., p.x < c.center().x);
                self.zone(Kind::Zone { text: "Remplacer".into(), on: left }, R::new(c.l, c.t, half - 2., c.h()));
                self.zone(Kind::Zone { text: "+ Ajouter".into(), on: !left }, R::new(c.l + half + 2., c.t, half - 2., c.h()));
                Some(if left { Zone::Replace(id) } else { Zone::Add(id) })
            }
        } else if let (None, Some(i)) = (hit, self.active) {
            let section = self.sections[i].name.clone();
            let text = format!("+ Nouveau bouton dans « {section} »");
            let w = (self.measure)(&text, 13., true).ceil() + 28.;
            let x = if p.x + 18. + w > self.bounds.r - 8. { p.x - 18. - w } else { p.x + 18. };
            self.zone(Kind::Zone { text, on: true }, R::new(x.round(), (p.y + 14.).round(), w, 28.));
            Some(Zone::Create(section))
        } else { None };
        self.dropping.zone.is_some()
    }
    pub fn drag_end(&mut self) -> Option<Zone> {
        self.clear_zones();
        self.dropping.hover = None;
        self.dropping.zone.take()
    }
    fn zone(&mut self, k: Kind, r: R) { let n = self.elts.len(); self.insert(Elt::new(format!("drop.{n}"), k, r, 95)) }
    fn clear_zones(&mut self) { self.elts.retain(|e| !e.id.starts_with("drop.")); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Action, Profile, Settings, Step};
    #[test]
    fn zones_follow_the_pointer() {
        let a = |id: &str, g: &str, s: Vec<Step>| Action { id: id.into(), group: g.into(), name: id.into(), steps: s, ..Default::default() };
        let list = vec![a("plein", "Web", vec![Step::open("x")]), a("vide", "Web", vec![]), a("c", "Jeux", vec![Step::open("x")])];
        let mut w = Wheel::new(list, Settings::default(), Profile::default(), Box::new(|s, z, _| s.chars().count() as f64 * z * 0.5));
        w.arrange(R::new(0., 0., 1920., 1080.), R::new(0., 0., 1920., 1040.), 1920);
        w.open(0.);
        let void = Pt { x: w.bounds.r - 20., y: w.bounds.t + 20. };
        assert!(!w.drag_over(void, 1000.), "aucune branche ouverte");
        let node = w.by_id("wheel.section:Web").unwrap().rect.center();
        assert!(!w.drag_over(node, 1000.) && w.active.is_none());
        w.drag_over(node, 1600.);
        assert_eq!(w.active, Some(0));
        let c = w.by_id("wheel.card:plein").unwrap().rect;
        w.drag_over(Pt { x: c.l + 10., y: c.center().y }, 2500.);
        assert_eq!(w.dropping.zone, Some(Zone::Replace("plein".into())));
        assert!(w.drag_over(Pt { x: c.r - 10., y: c.center().y }, 2510.));
        assert_eq!(w.drag_end(), Some(Zone::Add("plein".into())));
        let v = w.by_id("wheel.card:vide").unwrap().rect.center();
        w.drag_over(v, 2600.);
        assert_eq!(w.drag_end(), Some(Zone::Add("vide".into())));
        assert!(w.drag_over(void, 2700.));
        assert_eq!(w.drag_end(), Some(Zone::Create("Web".into())));
        assert!(!w.elts.iter().any(|e| e.id.starts_with("drop.")));
        assert!(is_link("https://a.fr/x") && !is_link("https://") && !is_link("bonjour http://a") && !is_link("http://a b"));
    }
    #[test]
    fn a_dragged_link_is_read_like_windows_gives_it() {
        unsafe {
            let _ = OleInitialize(None);
            let d: IDataObject = windows::Win32::UI::Shell::SHCreateDataObject(None, None, None).unwrap();
            let t: Vec<u16> = "https://www.wikipedia.org/\0".encode_utf16().collect();
            let g = GlobalAlloc(GMEM_MOVEABLE, t.len() * 2).unwrap();
            std::ptr::copy_nonoverlapping(t.as_ptr(), GlobalLock(g).cast(), t.len());
            let _ = GlobalUnlock(g);
            let f = FORMATETC { cfFormat: CF_UNICODETEXT.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 };
            d.SetData(&f, &STGMEDIUM { tymed: TYMED_HGLOBAL.0 as u32, u: STGMEDIUM_0 { hGlobal: g }, pUnkForRelease: std::mem::ManuallyDrop::new(None) }, true).unwrap();
            assert_eq!(items(&d), ["https://www.wikipedia.org/"]);
        }
    }
}
