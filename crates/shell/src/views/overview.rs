//! Win+Tab: every window of the desktop on a card of glass, and the virtual desktops below them.
use crate::state::*;
use crate::ui::*;
use nacho_smooth_core::i18n::tr;
use nacho_smooth_core::overview::{deal, Card};
use nacho_smooth_core::{rect, Rect};

const CARD: Card = Card { gap: 20.0, head: 36.0, pad: 8.0, least: 150.0, most: 470.0 };
/// Corners of a card, and of the glass below the desktops.
pub const ROUND: f32 = 18.0;
/// How far the cards stay from the edges.
const SIDE: f32 = 44.0;
const TOP: f32 = 26.0;
/// The picture of a desktop: how high it is, the name above it, and what is around both.
const DESK: f32 = 84.0;
const NAME: f32 = 24.0;
const PAD: f32 = 12.0;

/// Where everything goes, in units of the page and as it is read from the left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Plan {
    /// Of each window its card, and its picture on that.
    pub cards: Vec<(isize, Rect, Rect)>,
    /// The glass below the desktops.
    pub shelf: Rect,
    /// Their pictures, and the place for another one.
    pub desks: Vec<Rect>,
    pub add: Rect,
}

pub fn plan(st: &State, ctx: Ctx) -> Plan {
    let page = crate::layout::free(st, ctx);
    let n = st.desks.all.len() as f32 + 1.0;
    let all = page.w - 2.0 * SIDE - PAD;
    let w = (DESK * ctx.w / ctx.h).clamp(DESK * 0.6, DESK * 2.4).min(all / n - PAD).max(8.0).floor();
    let shelf = rect(((page.w - n * (w + PAD) - PAD) / 2.0).round(), page.h - DESK - NAME - 2.0 * PAD - 8.0, n * (w + PAD) + PAD, DESK + NAME + 2.0 * PAD - 4.0);
    let desk = |i: usize| rect(shelf.x + PAD + i as f32 * (w + PAD), shelf.y + PAD + NAME - 4.0, w, DESK);
    let room = rect(SIDE, TOP, page.w - 2.0 * SIDE, shelf.y - TOP - 22.0);
    let sizes: Vec<_> = st.deck.iter().map(|d| d.size).collect();
    let cards = st.deck.iter().zip(deal(&sizes, room, &CARD)).map(|(d, (card, shot))| (d.win, card, shot)).collect();
    Plan { cards, shelf, desks: (0..st.desks.all.len()).map(desk).collect(), add: desk(st.desks.all.len()) }
}

fn window(st: &State, h: isize) -> Option<&nacho_smooth_platform::wins::Win> {
    st.wins.iter().find(|w| w.hwnd == h)
}
/// What stands on the card of a window. It is painted on the card itself and goes where that goes.
pub fn head(ui: &Ui, h: isize) {
    let Some(w) = window(ui.st, h) else { return };
    let mut a = ui.p.area();
    a.x += CARD.pad + 4.0;
    a.w -= 2.0 * CARD.pad + 32.0;
    let id = ui.st.owner.get(&h).cloned().unwrap_or_default();
    ui.picture(&IconRef::App(id), a.cut_left(18.0).center(18.0, 18.0));
    a.cut_left(8.0);
    ui.text(&w.title, a, 12.5, 600, ui.c.text);
}
/// How much of a card that takes.
pub const HEAD: f32 = CARD.head;

pub fn draw(ui: &mut Ui) {
    let (st, c) = (ui.st, ui.c);
    let p = plan(st, ui.ctx);
    let page = ui.p.area();
    if p.cards.is_empty() {
        ui.empty(rect(0.0, 0.0, page.w, p.shelf.y), g::WINDOW, tr("No windows"), "");
    }
    let mut close = None;
    for (h, card, _) in &p.cards {
        let title = window(st, *h).map_or("", |w| &w.title);
        ui.spot(*card, title, ROUND, Act::Window(*h));
        if st.pointed == Some(*h) {
            close = Some((rect(card.right() - 32.0, card.y + 6.0, 24.0, 24.0), format!("{} {title}", tr("Close")), *h));
        }
    }
    for (n, r) in p.desks.iter().enumerate() {
        let (on, name) = (n == st.desks.shown, super::bar::desk_name(st, n));
        let own = st.desks.all[n].wallpaper.as_str();
        let picture = if own.is_empty() { None } else { st.icon(&format!("wall:{own}")) };
        match picture.or_else(|| st.desktops.get(&ui.ctx.monitor).cloned()) {
            Some(b) => ui.p.image(&b, *r, 10.0, if on { 1.0 } else { 0.72 }),
            None => ui.plate(*r, 10.0, c.card),
        }
        if on {
            ui.p.stroke(r.inset(-2.0, -2.0), 12.0, 2.0, c.accent);
        }
        let label = rect(r.x, r.y - NAME + 1.0, r.w, NAME - 4.0);
        ui.center(&name, label, 12.0, if on { 600 } else { 400 }, if on { c.text } else { c.dim });
        let s = ui.spot(rect(r.x, label.y, r.w, r.bottom() - label.y), &name, 10.0, Act::Desktop(n));
        s.role = Role::Radio(on);
        s.glow = None;
        if on && p.desks.len() > 1 {
            let q = rect(r.right() - 26.0, r.y + 4.0, 22.0, 22.0);
            ui.p.fill(q, 11.0, c.solid.alpha(0.72));
            ui.icon_button(q, g::CLOSE, tr("Close desktop"), Act::CloseDesktop);
        }
    }
    let r = p.add;
    ui.plate(r, 10.0, c.card);
    ui.p.icon(g::ADD, r, 18.0, c.text);
    ui.center(tr("New desktop"), rect(r.x, r.y - NAME + 1.0, r.w, NAME - 4.0), 12.0, 400, c.dim);
    ui.spot(r, tr("New desktop"), 10.0, Act::NewDesktop);
    // Behind all the others, which keep their numbers while the pointer goes from one to the next.
    if let Some((r, label, h)) = close {
        ui.icon_button(r, g::CLOSE, &label, Act::CloseWindow(h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::tests::{screen, state, Easel};

    fn with(windows: isize, desks: usize) -> State {
        let mut st = state();
        for hwnd in 1..=windows {
            st.wins.push(nacho_smooth_platform::wins::Win { hwnd, title: format!("Window {hwnd}"), aumid: String::new(), exe: String::new(), pid: 1, minimized: false, monitor: 0 });
            st.deck.push(Dealt { win: hwnd, size: (1600.0, 1000.0), from: None });
        }
        st.desks.all = vec![Default::default(); desks];
        st
    }
    fn acts(st: &State, ctx: Ctx) -> Vec<Act> {
        let page = crate::layout::free(st, ctx);
        Easel::new().draw(st, ctx, (page.w, page.h), draw).spots.into_iter().map(|s| s.act).collect()
    }
    #[test]
    fn cards_stay_off_the_desktops_and_the_bar() {
        let ctx = screen(1080.0);
        for (windows, desks) in [(0, 1), (1, 1), (7, 2), (24, 9), (3, 40)] {
            let st = with(windows, desks);
            let (p, page) = (plan(&st, ctx), crate::layout::free(&st, ctx));
            assert_eq!((p.cards.len(), p.desks.len()), (windows as usize, desks));
            assert!(p.cards.iter().all(|c| c.1.bottom() < p.shelf.y), "{windows} {desks}");
            assert!(p.shelf.x >= 0.0 && p.shelf.right() <= page.w && p.shelf.bottom() <= page.h, "{desks}: {:?}", p.shelf);
            assert!(p.desks.iter().chain([&p.add]).all(|d| d.x > p.shelf.x && d.right() < p.shelf.right() && d.bottom() < p.shelf.bottom()));
        }
    }
    #[test]
    fn only_the_desktop_that_is_shown_can_be_closed_and_never_the_last() {
        let closes = |st: &State| acts(st, screen(1080.0)).iter().filter(|a| matches!(a, Act::CloseDesktop)).count();
        assert_eq!([1, 2, 3].map(|n| closes(&with(2, n))), [0, 1, 1]);
    }
    #[test]
    fn the_window_under_the_pointer_can_be_closed() {
        let mut st = with(2, 1);
        assert!(matches!(acts(&st, screen(1080.0))[..], [Act::Window(1), Act::Window(2), Act::Desktop(0), Act::NewDesktop]));
        st.pointed = Some(2);
        assert!(matches!(acts(&st, screen(1080.0))[..], [Act::Window(1), Act::Window(2), Act::Desktop(0), Act::NewDesktop, Act::CloseWindow(2)]));
    }
}
