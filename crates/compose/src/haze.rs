//! What is in a piece of glass while that turns into something else. It is as wide as the glass at any moment, and blurred
//! for as long as it is not quite there, the way an app on a phone comes out of its icon.
use crate::effect::HAZE;
use crate::glass::{ease, put, span, Glass};
use crate::Gfx;
use std::time::Duration;
use windows::core::*;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// All of these are drawn as one picture, so it is only there while something changes.
pub struct Haze {
    pub visual: LayerVisual,
    /// Holds what is pinned to the resting point of the glass.
    pub inside: ContainerVisual,
    brush: CompositionEffectBrush,
    middle: bool,
}

/// How much of it can be seen, and how blurred that is, in its own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Look {
    pub seen: f32,
    pub blur: f32,
}
impl Look {
    pub const CLEAR: Look = Look { seen: 1.0, blur: 0.0 };
}

impl Haze {
    /// For content of size `w`×`h`. It hangs from the top of the glass, or stays in its `middle`.
    pub fn new(gfx: &Gfx, glass: &Glass, (w, h): (f32, f32), middle: bool) -> Result<Haze> {
        let c = &gfx.compositor;
        let (visual, inside, brush) = (c.CreateLayerVisual()?, c.CreateContainerVisual()?, gfx.haze()?);
        visual.SetEffect(&brush)?;
        visual.Children()?.InsertAtTop(&inside)?;
        let haze = Haze { visual, inside, brush, middle };
        haze.fit(glass, (w, h))?;
        Ok(haze)
    }
    /// The content has another size now.
    pub fn fit(&self, glass: &Glass, (w, h): (f32, f32)) -> Result<()> {
        let (w, h) = (w.max(1.0), h.max(1.0));
        self.visual.SetSize(Vector2 { X: w, Y: h })?;
        let y = if self.middle { format!("(g.h - {h} * g.w / {w}) / 2") } else { "0".into() };
        for (v, name, e) in [
            (self.visual.cast::<Visual>()?, h!("Offset"), format!("Vector3(g.px - g.w * g.ax, g.py - g.h * g.ay + {y}, 0)")),
            (self.visual.cast()?, h!("Scale"), format!("Vector3(g.w / {w}, g.w / {w}, 1)")),
            (self.inside.cast()?, h!("Offset"), format!("Vector3({w} * g.ax - g.px, {h} * g.ay - g.py, 0)")),
        ] {
            v.StartAnimation(name, &glass.expr(&HSTRING::from(e))?)?;
        }
        Ok(())
    }
    /// Change to another look, from the one it has or from `from`.
    pub fn turn(&self, from: Option<Look>, to: Look, (time, wait): (Duration, Duration)) -> Result<()> {
        // What goes is blurred before it is gone, and what comes can be seen before it is clear.
        let c = self.visual.Compositor()?;
        let (seen, blur) = if to.seen < 1.0 { (even(&c)?, ease(&c)?) } else { (ease(&c)?, even(&c)?) };
        let run = |o: CompositionObject, name: &HSTRING, from: Option<f32>, to: f32, by: &CubicBezierEasingFunction| -> Result<()> {
            if time.is_zero() {
                return put(&o, name, to);
            }
            let a = c.CreateScalarKeyFrameAnimation()?;
            if let Some(f) = from {
                a.InsertKeyFrame(0.0, f)?;
            }
            a.InsertKeyFrameWithEasingFunction(1.0, to, by)?;
            a.SetDuration(span(time))?;
            if !wait.is_zero() {
                a.SetDelayTime(span(wait))?;
                a.SetDelayBehavior(AnimationDelayBehavior::SetInitialValueBeforeDelay)?;
            }
            o.StartAnimation(name, &a)
        };
        run(self.visual.cast()?, h!("Opacity"), from.map(|l| l.seen), to.seen, &seen)?;
        run(self.brush.Properties()?.cast()?, HAZE, from.map(|l| l.blur), to.blur, &blur)
    }
}

/// Neither starts nor ends at once, so that both can be seen in between.
pub fn even(c: &Compositor) -> Result<CubicBezierEasingFunction> {
    c.CreateCubicBezierEasingFunction(Vector2 { X: 0.4, Y: 0.0 }, Vector2 { X: 0.4, Y: 1.0 })
}

/// Back in sight in `time`, once `after` has passed.
pub fn reappear(v: &impl Interface, (time, after): (Duration, Duration)) -> Result<()> {
    let v: Visual = v.cast()?;
    if time.is_zero() && after.is_zero() {
        v.SetOpacity(1.0)?;
        return put(&v, h!("Opacity"), 1.0);
    }
    let time = time.max(Duration::from_millis(1));
    let (c, all) = (v.Compositor()?, after + time);
    let a = c.CreateScalarKeyFrameAnimation()?;
    a.InsertKeyFrame(0.0, 0.0)?;
    if !after.is_zero() {
        a.InsertKeyFrame((after.as_secs_f32() / all.as_secs_f32()).min(0.999), 0.0)?;
    }
    a.InsertKeyFrameWithEasingFunction(1.0, 1.0, &even(&c)?)?;
    a.SetDuration(span(all))?;
    v.StartAnimation(h!("Opacity"), &a)
}
