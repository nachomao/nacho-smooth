//! Live pictures of other windows, drawn by the window manager on top of everything else in ours.
use nacho_smooth_motion::{Animated, Spring};
use nacho_smooth_shapes::{rect, Rect};
use std::ffi::c_void;
use std::time::{Duration, Instant};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::DirectComposition::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::LibraryLoader::*;
use windows_numerics::Matrix3x2;

type Shared = unsafe extern "system" fn(HWND, HWND, u32, *const DWM_THUMBNAIL_PROPERTIES, *mut c_void, *mut *mut c_void, *mut isize) -> HRESULT;

/// Not in the documentation, but what the system's own window switcher is made of. Without it
/// the pictures still work, only their corners are square.
fn shared() -> Option<Shared> {
    unsafe {
        let f = GetProcAddress(GetModuleHandleW(w!("dwmapi.dll")).ok()?, PCSTR(147 as _))?;
        Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Shared>(f))
    }
}

/// Goes with every change to a picture that `shared` has made, or Windows refuses it.
const ENABLE_3D: u32 = 0x400_0000;

struct Tree {
    dev: IDCompositionDesktopDevice,
    host: IDCompositionVisual2,
    _target: IDCompositionTarget,
}

impl Tree {
    fn new(win: HWND) -> Option<Tree> {
        unsafe {
            (|| -> Result<Tree> {
                let dev: IDCompositionDesktopDevice = DCompositionCreateDevice2(None)?;
                let _target = dev.CreateTargetForHwnd(win, true)?;
                let host = dev.CreateVisual()?;
                _target.SetRoot(&host)?;
                Ok(Tree { dev, host, _target })
            })()
            .ok()
        }
    }
    fn valid(&self) -> bool {
        unsafe {
            match self.dev.cast::<IDCompositionDevice>() {
                Ok(d) => d.CheckDeviceState().is_ok_and(|ok| ok.as_bool()),
                Err(_) => true,
            }
        }
    }
}

pub struct Thumbs {
    win: HWND,
    tree: Option<Tree>,
    shown: Vec<Pic>,
    /// The last list applied on the current tree, including windows DWM refused to register.
    wanted: Vec<(isize, Rect)>,
}

struct Pic {
    source: isize,
    /// The place it was given, and the part of it that it fills.
    at: Rect,
    fills: Rect,
    id: isize,
    /// Only with rounded corners.
    page: Option<Page>,
    /// Where it is now, if it goes from place to place: left, top, width, height.
    way: Option<[Animated; 4]>,
    light: Light,
}

/// A picture whose corners are cut by us.
struct Page {
    visual: IDCompositionVisual2,
    clip: IDCompositionRectangleClip,
}

/// A window on its way to a place, or out of it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Flight {
    pub source: isize,
    /// Where it sets out from if it is not on its way already. Without one it comes into sight where it goes.
    pub from: Option<Rect>,
    /// The place it is fitted into.
    pub to: Rect,
}

#[derive(Debug, PartialEq)]
enum Recovery {
    /// Committed cleanly, or nothing needed DirectComposition.
    Done,
    /// Device failed on first try: drop it, build a fresh one, and try rounded thumbnails again.
    Rebuild,
    /// Still failing after a rebuild: drop it and fall back to plain DWM thumbnails.
    Plain,
}

fn after_commit(ok: bool, rebuilt: bool) -> Recovery {
    if ok {
        Recovery::Done
    } else if !rebuilt {
        Recovery::Rebuild
    } else {
        Recovery::Plain
    }
}

fn settled(tree_valid: bool, wanted: &[(isize, Rect)], list: &[(isize, Rect)]) -> bool {
    tree_valid && wanted == list
}

impl Thumbs {
    pub fn new(win: isize) -> Thumbs {
        Thumbs { win: HWND(win as _), tree: None, shown: vec![], wanted: vec![] }
    }
    /// Whether the composition device, if created, is still valid.
    pub fn healthy(&self) -> bool {
        self.tree.as_ref().is_none_or(Tree::valid)
    }
    fn tree(&mut self) -> Option<&Tree> {
        if !self.healthy() {
            self.tree = None;
        }
        if self.tree.is_none() {
            self.tree = Tree::new(self.win);
        }
        self.tree.as_ref()
    }
    /// Whether this exact list has already been applied on a healthy device.
    pub fn shows(&self, list: &[(isize, Rect)]) -> bool {
        settled(self.healthy(), &self.wanted, list)
    }
    /// Drop the composition device so the next preview builds a fresh one after a display or DWM reset.
    pub fn recover(&mut self) {
        self.clear();
        self.tree = None;
    }
    /// Show exactly these windows at these places, in pixels of our window. Each is fitted inside its place.
    pub fn show(&mut self, list: &[(isize, Rect)], radius: f32) {
        if !self.healthy() {
            self.recover();
        }
        if self.wanted == list {
            return;
        }
        self.apply(list, radius, true);
        let mut rebuilt = false;
        loop {
            let ok = self.tree.as_ref().is_none_or(|t| unsafe { t.dev.Commit() }.is_ok());
            match after_commit(ok, rebuilt) {
                Recovery::Done => break,
                Recovery::Rebuild => {
                    rebuilt = true;
                    self.recover();
                    self.apply(list, radius, true);
                }
                Recovery::Plain => {
                    self.recover();
                    self.apply(list, radius, false);
                    break;
                }
            }
        }
        self.wanted.clear();
        self.wanted.extend_from_slice(list);
    }
    fn apply(&mut self, list: &[(isize, Rect)], radius: f32, rounded: bool) {
        let mut old = std::mem::take(&mut self.shown);
        for (source, at) in list {
            // Starting over makes it blink, so one that has only moved is moved. Rounding to whole
            // pixels may have changed its size by one.
            let same = |p: &Pic| p.source == *source && p.way.is_none() && (p.at.w - at.w).abs() < 1.5 && (p.at.h - at.h).abs() < 1.5;
            let pic = match old.iter().position(same) {
                Some(i) => Some(old.remove(i).moved(*at)),
                None => self.add(*source, *at, radius, rounded),
            };
            self.shown.extend(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
    }
    /// Send exactly these windows to their places, the lowest one first. Those that are there already set out from where
    /// they are, however fast they move, and the others from where they are said to be. `time`: how long it takes to
    /// come into sight, or to leave it.
    pub fn fly(&mut self, list: &[Flight], radius: f32, spring: Option<Spring>, time: Duration) {
        if !self.healthy() {
            self.recover();
        }
        let now = Instant::now();
        let mut old = std::mem::take(&mut self.shown);
        for f in list {
            let known = old.iter().position(|p| p.source == f.source).map(|i| old.remove(i));
            let fresh = known.is_none();
            let Some(mut pic) = known.or_else(|| self.add(f.source, f.to, radius, true)) else { continue };
            if let Some(t) = self.tree.as_ref() {
                if pic.head_for(t, now, f, fresh, spring).is_err() {
                    pic.way = None;
                    pic.put();
                }
                if fresh && f.from.is_none() {
                    pic.light = Light::new(0.0);
                }
                // One that was on its way out turns around as well.
                pic.fade(t, now, 1.0, time);
            }
            self.shown.push(pic);
        }
        for p in old {
            self.drop_pic(p);
        }
        self.wanted.clear();
        self.wanted.extend(list.iter().map(|f| (f.source, f.to)));
        self.commit();
    }
    /// Send them back to where their windows are, `front` above all others. Those without a place go out of sight where
    /// they are.
    pub fn fly_home(&mut self, home: &[(isize, Option<Rect>)], front: Option<isize>, spring: Option<Spring>, time: Duration) {
        let now = Instant::now();
        let Some(t) = &self.tree else { return self.clear() };
        for p in &mut self.shown {
            match home.iter().find(|h| h.0 == p.source).and_then(|h| h.1) {
                Some(to) => _ = p.head_for(t, now, &Flight { source: p.source, from: None, to }, false, spring),
                None => p.fade(t, now, 0.0, time),
            }
            if let Some(v) = p.page.as_ref().filter(|_| front == Some(p.source)) {
                unsafe {
                    let _ = t.host.RemoveVisual(&v.visual);
                    let _ = t.host.AddVisual(&v.visual, false, None);
                }
            }
        }
        self.wanted.clear();
        self.commit();
    }
    fn commit(&self) {
        if let Some(t) = &self.tree {
            // A device that is lost now is found out about by `healthy`.
            let _ = unsafe { t.dev.Commit() };
        }
    }
    /// Whether any of these windows is on show.
    pub fn any(&self, list: &[(isize, Rect)]) -> bool {
        self.shown.iter().any(|p| list.iter().any(|l| l.0 == p.source))
    }
    pub fn clear(&mut self) {
        self.wanted.clear();
        if self.shown.is_empty() {
            if !self.healthy() {
                self.tree = None;
            }
            return;
        }
        for p in std::mem::take(&mut self.shown) {
            self.drop_pic(p);
        }
        if let Some(t) = &self.tree {
            if !t.valid() || unsafe { t.dev.Commit() }.is_err() {
                self.tree = None;
            }
        }
    }
    fn drop_pic(&self, p: Pic) {
        unsafe {
            let _ = DwmUnregisterThumbnail(p.id);
            if let (Some(v), Some(t)) = (p.page, &self.tree) {
                let _ = t.host.RemoveVisual(&v.visual);
            }
        }
    }
    fn add(&mut self, src: isize, at: Rect, radius: f32, rounded: bool) -> Option<Pic> {
        let win = self.win;
        let source = HWND(src as _);
        unsafe {
            let plain = DwmRegisterThumbnail(win, source).ok()?;
            let size = DwmQueryThumbnailSourceSize(plain).unwrap_or_default();
            if size.cx <= 0 || size.cy <= 0 {
                let _ = DwmUnregisterThumbnail(plain);
                return None;
            }
            let q = fit((size.cx as f32, size.cy as f32), at);
            let whole = RECT { left: 0, top: 0, right: size.cx, bottom: size.cy };
            if rounded {
                if let (Some(f), Some(t)) = (shared(), self.tree()) {
                    // Windows makes it small. Shrunk by the compositor, text loses whole rows of pixels.
                    let p = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION | DWM_TNP_RECTSOURCE | DWM_TNP_OPACITY | ENABLE_3D,
                        rcDestination: RECT { left: 0, top: 0, right: q.w as i32, bottom: q.h as i32 },
                        rcSource: whole,
                        opacity: 255,
                        fVisible: true.into(),
                        ..Default::default()
                    };
                    let (mut v, mut id) = (std::ptr::null_mut(), 0isize);
                    if f(win, source, 2, &p, t.dev.as_raw(), &mut v, &mut id).is_ok() && !v.is_null() {
                        let v = IUnknown::from_raw(v);
                        if let Ok(page) = place(t, &v, q, radius) {
                            let _ = DwmUnregisterThumbnail(plain);
                            return Some(Pic { source: src, at, fills: q, id, page: Some(page), way: None, light: Light::new(1.0) });
                        }
                        let _ = DwmUnregisterThumbnail(id);
                    }
                }
            }
            let p = Pic { source: src, at, fills: q, id: plain, page: None, way: None, light: Light::new(1.0) };
            p.put();
            Some(p)
        }
    }
}

impl Pic {
    /// Go to a place on a spring. The window manager draws it as large as it will be there, and the compositor stretches it
    /// until it has arrived.
    fn head_for(&mut self, t: &Tree, now: Instant, f: &Flight, fresh: bool, spring: Option<Spring>) -> Result<()> {
        const SMALLER: f32 = 0.9;
        let source = unsafe { DwmQueryThumbnailSourceSize(self.id) }.map_or((self.fills.w, self.fills.h), |s| (s.cx as f32, s.cy as f32));
        let q = fit(source, f.to);
        let mut way = self.way.unwrap_or_else(|| parts(self.fills).map(Animated::new));
        if fresh {
            way = parts(f.from.unwrap_or_else(|| q.center(q.w * SMALLER, q.h * SMALLER))).map(Animated::new);
        }
        (self.at, self.fills) = (f.to, q);
        let Some(page) = &self.page else {
            self.put();
            return Ok(());
        };
        unsafe {
            let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_RECTDESTINATION | ENABLE_3D, rcDestination: RECT { left: 0, top: 0, right: q.w as i32, bottom: q.h as i32 }, ..Default::default() };
            DwmUpdateThumbnailProperties(self.id, &p)?;
            page.clip.SetRight2(q.w)?;
            page.clip.SetBottom2(q.h)?;
            for (a, to) in way.iter_mut().zip(parts(q)) {
                a.go(now, to, spring);
            }
            let m = t.dev.CreateMatrixTransform()?;
            for ((a, k), (row, column)) in way.iter().zip([1.0, 1.0, 1.0 / q.w, 1.0 / q.h]).zip([(2, 0), (2, 1), (0, 0), (1, 1)]) {
                if a.settled(now) {
                    m.SetMatrixElement2(row, column, a.target() * k)?;
                } else {
                    m.SetMatrixElement(row, column, &track(t, a, now, k)?)?;
                }
            }
            page.visual.SetTransform(&m)?;
        }
        self.way = Some(way);
        Ok(())
    }
    fn moved(mut self, at: Rect) -> Pic {
        let q = at.center(self.fills.w, self.fills.h);
        // Between two pixels it would be blurred.
        self.fills = rect(q.x.round(), q.y.round(), q.w, q.h);
        self.at = at;
        self.put();
        self
    }
    fn put(&self) {
        let q = self.fills;
        unsafe {
            let _ = match &self.page {
                Some(v) => v.visual.SetTransform2(&Matrix3x2::translation(q.x, q.y)),
                None => {
                    let to = RECT { left: q.x as i32, top: q.y as i32, right: q.right() as i32, bottom: q.bottom() as i32 };
                    let p = DWM_THUMBNAIL_PROPERTIES { dwFlags: DWM_TNP_VISIBLE | DWM_TNP_RECTDESTINATION, rcDestination: to, fVisible: true.into(), ..Default::default() };
                    DwmUpdateThumbnailProperties(self.id, &p)
                }
            };
        }
    }
    /// Come into sight or leave it, from however much of it can be seen now.
    fn fade(&mut self, t: &Tree, now: Instant, to: f32, time: Duration) {
        let from = self.light.at(now);
        self.light = Light { from, to, since: now, time };
        let Some(page) = self.page.as_ref().filter(|_| from != to) else { return };
        let go = || -> Result<()> {
            unsafe {
                let v: IDCompositionVisual3 = page.visual.cast()?;
                if time.is_zero() {
                    return v.SetOpacity2(to);
                }
                let (a, s) = (t.dev.CreateAnimation()?, time.as_secs_f32());
                // As `Light::at` has it.
                a.AddCubic(0.0, from, 2.0 * (to - from) / s, (from - to) / (s * s), 0.0)?;
                a.End(s as f64, to)?;
                v.SetOpacity(&a)
            }
        };
        let _ = go();
    }
}

/// How much of a picture can be seen, and how that changes: fast at first.
#[derive(Clone, Copy, Debug)]
struct Light {
    from: f32,
    to: f32,
    since: Instant,
    time: Duration,
}
impl Light {
    fn new(v: f32) -> Light {
        Light { from: v, to: v, since: Instant::now(), time: Duration::ZERO }
    }
    fn at(&self, now: Instant) -> f32 {
        let gone = now.saturating_duration_since(self.since);
        if gone >= self.time {
            return self.to;
        }
        let u = gone.as_secs_f32() / self.time.as_secs_f32();
        self.from + (self.to - self.from) * (2.0 - u) * u
    }
}

/// Where a picture of that size goes inside a place: never larger than it is, and on whole pixels.
fn fit((w, h): (f32, f32), at: Rect) -> Rect {
    let k = (at.w / w).min(at.h / h).min(1.0);
    let q = at.center((w * k).round().max(1.0), (h * k).round().max(1.0));
    rect(q.x.round(), q.y.round(), q.w, q.h)
}
fn parts(r: Rect) -> [f32; 4] {
    [r.x, r.y, r.w, r.h]
}
/// A piece of a movement, `long` seconds from `from` on, as the curve that has its ends and the speed at both: what is
/// multiplied with 1, t, the square of t and its cube.
fn curve(a: &Animated, now: Instant, from: f32, long: f32) -> [f32; 4] {
    let at = |t: f32| a.at(now + Duration::from_secs_f32(t));
    let ((x0, v0), (x1, v1)) = (at(from), at(from + long));
    let d = x1 - x0;
    [x0, v0, (3.0 * d / long - 2.0 * v0 - v1) / long, (v0 + v1 - 2.0 * d / long) / (long * long)]
}
/// The same spring as the glass below is on, for a compositor that has none.
unsafe fn track(t: &Tree, a: &Animated, now: Instant, k: f32) -> Result<IDCompositionAnimation> {
    const STEP: f32 = 1.0 / 40.0;
    let x = t.dev.CreateAnimation()?;
    let n = (a.rests_in(now).as_secs_f32() / STEP).ceil().max(1.0) as u32;
    for i in 0..n {
        let from = i as f32 * STEP;
        let [c0, c1, c2, c3] = curve(a, now, from, STEP);
        x.AddCubic(from as f64, c0 * k, c1 * k, c2 * k, c3 * k)?;
    }
    x.End((n as f32 * STEP) as f64, a.target() * k)?;
    Ok(x)
}

fn place(t: &Tree, v: &IUnknown, at: Rect, radius: f32) -> Result<Page> {
    unsafe {
        let v: IDCompositionVisual2 = v.cast()?;
        let clip = t.dev.CreateRectangleClip()?;
        clip.SetLeft2(0.0)?;
        clip.SetTop2(0.0)?;
        clip.SetRight2(at.w)?;
        clip.SetBottom2(at.h)?;
        clip.SetTopLeftRadiusX2(radius)?;
        clip.SetTopLeftRadiusY2(radius)?;
        clip.SetTopRightRadiusX2(radius)?;
        clip.SetTopRightRadiusY2(radius)?;
        clip.SetBottomLeftRadiusX2(radius)?;
        clip.SetBottomLeftRadiusY2(radius)?;
        clip.SetBottomRightRadiusX2(radius)?;
        clip.SetBottomRightRadiusY2(radius)?;
        let page = t.dev.CreateVisual()?;
        page.SetTransform2(&Matrix3x2::translation(at.x, at.y))?;
        page.SetClip(&clip)?;
        page.AddVisual(&v, false, None)?;
        t.host.AddVisual(&page, false, None)?;
        Ok(Page { visual: page, clip })
    }
}

impl Drop for Thumbs {
    fn drop(&mut self) {
        self.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_that_turns_around_goes_on_from_what_can_be_seen() {
        let (now, ms) = (Instant::now(), Duration::from_millis);
        let out = Light { from: 1.0, to: 0.0, since: now, time: ms(100) };
        assert_eq!((out.at(now), out.at(now + ms(100)), out.at(now + ms(500))), (1.0, 0.0, 0.0));
        let half = out.at(now + ms(50));
        assert!((0.2..0.3).contains(&half), "{half}");
        let back = Light { from: half, to: 1.0, since: now + ms(50), time: ms(100) };
        assert_eq!((back.at(now + ms(50)), back.at(now + ms(150))), (half, 1.0));
    }
    #[test]
    fn a_picture_follows_the_spring_of_its_glass() {
        let start = Instant::now();
        let mut a = Animated::new(100.0);
        a.go(start, 900.0, Some(Spring::new(17.0, 0.86)));
        const STEP: f32 = 1.0 / 40.0;
        let mut last = 100.0;
        for i in 0..24 {
            let from = i as f32 * STEP;
            let [c0, c1, c2, c3] = curve(&a, start, from, STEP);
            assert!((c0 - last).abs() < 0.1, "one piece begins where the other ends");
            for n in 0..=5 {
                let t = STEP * n as f32 / 5.0;
                let there = a.value(start + Duration::from_secs_f32(from + t));
                assert!((c0 + c1 * t + c2 * t * t + c3 * t * t * t - there).abs() < 1.0, "{i} {n}: {there}");
            }
            last = c0 + c1 * STEP + c2 * STEP * STEP + c3 * STEP.powi(3);
        }
    }
    #[test]
    fn pictures_are_never_larger_than_their_windows() {
        assert_eq!(fit((400.0, 200.0), rect(10.0, 10.0, 200.0, 200.0)), rect(10.0, 60.0, 200.0, 100.0));
        assert_eq!(fit((100.0, 50.0), rect(0.0, 0.0, 200.0, 200.0)), rect(50.0, 75.0, 100.0, 50.0));
    }
    #[test]
    fn commit_failure_rebuilds_once_then_falls_back_to_plain() {
        assert_eq!(after_commit(true, false), Recovery::Done);
        assert_eq!(after_commit(true, true), Recovery::Done);
        assert_eq!(after_commit(false, false), Recovery::Rebuild);
        assert_eq!(after_commit(false, true), Recovery::Plain);
    }

    #[test]
    fn settled_list_requires_a_healthy_device_and_matching_targets() {
        let a = [(1, rect(0.0, 0.0, 100.0, 60.0))];
        let b = [(2, rect(0.0, 0.0, 100.0, 60.0))];
        assert!(settled(true, &a, &a));
        assert!(!settled(false, &a, &a), "a lost device must rebuild even for the same list");
        assert!(!settled(true, &a, &b));
        assert!(!settled(true, &[], &a));
    }
}
