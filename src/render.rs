//! Dessin : Direct2D dans une fenêtre transparente DirectComposition.
use crate::data::Pt;
use crate::icons::Icons;
use crate::modify::{Mark, Tool};
use crate::wheel::{Command, Elt, Kind, Wheel};
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::{Direct2D::{Common::*, *}, Direct3D::*, Direct3D11::*, DirectComposition::*, DirectWrite::*, Dxgi::{Common::*, *}};
use windows::core::*;
use windows_numerics::{Matrix3x2, Vector2};

pub const WHITE: u32 = 0xfaf9ff;
pub const MUTED: u32 = 0xb9b7cb;
const ACCENT: u32 = 0xc0adff;
const PINK: u32 = 0xff83ac;
/// Marge autour d'un élément, pour son ombre et son anneau.
const PAD: f32 = 24.;

pub fn color(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r: (rgb >> 16 & 255) as f32 / 255., g: (rgb >> 8 & 255) as f32 / 255., b: (rgb & 255) as f32 / 255., a }
}
fn v(x: f32, y: f32) -> Vector2 { Vector2 { X: x, Y: y } }
fn rect(l: f32, t: f32, w: f32, h: f32) -> D2D_RECT_F { D2D_RECT_F { left: l, top: t, right: l + w, bottom: t + h } }

pub struct Gpu { d3: ID3D11Device, dx: IDXGIDevice, factory: ID2D1Factory1, device: ID2D1Device, pub dw: IDWriteFactory, comp: IDCompositionDevice }
impl Gpu {
    pub fn new() -> Result<Rc<Gpu>> {
        unsafe {
            let mut d3 = None;
            // Sans carte graphique (session à distance, pilote en panne) : rendu logiciel de Windows.
            for kind in [D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP] {
                let r = D3D11CreateDevice(None, kind, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_SINGLETHREADED, None, D3D11_SDK_VERSION, Some(&mut d3), None, None);
                if r.is_ok() { break }
            }
            let d3 = d3.ok_or(Error::from_hresult(E_FAIL))?;
            let dx: IDXGIDevice = d3.cast()?;
            let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            Ok(Rc::new(Gpu { device: factory.CreateDevice(&dx)?, comp: DCompositionCreateDevice(&dx)?, dw: DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?, d3, dx, factory }))
        }
    }
    /// Rend la mémoire de travail quand plus rien n'est affiché.
    pub fn trim(&self) { if let Ok(d) = self.dx.cast::<IDXGIDevice3>() { unsafe { d.Trim() } } }
}
/// Mesure un texte en points, sans dessiner.
pub fn measure(dw: &IDWriteFactory, text: &str, size: f64, bold: bool) -> f64 {
    let run = || -> Result<f64> {
        unsafe {
            let f = dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT(if bold { 600 } else { 400 }), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size as f32, w!("fr"))?;
            let mut m = DWRITE_TEXT_METRICS::default();
            dw.CreateTextLayout(&text.encode_utf16().collect::<Vec<_>>(), &f, 10000., 100.)?.GetMetrics(&mut m)?;
            Ok(m.widthIncludingTrailingWhitespace as f64)
        }
    };
    run().unwrap_or(text.chars().count() as f64 * size * 0.55)
}

#[derive(Clone, PartialEq, Eq, Hash)]
struct Font { family: String, size: u32, weight: i32, center: bool, wrap: bool }

pub struct Canvas { pub gpu: Rc<Gpu>, g: ID2D1DeviceContext, brush: ID2D1SolidColorBrush, fonts: RefCell<HashMap<Font, IDWriteTextFormat>>, dash: ID2D1StrokeStyle1 }
impl Canvas {
    fn new(gpu: Rc<Gpu>) -> Result<Canvas> {
        unsafe {
            let g = gpu.device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            g.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = g.CreateSolidColorBrush(&color(0, 1.), None)?;
            let dash = gpu.factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES1 { dashStyle: D2D1_DASH_STYLE_CUSTOM, miterLimit: 10., ..Default::default() }, Some(&[3., 2.]))?;
            Ok(Canvas { gpu, g, brush, fonts: RefCell::default(), dash })
        }
    }
    fn solid(&self, rgb: u32, a: f32) -> &ID2D1SolidColorBrush { unsafe { self.brush.SetColor(&color(rgb, a)) } &self.brush }
    fn gradient(&self, y0: f32, y1: f32, top: f32, bottom: f32) -> Result<ID2D1LinearGradientBrush> {
        unsafe {
            let stops = [D2D1_GRADIENT_STOP { position: 0., color: color(0xffffff, top) }, D2D1_GRADIENT_STOP { position: 1., color: color(0xffffff, bottom) }];
            let s = self.g.cast::<ID2D1RenderTarget>()?.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)?;
            self.g.CreateLinearGradientBrush(&D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: v(0., y0), endPoint: v(0., y1) }, None, &s)
        }
    }
    /// Verre sombre : ombre douce, voile, lumière du haut, bord clair.
    fn glass(&self, r: D2D_RECT_F, radius: (f32, f32), fill: (u32, f32), lit: f32) -> Result<()> {
        let round = |e: f32, dy: f32| D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: r.left - e, top: r.top - e + dy, right: r.right + e, bottom: r.bottom + e + dy }, radiusX: (radius.0 + e).max(0.), radiusY: (radius.1 + e).max(0.) };
        unsafe {
            for i in 0..9 { self.g.FillRoundedRectangle(&round(i as f32 * 1.6, 5.), self.solid(0, 0.030)) }
            self.g.FillRoundedRectangle(&round(0., 0.), self.solid(fill.0, fill.1.min(1.)));
            self.g.FillRoundedRectangle(&round(0., 0.), &self.gradient(r.top, r.bottom, 0.105 + lit * 0.082, 0.03 + lit * 0.07)?);
            self.g.DrawRoundedRectangle(&round(-0.5, 0.), &self.gradient(r.top, r.bottom, 0.24 + lit * 0.1, 0.10 + lit * 0.1)?, 1., None);
        }
        Ok(())
    }
    fn format(&self, f: &Font) -> Result<IDWriteTextFormat> {
        if let Some(t) = self.fonts.borrow().get(f) { return Ok(t.clone()) }
        unsafe {
            let t = self.gpu.dw.CreateTextFormat(&HSTRING::from(&f.family), None, DWRITE_FONT_WEIGHT(f.weight), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, f.size as f32 / 10., w!("fr"))?;
            if f.center { t.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER)? }
            if !f.wrap {
                t.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                t.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            }
            t.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, ..Default::default() }, &self.gpu.dw.CreateEllipsisTrimmingSign(&t)?)?;
            self.fonts.borrow_mut().insert(f.clone(), t.clone());
            Ok(t)
        }
    }
    fn text(&self, s: &str, t: &Type, r: D2D_RECT_F) -> Result<()> {
        let f = Font { family: t.family.clone(), size: (t.size * 10.) as u32, weight: t.weight, center: t.center, wrap: false };
        unsafe { self.g.DrawText(&s.encode_utf16().collect::<Vec<_>>(), &self.format(&f)?, &r, self.solid(t.rgb, t.a), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL) }
        Ok(())
    }
    fn bitmap(&self, w: u32, h: u32, pixels: Option<&[u8]>) -> Result<ID2D1Bitmap1> {
        let p = D2D1_BITMAP_PROPERTIES1 {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96., dpiY: 96.,
            bitmapOptions: if pixels.is_some() { D2D1_BITMAP_OPTIONS_NONE } else { D2D1_BITMAP_OPTIONS_TARGET }, ..Default::default()
        };
        unsafe { self.g.CreateBitmap(D2D_SIZE_U { width: w, height: h }, pixels.map(|p| p.as_ptr().cast()), w * 4, &p) }
    }

    /// Dessine une fois l'élément complet dans une image : les animations ne font ensuite que la déplacer.
    fn body(&self, e: &Elt, w: &Wheel, icons: &Icons, k: f32) -> Result<ID2D1Bitmap1> {
        let (ew, eh) = (e.rect.w() as f32, e.rect.h() as f32);
        let pad = (PAD * k).ceil();
        let out = self.bitmap((ew * k).ceil() as u32 + 2 * pad as u32, (eh * k).ceil() as u32 + 2 * pad as u32, None)?;
        let old = unsafe { self.g.GetTarget() };
        unsafe {
            self.g.SetTarget(&out);
            self.g.BeginDraw();
            self.g.Clear(None);
            self.g.SetTransform(&Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: pad, M32: pad });
        }
        let r = self.paint(e, w, icons, ew, eh);
        unsafe {
            self.g.EndDraw(None, None)?;
            if let Ok(t) = old { self.g.SetTarget(&t) }
        }
        r.map(|_| out)
    }
    fn paint(&self, e: &Elt, w: &Wheel, icons: &Icons, ew: f32, eh: f32) -> Result<()> {
        let g = &self.g;
        let fill = |base: f32| {
            // 0,77 × le réglage : la valeur enregistrée aujourd'hui donne le verre validé (0,90).
            let s = w.profile.style_in(e.style_id(), w.screen_width, e.state);
            let own = s.get("Background").and_then(|v| parse_color(v));
            own.unwrap_or((0x1d1c26, base * w.settings.glass_opacity as f32))
        };
        let ty = |id: String, size: f32, weight: i32, rgb: u32, center: bool| {
            let s = w.profile.style_in(&id, w.screen_width, e.state);
            let mut t = Type { family: "Segoe UI".into(), size, weight, rgb, a: 1., center, text: None, visible: true };
            if let Some(v) = s.get("FontFamily") { t.family = v.split(',').next().unwrap_or("Segoe UI").trim().into() }
            if let Some(v) = s.get("FontSize").and_then(|v| v.parse::<f32>().ok()).filter(|v| *v > 0.) { t.size = v }
            if let Some(v) = s.get("FontWeight").and_then(|v| weight_of(v)) { t.weight = v }
            if let Some((rgb, a)) = s.get("Foreground").and_then(|v| parse_color(v)) { (t.rgb, t.a) = (rgb, a) }
            t.text = s.get("Text").map(|v| v.to_string());
            t.visible = s.get("Visible") != Some(&"false");
            t
        };
        let put = |s: &str, t: Type, r: D2D_RECT_F| if t.visible { self.text(t.text.as_deref().unwrap_or(s), &t, r) } else { Ok(()) };
        let all = rect(0., 0., ew, eh);
        let oval = (ew / 2., eh / 2.);
        unsafe {
            match &e.kind {
                Kind::Hub => {
                    self.glass(all, oval, fill(0.77), 0.)?;
                    g.FillEllipse(&D2D1_ELLIPSE { point: v(ew / 2., eh / 2.), radiusX: 3., radiusY: 3. }, self.solid(WHITE, 1.));
                }
                Kind::Search => {
                    self.glass(all, oval, fill(0.77), 0.)?;
                    let (x, y, b) = (ew / 2., eh / 2., self.solid(WHITE, 1.));
                    g.DrawEllipse(&D2D1_ELLIPSE { point: v(x - 1.5, y - 1.5), radiusX: 4., radiusY: 4. }, b, 1.6, None);
                    g.DrawLine(v(x + 1.5, y + 1.5), v(x + 5., y + 5.), b, 1.6, None);
                }
                Kind::Node { icon, active, section } => {
                    let lit = if *active { 0.8 } else { 0. };
                    self.glass(all, oval, fill(0.77), lit)?;
                    let name = &w.sections[*section].name;
                    let mut t = ty(format!("wheel.section.icon:{name}"), 20., 400, if *active { ACCENT } else { WHITE }, true);
                    t.family = "Segoe UI Symbol".into();
                    put(icon, t, rect(0., -1., ew, eh))?;
                }
                Kind::Label { section, title, sub } => {
                    self.glass(all, (13., 13.), fill(0.77), 0.)?;
                    let name = &w.sections[*section].name;
                    let top = (eh - 40.) / 2.;
                    for (part, s, size, weight, rgb, y, h) in [("title", title, 13., 600, WHITE, 3., 19.), ("subtitle", sub, 11., 400, MUTED, 20., 16.)] {
                        let id = format!("wheel.label.{part}:{name}");
                        let o = w.profile.layout.attachments.get(&id).copied().unwrap_or_default();
                        put(s, ty(id, size, weight, rgb, true), rect(2. + o.x as f32, top + y + o.y as f32, ew - 4., h))?;
                    }
                }
                Kind::Badge(s) => {
                    g.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: all, radiusX: 8., radiusY: 8. }, self.solid(WHITE, 1.));
                    put(s, Type { family: "Segoe UI".into(), size: 9., weight: 600, rgb: 0x15131d, a: 1., center: true, text: None, visible: true }, all)?;
                }
                Kind::Card { id, title, sub, icon, chevron } => {
                    self.glass(all, (13., 13.), fill(0.77), 0.)?;
                    let y = eh / 2. - 28.;
                    let b = rect(12., y + 12., 32., 32.);
                    g.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: b, radiusX: 10., radiusY: 10. }, self.solid(0xffffff, 0.12));
                    match icons.get(id) {
                        Some(i) => {
                            let m = self.bitmap(i.w, i.h, Some(&i.pixels))?;
                            let k = 22. / i.w.max(i.h) as f32;
                            let (iw, ih) = (i.w as f32 * k, i.h as f32 * k);
                            g.DrawBitmap(&m, Some(&rect(28. - iw / 2., y + 28. - ih / 2., iw, ih)), 1., D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                        }
                        None => self.text(icon, &Type { family: "Segoe UI Symbol".into(), size: 16., weight: 400, rgb: WHITE, a: 1., center: true, text: None, visible: true }, b)?,
                    }
                    let end = if *chevron { 24. } else { 8. };
                    put(title, ty(format!("wheel.card.title:{id}"), 13., 600, WHITE, false), rect(54., y + 9., ew - 54. - end, 20.))?;
                    put(sub, ty(format!("wheel.card.subtitle:{id}"), 11., 400, MUTED, false), rect(54., y + 28., ew - 54. - end, 17.))?;
                    if *chevron { self.text("›", &Type { family: "Segoe UI".into(), size: 18., weight: 400, rgb: MUTED, a: 1., center: true, text: None, visible: true }, rect(ew - 24., y + 14., 18., 26.))? }
                }
                Kind::Menu(items) => {
                    self.glass(all, (22., 22.), (0x1d1c26, 0.97), 0.)?;
                    for (i, it) in items.iter().enumerate() {
                        let r = rect(8., 8. + i as f32 * 40., ew - 16., 38.);
                        if e.hover.to as i32 == i as i32 {
                            g.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r, radiusX: 12., radiusY: 12. }, self.solid(0xffffff, 0.105));
                        }
                        let rgb = if it.danger { PINK } else { WHITE };
                        let mark = Type { family: "Segoe MDL2 Assets".into(), size: 15., weight: 400, rgb: if it.danger { PINK } else { MUTED }, a: 1., center: true, text: None, visible: true };
                        self.text(glyph(&it.command), &mark, rect(r.left + 8., r.top, 24., 38.))?;
                        self.text(&it.text, &Type { family: "Segoe UI".into(), size: 14.5, weight: 500, rgb, a: 1., center: false, text: None, visible: true }, rect(r.left + 42., r.top, r.right - r.left - 50., 38.))?;
                    }
                }
                Kind::Tip(s) => {
                    self.glass(all, (eh / 2., eh / 2.), (0x1d1c26, 0.97), 0.)?;
                    self.text(s, &Type { family: "Segoe UI".into(), size: 12., weight: 400, rgb: WHITE, a: 1., center: true, text: None, visible: true }, all)?;
                }
                Kind::Custom { kind, content } => {
                    let s = w.profile.style_in(&e.id, w.screen_width, e.state);
                    let paint = s.get("Background").and_then(|v| parse_color(v));
                    match (kind.as_str(), icons.get(&e.id)) {
                        ("Image", Some(i)) => {
                            let m = self.bitmap(i.w, i.h, Some(&i.pixels))?;
                            let k = (ew / i.w as f32).min(eh / i.h as f32);
                            let (iw, ih) = (i.w as f32 * k, i.h as f32 * k);
                            g.DrawBitmap(&m, Some(&rect((ew - iw) / 2., (eh - ih) / 2., iw, ih)), 1., D2D1_INTERPOLATION_MODE_HIGH_QUALITY_CUBIC, None, None);
                        }
                        ("Image", None) => {
                            g.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: all, radiusX: 4., radiusY: 4. }, self.solid(MUTED, 0.6), 1., None);
                            self.text("Image introuvable", &ty(e.id.clone(), 11., 400, MUTED, true), all)?;
                        }
                        ("Shape" | "Separator", _) => {
                            let (rgb, a) = paint.unwrap_or((ACCENT, 1.));
                            let r = if kind == "Shape" { 4f32.min(eh / 2.) } else { 0. };
                            g.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: all, radiusX: r, radiusY: r }, self.solid(rgb, a));
                        }
                        _ => {
                            if let Some((rgb, a)) = paint { g.FillRectangle(&all, self.solid(rgb, a)) }
                            let t = ty(e.id.clone(), 16., 400, WHITE, false);
                            let f = self.format(&Font { family: t.family.clone(), size: (t.size * 10.) as u32, weight: t.weight, center: false, wrap: true })?;
                            g.DrawText(&t.text.as_deref().unwrap_or(content).encode_utf16().collect::<Vec<_>>(), &f, &all, self.solid(t.rgb, t.a), D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, DWRITE_MEASURING_MODE_NATURAL);
                        }
                    }
                }
                Kind::Banner(s) => {
                    // Taille constante à l'écran : le bandeau compense la réduction de la roue.
                    let k = eh / 46.;
                    self.glass(all, (eh / 2., eh / 2.), (0x1d1c26, 0.97), 0.)?;
                    self.text(s, &Type { family: "Segoe UI".into(), size: 13. * k, weight: 600, rgb: WHITE, a: 1., center: false, text: None, visible: true }, rect(18. * k, 0., ew - 18. * k, eh))?;
                }
                Kind::Zone { text, on } => {
                    let round = D2D1_ROUNDED_RECT { rect: rect(1., 1., ew - 2., eh - 2.), radiusX: 12f32.min(eh / 2.), radiusY: 12f32.min(eh / 2.) };
                    g.FillRoundedRectangle(&round, if *on { self.solid(ACCENT, 0.95) } else { self.solid(0x1d1c26, 0.85) });
                    g.DrawRoundedRectangle(&round, self.solid(ACCENT, if *on { 1. } else { 0.5 }), 2., None);
                    self.text(text, &Type { family: "Segoe UI".into(), size: 13., weight: 600, rgb: if *on { 0x1b1033 } else { WHITE }, a: 1., center: true, text: None, visible: true }, all)?;
                }
                Kind::Tool { tool, face, main, on } => {
                    let a = if *on { 1. } else { 0.35 };
                    if matches!(tool, Tool::Resize | Tool::Rotate) {
                        g.FillEllipse(&D2D1_ELLIPSE { point: v(ew / 2., eh / 2.), radiusX: ew / 2. - 1., radiusY: eh / 2. - 1. }, self.solid(ACCENT, 1.));
                        g.DrawEllipse(&D2D1_ELLIPSE { point: v(ew / 2., eh / 2.), radiusX: ew / 2. - 1., radiusY: eh / 2. - 1. }, self.solid(WHITE, 1.), 1.5, None);
                        return Ok(());
                    }
                    let bar = matches!(tool, Tool::Undo | Tool::Redo | Tool::Done);
                    let round = D2D1_ROUNDED_RECT { rect: all, radiusX: eh / 2., radiusY: eh / 2. };
                    if *main { g.FillRoundedRectangle(&round, self.solid(0xe9e4ff, 1.)) }
                    else if bar { g.FillRoundedRectangle(&round, self.solid(0xffffff, 0.12 * a)) }
                    else { self.glass(all, (eh / 2., eh / 2.), (0x2a2540, 0.96), 0.4)? }
                    let size = match tool { Tool::Cut { .. } => 11., Tool::Done => 13.5 * eh / 34., Tool::Undo | Tool::Redo => 17. * eh / 34., _ => 16. };
                    let family = if matches!(tool, Tool::Done) { "Segoe UI" } else { "Segoe UI Symbol" };
                    let up = if matches!(tool, Tool::Cut { .. } | Tool::Done) { 0. } else { 1. };
                    self.text(face, &Type { family: family.into(), size, weight: if *main { 600 } else { 400 }, rgb: if *main { 0x1b1033 } else { WHITE }, a, center: true, text: None, visible: true }, rect(0., -up, ew, eh))?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// `dpi` : pixels par point. `origin` : coin de la fenêtre à l'écran, en pixels.
    pub fn wheel(&self, w: &mut Wheel, icons: &Icons, t: f64, dpi: f64, origin: Pt) -> Result<()> {
        let k = (w.view.scale * dpi) as f32;
        for i in 0..w.elts.len() {
            if w.elts[i].body.is_none() && !matches!(w.elts[i].kind, Kind::Disk | Kind::Halo | Kind::Spoke { .. } | Kind::Link(_) | Kind::Mark(_) | Kind::Guide { .. }) {
                let b = self.body(&w.elts[i], w, icons, k)?;
                w.elts[i].body = Some(b);
            }
        }
        let base = Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: (w.view.ox * dpi - origin.x) as f32, M32: (w.view.oy * dpi - origin.y) as f32 };
        let root = w.root.at(t) as f32;
        let g = &self.g;
        unsafe {
            g.BeginDraw();
            g.Clear(None);
            g.SetTransform(&Matrix3x2::identity());
            if root < 1. {
                let p = D2D1_LAYER_PARAMETERS1 {
                    contentBounds: D2D_RECT_F { left: f32::MIN, top: f32::MIN, right: f32::MAX, bottom: f32::MAX },
                    maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: root, ..Default::default()
                };
                g.PushLayer(&p, None);
            }
            for e in &w.elts {
                let a = e.opacity.at(t) as f32;
                if a <= 0.003 { continue }
                g.SetTransform(&base);
                let c = e.rect.center();
                let (cx, cy, rx, ry) = (c.x as f32, c.y as f32, (e.rect.w() / 2.) as f32, (e.rect.h() / 2.) as f32);
                match &e.kind {
                    Kind::Disk => g.FillEllipse(&D2D1_ELLIPSE { point: v(cx, cy), radiusX: rx, radiusY: ry }, self.solid(0, 0.22 * a)),
                    Kind::Halo => g.DrawEllipse(&D2D1_ELLIPSE { point: v(cx, cy), radiusX: rx, radiusY: ry }, self.solid(0xffffff, 0.10 * a), 1., None),
                    Kind::Spoke { from, to, active } => {
                        let (dx, dy) = (to.x - from.x, to.y - from.y);
                        let d = dx.hypot(dy).max(1.);
                        let (s, z) = (38. / d, e.size.at(t) - 30. / d);
                        if z > s {
                            let p = |k: f64| v((from.x + dx * k) as f32, (from.y + dy * k) as f32);
                            let (b, w) = if *active { (self.solid(WHITE, a), 2.) } else { (self.solid(0xffffff, 0.35 * a), 1.) };
                            g.DrawLine(p(s), p(z), b, w, None);
                        }
                    }
                    Kind::Guide { from, to } => g.DrawLine(v(from.x as f32, from.y as f32), v(to.x as f32, to.y as f32), self.solid(ACCENT, 0.8), 1., None),
                    Kind::Mark(m) => {
                        let dash = &self.dash;
                        if *m == Mark::Target { g.DrawEllipse(&D2D1_ELLIPSE { point: v(cx, cy), radiusX: rx, radiusY: ry }, self.solid(ACCENT, 0.9), 1.5, dash) }
                        else { g.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: rect(cx - rx, cy - ry, 2. * rx, 2. * ry), radiusX: 12f32.min(ry), radiusY: 12f32.min(ry) }, self.solid(ACCENT, 1.), 2., dash) }
                    }
                    Kind::Link(c) => {
                        let q = |i: usize| v(c[i].x as f32, c[i].y as f32);
                        let path = self.gpu.factory.CreatePathGeometry()?;
                        let s = path.Open()?;
                        s.BeginFigure(q(0), D2D1_FIGURE_BEGIN_HOLLOW);
                        s.AddBezier(&D2D1_BEZIER_SEGMENT { point1: q(1), point2: q(2), point3: q(3) });
                        s.EndFigure(D2D1_FIGURE_END_OPEN);
                        s.Close()?;
                        g.DrawGeometry(&path, self.solid(0xffffff, 0.6 * a), 1., None);
                    }
                    _ => {
                        let Some(b) = &e.body else { continue };
                        let (size, z) = (e.size.at(t) as f32, b.GetSize());
                        let still = size == 1. && e.angle == 0. && e.dx.done(t) && e.dy.done(t);
                        let pad = (PAD * k).ceil();
                        // Coin de l'élément en pixels ; entier au repos, pour un texte net.
                        let mut x = (cx - rx + e.dx.at(t) as f32) * k + base.M31;
                        let mut y = (cy - ry + e.dy.at(t) as f32) * k + base.M32;
                        if still { (x, y) = (x.round(), y.round()) }
                        // Le menu grandit depuis le point cliqué, le reste depuis son centre.
                        let (px, py) = if matches!(e.kind, Kind::Menu(_)) { (pad, pad) } else { (pad + rx * k, pad + ry * k) };
                        let m = Matrix3x2::translation(-px, -py) * Matrix3x2::scale(size, size) * Matrix3x2::rotation(e.angle.to_radians() as f32) * Matrix3x2::translation(x - pad + px, y - pad + py);
                        g.SetTransform(&m);
                        g.DrawBitmap(b, Some(&rect(0., 0., z.width, z.height)), a, if still { D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_INTERPOLATION_MODE_LINEAR }, None, None);
                        let h = if matches!(e.kind, Kind::Menu(_)) { 0. } else { e.hover.at(t) as f32 * a };
                        let ring = matches!(e.kind, Kind::Node { .. } | Kind::Hub | Kind::Search);
                        let active = matches!(e.kind, Kind::Node { active: true, .. });
                        if h > 0. || active {
                            g.SetTransform(&(Matrix3x2 { M11: k, M12: 0., M21: 0., M22: k, M31: pad, M32: pad } * m));
                            if ring {
                                let el = D2D1_ELLIPSE { point: v(rx, ry), radiusX: rx + 6., radiusY: ry + 6. };
                                g.DrawEllipse(&el, if active { self.solid(ACCENT, a) } else { self.solid(WHITE, h) }, 2., None);
                            } else if let Kind::Card { .. } | Kind::Tool { on: true, .. } = e.kind {
                                let c = if matches!(e.kind, Kind::Card { .. }) { 13. } else { ry };
                                let q = |i: f32| D2D1_ROUNDED_RECT { rect: rect(i, i, rx * 2. - 2. * i, ry * 2. - 2. * i), radiusX: c - i, radiusY: c - i };
                                g.FillRoundedRectangle(&q(0.), self.solid(0xffffff, 0.085 * h));
                                g.DrawRoundedRectangle(&q(0.5), self.solid(0xffffff, 0.16 * h), 1., None);
                            }
                        }
                    }
                }
            }
            if root < 1. { g.PopLayer() }
            g.EndDraw(None, None)
        }
    }
    fn wrapped(&self, s: &str, width: f32) -> Result<(IDWriteTextLayout, f32)> {
        unsafe {
            let f = self.format(&Font { family: "Segoe UI".into(), size: 125, weight: 400, center: false, wrap: true })?;
            let l = self.gpu.dw.CreateTextLayout(&s.encode_utf16().collect::<Vec<_>>(), &f, width, 160.)?;
            let mut m = DWRITE_TEXT_METRICS::default();
            l.GetMetrics(&mut m)?;
            Ok((l, m.height.min(160.)))
        }
    }
    pub fn toast(&self, title: &str, message: &str, undo: bool, a: f32, dpi: f32, w: f32, h: f32) -> Result<()> {
        unsafe {
            self.g.BeginDraw();
            self.g.Clear(None);
            self.g.SetTransform(&Matrix3x2::scale(dpi, dpi));
            let p = D2D1_LAYER_PARAMETERS1 { contentBounds: rect(0., 0., w, h), maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, maskTransform: Matrix3x2::identity(), opacity: a, ..Default::default() };
            self.g.PushLayer(&p, None);
            self.glass(rect(PAD, PAD, w - 2. * PAD, h - 2. * PAD), (22., 22.), (0x1d1c26, 0.97), 0.)?;
            self.text(title, &Type { family: "Segoe UI".into(), size: 14., weight: 600, rgb: WHITE, a: 1., center: false, text: None, visible: true }, rect(PAD + 18., PAD + 12., w - 2. * PAD - 36., 20.))?;
            self.g.DrawTextLayout(v(PAD + 18., PAD + 36.), &self.wrapped(message, w - 2. * PAD - 36.)?.0, self.solid(MUTED, 1.), D2D1_DRAW_TEXT_OPTIONS_CLIP);
            if undo {
                let b = undo_button(w, h);
                self.g.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: b, radiusX: 16., radiusY: 16. }, self.solid(0xe9e4ff, 1.));
                self.text("Annuler", &Type { family: "Segoe UI".into(), size: 13.5, weight: 600, rgb: 0x1b1033, a: 1., center: true, text: None, visible: true }, b)?;
            }
            self.g.PopLayer();
            self.g.EndDraw(None, None)
        }
    }
}
/// Bouton « Annuler » de la notification, en points.
pub fn undo_button(w: f32, h: f32) -> D2D_RECT_F { rect(w - PAD - 18. - 92., h - PAD - 14. - 32., 92., 32.) }
fn glyph(c: &Command) -> &'static str {
    use crate::edit::Op;
    match c {
        Command::Quit => "\u{E711}", Command::Settings => "\u{E713}", Command::Modify | Command::Configure(_) => "\u{E70F}", Command::Finish => "\u{E73E}",
        Command::Tree => "\u{E8A9}", Command::Undo => "\u{E7A7}", Command::Redo => "\u{E7A6}", Command::Test(_) => "\u{E768}", Command::Known(_) => "\u{E734}",
        Command::Column(_) => "\u{E89F}", Command::Detach(_) => "\u{E8C6}", Command::Reattach(_) => "\u{E71B}",
        Command::Op(Op::Delete(_) | Op::DeleteSection(_)) => "\u{E74D}", Command::Op(Op::Duplicate(_)) => "\u{E8C8}", Command::Op(_) => "\u{E710}",
    }
}
/// Taille de la notification pour ce message, marges d'ombre comprises.
pub fn toast_size(gpu: &Rc<Gpu>, message: &str, undo: bool) -> Result<(f32, f32)> {
    let w = 340. + 2. * PAD;
    Ok((w, Canvas::new(gpu.clone())?.wrapped(message, w - 2. * PAD - 36.)?.1 + 50. + if undo { 42. } else { 0. } + 2. * PAD))
}

struct Type { family: String, size: f32, weight: i32, rgb: u32, a: f32, center: bool, text: Option<String>, visible: bool }
fn parse_color(s: &str) -> Option<(u32, f32)> {
    let h = s.trim().strip_prefix('#')?;
    let n = u32::from_str_radix(h, 16).ok()?;
    match h.len() { 6 => Some((n, 1.)), 8 => Some((n & 0xffffff, (n >> 24) as f32 / 255.)), _ => None }
}
fn weight_of(s: &str) -> Option<i32> {
    Some(match s.to_lowercase().as_str() {
        "thin" => 100, "light" => 300, "normal" | "regular" => 400, "medium" => 500, "semibold" | "demibold" => 600, "bold" => 700, "black" | "heavy" => 900,
        n => n.parse().ok().filter(|n| (1..=999).contains(n))?,
    })
}

/// Surface d'une fenêtre, synchronisée avec l'écran.
pub struct Surface { pub canvas: Canvas, chain: IDXGISwapChain2, pub ready: HANDLE, _target: IDCompositionTarget, _visual: IDCompositionVisual }
impl Surface {
    pub fn new(gpu: Rc<Gpu>, hwnd: HWND, w: u32, h: u32) -> Result<Surface> {
        unsafe {
            let factory: IDXGIFactory2 = gpu.dx.GetAdapter()?.GetParent()?;
            let d = DXGI_SWAP_CHAIN_DESC1 {
                Width: w, Height: h, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT, BufferCount: 2, SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED, Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32, ..Default::default()
            };
            let chain: IDXGISwapChain2 = factory.CreateSwapChainForComposition(&gpu.dx, &d, None)?.cast()?;
            chain.SetMaximumFrameLatency(1)?;
            let ready = chain.GetFrameLatencyWaitableObject();
            let target = gpu.comp.CreateTargetForHwnd(hwnd, true)?;
            let visual = gpu.comp.CreateVisual()?;
            visual.SetContent(&chain)?;
            target.SetRoot(&visual)?;
            gpu.comp.Commit()?;
            let canvas = Canvas::new(gpu)?;
            let p = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: 96., dpiY: 96., bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW, ..Default::default()
            };
            canvas.g.SetTarget(&canvas.g.CreateBitmapFromDxgiSurface(&chain.GetBuffer::<IDXGISurface>(0)?, Some(&p))?);
            Ok(Surface { canvas, chain, ready, _target: target, _visual: visual })
        }
    }
    pub fn present(&self) -> Result<()> { unsafe { self.chain.Present(1, DXGI_PRESENT(0)).ok() } }
}
impl Drop for Surface { fn drop(&mut self) { unsafe { let _ = CloseHandle(self.ready); } } }

/// Image de la roue, sans fenêtre : sert à vérifier le dessin. Rend des pixels BGRA prémultipliés.
pub fn snapshot(gpu: Rc<Gpu>, w: &mut Wheel, icons: &Icons, t: f64, dpi: f64, size: (u32, u32), origin: Pt) -> Result<Vec<u8>> {
    unsafe {
        let mut d = D3D11_TEXTURE2D_DESC { Width: size.0, Height: size.1, MipLevels: 1, ArraySize: 1, Format: DXGI_FORMAT_B8G8R8A8_UNORM, SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 }, BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
        let (mut tex, mut copy) = (None, None);
        gpu.d3.CreateTexture2D(&d, None, Some(&mut tex))?;
        (d.BindFlags, d.Usage, d.CPUAccessFlags) = (0, D3D11_USAGE_STAGING, D3D11_CPU_ACCESS_READ.0 as u32);
        gpu.d3.CreateTexture2D(&d, None, Some(&mut copy))?;
        let (tex, copy) = (tex.unwrap(), copy.unwrap());
        let c = Canvas::new(gpu.clone())?;
        c.g.SetTarget(&c.g.CreateBitmapFromDxgiSurface(&tex.cast::<IDXGISurface>()?, None)?);
        c.wheel(w, icons, t, dpi, origin)?;
        let ctx = gpu.d3.GetImmediateContext()?;
        ctx.CopyResource(&copy, &tex);
        let mut m = D3D11_MAPPED_SUBRESOURCE::default();
        ctx.Map(&copy, 0, D3D11_MAP_READ, 0, Some(&mut m))?;
        let mut out = vec![];
        for y in 0..size.1 { out.extend_from_slice(std::slice::from_raw_parts((m.pData as *const u8).add((y * m.RowPitch) as usize), size.0 as usize * 4)) }
        ctx.Unmap(&copy, 0);
        Ok(out)
    }
}
