//! Springs that can be interrupted at any moment without a jump, and the motion
//! tokens the shell is built from. No OS code.

use std::time::{Duration, Instant};

/// A mass-1 spring. `omega` is the undamped angular frequency in rad/s, `zeta` the damping ratio.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spring {
    pub omega: f32,
    pub zeta: f32,
}

impl Spring {
    pub const fn new(omega: f32, zeta: f32) -> Self {
        Self { omega, zeta }
    }

    /// What Windows calls the period of a spring animation. Despite the name it is not the time of
    /// one oscillation but the inverse of the angular frequency (measured, not documented).
    pub fn period(&self) -> Duration {
        Duration::from_secs_f32(1.0 / self.omega)
    }

    /// Position and velocity `t` seconds after starting at `x0` with velocity `v0`.
    pub fn sample(&self, x0: f32, v0: f32, target: f32, t: f32) -> (f32, f32) {
        let (w, z, d) = (self.omega, self.zeta, x0 - target);
        if t <= 0.0 {
            return (x0, v0);
        }
        if (z - 1.0).abs() < 1e-3 {
            let c = v0 + w * d;
            let e = (-w * t).exp();
            return (target + (d + c * t) * e, (c - w * (d + c * t)) * e);
        }
        if z < 1.0 {
            let wd = w * (1.0 - z * z).sqrt();
            let e = (-z * w * t).exp();
            let b = (v0 + z * w * d) / wd;
            let (s, c) = (wd * t).sin_cos();
            let x = e * (d * c + b * s);
            let v = -z * w * x + e * wd * (b * c - d * s);
            return (target + x, v);
        }
        let q = w * (z * z - 1.0).sqrt();
        let (r1, r2) = (-z * w + q, -z * w - q);
        let c2 = (v0 - r1 * d) / (r2 - r1);
        let c1 = d - c2;
        let (e1, e2) = ((r1 * t).exp(), (r2 * t).exp());
        (target + c1 * e1 + c2 * e2, c1 * r1 * e1 + c2 * r2 * e2)
    }

    /// Time until the envelope is within `eps` of the travelled distance.
    pub fn settle(&self, eps: f32) -> f32 {
        if (self.zeta - 1.0).abs() < 1e-3 {
            // Here the envelope is (1 + x) * exp(-x), so it takes longer than the power alone.
            return (0..8).fold(-eps.ln(), |x, _| x.ln_1p() - eps.ln()) / self.omega;
        }
        let decay = if self.zeta <= 1.0 { self.zeta * self.omega } else { self.omega * (self.zeta - (self.zeta * self.zeta - 1.0).sqrt()) };
        -eps.ln() / decay
    }

    pub fn overshoot(&self) -> f32 {
        if self.zeta >= 1.0 {
            0.0
        } else {
            (-self.zeta * std::f32::consts::PI / (1.0 - self.zeta * self.zeta).sqrt()).exp()
        }
    }
}

/// A value on a spring. Mirrors what the compositor runs, so a new target can start
/// from the exact position and velocity on screen.
#[derive(Clone, Copy, Debug)]
pub struct Animated {
    pub spring: Spring,
    from: f32,
    velocity: f32,
    target: f32,
    start: Instant,
    instant: bool,
}

impl Animated {
    pub fn new(value: f32) -> Self {
        Self { spring: Spring::new(15.0, 1.0), from: value, velocity: 0.0, target: value, start: Instant::now(), instant: true }
    }
    pub fn target(&self) -> f32 {
        self.target
    }
    pub fn at(&self, now: Instant) -> (f32, f32) {
        if self.instant {
            return (self.target, 0.0);
        }
        let t = now.saturating_duration_since(self.start).as_secs_f32();
        if t > self.spring.settle(0.0005) {
            return (self.target, 0.0);
        }
        self.spring.sample(self.from, self.velocity, self.target, t)
    }
    pub fn value(&self, now: Instant) -> f32 {
        self.at(now).0
    }
    /// How long until it is within `eps` of its target and stays there.
    pub fn left(&self, now: Instant, eps: f32) -> Duration {
        if self.settled(now) {
            return Duration::ZERO;
        }
        let gone = now.saturating_duration_since(self.start).as_secs_f32();
        const STEP: f32 = 0.004;
        let steps = ((self.spring.settle(0.0005) - gone) / STEP).max(0.0) as u32;
        let far = |i: &u32| (self.spring.sample(self.from, self.velocity, self.target, gone + *i as f32 * STEP).0 - self.target).abs() > eps;
        let wait = self.start.saturating_duration_since(now);
        (0..=steps).rev().find(far).map_or(Duration::ZERO, |i| wait + Duration::from_secs_f32((i + 1) as f32 * STEP))
    }
    pub fn settled(&self, now: Instant) -> bool {
        self.rests_in(now).is_zero()
    }
    /// How long until it does not move at all any more.
    pub fn rests_in(&self, now: Instant) -> Duration {
        if self.instant {
            return Duration::ZERO;
        }
        (self.start + Duration::from_secs_f32(self.spring.settle(0.0005))).saturating_duration_since(now)
    }
    pub fn set(&mut self, value: f32) {
        *self = Self { target: value, from: value, velocity: 0.0, instant: true, ..*self };
    }
    /// Head for `target`, keeping position and velocity. Returns the starting velocity.
    pub fn go(&mut self, now: Instant, target: f32, spring: Option<Spring>) -> f32 {
        self.go_after(now, target, spring, Duration::ZERO)
    }
    /// The same, but it stays where it is for a while before it sets out.
    pub fn go_after(&mut self, now: Instant, target: f32, spring: Option<Spring>, after: Duration) -> f32 {
        let Some(spring) = spring else {
            self.set(target);
            return 0.0;
        };
        let (x, v) = self.at(now);
        *self = Self { spring, from: x, velocity: v, target, start: now + after, instant: (x - target).abs() < 1e-4 && v.abs() < 1e-3 };
        v
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Style {
    #[default]
    Springy,
    Calm,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Speed {
    Relaxed,
    #[default]
    Normal,
    Snappy,
}

/// Every duration and spring in the shell comes from here.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct Motion {
    pub style: Style,
    pub speed: Speed,
    /// No animations are wanted: everything arrives at once.
    pub reduced: bool,
}

impl Motion {
    fn k(&self) -> f32 {
        match self.speed {
            Speed::Relaxed => 0.72,
            Speed::Normal => 1.0,
            Speed::Snappy => 1.4,
        }
    }
    fn spring(&self, omega: f32, zeta: f32) -> Option<Spring> {
        if self.reduced {
            return None;
        }
        let zeta = if self.style == Style::Calm { 1.0 } else { zeta };
        Some(Spring::new(omega * self.k(), zeta))
    }
    fn time(&self, ms: f32) -> Duration {
        if self.reduced {
            Duration::ZERO
        } else {
            Duration::from_secs_f32(ms / 1000.0 / self.k())
        }
    }
    /// The pill growing into a panel, an island opening.
    pub fn panel(&self) -> Option<Spring> {
        self.spring(15.0, 0.78)
    }
    /// Shrinking back never overshoots: a bounce on the way out reads as a glitch.
    pub fn retreat(&self) -> Option<Spring> {
        self.spring(19.0, 1.0)
    }
    /// Selection rings, dragged things finding their place, icon magnification.
    pub fn follow(&self) -> Option<Spring> {
        self.spring(22.0, 0.82)
    }
    /// One line of a song giving way to the next: slow enough to be seen, done long before the one after it.
    pub fn verse(&self) -> (Option<Spring>, Duration) {
        (self.spring(11.0, 0.85), self.time(240.0))
    }
    pub fn content_in(&self) -> Duration {
        self.time(150.0)
    }
    pub fn content_out(&self) -> Duration {
        self.time(80.0)
    }
    pub fn popover(&self) -> Duration {
        self.time(140.0)
    }
    /// Coming over the edge of the screen. `near` is 1 at the pointer and falls to 0 far from it:
    /// what is close swings the most, so the bar looks fullest where the pointer is.
    pub fn emerge(&self, near: f32) -> Option<Spring> {
        self.spring(23.0 + 4.0 * near, 0.78 - 0.24 * near)
    }
    /// Going back over it.
    pub fn sink(&self) -> Option<Spring> {
        self.spring(18.0, 1.0)
    }
    /// The run-up before that: how fast it sets out the other way, as a part of the whole way each second. With the spring it
    /// gets faster, so it goes equally far back at any speed. What is close to the pointer goes further, and nothing where
    /// it is to be calm.
    pub fn run_up(&self, near: f32) -> Option<f32> {
        self.sink().filter(|_| self.style != Style::Calm).map(|s| s.omega * (0.36 + 0.22 * near))
    }
    /// How long that can be seen.
    pub fn sinking(&self) -> Duration {
        self.time(260.0)
    }
    /// A dock unrolls to both sides of the pointer while it comes over the edge.
    pub fn unroll(&self) -> Option<Spring> {
        self.spring(16.0, 0.84)
    }
    /// And draws itself together again on its way out: slower than it sinks, so that this can be seen.
    pub fn roll_up(&self) -> Option<Spring> {
        self.spring(15.0, 1.0)
    }
    /// An island jumps out of the dock, whole, before it opens.
    pub fn leap(&self) -> Option<Spring> {
        self.spring(23.0, 0.7)
    }
    /// It opens into its panel, slower than it jumps, and that much later.
    pub fn open(&self) -> (Option<Spring>, Duration) {
        (self.spring(14.5, 0.84), self.time(60.0))
    }
    /// And goes back into the dock, sooner than other things shrink, as it has to melt into it at the end.
    pub fn land(&self) -> Option<Spring> {
        self.spring(22.0, 1.0)
    }
    /// While it opens, what it was gives way to what it becomes. How long each of them takes, and when it begins.
    pub fn give_way(&self) -> [(Duration, Duration); 2] {
        [(self.time(190.0), self.time(40.0)), (self.time(280.0), self.time(110.0))]
    }
    /// On the way back it is the panel that gives way, and then the island is there again.
    pub fn take_back(&self) -> [(Duration, Duration); 2] {
        [(self.time(180.0), Duration::ZERO), (self.time(220.0), self.time(90.0))]
    }
    /// When the wave that starts at the pointer gets `far` away from it.
    pub fn wave(&self, far: f32) -> Duration {
        self.time((far / 8.0).clamp(0.0, 120.0))
    }
    /// Something small that was let go, or has just appeared.
    pub fn bounce(&self) -> Option<Spring> {
        self.spring(25.0, 0.42)
    }
    /// What hangs on the pointer swings back.
    pub fn swing(&self) -> Option<Spring> {
        self.spring(13.0, 0.5)
    }
    /// One hop of an icon, from the ground to the ground.
    pub fn hop(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(520.0)
        }
    }
    /// Light spreading from a click.
    pub fn bloom(&self) -> Duration {
        self.time(420.0)
    }
    /// A picture on its way across the screen; not at all for those who like it calm.
    pub fn flight(&self) -> Duration {
        if self.style == Style::Calm {
            Duration::ZERO
        } else {
            self.time(560.0)
        }
    }
    /// Windows on their way to their cards, all at once: they settle, but do not swing far.
    pub fn deal(&self) -> Option<Spring> {
        self.spring(17.0, 0.86)
    }
    /// Hover and press feedback drawn by the app itself.
    pub fn feedback(&self) -> Option<Spring> {
        self.spring(32.0, 1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arrives_and_overshoots_as_configured() {
        let s = Spring::new(15.0, 0.7);
        let peak = (0..2000).map(|i| s.sample(0.0, 0.0, 1.0, i as f32 / 1000.0).0).fold(0.0, f32::max);
        assert!((peak - 1.0 - s.overshoot()).abs() < 1e-3);
        assert!((s.sample(0.0, 0.0, 1.0, 3.0).0 - 1.0).abs() < 1e-4);
    }

    #[test]
    fn leaving_can_be_seen() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            let gone = |part: f32| m.sink().unwrap().sample(0.0, 0.0, 1.0, m.sinking().as_secs_f32() * part).0;
            assert!(gone(0.2) < 0.4 && gone(1.0) > 0.9, "{speed:?}: {} {}", gone(0.2), gone(1.0));
        }
    }

    #[test]
    fn the_bar_lifts_a_little_and_leaves_as_soon_as_before() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            for (near, height) in [(0.0, 2.0..4.0), (1.0, 5.0..8.0)] {
                let at = |part| m.sink().unwrap().sample(0.0, -76.0 * m.run_up(near).unwrap(), 76.0, m.sinking().as_secs_f32() * part);
                assert!(height.contains(&-at(0.08).0), "{:?}", at(0.08));
                assert!(at(0.25).1 > 0.0, "on its way after a quarter of the time");
                assert!((0.9..=1.0).contains(&(at(1.0).0 / 76.0)));
            }
        }
        for m in [Motion { reduced: true, ..Default::default() }, Motion { style: Style::Calm, ..Default::default() }] {
            assert_eq!(m.run_up(1.0), None);
        }
    }
    #[test]
    fn it_is_there_when_it_says_so() {
        let t0 = Instant::now();
        for z in [0.5, 0.78, 1.0, 1.6] {
            let mut a = Animated::new(0.0);
            assert_eq!(a.left(t0, 1.0), Duration::ZERO);
            a.go(t0, 300.0, Some(Spring::new(21.0, z)));
            let there = a.left(t0, 1.0);
            assert!((a.value(t0 + there - Duration::from_millis(4)) - 300.0).abs() > 1.0, "{z}: not sooner");
            for ms in (0..1000).step_by(5) {
                assert!((a.value(t0 + there + Duration::from_millis(ms)) - 300.0).abs() <= 1.0, "{z}: and it stays");
            }
            let later = a.left(t0 + there / 2, 1.0);
            assert!(later.abs_diff(there / 2) <= Duration::from_millis(5), "{z}: {later:?} of {there:?}");
        }
    }
    #[test]
    fn what_has_settled_is_where_it_belongs() {
        for z in [0.5, 0.78, 1.0, 1.6] {
            let s = Spring::new(19.0, z);
            assert!((s.sample(0.0, 0.0, 1.0, s.settle(0.0005)).0 - 1.0).abs() < 0.001, "{z}");
        }
    }
    #[test]
    fn it_waits_before_it_sets_out() {
        let (t0, wait) = (Instant::now(), Duration::from_millis(60));
        let spring = Some(Spring::new(15.0, 0.8));
        let (mut a, mut b) = (Animated::new(40.0), Animated::new(40.0));
        a.go(t0, 500.0, spring);
        b.go_after(t0, 500.0, spring, wait);
        assert_eq!(b.at(t0 + wait / 2), (40.0, 0.0));
        assert!(!b.settled(t0 + wait));
        for ms in [0, 50, 200, 900] {
            let t = Duration::from_millis(ms);
            assert_eq!(a.at(t0 + t), b.at(t0 + wait + t));
        }
        assert_eq!(b.left(t0, 1.0), a.left(t0, 1.0) + wait);
        // Called back before it has moved, it has nowhere to go.
        b.go(t0 + wait / 2, 40.0, spring);
        assert!(b.settled(t0 + wait / 2));
    }
    #[test]
    fn an_island_is_out_of_the_dock_before_it_opens() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            let (open, wait) = m.open();
            let at = |t: Duration| (m.leap().unwrap().sample(0.0, 0.0, 1.0, t.as_secs_f32()).0, open.unwrap().sample(0.0, 0.0, 1.0, t.saturating_sub(wait).as_secs_f32()).0);
            assert!(at(wait).0 > 0.35 && at(wait).1 == 0.0, "{speed:?}: {:?}", at(wait));
            assert!(at(wait * 2).0 > at(wait * 2).1 + 0.4, "{speed:?}: {:?}", at(wait * 2));
            // What it was is gone before all of what it becomes is there.
            let [(out, first), (into, then)] = m.give_way();
            assert!(first + out < then + into);
        }
    }
    #[test]
    fn velocity_is_the_derivative() {
        for z in [0.5, 0.8, 1.0, 1.6] {
            let s = Spring::new(12.0, z);
            let h = 1e-3;
            for t in [0.05f32, 0.2, 0.5] {
                let d = (s.sample(3.0, -4.0, 8.0, t + h).0 - s.sample(3.0, -4.0, 8.0, t - h).0) / (2.0 * h);
                assert!((d - s.sample(3.0, -4.0, 8.0, t).1).abs() < 0.05, "zeta {z} t {t}");
            }
        }
    }

    #[test]
    fn interrupting_does_not_jump() {
        let t0 = Instant::now();
        let mut a = Animated::new(0.0);
        a.go(t0, 100.0, Some(Spring::new(15.0, 0.75)));
        let mid = t0 + Duration::from_millis(90);
        let (x, v) = a.at(mid);
        a.go(mid, 20.0, Some(Spring::new(19.0, 1.0)));
        let (x2, v2) = a.at(mid);
        assert!((x - x2).abs() < 1e-3 && (v - v2).abs() < 1e-2 && v > 0.0);
    }

    #[test]
    fn reduced_motion_is_instant() {
        let m = Motion { reduced: true, ..Default::default() };
        assert!(m.panel().is_none() && m.content_in().is_zero());
        let mut a = Animated::new(0.0);
        a.go(Instant::now(), 5.0, m.panel());
        assert_eq!(a.value(Instant::now()), 5.0);
    }

    #[test]
    fn the_wave_starts_at_the_pointer() {
        let m = Motion::default();
        assert!(m.wave(0.0).is_zero() && m.wave(-5.0).is_zero());
        assert!(m.wave(100.0) < m.wave(300.0) && m.wave(1e6) <= Duration::from_millis(121));
        assert!(m.emerge(1.0).unwrap().overshoot() > m.emerge(0.0).unwrap().overshoot());
    }

    #[test]
    fn a_dock_is_up_before_it_is_unrolled_and_rolls_up_while_it_sinks() {
        for speed in [Speed::Relaxed, Speed::Normal, Speed::Snappy] {
            let m = Motion { speed, ..Default::default() };
            let at = |s: Option<Spring>, part: f32| s.unwrap().sample(0.0, 0.0, 1.0, m.sinking().as_secs_f32() * part).0;
            assert!(at(m.emerge(0.5), 0.4) > at(m.unroll(), 0.4) + 0.15, "{speed:?}");
            assert!(m.unroll().unwrap().overshoot() < 0.01, "a long one would swing over the edges of the screen");
            assert!((0.6..0.99).contains(&at(m.roll_up(), 1.0)), "{speed:?}: {}", at(m.roll_up(), 1.0));
        }
    }

    #[test]
    fn calm_never_overshoots() {
        let m = Motion { style: Style::Calm, ..Default::default() };
        assert_eq!(m.panel().unwrap().overshoot(), 0.0);
        assert_eq!(m.emerge(1.0).unwrap().overshoot(), 0.0);
        assert_eq!(m.unroll().unwrap().overshoot(), 0.0);
        assert!(m.hop().is_zero());
    }
}
