//! What lies under the view of all windows: the desktop out of focus, a card of glass for each window, and the glass below
//! the desktops. The pictures of the windows leave from where those are and lie down on their cards; both are on the same
//! spring, so they arrive as one. On the way back it is the other way round.
use crate::state::State;
use crate::surface::{px, Cx};
use crate::ui::Ui;
use crate::views::overview::{head, plan, HEAD, ROUND};
use nacho_smooth_compose::glass::{fade, fade_late, go, ui_color};
use nacho_smooth_compose::prism::Prism;
use nacho_smooth_compose::thumbs::Flight;
use nacho_smooth_compose::{Backdrop, Bitmap, Gfx, Glass, GlassLook, GlassStyle, Layer, LiquidSource, Shape, SharpImage, Thumbs};
use nacho_smooth_core::{rect, Rect};
use nacho_smooth_motion::Motion;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Graphics::Direct3D11::ID3D11ShaderResourceView;
use windows::UI::Composition::*;
use windows_numerics::Vector2;

/// Corners of the pictures on the cards.
const SHOT_ROUND: f32 = 11.0;
/// So much larger is the picture under the pointer, at each side.
const SWELLS: f32 = 3.0;
/// How far below its place the glass of the desktops comes from.
const RISES: f32 = 70.0;
/// Pixels of a refraction that the processor has to paint: all of them are wanted at once.
const ROUGH: f32 = 90_000.0;

/// What the cards are made of. The windows are still there behind the desktop out of focus, so that is what this glass has to
/// bend, and not what is really behind it. It takes a moment to make, so it is kept.
pub struct Ground {
    style: GlassStyle,
    brush: CompositionBrush,
    _soft: Option<Layer>,
    sharp: Option<SharpImage>,
    /// The same picture on the graphics card, as soon as that has been asked to draw glass.
    bent: Option<ID3D11ShaderResourceView>,
}

impl Ground {
    /// `soft`: the desktop out of focus, if there is a picture. `solid`: nothing is to be seen through.
    #[allow(clippy::too_many_arguments)]
    pub fn new(gfx: &Rc<Gfx>, st: &State, scale: f32, shadow: (f32, f32), look: GlassLook, screen: (f32, f32), soft: Option<SharpImage>, prism: Option<&Prism>, solid: bool) -> Result<Ground> {
        let plain = gfx.compositor.CreateColorBrushWithColor(ui_color(st.pal.solid))?.cast()?;
        let sharp = soft.filter(|_| !solid);
        let bent = sharp.as_ref().zip(prism).and_then(|(s, p)| p.picture(s).ok());
        let (layer, brush) = match &sharp {
            Some(s) => {
                let (b, l) = (Bitmap::new(s.w, s.h, s.bgra.to_vec()), gfx.layer()?);
                l.paint(b.w as f32, b.h as f32, 1.0, |p| p.image(&b, p.area(), 0.0, 1.0))?;
                l.stretch()?;
                let brush: CompositionBrush = l.brush().cast()?;
                (Some(l), brush)
            }
            None => (None, plain),
        };
        let backdrop = if sharp.is_some() { Backdrop::Wallpaper(brush.clone()) } else { Backdrop::Solid };
        let liquid = match &sharp {
            Some(_) if bent.is_some() => LiquidSource::Live,
            Some(s) => LiquidSource::Wallpaper(Arc::new(s.clone())),
            None => LiquidSource::None,
        };
        let mut style = GlassStyle::new(gfx, backdrop, scale, shadow, (0.0, 1.0), look, liquid, screen)?;
        style.pixels = ROUGH;
        Ok(Ground { style, brush, _soft: layer, sharp, bent })
    }
    /// Whether it could be made better now that the graphics card draws glass anyway.
    pub fn outdated(&self, prism: Option<&Prism>) -> bool {
        self.bent.is_none() && self.sharp.is_some() && prism.is_some()
    }
}

struct Card {
    win: isize,
    glass: Glass,
    holder: ContainerVisual,
    head: Layer,
    /// What is painted on it: when that changes, it is painted again.
    says: (String, bool, (i32, i32)),
    /// The place of the window, in pixels of the overlay.
    home: Option<Rect>,
    to: Rect,
    shot: Rect,
    /// Where the glass was when the graphics card drew it.
    drawn: Option<Rect>,
}

pub struct Deck {
    pub root: ContainerVisual,
    wall: SpriteVisual,
    shade: SpriteVisual,
    glasses: ContainerVisual,
    cards: Vec<Card>,
    shelf: Glass,
    shelf_drawn: Option<Rect>,
    /// Those of windows that were closed, on their way out.
    gone: Vec<Glass>,
    /// When nothing is left of it, once it is on its way back.
    until: Option<Instant>,
}

/// Bend what is behind the glass where it is heading. Until it is there, that is stretched along with it.
fn bend(g: &Glass, drawn: &mut Option<Rect>, ground: &Ground, prism: Option<&Prism>, screen: (f32, f32)) {
    let (Some(from), Some(prism)) = (&ground.bent, prism) else { return };
    let to = g.target();
    if *drawn != Some(to.rect) && g.update_liquid(to, prism, from, screen, &[], 0.0).is_ok() {
        *drawn = Some(to.rect);
    }
}

impl Deck {
    pub fn new(cx: &Cx, ground: &Ground, screen: (f32, f32)) -> Result<Deck> {
        let c = &cx.gfx.compositor;
        let (root, glasses) = (c.CreateContainerVisual()?, c.CreateContainerVisual()?);
        let (wall, shade) = (c.CreateSpriteVisual()?, c.CreateSpriteVisual()?);
        let whole = Vector2 { X: screen.0, Y: screen.1 };
        wall.SetBrush(&ground.brush)?;
        // Titles have to be read on any picture.
        shade.SetBrush(&c.CreateColorBrushWithColor(ui_color(cx.st.pal.solid.alpha(if cx.st.pal.dark { 0.42 } else { 0.34 })))?)?;
        for v in [&wall, &shade] {
            v.SetSize(whole)?;
            v.SetOpacity(0.0)?;
            root.Children()?.InsertAtTop(v)?;
        }
        root.Children()?.InsertAtTop(&glasses)?;
        let shelf = Glass::new(cx.gfx, screen)?;
        shelf.style(&ground.style, &cx.st.pal)?;
        glasses.Children()?.InsertAtTop(&shelf.root)?;
        Ok(Deck { root, wall, shade, glasses, cards: vec![], shelf, shelf_drawn: None, gone: vec![], until: None })
    }
    /// Whether it is on its way back.
    pub fn leaves(&self) -> bool {
        self.until.is_some()
    }
    /// Bring the cards in line with the windows. `at`: where the page is, and `origin` the corner of the screen on the desktop.
    #[allow(clippy::too_many_arguments)]
    pub fn arrange(&mut self, cx: &Cx, ground: &Ground, prism: Option<&Prism>, thumbs: &mut Thumbs, at: Rect, origin: (i32, i32), screen: (f32, f32)) -> Result<()> {
        let (st, k, motion) = (cx.st, cx.scale, cx.motion);
        let first = self.cards.is_empty() && !self.shelf.visible() && !self.shelf.leaving();
        let again = self.until.take().is_some();
        if first || again {
            fade(&self.wall, None, 1.0, motion.content_in(), Duration::ZERO)?;
            fade(&self.shade, None, 1.0, motion.popover().mul_f32(1.6), Duration::ZERO)?;
        }
        let p = plan(st, cx.ctx);
        let place = |r: Rect| px(if st.rtl { r.mirror(at.w) } else { r }.offset(at.x, at.y), k);
        let spring = if first || again { motion.deal() } else { motion.follow() };

        let mut old = std::mem::take(&mut self.cards);
        for (win, card, shot) in &p.cards {
            let (to, shot) = (place(*card), place(*shot));
            let shape = Shape { rect: to, radius: ROUND * st.cfg.look.corners / 100.0 * k };
            let mut c = match old.iter().position(|c| c.win == *win) {
                Some(i) => old.remove(i),
                None => {
                    let home = st.deck.iter().find(|d| d.win == *win).and_then(|d| d.from).map(|r| r.offset(-origin.0 as f32, -origin.1 as f32));
                    let glass = Glass::new(cx.gfx, screen)?;
                    glass.style(&ground.style, &st.pal)?;
                    let (holder, head) = (cx.gfx.compositor.CreateContainerVisual()?, cx.gfx.layer()?);
                    holder.Children()?.InsertAtTop(&head.visual)?;
                    glass.content.Children()?.InsertAtTop(&holder)?;
                    self.glasses.Children()?.InsertAtTop(&glass.root)?;
                    // A minimised window has no place to come from.
                    let from = home.unwrap_or_else(|| to.center(to.w * 0.9, to.h * 0.9));
                    // Nothing is painted for a place that it leaves at once.
                    glass.bare(true, Duration::ZERO)?;
                    glass.move_to(Shape { rect: from, radius: 8.0 * k }, None)?;
                    Card { win: *win, glass, holder, head, says: Default::default(), home, to, shot, drawn: None }
                }
            };
            (c.to, c.shot) = (to, shot);
            c.write(cx)?;
            if c.glass.leaving() || !c.glass.visible() {
                c.glass.fade_in(motion.content_in())?;
            }
            c.glass.move_to(shape, spring)?;
            c.glass.bare(false, Duration::ZERO)?;
            bend(&c.glass, &mut c.drawn, ground, prism, screen);
            self.cards.push(c);
        }
        for c in old {
            c.glass.pop_out(motion.popover())?;
            self.gone.push(c.glass);
        }

        let shelf = Shape { rect: place(p.shelf), radius: ROUND * st.cfg.look.corners / 100.0 * k };
        // At once: what is on it does not wait for it either.
        self.shelf.move_to(shelf, None)?;
        if first || again {
            rise(&self.shelf, motion, k)?;
        }
        bend(&self.shelf, &mut self.shelf_drawn, ground, prism, screen);

        // Those in front have to lie above the others on their way.
        let mut order: Vec<&Card> = self.cards.iter().collect();
        order.sort_by_key(|c| std::cmp::Reverse(st.wins.iter().position(|w| w.hwnd == c.win)));
        let swells = |c: &Card| if st.pointed == Some(c.win) && !motion.reduced { -(SWELLS * k).round() } else { 0.0 };
        let list: Vec<Flight> = order.iter().map(|c| Flight { source: c.win, from: c.home, to: c.shot.inset(swells(c), swells(c)) }).collect();
        if first || again || !thumbs.shows(&list.iter().map(|f| (f.source, f.to)).collect::<Vec<_>>()) {
            thumbs.fly(&list, SHOT_ROUND * k, spring, motion.content_in());
        }
        Ok(())
    }
    /// Everything goes back to where it came from, `front` above the others.
    pub fn leave(&mut self, motion: Motion, thumbs: &mut Thumbs, front: Option<isize>, scale: f32) -> Result<()> {
        if self.until.is_some() {
            return Ok(());
        }
        let (now, on, out, wait) = (Instant::now(), motion.land(), motion.sinking(), motion.content_out());
        let homes: Vec<(isize, Option<Rect>)> = self.cards.iter().map(|c| (c.win, c.home)).collect();
        thumbs.fly_home(&homes, front, on, motion.popover());
        for c in &self.cards {
            if let Some(home) = c.home {
                c.glass.move_to(Shape { rect: home, radius: 8.0 * scale }, on)?;
            }
            c.glass.fade_out(motion.popover())?;
        }
        sink(&self.shelf, motion, scale)?;
        // Not before the pictures are nearly there: the windows themselves are right behind it.
        fade_late(&self.wall, 0.0, out, wait)?;
        fade_late(&self.shade, 0.0, out, wait)?;
        let there = self.cards.iter().filter(|c| c.home.is_some()).map(|c| c.glass.left(now)).max().unwrap_or_default();
        self.until = Some(now + there.max(wait + out));
        Ok(())
    }
    /// Finish what was scheduled: `None` once all of it is gone, otherwise when to look again, if at all.
    pub fn tick(&mut self, now: Instant) -> Option<Option<Instant>> {
        if self.until.is_some_and(|t| now >= t) {
            return None;
        }
        let glasses = &self.glasses;
        let mut next = self.until;
        self.gone.retain(|g| match g.tick(now).ok().flatten() {
            Some(t) => {
                next = Some(next.map_or(t, |n| n.min(t)));
                true
            }
            None => {
                let _ = glasses.Children().and_then(|c| c.Remove(&g.root));
                false
            }
        });
        Some(next)
    }
    /// Show the pictures once more where they belong, after the window manager has started over.
    pub fn show_again(&self, thumbs: &mut Thumbs, scale: f32) {
        let list: Vec<Flight> = self.cards.iter().map(|c| Flight { source: c.win, from: None, to: c.shot }).collect();
        thumbs.fly(&list, SHOT_ROUND * scale, None, Duration::ZERO);
    }
}

impl Card {
    /// The icon and the title, if they are not what is on it already.
    fn write(&mut self, cx: &Cx) -> Result<()> {
        let st = cx.st;
        let title = st.wins.iter().find(|w| w.hwnd == self.win).map_or(String::new(), |w| w.title.clone());
        let icon = st.owner.get(&self.win).is_some_and(|id| st.app_icon(id).is_some());
        let says = (title, icon, (self.to.w as i32, self.to.h as i32));
        if self.says == says && !self.head.stale() {
            return Ok(());
        }
        self.glass.pin(&self.holder, self.to.w, self.to.h)?;
        self.head.paint(self.to.w / cx.scale, HEAD, cx.scale, |p| {
            let ui = Ui::new(p, st, cx.ctx);
            head(&ui, self.win);
            ui.done();
        })?;
        self.says = says;
        Ok(())
    }
}

/// Come into sight from below, or turn around on the way there.
pub fn rise(g: &Glass, motion: Motion, scale: f32) -> Result<()> {
    let hidden = !g.leaving();
    g.fade_in(motion.content_in())?;
    go(&g.root, h!("Offset.Y"), motion.deal().filter(|_| hidden).map(|_| RISES * scale), 0.0, motion.deal(), Duration::ZERO)
}
pub fn sink(g: &Glass, motion: Motion, scale: f32) -> Result<()> {
    if let Some(on) = motion.retreat() {
        go(&g.root, h!("Offset.Y"), None, RISES * scale, Some(on), Duration::ZERO)?;
    }
    g.fade_out(motion.popover())
}
/// Whether a point of the screen is on the glass below the desktops, in units of the interface.
pub fn on_shelf(st: &State, ctx: crate::ui::Ctx, (x, y): (f32, f32)) -> bool {
    let (p, at) = (plan(st, ctx).shelf, crate::layout::free(st, ctx));
    let r = if st.rtl { p.mirror(at.w) } else { p };
    rect(r.x + at.x, r.y + at.y, r.w, r.h).contains(x, y)
}
