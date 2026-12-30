//! A piece of glass: backdrop, tint, rim, shadow and content that all follow one shape.
//!
//! The shape is five numbers in one property set. Springs run on those numbers inside the
//! compositor, and everything else is an expression of them, so no part can lag behind another.
use crate::effect::Effect;
use crate::gfx::{Gfx, Layer};
use crate::liquid::{refract_within, LiquidParams, SharpImage, MAX_STATIC_PIXELS};
use crate::prism::{Pane, Prism};
use nacho_smooth_motion::{Animated, Spring};
use nacho_smooth_shapes::color::{Color, Palette};
use nacho_smooth_shapes::{rect, Rect};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Foundation::{IReference, PropertyValue, TimeSpan};
use windows::Graphics::Effects::IGraphicsEffectSource;
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
use windows::UI::Composition::*;
use windows_numerics::{Vector2, Vector3};

/// Visual finish of a piece of glass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum GlassFinish {
    #[default]
    Classic,
    Frosted,
    Liquid,
}

/// Normalized user settings controlling the glass material.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GlassLook {
    pub finish: GlassFinish,
    /// `0.0` (ultra-clear) to `1.0` (dense, high legibility).
    pub tint_t: f32,
    /// `0.0` (sharpest) to `1.0` (softest blur).
    pub blur: f32,
    /// `0.0` (border off) to `1.0` (border clearer); amplifies built-in rim highlights.
    pub border_boost: f32,
}

impl Default for GlassLook {
    fn default() -> Self {
        Self { finish: GlassFinish::Classic, tint_t: 0.5, blur: 0.5, border_boost: 0.5 }
    }
}

/// Optical parameters shared between the live compositor (`Glass::style`) and offline preview renderer.
#[derive(Clone, Debug, PartialEq)]
pub struct GlassRecipe {
    pub extra_blur: f32,
    pub saturation: f32,
    pub luminosity: Option<(f32, f32)>,
    pub tint: Vec<(f32, Color)>,
    pub grain: bool,
    pub sheen: Vec<(f32, Color)>,
    pub outer_rim: Option<Color>,
    pub rim_angle: ((f32, f32), (f32, f32)),
    pub rim: Vec<(f32, Color)>,
    pub rim_width: f32,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

impl GlassRecipe {
    pub fn compute(look: GlassLook, p: &Palette) -> Self {
        let classic = |p: &Palette| Self {
            extra_blur: 0.0,
            saturation: if p.dark { 1.55 } else { 1.35 },
            luminosity: None,
            tint: vec![(0.0, p.tint.0), (1.0, p.tint.1)],
            grain: false,
            sheen: vec![],
            outer_rim: None,
            rim_angle: ((0.0, 0.0), (0.0, 1.0)),
            rim: vec![(0.0, p.rim.0), (1.0, p.rim.1)],
            rim_width: if p.edge.is_some() { 2.0 } else { 1.0 },
        };
        if p.edge.is_some() || look.finish == GlassFinish::Classic {
            return classic(p);
        }
        let t = look.tint_t.clamp(0.0, 1.0);
        let b = look.blur.clamp(0.0, 1.0);
        let boost = look.border_boost.clamp(0.0, 1.0);
        let (h, _, _) = p.accent.hsl();
        let w = |a: f32| Color::WHITE.alpha(a.clamp(0.0, 1.0));
        let k = |a: f32| Color::BLACK.alpha(a.clamp(0.0, 1.0));
        match look.finish {
            GlassFinish::Classic => classic(p),
            GlassFinish::Frosted => {
                let rs = 1.0 + 0.50 * boost;
                // Avoid stacking muddy blur on top of DWM's pre-blurred HostBackdropBrush.
                let extra_blur = if b <= 0.5 { 0.0 } else { (b - 0.5) * 10.0 };
                let saturation = if p.dark { 1.75 } else { 1.55 };
                if p.dark {
                    let gain = lerp(0.95, 0.62, t);
                    let bias = lerp(0.012, 0.030, t);
                    let base_a = lerp(0.08, 0.55, t);
                    Self {
                        extra_blur,
                        saturation,
                        luminosity: Some((gain, bias)),
                        tint: vec![
                            (0.0, Color::from_hsl(h, 0.12, 0.11).alpha(base_a * 0.88)),
                            (0.5, Color::from_hsl(h, 0.13, 0.075).alpha(base_a)),
                            (1.0, Color::from_hsl(h, 0.16, 0.055).alpha((base_a * 1.12).min(0.86))),
                        ],
                        grain: true,
                        sheen: vec![(0.0, w(0.07)), (0.28, w(0.015)), (0.55, w(0.0))],
                        outer_rim: Some(k((0.26 * rs).min(0.46))),
                        rim_angle: ((0.0, 0.0), (0.0, 1.0)),
                        rim: vec![(0.0, w((0.32 * rs).min(0.75))), (0.35, w((0.12 * rs).min(0.40))), (1.0, w((0.15 * rs).min(0.45)))],
                        rim_width: 1.0,
                    }
                } else {
                    let gain = lerp(0.96, 0.68, t);
                    let bias = (1.0 - gain) * 0.85;
                    let base_a = lerp(0.12, 0.62, t);
                    Self {
                        extra_blur,
                        saturation,
                        luminosity: Some((gain, bias)),
                        tint: vec![
                            (0.0, Color::from_hsl(h, 0.10, 0.99).alpha((base_a * 1.06).min(0.90))),
                            (0.5, Color::from_hsl(h, 0.10, 0.96).alpha(base_a)),
                            (1.0, Color::from_hsl(h, 0.12, 0.93).alpha(base_a * 0.92)),
                        ],
                        grain: true,
                        sheen: vec![(0.0, w(0.22)), (0.28, w(0.05)), (0.55, w(0.0))],
                        outer_rim: Some(k((0.10 * rs).min(0.24))),
                        rim_angle: ((0.0, 0.0), (0.0, 1.0)),
                        rim: vec![(0.0, w((0.80 * rs).min(1.0))), (0.35, w((0.38 * rs).min(0.72))), (1.0, w((0.42 * rs).min(0.72)))],
                        rim_width: 1.0,
                    }
                }
            }
            GlassFinish::Liquid => {
                let rs = 1.0 + 0.45 * boost;
                let extra_blur = if b <= 0.5 { 0.0 } else { (b - 0.5) * 8.0 };
                let saturation = if p.dark { 1.45 } else { 1.25 };
                if p.dark {
                    let gain = lerp(1.02, 0.72, t);
                    let bias = lerp(0.0, 0.02, t);
                    let base_a = lerp(0.05, 0.48, t);
                    Self {
                        extra_blur,
                        saturation,
                        luminosity: Some((gain, bias)),
                        tint: vec![(0.0, Color::from_hsl(h, 0.10, 0.10).alpha(base_a * 0.85)), (1.0, Color::from_hsl(h, 0.10, 0.07).alpha((base_a * 1.05).min(0.82)))],
                        grain: false,
                        sheen: vec![],
                        outer_rim: Some(k((0.24 * rs).min(0.45))),
                        rim_angle: ((0.12, 0.0), (0.88, 1.0)),
                        rim: vec![(0.0, w((0.48 * rs).min(0.90))), (0.45, w((0.10 * rs).min(0.35))), (1.0, w((0.30 * rs).min(0.68)))],
                        rim_width: 1.0,
                    }
                } else {
                    let gain = lerp(1.01, 0.80, t);
                    let bias = (1.0 - lerp(1.0, 0.80, t)) * 0.65;
                    let base_a = lerp(0.03, 0.44, t);
                    Self {
                        extra_blur,
                        saturation,
                        luminosity: Some((gain, bias)),
                        tint: vec![(0.0, Color::from_hsl(h, 0.06, 0.99).alpha(base_a)), (1.0, Color::from_hsl(h, 0.06, 0.96).alpha(base_a))],
                        grain: false,
                        sheen: vec![],
                        outer_rim: Some(k((0.10 * rs).min(0.22))),
                        rim_angle: ((0.12, 0.0), (0.88, 1.0)),
                        rim: vec![(0.0, w((0.85 * rs).min(1.0))), (0.45, w((0.25 * rs).min(0.60))), (1.0, w((0.65 * rs).min(0.95)))],
                        rim_width: 1.0,
                    }
                }
            }
        }
    }
}

pub fn ui_color(c: Color) -> windows::UI::Color {
    let q = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    windows::UI::Color { A: q(c.a), R: q(c.r), G: q(c.g), B: q(c.b) }
}
pub fn single(v: f32) -> Result<IReference<f32>> {
    PropertyValue::CreateSingle(v)?.cast()
}
pub fn span(d: Duration) -> TimeSpan {
    TimeSpan { Duration: (d.as_nanos() / 100) as i64 }
}

/// How the glass is made; shared by all pieces on one screen.
#[derive(Clone)]
pub enum Backdrop {
    /// What is behind the window, blurred live by the compositor.
    Live,
    /// The wallpaper, blurred once. Placed at the origin of the overlay.
    Wallpaper(CompositionBrush),
    Solid,
}

/// Where Liquid Glass gets its unblurred source pixels for optical refraction.
#[derive(Clone, Default)]
pub enum LiquidSource {
    /// No pixel-level refraction; render via the compositor `Backdrop`.
    #[default]
    None,
    /// Static unblurred monitor wallpaper (`Glass::Wallpaper` or power-saving fallback).
    Wallpaper(Arc<SharpImage>),
    /// Live desktop capture via DXGI Desktop Duplication (`look.live_refract`).
    /// Never paints the static wallpaper; keeps `Backdrop::Live` visible until a live crop arrives.
    Live,
}

pub struct GlassStyle {
    pub backdrop: Backdrop,
    pub look: GlassLook,
    /// How many pixels a refraction painted by the processor has at most. It is stretched to the size of the glass.
    pub pixels: f32,
    /// Source for pixel-level Liquid Glass refraction.
    pub liquid: LiquidSource,
    /// Full monitor dimensions in physical pixels (matches `LiquidSource::Wallpaper`).
    pub screen: (f32, f32),
    scale: f32,
    /// Subtle tileable micro-grain brush for `GlassFinish::Frosted`.
    grain: Option<CompositionBrush>,
    _grain_layer: Option<Layer>,
    /// None at all, if nobody wants one.
    shadow: Option<CompositionNineGridBrush>,
    shadow_reach: f32,
    /// How far it falls, and which way.
    shadow_drop: (f32, f32),
}

impl GlassStyle {
    /// `round`: 1 for a shadow of round corners, 0 for one of square ones. `way`: where it falls, `(0, 1)` is down.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Rc<Gfx>, backdrop: Backdrop, scale: f32, (strength, round): (f32, f32), way: (f32, f32), look: GlassLook, liquid: LiquidSource, screen: (f32, f32)) -> Result<GlassStyle> {
        let (reach, corner) = ((34.0 * scale).round(), (22.0 * scale * round).round());
        let refined = look.finish != GlassFinish::Classic;
        let make = || -> Result<CompositionNineGridBrush> {
            let inset = reach + corner;
            let n = (inset * 2.0) as u32 + 2;
            let px = shadow_pixels(n, reach, corner, strength, refined);
            let layer = gfx.layer()?;
            layer.paint(n as f32, n as f32, 1.0, |p| p.raw(n, n, &px))?;
            layer.stretch()?;
            let nine = gfx.compositor.CreateNineGridBrush()?;
            nine.SetInsets(inset)?;
            nine.SetSource(layer.brush())?;
            Ok(nine)
        };
        let shadow = if strength > 0.0 { Some(make()?) } else { None };
        let drop = (reach * 0.18).round();
        let (grain, _grain_layer) = if look.finish == GlassFinish::Frosted { make_grain(gfx) } else { (None, None) };
        Ok(GlassStyle { backdrop, look, pixels: MAX_STATIC_PIXELS, liquid, screen, scale, grain, _grain_layer, shadow, shadow_reach: reach, shadow_drop: (way.0 * drop, way.1 * drop) })
    }
}

fn make_grain(gfx: &Rc<Gfx>) -> (Option<CompositionBrush>, Option<Layer>) {
    const N: u32 = 128;
    let built = (|| -> Result<(CompositionBrush, Layer)> {
        let px = grain_pixels(N);
        let layer = gfx.layer()?;
        layer.paint(N as f32, N as f32, 1.0, |p| p.raw(N, N, &px))?;
        let src = CompositionEffectSourceParameter::Create(h!("grain"))?;
        let fx = Effect::border_wrap(src.cast::<IGraphicsEffectSource>()?);
        let brush = gfx.compositor.CreateEffectFactory(&fx)?.CreateBrush()?;
        brush.SetSourceParameter(h!("grain"), layer.brush())?;
        Ok((brush.cast()?, layer))
    })();
    match built {
        Ok((b, l)) => (Some(b), Some(l)),
        Err(_) => (None, None),
    }
}

/// Deterministic tileable neutral micro-grain in premultiplied BGRA.
fn grain_pixels(n: u32) -> Vec<u8> {
    let mut state: u32 = 0x9e37_79b9;
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for _ in 0..(n * n) {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        let bright = (state & 1) != 0;
        let a = ((state >> 8) & 0x07) as u8;
        let c = if bright { a } else { 0 };
        out.extend_from_slice(&[c, c, c, a]);
    }
    out
}

fn shadow_pixels(n: u32, reach: f32, corner: f32, strength: f32, refined: bool) -> Vec<u8> {
    let half = n as f32 / 2.0;
    let edge = half - reach;
    let (soft_k, tight_k) = if refined { (0.60, 0.36) } else { (0.62, 0.30) };
    let mut out = Vec::with_capacity((n * n * 4) as usize);
    for y in 0..n {
        for x in 0..n {
            let (px, py) = ((x as f32 + 0.5 - half).abs(), (y as f32 + 0.5 - half).abs());
            let (qx, qy) = (px - edge + corner, py - edge + corner);
            let d = qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner;
            // A wide soft fall-off plus a tight contact shadow.
            let soft = (1.0 - (d / reach + 0.12).clamp(0.0, 1.0)).powi(3) * soft_k;
            let tight = (1.0 - (d / (reach * 0.22)).clamp(0.0, 1.0)).powi(2) * tight_k;
            let a = ((soft + tight) * strength).clamp(0.0, 1.0);
            out.extend_from_slice(&[0, 0, 0, (a * 255.0).round() as u8]);
        }
    }
    out
}

/// Where a piece of glass is, in physical pixels of its overlay. `ax`/`ay` say which point of it
/// stays put while it grows: `(0.5, 1.0)` is the middle of the bottom edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Shape {
    pub rect: Rect,
    pub radius: f32,
}

fn same_shape(a: Shape, b: Shape, eps: f32) -> bool {
    (a.rect.x - b.rect.x).abs() <= eps && (a.rect.y - b.rect.y).abs() <= eps && (a.rect.w - b.rect.w).abs() <= eps && (a.rect.h - b.rect.h).abs() <= eps && (a.radius - b.radius).abs() <= eps
}

struct LiquidState {
    source: LiquidSource,
    pixels: f32,
    screen: (f32, f32),
    look: GlassLook,
    pal: Palette,
    scale: f32,
    painted: Option<Shape>,
    /// True once `refract` holds a live crop rendered with the current style.
    live_captured: bool,
    /// True when `refract_visual` is currently shown instead of the `backdrop`/`tint` fallback.
    showing_refract: bool,
    /// True when live capture is visible to screenshots: `refract_visual` draws only the premultiplied
    /// curved bezel over the live `HostBackdropBrush` + `tint` interior.
    bezel_only: bool,
}

pub struct Glass {
    gfx: Rc<Gfx>,
    pub root: ContainerVisual,
    props: CompositionPropertySet,
    backdrop: SpriteVisual,
    /// Offscreen surface + brush owner; never placed in the visual tree because `Layer::paint`
    /// calls `SetSize` on `refract.visual`, which would stop the `Size` ExpressionAnimation.
    refract: Layer,
    /// The same from the graphics card, for live glass.
    pane: RefCell<Option<Pane>>,
    refract_visual: SpriteVisual,
    tint: SpriteVisual,
    grain: SpriteVisual,
    sheen: SpriteVisual,
    /// Hardly a trace of white, and only while the glass is drawn anew.
    veil: SpriteVisual,
    shadow: SpriteVisual,
    outer_rim: ShapeVisual,
    rim: ShapeVisual,
    /// Clipped to the shape; its origin is the overlay's origin.
    pub content: ContainerVisual,
    /// Not clipped; its origin is the overlay's origin too.
    pub above: ContainerVisual,
    anchor: Cell<(f32, f32)>,
    values: RefCell<[Animated; 5]>,
    visible: Cell<bool>,
    pressed: Cell<bool>,
    bare: Cell<bool>,
    lifted: Cell<(f32, f32)>,
    fade_until: Cell<Option<Instant>>,
    /// Blurs what other glass of the same window shows underneath.
    frost: RefCell<Option<SpriteVisual>>,
    /// Active when Liquid Glass renders via real optical refraction (`refract` layer).
    liquid: RefCell<Option<LiquidState>>,
}

const NAMES: [&HSTRING; 5] = [h!("px"), h!("py"), h!("w"), h!("h"), h!("r")];

impl Glass {
    pub fn new(gfx: &Rc<Gfx>, overlay: (f32, f32)) -> Result<Glass> {
        let c = &gfx.compositor;
        let props = c.CreatePropertySet()?;
        for n in NAMES.iter().chain(&[h!("ax"), h!("ay")]) {
            props.InsertScalar(n, 0.0)?;
        }
        let expr = |e: &HSTRING| -> Result<ExpressionAnimation> {
            let x = c.CreateExpressionAnimationWithExpression(e)?;
            x.SetReferenceParameter(h!("g"), &props)?;
            Ok(x)
        };
        const POS: &str = "Vector2(g.px - g.w * g.ax, g.py - g.h * g.ay)";
        let pos2 = expr(&HSTRING::from(POS))?;
        let pos3 = expr(&HSTRING::from("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?;
        let size = expr(h!("Vector2(g.w, g.h)"))?;
        let radius = expr(h!("Vector2(Min(g.r, Min(g.w, g.h) / 2), Min(g.r, Min(g.w, g.h) / 2))"))?;

        let geo = c.CreateRoundedRectangleGeometry()?;
        geo.StartAnimation(h!("Offset"), &pos2)?;
        geo.StartAnimation(h!("Size"), &size)?;
        geo.StartAnimation(h!("CornerRadius"), &radius)?;

        let root = c.CreateContainerVisual()?;
        let shadow = c.CreateSpriteVisual()?;
        let body = c.CreateContainerVisual()?;
        body.SetSize(Vector2 { X: overlay.0, Y: overlay.1 })?;
        body.SetClip(&c.CreateGeometricClipWithGeometry(&geo)?)?;
        let (backdrop, refract_visual, tint, grain, sheen, veil) =
            (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        let refract = gfx.layer()?;
        refract.stretch()?;
        refract_visual.SetBrush(refract.brush())?;
        refract_visual.SetIsVisible(false)?;
        veil.SetBrush(&c.CreateColorBrushWithColor(windows::UI::Color { A: 1, R: 255, G: 255, B: 255 })?)?;
        veil.SetOpacity(0.0)?;
        grain.SetIsVisible(false)?;
        sheen.SetIsVisible(false)?;
        for v in [&backdrop, &tint, &refract_visual, &grain, &sheen, &veil] {
            v.StartAnimation(h!("Offset"), &pos3)?;
            v.StartAnimation(h!("Size"), &size)?;
            body.Children()?.InsertAtTop(v)?;
        }
        let content = c.CreateContainerVisual()?;
        body.Children()?.InsertAtTop(&content)?;
        let above = c.CreateContainerVisual()?;

        // Crisp dark outer separation hairline for macOS frosted/liquid finishes.
        let outer_rim = c.CreateShapeVisual()?;
        outer_rim.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax - 1, g.py - g.h * g.ay - 1, 0)"))?)?;
        outer_rim.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w + 2, g.h + 2)"))?)?;
        outer_rim.SetIsVisible(false)?;
        let oline = c.CreateRoundedRectangleGeometry()?;
        oline.SetOffset(Vector2 { X: 0.5, Y: 0.5 })?;
        oline.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w + 1, g.h + 1)"))?)?;
        oline.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Min(g.r, Min(g.w, g.h) / 2) + 0.5, Min(g.r, Min(g.w, g.h) / 2) + 0.5)"))?)?;
        let oshape = c.CreateSpriteShapeWithGeometry(&oline)?;
        oshape.SetStrokeThickness(1.0)?;
        outer_rim.Shapes()?.Append(&oshape)?;

        // Single clean outer specular rim bound to the glass shape.
        let rim = c.CreateShapeVisual()?;
        rim.StartAnimation(h!("Offset"), &pos3)?;
        rim.StartAnimation(h!("Size"), &size)?;
        let line = c.CreateRoundedRectangleGeometry()?;
        line.SetOffset(Vector2 { X: 0.5, Y: 0.5 })?;
        line.StartAnimation(h!("Size"), &expr(h!("Vector2(Max(g.w - 1, 0), Max(g.h - 1, 0))"))?)?;
        line.StartAnimation(h!("CornerRadius"), &expr(h!("Vector2(Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0), Max(Min(g.r, Min(g.w, g.h) / 2) - 0.5, 0))"))?)?;
        let shape = c.CreateSpriteShapeWithGeometry(&line)?;
        shape.SetStrokeThickness(1.0)?;
        rim.Shapes()?.Append(&shape)?;

        let kids = root.Children()?;
        kids.InsertAtTop(&shadow)?;
        kids.InsertAtTop(&outer_rim)?;
        kids.InsertAtTop(&body)?;
        kids.InsertAtTop(&rim)?;
        kids.InsertAtTop(&above)?;
        root.SetIsVisible(false)?;
        Ok(Glass {
            gfx: gfx.clone(),
            root,
            props,
            backdrop,
            refract,
            pane: RefCell::new(None),
            refract_visual,
            tint,
            grain,
            sheen,
            veil,
            shadow,
            outer_rim,
            rim,
            content,
            above,
            anchor: Cell::new((0.0, 0.0)),
            values: RefCell::new([Animated::new(0.0); 5]),
            visible: Cell::new(false),
            pressed: Cell::new(false),
            bare: Cell::new(false),
            lifted: Cell::new((0.0, 0.0)),
            fade_until: Cell::new(None),
            frost: RefCell::new(None),
            liquid: RefCell::new(None),
        })
    }

    /// For glass that lies on other glass. The live backdrop only knows what is behind the window, so
    /// without this the text underneath would shine through. Call it before `style`.
    pub fn over(&self) -> Result<()> {
        let v = self.gfx.compositor.CreateSpriteVisual()?;
        v.StartAnimation(h!("Offset"), &self.expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
        v.StartAnimation(h!("Size"), &self.expr(h!("Vector2(g.w, g.h)"))?)?;
        self.backdrop.Parent()?.Children()?.InsertAbove(&v, &self.backdrop)?;
        self.frost.replace(Some(v));
        Ok(())
    }
    /// A formula in which `g` is the shape.
    pub(crate) fn expr(&self, e: &HSTRING) -> Result<ExpressionAnimation> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(e)?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        Ok(x)
    }

    pub fn style(&self, s: &GlassStyle, p: &Palette) -> Result<()> {
        let c = &self.gfx.compositor;
        let recipe = GlassRecipe::compute(s.look, p);
        let solid = matches!(s.backdrop, Backdrop::Solid);
        let enhanced = s.look.finish != GlassFinish::Classic && p.edge.is_none();
        let use_liquid = s.look.finish == GlassFinish::Liquid && p.edge.is_none() && !solid && !matches!(s.liquid, LiquidSource::None);
        let is_live_liquid = use_liquid && matches!(s.liquid, LiquidSource::Live);
        let was_showing_live = self.liquid.borrow().as_ref().is_some_and(|ls| matches!(ls.source, LiquidSource::Live) && ls.showing_refract);

        // Configure backdrop/tint/grain/sheen whenever not using static wallpaper refraction,
        // so Live Liquid mode always has a styled HostBackdropBrush ready as a seamless fallback.
        if !use_liquid || is_live_liquid {
            match &s.backdrop {
                Backdrop::Live => {
                    if let Ok(behind) = c.CreateHostBackdropBrush() {
                        self.backdrop.SetBrush(&backdrop_fx(c, &behind.cast()?, &recipe, s.scale)?)?;
                    } else {
                        self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?;
                    }
                }
                Backdrop::Wallpaper(b) if enhanced => {
                    self.backdrop.SetBrush(&backdrop_fx(c, b, &recipe, s.scale)?)?;
                }
                Backdrop::Wallpaper(b) => self.backdrop.SetBrush(b)?,
                Backdrop::Solid => self.backdrop.SetBrush(&c.CreateColorBrushWithColor(ui_color(p.solid))?)?,
            }
            // The wallpaper is drawn as if the sprite were the whole screen.
            let expr = |e: &HSTRING| self.expr(e);
            if let Backdrop::Wallpaper(_) = s.backdrop {
                self.backdrop.StopAnimation(h!("Offset"))?;
                self.backdrop.StopAnimation(h!("Size"))?;
                self.backdrop.SetOffset(Vector3::default())?;
                let overlay = self.content.Parent()?.cast::<Visual>()?.Size()?;
                self.backdrop.SetSize(overlay)?;
            } else {
                self.backdrop.StartAnimation(h!("Offset"), &expr(h!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay, 0)"))?)?;
                self.backdrop.StartAnimation(h!("Size"), &expr(h!("Vector2(g.w, g.h)"))?)?;
            }
            self.tint.SetBrush(&gradient(c, ((0.0, 0.0), (0.0, 1.0)), &recipe.tint)?)?;

            match (recipe.grain && !solid, &s.grain) {
                (true, Some(b)) => {
                    self.grain.SetBrush(b)?;
                    self.grain.SetIsVisible(true)?;
                }
                _ => self.grain.SetIsVisible(false)?,
            }

            if !recipe.sheen.is_empty() && p.edge.is_none() {
                self.sheen.SetBrush(&gradient(c, ((0.0, 0.0), (0.0, 1.0)), &recipe.sheen)?)?;
                self.sheen.SetIsVisible(true)?;
            } else {
                self.sheen.SetIsVisible(false)?;
            }
        }

        if use_liquid {
            match &s.liquid {
                LiquidSource::Wallpaper(sharp) => {
                    self.liquid.replace(Some(LiquidState {
                        source: LiquidSource::Wallpaper(sharp.clone()),
                        pixels: s.pixels,
                        screen: s.screen,
                        look: s.look,
                        pal: *p,
                        scale: s.scale,
                        painted: None,
                        live_captured: false,
                        showing_refract: true,
                        bezel_only: false,
                    }));
                    self.pane.replace(None);
                    self.refract_visual.SetBrush(self.refract.brush())?;
                    self.backdrop.SetIsVisible(false)?;
                    self.tint.SetIsVisible(false)?;
                    self.refract_visual.SetIsVisible(true)?;
                    self.grain.SetIsVisible(false)?;
                    self.sheen.SetIsVisible(false)?;
                    let target = self.target();
                    if !self.bare.get() && target.rect.w >= 2.0 && target.rect.h >= 2.0 {
                        self.paint_liquid_from_sharp(target)?;
                    }
                }
                LiquidSource::Live => {
                    // Keep showing existing live refracted pixels across tint/blur restyles
                    // until the immediate post-restyle poll updates the surface with the new look.
                    let bezel_only = matches!(s.backdrop, Backdrop::Live);
                    let show_refract = was_showing_live;
                    self.liquid.replace(Some(LiquidState {
                        source: LiquidSource::Live,
                        pixels: s.pixels,
                        screen: s.screen,
                        look: s.look,
                        pal: *p,
                        scale: s.scale,
                        painted: None,
                        live_captured: false,
                        showing_refract: show_refract,
                        bezel_only,
                    }));
                    self.refract_visual.SetIsVisible(show_refract)?;
                    self.backdrop.SetIsVisible(bezel_only || !show_refract)?;
                    self.tint.SetIsVisible(bezel_only || !show_refract)?;
                    self.grain.SetIsVisible(false)?;
                    self.sheen.SetIsVisible(false)?;
                }
                LiquidSource::None => unreachable!(),
            }
        } else {
            self.liquid.replace(None);
            self.pane.replace(None);
            self.refract_visual.SetIsVisible(false)?;
            self.backdrop.SetIsVisible(true)?;
            self.tint.SetIsVisible(true)?;
        }
        if let Some(f) = &*self.frost.borrow() {
            let live = matches!(s.backdrop, Backdrop::Live);
            if live {
                let src = CompositionEffectSourceParameter::Create(h!("below"))?;
                let brush = c.CreateEffectFactory(&Effect::blur(src.cast::<IGraphicsEffectSource>()?, s.shadow_reach * 0.6))?.CreateBrush()?;
                brush.SetSourceParameter(h!("below"), &c.CreateBackdropBrush()?)?;
                f.SetBrush(&brush)?;
            }
            f.SetIsVisible(live && (!self.is_showing_refract() || self.is_bezel_only()))?;
        }

        if let Some(col) = recipe.outer_rim {
            let oshape = self.outer_rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
            oshape.SetStrokeBrush(&c.CreateColorBrushWithColor(ui_color(col))?)?;
            self.outer_rim.SetIsVisible(true)?;
        } else {
            self.outer_rim.SetIsVisible(false)?;
        }

        let line = self.rim.Shapes()?.GetAt(0)?.cast::<CompositionSpriteShape>()?;
        line.SetStrokeBrush(&gradient(c, recipe.rim_angle, &recipe.rim)?)?;
        line.SetStrokeThickness(if p.edge.is_some() { recipe.rim_width } else { recipe.rim_width * s.scale.clamp(1.0, 1.5) })?;

        let Some(shadow) = &s.shadow else { return self.shadow.SetBrush(None::<&CompositionBrush>) };
        self.shadow.SetBrush(shadow)?;
        let expr = |e: &HSTRING| self.expr(e);
        let (r, (dx, dy)) = (s.shadow_reach, s.shadow_drop);
        self.shadow.StartAnimation(h!("Offset"), &expr(&HSTRING::from(format!("Vector3(g.px - g.w * g.ax - {}, g.py - g.h * g.ay - {}, 0)", r - dx, r - dy)))?)?;
        self.shadow.StartAnimation(h!("Size"), &expr(&HSTRING::from(format!("Vector2(g.w + {}, g.h + {})", r * 2.0, r * 2.0)))?)
    }

    fn paint_liquid_from_sharp(&self, shape: Shape) -> Result<()> {
        let (sharp, screen, params, pixels) = {
            let guard = self.liquid.borrow();
            let Some(ls) = guard.as_ref() else { return Ok(()) };
            let LiquidSource::Wallpaper(ref sharp) = ls.source else { return Ok(()) };
            let params = LiquidParams {
                rect: shape.rect,
                radius: shape.radius,
                scale: ls.scale,
                dark: ls.pal.dark,
                accent: ls.pal.accent,
                tint_t: ls.look.tint_t,
                blur: ls.look.blur,
                border_boost: ls.look.border_boost,
            };
            (sharp.clone(), ls.screen, params, ls.pixels)
        };
        let (pw, ph, px) = refract_within(&sharp, screen, params, pixels);
        self.refract.paint(pw as f32, ph as f32, 1.0, |p| p.raw(pw, ph, &px))?;
        self.refract.stretch()?;
        if let Some(ls) = self.liquid.borrow_mut().as_mut() {
            ls.painted = Some(shape);
            ls.live_captured = false;
            ls.showing_refract = true;
        }
        Ok(())
    }

    /// Repaints the Liquid Glass refraction from a live picture of the desktop, as it looks at `shape`. `screen` is its size.
    /// `masks` are active Nacho Smooth glass bounds to exclude from live desktop reads (empty for static offscreen sources like Overview).
    pub fn update_liquid(&self, shape: Shape, prism: &Prism, desktop: &ID3D11ShaderResourceView, screen: (f32, f32), masks: &[[f32; 4]], margin: f32) -> Result<()> {
        if !self.shows_glass() || shape.rect.w < 2.0 || shape.rect.h < 2.0 {
            return Ok(());
        }
        let (params, bezel_only) = {
            let guard = self.liquid.borrow();
            let Some(ls) = guard.as_ref() else { return Ok(()) };
            if !matches!(ls.source, LiquidSource::Live) {
                return Ok(());
            }
            (
                LiquidParams {
                    rect: shape.rect,
                    radius: shape.radius,
                    scale: ls.scale,
                    dark: ls.pal.dark,
                    accent: ls.pal.accent,
                    tint_t: ls.look.tint_t,
                    blur: ls.look.blur,
                    border_boost: ls.look.border_boost,
                },
                ls.bezel_only,
            )
        };
        let mut pane = self.pane.borrow_mut();
        let fresh = prism.paint(&mut pane, desktop, screen, &params, bezel_only, masks, margin)?;
        // Nothing is asked of the compositor that is so already: this runs for every frame of a movement.
        if let Some(pane) = pane.as_ref().filter(|_| fresh || !self.is_showing_refract()) {
            self.refract_visual.SetBrush(&pane.brush)?;
            self.refract_visual.SetIsVisible(true)?;
            if !bezel_only {
                self.backdrop.SetIsVisible(false)?;
                self.tint.SetIsVisible(false)?;
                if let Some(f) = &*self.frost.borrow() {
                    f.SetIsVisible(false)?;
                }
            }
        }
        if let Some(ls) = self.liquid.borrow_mut().as_mut() {
            ls.painted = Some(shape);
            ls.live_captured = true;
            ls.showing_refract = true;
        }
        Ok(())
    }

    /// Whether this glass is currently configured for `LiquidSource::Live`.
    pub fn is_live_liquid(&self) -> bool {
        self.liquid.borrow().as_ref().is_some_and(|ls| matches!(ls.source, LiquidSource::Live))
    }

    /// Whether live refraction renders only the curved bezel over the live compositor backdrop.
    pub fn is_bezel_only(&self) -> bool {
        self.liquid.borrow().as_ref().is_some_and(|ls| ls.bezel_only)
    }

    /// How many pixels around it matter for what it shows.
    pub fn reach(&self) -> i32 {
        self.liquid.borrow().as_ref().map_or(0, |ls| crate::liquid::reach(ls.look.blur, ls.scale))
    }

    /// Whether `refract_visual` is currently shown instead of the compositor backdrop fallback.
    pub fn is_showing_refract(&self) -> bool {
        self.liquid.borrow().as_ref().is_some_and(|ls| ls.showing_refract)
    }

    /// Whether any glass of it can be seen. What goes back into a dock is bare at the end, and until then it is still glass.
    pub fn shows_glass(&self) -> bool {
        self.leaving() || self.visible.get() && !self.bare.get()
    }

    /// Whether this Liquid Glass surface already painted from a live desktop capture crop with the current style.
    pub fn has_live_crop(&self) -> bool {
        self.liquid.borrow().as_ref().is_some_and(|ls| ls.live_captured)
    }

    /// Whether this live Liquid Glass surface needs a new picture at `now`.
    pub fn needs_live_repaint(&self, now: Instant) -> bool {
        if !self.shows_glass() {
            return false;
        }
        let shape = self.shape(now);
        if shape.rect.w < 2.0 || shape.rect.h < 2.0 {
            return false;
        }
        self.liquid.borrow().as_ref().is_some_and(|ls| matches!(ls.source, LiquidSource::Live) && (!ls.live_captured || ls.painted.is_none_or(|p| !same_shape(p, shape, 0.5))))
    }

    /// Switches a live Liquid Glass surface back to its `HostBackdropBrush` fallback (e.g. if capture fails).
    pub fn fallback_to_backdrop(&self) -> Result<()> {
        let switched = {
            let mut guard = self.liquid.borrow_mut();
            let Some(ls) = guard.as_mut().filter(|ls| matches!(ls.source, LiquidSource::Live) && ls.showing_refract) else {
                return Ok(());
            };
            ls.showing_refract = false;
            ls.live_captured = false;
            true
        };
        if switched {
            self.refract_visual.SetIsVisible(false)?;
            self.backdrop.SetIsVisible(true)?;
            self.tint.SetIsVisible(true)?;
            if let Some(f) = &*self.frost.borrow() {
                f.SetIsVisible(true)?;
            }
        }
        Ok(())
    }

    pub fn resize_overlay(&self, w: f32, h: f32) -> Result<()> {
        let s = Vector2 { X: w, Y: h };
        self.content.Parent()?.cast::<Visual>()?.SetSize(s)
    }

    /// Tie content of size `w`×`h` to the resting point: while the glass grows from its bottom
    /// edge the content stays on that edge and is only uncovered.
    pub fn pin(&self, v: &ContainerVisual, w: f32, h: f32) -> Result<()> {
        v.SetSize(Vector2 { X: w, Y: h })?;
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(&HSTRING::from(format!("Vector3(g.px - {w} * g.ax, g.py - {h} * g.ay, 0)")))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("Offset"), &x)
    }

    fn numbers(&self, s: Shape) -> [f32; 5] {
        let (ax, ay) = self.anchor.get();
        [s.rect.x + s.rect.w * ax, s.rect.y + s.rect.h * ay, s.rect.w, s.rect.h, s.radius]
    }

    /// Change the resting point without moving anything.
    pub fn set_anchor(&self, ax: f32, ay: f32) -> Result<()> {
        if self.anchor.get() == (ax, ay) {
            return Ok(());
        }
        let now = Instant::now();
        let shape = self.shape(now);
        self.anchor.set((ax, ay));
        self.props.InsertScalar(h!("ax"), ax)?;
        self.props.InsertScalar(h!("ay"), ay)?;
        self.move_to(shape, None)
    }

    /// Head for a shape. `None` jumps there.
    pub fn move_to(&self, s: Shape, spring: Option<Spring>) -> Result<()> {
        self.open_to(s, spring, (spring, Duration::ZERO))
    }
    /// The same with one spring for its place, and one for its size that sets out a while later.
    pub fn open_to(&self, s: Shape, place: Option<Spring>, size: (Option<Spring>, Duration)) -> Result<()> {
        let now = Instant::now();
        let target = self.numbers(s);
        let mut vals = self.values.borrow_mut();
        for (i, a) in vals.iter_mut().enumerate() {
            let (spring, after) = if i < 2 { (place, Duration::ZERO) } else { size };
            if a.target() == target[i] && (spring.is_some() || a.settled(now)) {
                continue;
            }
            drive(&self.gfx.compositor, &self.props, NAMES[i], a, target[i], (spring, after), now)?;
        }
        drop(vals);
        if !self.bare.get() && s.rect.w >= 2.0 && s.rect.h >= 2.0 {
            let needs = self.liquid.borrow().as_ref().is_some_and(|ls| matches!(ls.source, LiquidSource::Wallpaper(_)) && ls.painted.is_none_or(|p| !same_shape(p, s, 0.5)));
            if needs {
                self.paint_liquid_from_sharp(s)?;
            }
        }
        Ok(())
    }
    /// Put what has arrived where it belongs once more. A spring that runs while the screen is off can get
    /// stuck on its way, and nothing tells.
    pub fn settle(&self) -> Result<()> {
        let now = Instant::now();
        for (a, name) in self.values.borrow_mut().iter_mut().zip(NAMES) {
            if a.settled(now) {
                let to = a.target();
                drive(&self.gfx.compositor, &self.props, name, a, to, (None, Duration::ZERO), now)?;
            }
        }
        Ok(())
    }
    /// Where it is on screen right now.
    pub fn shape(&self, now: Instant) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].value(now));
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    pub fn target(&self) -> Shape {
        let v = self.values.borrow();
        let [px, py, w, h, r] = [0, 1, 2, 3, 4].map(|i| v[i].target());
        let (ax, ay) = self.anchor.get();
        Shape { rect: rect(px - w * ax, py - h * ay, w, h), radius: r }
    }
    /// How long until nothing of it is more than a pixel from where it belongs.
    pub fn left(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.left(now, 1.0)).max().unwrap_or_default()
    }
    /// How long until its place on the overlay is as asked for: no time at all if it is already, and until it is at rest if
    /// it will not be on this way.
    pub fn until(&self, now: Instant, there: impl Fn(Rect) -> bool) -> Duration {
        const STEP: Duration = Duration::from_millis(4);
        let all = self.left(now);
        (0..).map(|i| STEP * i).take_while(|t| *t < all).find(|t| there(self.shape(now + *t).rect)).unwrap_or(all)
    }
    /// How long until nothing of it moves at all.
    pub fn rests_in(&self, now: Instant) -> Duration {
        self.values.borrow().iter().map(|v| v.rests_in(now)).max().unwrap_or_default()
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.values.borrow().iter().all(|v| v.settled(now))
    }
    pub fn visible(&self) -> bool {
        self.visible.get()
    }
    pub fn show(&self) -> Result<()> {
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, None, 1.0, Duration::ZERO, Duration::ZERO)?;
        scale(&self.root, None, 1.0, None, Duration::ZERO)
    }
    pub fn hide(&self) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(None);
        self.root.SetIsVisible(false)
    }
    /// Have all of it drawn again for a moment. Windows keeps the blur it has until something in front of
    /// it changes, even one that was made while other glass was open.
    pub fn freshen(&self) -> Result<()> {
        fade(&self.veil, Some(1.0), 0.0, Duration::from_millis(1500), Duration::ZERO)
    }
    /// Only what is in it can be seen, because it lies on glass that is there for several.
    pub fn bare(&self, on: bool, time: Duration) -> Result<()> {
        self.bare_after(on, time, Duration::ZERO)
    }
    pub fn bare_after(&self, on: bool, time: Duration, wait: Duration) -> Result<()> {
        if self.bare.replace(on) == on {
            return Ok(());
        }
        let (over, under, to): ([Visual; 5], [Visual; 3], _) = (
            [self.tint.cast()?, self.grain.cast()?, self.sheen.cast()?, self.rim.cast()?, self.outer_rim.cast()?],
            [self.backdrop.cast()?, self.refract_visual.cast()?, self.shadow.cast()?],
            if on { 0.0 } else { 1.0 },
        );
        over.iter().try_for_each(|v| fade(v, None, to, time, wait))?;
        // The backdrop knows nothing of the glass below, so it would darken that where it is only half there. These two are
        // never seen without the tint.
        let wait = if on { wait.saturating_sub(time / 2) } else { wait + time / 2 };
        under.iter().try_for_each(|v| fade(v, None, to, time / 2, wait))?;
        if !on {
            let target = self.target();
            let needs = self.liquid.borrow().as_ref().is_some_and(|ls| matches!(ls.source, LiquidSource::Wallpaper(_)) && ls.painted.is_none());
            if needs && target.rect.w >= 2.0 && target.rect.h >= 2.0 {
                self.paint_liquid_from_sharp(target)?;
            }
        }
        Ok(())
    }
    /// It ends where windows begin, so it throws no shadow on them.
    pub fn flat(&self) -> Result<()> {
        self.shadow.SetIsVisible(false)
    }
    /// Give way a little under the finger.
    pub fn press(&self, down: bool, on: Option<Spring>) -> Result<()> {
        if self.pressed.replace(down) == down {
            return Ok(());
        }
        let r = self.target().rect;
        self.root.SetCenterPoint(Vector3 { X: r.cx(), Y: r.cy(), Z: 0.0 })?;
        scale(&self.root, None, if down { 0.955 } else { 1.0 }, on, Duration::ZERO)
    }
    /// Rise towards the pointer by so many pixels; none to lie down again.
    pub fn lift(&self, by: (f32, f32), on: Option<Spring>) -> Result<()> {
        let was = self.lifted.replace(by);
        if was.0 != by.0 {
            go(&self.root, h!("Offset.X"), None, by.0, on, Duration::ZERO)?;
        }
        if was.1 != by.1 {
            go(&self.root, h!("Offset.Y"), None, by.1, on, Duration::ZERO)?;
        }
        Ok(())
    }
    /// The point that stays while the glass grows, for expressions about it.
    pub(crate) fn rest(&self, v: &Visual) -> Result<()> {
        let x = self.gfx.compositor.CreateExpressionAnimationWithExpression(h!("Vector3(g.px, g.py, 0)"))?;
        x.SetReferenceParameter(h!("g"), &self.props)?;
        v.StartAnimation(h!("CenterPoint"), &x)
    }
    pub fn anchor(&self) -> (f32, f32) {
        self.anchor.get()
    }
    /// Fade and scale in from the point nearest its owner.
    pub fn pop_in(&self, from: (f32, f32), time: Duration) -> Result<()> {
        self.show()?;
        if time.is_zero() {
            return Ok(());
        }
        self.root.SetCenterPoint(Vector3 { X: from.0, Y: from.1, Z: 0.0 })?;
        fade(&self.root, Some(0.0), 1.0, time, Duration::ZERO)?;
        zoom(&self.root, Some(0.93), 1.0, time)
    }
    pub fn pop_out(&self, time: Duration) -> Result<()> {
        if time.is_zero() || !self.visible() {
            return self.hide();
        }
        self.fade_out(time)?;
        zoom(&self.root, None, 0.96, time)
    }
    /// Appear in place. On its way out it turns around where it is.
    pub fn fade_in(&self, time: Duration) -> Result<()> {
        let from = (!self.leaving()).then_some(0.0);
        self.visible.set(true);
        self.fade_until.set(None);
        self.root.SetIsVisible(true)?;
        fade(&self.root, from, 1.0, time, Duration::ZERO)
    }
    pub fn fade_out(&self, time: Duration) -> Result<()> {
        self.fade_out_after(time, Duration::ZERO)
    }
    /// The same for glass that goes somewhere first.
    pub fn fade_out_after(&self, time: Duration, wait: Duration) -> Result<()> {
        self.visible.set(false);
        self.fade_until.set(Some(Instant::now() + wait + time));
        fade(&self.root, None, 0.0, time, wait)
    }
    /// On its way out, but still to be seen.
    pub fn leaving(&self) -> bool {
        self.fade_until.get().is_some()
    }
    /// Finish a `pop_out`. Returns when to call again.
    pub fn tick(&self, now: Instant) -> Result<Option<Instant>> {
        match self.fade_until.get() {
            Some(t) if now >= t => self.hide().map(|_| None),
            other => Ok(other),
        }
    }
}

/// Run one number on a spring in the compositor, starting from where it is and how fast it moves.
/// With the spring goes how long it waits before it sets out.
fn drive(c: &Compositor, props: &CompositionPropertySet, name: &HSTRING, a: &mut Animated, target: f32, (spring, after): (Option<Spring>, Duration), now: Instant) -> Result<()> {
    let from = a.value(now);
    let v = a.go_after(now, target, spring, after);
    match spring {
        Some(s) if !a.settled(now) => {
            let x = c.CreateSpringScalarAnimation()?;
            x.SetDampingRatio(s.zeta)?;
            x.SetPeriod(span(s.period()))?;
            x.SetInitialValue(&single(from)?)?;
            x.SetInitialVelocity(v)?;
            x.SetFinalValue(&single(target)?)?;
            if !after.is_zero() {
                x.SetDelayTime(span(after))?;
                x.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            }
            props.StartAnimation(name, &x)
        }
        _ => {
            props.InsertScalar(name, target)?;
            put(props, name, target)
        }
    }
}

pub fn fade(v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(ease, v, from, to, time, delay)
}
/// Stays in sight for most of the time, for what should be seen leaving.
pub fn fade_late(v: &impl Interface, to: f32, time: Duration, delay: Duration) -> Result<()> {
    fade_by(|c| c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.85, Y: 1.0 }), v, None, to, time, delay)
}
fn fade_by(ease: impl Fn(&Compositor) -> Result<CubicBezierEasingFunction>, v: &impl Interface, from: Option<f32>, to: f32, time: Duration, delay: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() {
        v.SetOpacity(to)?;
        return put(&v, h!("Opacity"), to);
    }
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time))?;
    if !delay.is_zero() {
        a.SetDelayTime(span(delay))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    v.StartAnimation(h!("Opacity"), &a)
}

/// Both sides of a visual's size, each animated on its own: other movements touch only one of them.
const SIDES: [&HSTRING; 2] = [h!("Scale.X"), h!("Scale.Y")];

pub fn zoom(v: &impl Interface, from: Option<f32>, to: f32, time: Duration) -> Result<()> {
    let v: Visual = v.cast()?;
    let c = v.Compositor()?;
    let a = c.CreateScalarKeyFrameAnimation()?;
    if let Some(f) = from {
        a.InsertKeyFrame(0.0, f)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, to, &ease(&c)?)?;
    a.SetDuration(span(time.max(Duration::from_millis(1))))?;
    SIDES.iter().try_for_each(|n| v.StartAnimation(n, &a))
}

/// Set one number of something that may be moving, at once. An animation surely takes the place of
/// the one before. A value set after stopping that one can get lost, because the compositor skips
/// what it believes to be there already and does not know where the animation has got to.
pub fn put(o: &impl Interface, name: &HSTRING, v: f32) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let a = o.Compositor()?.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, v)?;
    a.InsertKeyFrame(1.0, v)?;
    a.SetDuration(span(Duration::from_millis(1)))?;
    o.StartAnimation(name, &a)
}

/// Send one number of something to a value: on a spring that starts from where it is, as fast as it
/// moves, or from `from`; without a spring at once. It sets out `after` a while.
pub fn go(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    go_at(o, name, from, to, on, after, None)
}
/// The same with a speed of its own to set out with.
pub fn go_at(o: &impl Interface, name: &HSTRING, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration, speed: Option<f32>) -> Result<()> {
    let o: CompositionObject = o.cast()?;
    let c = o.Compositor()?;
    // A spring without a way to go would not even start, and leave everything as it is.
    let Some(s) = on.filter(|_| from != Some(to)) else {
        return put(&o, name, to);
    };
    let a = c.CreateSpringScalarAnimation()?;
    a.SetDampingRatio(s.zeta)?;
    a.SetPeriod(span(s.period()))?;
    a.SetFinalValue(&single(to)?)?;
    if let Some(f) = from {
        a.SetInitialValue(&single(f)?)?;
    }
    if let Some(v) = speed {
        a.SetInitialVelocity(v)?;
    }
    if !after.is_zero() {
        a.SetDelayTime(span(after))?;
        a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
    }
    o.StartAnimation(name, &a)
}
pub fn scale(v: &impl Interface, from: Option<f32>, to: f32, on: Option<Spring>, after: Duration) -> Result<()> {
    SIDES.iter().try_for_each(|n| go(v, n, from, to, on, after))
}

/// Quick start, long soft landing.
pub fn ease(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.16, Y: 1.0 }, Vector2 { X: 0.3, Y: 1.0 })
}

fn gradient(c: &Compositor, ((sx, sy), (ex, ey)): ((f32, f32), (f32, f32)), stops: &[(f32, Color)]) -> Result<CompositionLinearGradientBrush> {
    let g = c.CreateLinearGradientBrush()?;
    g.SetStartPoint(Vector2 { X: sx, Y: sy })?;
    g.SetEndPoint(Vector2 { X: ex, Y: ey })?;
    let list = g.ColorStops()?;
    for &(off, col) in stops {
        list.Append(&c.CreateColorGradientStopWithOffsetAndColor(off, ui_color(col))?)?;
    }
    Ok(g)
}

/// Chains optional extra Gaussian blur, saturation boost, and luminosity compression over a backdrop brush.
fn backdrop_fx(c: &Compositor, source: &CompositionBrush, recipe: &GlassRecipe, scale: f32) -> Result<CompositionBrush> {
    let build_full = || -> Result<CompositionBrush> {
        let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
        let mut node: IGraphicsEffectSource = src.cast()?;
        if recipe.extra_blur > 0.5 {
            node = Effect::blur(node, recipe.extra_blur * scale).cast()?;
        }
        node = Effect::saturation(node, recipe.saturation).cast()?;
        let fx = match recipe.luminosity {
            Some((gain, bias)) => Effect::color_matrix(node, Effect::scale_bias_matrix(gain, bias)),
            None => node.cast()?,
        };
        let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
        brush.SetSourceParameter(h!("behind"), source)?;
        brush.cast()
    };
    let build_sat = || -> Result<CompositionBrush> {
        let src = CompositionEffectSourceParameter::Create(h!("behind"))?;
        let fx = Effect::saturation(src.cast::<IGraphicsEffectSource>()?, recipe.saturation);
        let brush = c.CreateEffectFactory(&fx)?.CreateBrush()?;
        brush.SetSourceParameter(h!("behind"), source)?;
        brush.cast()
    };
    build_full().or_else(|_| build_sat()).or_else(|_| Ok(source.clone()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use nacho_smooth_shapes::color::rgb;

    #[test]
    fn recipe_matches_each_finish_and_contrast() {
        let accent = rgb(0x7aa2f7);
        for dark in [true, false] {
            let p = Palette::new(dark, accent, 0.62);
            let classic = GlassRecipe::compute(GlassLook { finish: GlassFinish::Classic, tint_t: 0.5, blur: 0.5, border_boost: 0.0 }, &p);
            assert_eq!(classic.tint, vec![(0.0, p.tint.0), (1.0, p.tint.1)]);
            assert_eq!(classic.rim, vec![(0.0, p.rim.0), (1.0, p.rim.1)]);
            assert!(classic.sheen.is_empty() && classic.outer_rim.is_none() && !classic.grain);

            let frosted = GlassRecipe::compute(GlassLook { finish: GlassFinish::Frosted, tint_t: 0.5, blur: 0.5, border_boost: 0.0 }, &p);
            assert!(frosted.grain && !frosted.sheen.is_empty() && frosted.outer_rim.is_some());
            assert!(frosted.rim[0].1.a > 0.25, "built-in rim stays visible even with border off");
            assert_eq!(frosted.extra_blur, 0.0, "no muddy double-blur at default blur<=50%");
            assert!(frosted.luminosity.is_some());
            let frosted_max = GlassRecipe::compute(GlassLook { finish: GlassFinish::Frosted, tint_t: 0.5, blur: 1.0, border_boost: 0.0 }, &p);
            assert!(frosted_max.extra_blur > 0.0 && frosted_max.extra_blur <= 5.5);

            let liquid = GlassRecipe::compute(GlassLook { finish: GlassFinish::Liquid, tint_t: 0.5, blur: 0.5, border_boost: 0.0 }, &p);
            assert!(!liquid.grain && liquid.sheen.is_empty() && liquid.outer_rim.is_some());
            assert_eq!(liquid.extra_blur, 0.0);
            assert!(liquid.tint[0].1.a < frosted.tint[0].1.a, "liquid is clearer than frosted");

            let boosted = GlassRecipe::compute(GlassLook { finish: GlassFinish::Liquid, tint_t: 0.5, blur: 0.5, border_boost: 1.0 }, &p);
            assert!(boosted.rim[0].1.a >= liquid.rim[0].1.a);
        }
        let cp = Palette::contrast(nacho_smooth_shapes::color::Contrast { window: rgb(0x000000), text: rgb(0xffffff), highlight: rgb(0xd6b4fd), highlight_text: rgb(0x2b2b2b), link: rgb(0x8080ff) });
        for finish in [GlassFinish::Classic, GlassFinish::Frosted, GlassFinish::Liquid] {
            let r = GlassRecipe::compute(GlassLook { finish, tint_t: 0.5, blur: 0.5, border_boost: 1.0 }, &cp);
            assert!(r.extra_blur == 0.0 && r.luminosity.is_none() && !r.grain && r.sheen.is_empty() && r.outer_rim.is_none());
            assert_eq!(r.rim_width, 2.0);
        }
    }

    #[test]
    fn compositor_builds_all_finishes_and_effects() {
        crate::gfx::tests::queue();
        let gfx = Gfx::new().unwrap();
        let c = &gfx.compositor;

        // Verify raw ColorMatrix + GaussianBlur + Saturation + Border(Wrap) effect factories succeed.
        let src = CompositionEffectSourceParameter::Create(h!("s")).unwrap();
        let chain = Effect::color_matrix(Effect::saturation(Effect::blur(src.cast().unwrap(), 8.0).cast().unwrap(), 1.8).cast().unwrap(), Effect::scale_bias_matrix(0.75, 0.02));
        c.CreateEffectFactory(&chain).unwrap();
        let src2 = CompositionEffectSourceParameter::Create(h!("g")).unwrap();
        c.CreateEffectFactory(&Effect::border_wrap(src2.cast().unwrap())).unwrap();

        let wall_layer = gfx.layer().unwrap();
        wall_layer.paint(16.0, 16.0, 1.0, |p| p.fill(p.area(), 0.0, rgb(0x3a4a7a))).unwrap();
        let wall: CompositionBrush = wall_layer.brush().cast().unwrap();
        let sharp = Arc::new(SharpImage { w: 128, h: 64, bgra: Arc::new(vec![180; 128 * 64 * 4]) });
        let device = crate::prism::tests::device();
        let prism = Prism::new(&gfx, &device).unwrap();
        let desktop = crate::prism::tests::picture(&device, (1920, 1080), &vec![140u8; 1920 * 1080 * 4]);
        let update = |g: &Glass, shape: Shape| {
            let m = [crate::prism::mask_rect(shape.rect, 4.5)];
            g.update_liquid(shape, &prism, &desktop, (1920.0, 1080.0), &m, 4.5).unwrap();
        };

        for dark in [true, false] {
            let p = Palette::new(dark, rgb(0x7aa2f7), 0.62);
            for finish in [GlassFinish::Classic, GlassFinish::Frosted, GlassFinish::Liquid] {
                let look = GlassLook { finish, tint_t: 0.49, blur: 0.5, border_boost: 0.5 };
                for backdrop in [Backdrop::Live, Backdrop::Wallpaper(wall.clone()), Backdrop::Solid] {
                    let liquid = match (&backdrop, finish) {
                        (Backdrop::Wallpaper(_), GlassFinish::Liquid) => LiquidSource::Wallpaper(sharp.clone()),
                        (Backdrop::Live, GlassFinish::Liquid) => LiquidSource::Live,
                        _ => LiquidSource::None,
                    };
                    let style = GlassStyle::new(&gfx, backdrop, 1.5, (1.0, 1.0), (0.0, -1.0), look, liquid, (1920.0, 1080.0)).unwrap();
                    let g = Glass::new(&gfx, (1920.0, 1080.0)).unwrap();
                    g.show().unwrap();
                    let sh = Shape { rect: rect(10.0, 10.0, 100.0, 40.0), radius: 14.0 };
                    g.move_to(sh, None).unwrap();
                    g.style(&style, &p).unwrap();
                    if g.is_live_liquid() {
                        update(&g, sh);
                    }
                    g.bare(true, Duration::ZERO).unwrap();
                    g.bare(false, Duration::ZERO).unwrap();
                    g.resize_overlay(1280.0, 720.0).unwrap();
                }
            }
        }

        // Glass::Live + LiquidFinish with LiquidSource::None uses HostBackdropBrush directly (no wallpaper).
        let p = Palette::new(false, rgb(0x7aa2f7), 0.62);
        let look = GlassLook { finish: GlassFinish::Liquid, tint_t: 0.42, blur: 0.25, border_boost: 0.0 };
        let live_host_style = GlassStyle::new(&gfx, Backdrop::Live, 1.5, (1.0, 1.0), (0.0, -1.0), look, LiquidSource::None, (1920.0, 1080.0)).unwrap();
        let host_g = Glass::new(&gfx, (1920.0, 1080.0)).unwrap();
        host_g.show().unwrap();
        host_g.move_to(Shape { rect: rect(20.0, 20.0, 200.0, 80.0), radius: 18.0 }, None).unwrap();
        host_g.style(&live_host_style, &p).unwrap();
        assert!(!host_g.is_live_liquid());
        assert!(!host_g.is_showing_refract());
        assert!(host_g.backdrop.IsVisible().unwrap());
        assert!(host_g.tint.IsVisible().unwrap());
        assert!(!host_g.refract_visual.IsVisible().unwrap());

        // Large Live Liquid Glass lifecycle: HostBackdropBrush fallback -> live crop -> expand without flash -> restyle -> fallback.
        let style = GlassStyle::new(&gfx, Backdrop::Live, 1.5, (1.0, 1.0), (0.0, -1.0), look, LiquidSource::Live, (1920.0, 1080.0)).unwrap();
        let big = Glass::new(&gfx, (1920.0, 1080.0)).unwrap();
        big.show().unwrap();
        let small_shape = Shape { rect: rect(100.0, 80.0, 300.0, 60.0), radius: 24.0 };
        let big_shape = Shape { rect: rect(100.0, 80.0, 1200.0, 900.0), radius: 24.0 };
        big.move_to(small_shape, None).unwrap();
        big.style(&style, &p).unwrap();
        assert!(big.is_live_liquid());
        assert!(!big.has_live_crop());
        assert!(!big.is_showing_refract());
        assert!(big.backdrop.IsVisible().unwrap(), "falls back to HostBackdropBrush before first live crop");
        assert!(big.tint.IsVisible().unwrap());
        assert!(!big.refract_visual.IsVisible().unwrap());
        assert!(big.needs_live_repaint(Instant::now()));

        // Moving before the first crop must never paint wallpaper or flip refract_visual on.
        big.move_to(big_shape, None).unwrap();
        assert!(!big.is_showing_refract());
        assert!(big.backdrop.IsVisible().unwrap());
        assert!(!big.refract_visual.IsVisible().unwrap());

        // First live crop enables the curved bezel overlay while keeping HostBackdropBrush + tint visible for the interior.
        update(&big, big_shape);
        assert!(big.has_live_crop());
        assert!(big.is_showing_refract());
        assert!(big.is_bezel_only());
        assert!(big.refract_visual.IsVisible().unwrap());
        assert!(big.backdrop.IsVisible().unwrap());
        assert!(big.tint.IsVisible().unwrap());
        assert!(!big.needs_live_repaint(Instant::now()));
        assert_eq!(big.pane.borrow().as_ref().unwrap().brush.Stretch().unwrap(), CompositionStretch::Fill);
        assert_eq!(big.refract_visual.Size().unwrap(), Vector2 { X: 0.0, Y: 0.0 });

        // Expanding / repeated mid-spring move_to calls must NEVER clear has_live_crop or flash backdrop/wallpaper.
        let spring = Some(Spring::new(15.0, 0.8));
        big.move_to(small_shape, spring).unwrap();
        assert!(big.has_live_crop());
        assert!(big.is_showing_refract());
        assert!(big.refract_visual.IsVisible().unwrap());
        assert!(big.backdrop.IsVisible().unwrap());
        assert!(big.needs_live_repaint(Instant::now() + Duration::from_millis(50)));
        big.move_to(big_shape, spring).unwrap();
        assert!(big.has_live_crop());
        assert!(big.is_showing_refract());

        // Restyling while already live keeps refract_visual visible and requests a repaint with new look.
        let style2 = GlassStyle::new(&gfx, Backdrop::Live, 1.5, (1.0, 1.0), (0.0, -1.0), GlassLook { tint_t: 0.7, ..look }, LiquidSource::Live, (1920.0, 1080.0)).unwrap();
        big.style(&style2, &p).unwrap();
        assert!(big.is_showing_refract());
        assert!(big.refract_visual.IsVisible().unwrap());
        assert!(!big.has_live_crop());
        assert!(big.needs_live_repaint(Instant::now()));

        // On its way back into a dock it is glass to the end.
        big.bare_after(true, Duration::from_millis(50), Duration::from_millis(100)).unwrap();
        assert!(!big.shows_glass());
        big.fade_out_after(Duration::from_millis(50), Duration::from_millis(100)).unwrap();
        assert!(big.shows_glass() && big.needs_live_repaint(Instant::now()));
        big.show().unwrap();
        big.bare(false, Duration::ZERO).unwrap();

        // Fallback restores HostBackdropBrush cleanly.
        big.fallback_to_backdrop().unwrap();
        assert!(!big.is_showing_refract());
        assert!(!big.refract_visual.IsVisible().unwrap());
        assert!(big.backdrop.IsVisible().unwrap());
        assert!(big.tint.IsVisible().unwrap());

        // Static wallpaper Liquid mode still works when Backdrop::Wallpaper + LiquidSource::Wallpaper.
        let wall_style = GlassStyle::new(&gfx, Backdrop::Wallpaper(wall.clone()), 1.5, (1.0, 1.0), (0.0, -1.0), look, LiquidSource::Wallpaper(sharp), (1920.0, 1080.0)).unwrap();
        let wg = Glass::new(&gfx, (1920.0, 1080.0)).unwrap();
        wg.show().unwrap();
        wg.move_to(small_shape, None).unwrap();
        wg.style(&wall_style, &p).unwrap();
        assert!(!wg.is_live_liquid());
        assert!(wg.is_showing_refract());
        assert!(wg.refract_visual.IsVisible().unwrap());
        assert!(!wg.backdrop.IsVisible().unwrap());

        // Overview (Deck) GPU refraction uses Backdrop::Wallpaper + LiquidSource::Live -> opaque full-pane refraction.
        let deck_style = GlassStyle::new(&gfx, Backdrop::Wallpaper(wall), 1.5, (1.0, 1.0), (0.0, -1.0), look, LiquidSource::Live, (1920.0, 1080.0)).unwrap();
        let dg = Glass::new(&gfx, (1920.0, 1080.0)).unwrap();
        dg.show().unwrap();
        dg.move_to(small_shape, None).unwrap();
        dg.style(&deck_style, &p).unwrap();
        assert!(dg.is_live_liquid());
        assert!(!dg.is_bezel_only());
        dg.update_liquid(small_shape, &prism, &desktop, (1920.0, 1080.0), &[], 0.0).unwrap();
        assert!(dg.is_showing_refract());
        assert!(dg.refract_visual.IsVisible().unwrap());
        assert!(!dg.backdrop.IsVisible().unwrap());
        assert!(!dg.tint.IsVisible().unwrap());
    }
}
