//! All windows of a desktop at once: how large their pictures are and where they stand.
use crate::{rect, Rect};

/// What a card needs around the picture of its window.
#[derive(Clone, Copy, Debug)]
pub struct Card {
    /// Between two of them.
    pub gap: f32,
    /// Above the picture, for the title.
    pub head: f32,
    /// At its other sides.
    pub pad: f32,
    /// The picture is no narrower, so that some of the title fits, and no higher.
    pub least: f32,
    pub most: f32,
}

/// A window can be as narrow or as wide as it likes, its card cannot.
const SHAPES: (f32, f32) = (0.5, 2.8);
/// So much larger the pictures have to become for another row.
const WORTH_IT: f32 = 1.04;

/// How many stand in each of `rows` rows, in their order, so that the fullest row is as empty as it can be.
fn split(wide: &[f32], rows: usize) -> Vec<usize> {
    let n = wide.len();
    let sum = |from: usize, to: usize| wide[from..to].iter().sum::<f32>();
    // `best[r][i]`: the fullest of `r + 1` rows with the first `i` of them, and where the last row begins.
    let mut best = vec![(0..=n).map(|i| (sum(0, i), 0)).collect::<Vec<_>>()];
    for r in 1..rows {
        let last = &best[r - 1];
        let row = (0..=n).map(|i| (r.min(i)..=i).map(|k| (last[k].0.max(sum(k, i)), k)).min_by(|a, b| a.0.total_cmp(&b.0)).unwrap_or((f32::MAX, 0))).collect();
        best.push(row);
    }
    let (mut out, mut end) = (vec![], n);
    for r in (0..rows).rev() {
        let from = best[r][end].1;
        out.push(end - from);
        end = from;
    }
    out.reverse();
    out
}

/// The card and the picture of each window. Pictures are equally high and as wide as their windows are for that.
pub fn deal(windows: &[(f32, f32)], room: Rect, c: &Card) -> Vec<(Rect, Rect)> {
    if windows.is_empty() {
        return vec![];
    }
    let wide: Vec<f32> = windows.iter().map(|(w, h)| (w.max(1.0) / h.max(1.0)).clamp(SHAPES.0, SHAPES.1)).collect();
    let high = |rows: &[usize]| {
        let n = rows.len() as f32;
        let down = (room.h - c.gap * (n - 1.0)) / n - c.head - c.pad;
        let mut from = 0;
        rows.iter().fold(down, |h, m| {
            let (all, k) = (wide[from..from + m].iter().sum::<f32>(), *m as f32);
            from += m;
            h.min((room.w - c.gap * (k - 1.0) - 2.0 * c.pad * k) / all)
        })
    };
    let (mut rows, mut h) = (vec![windows.len()], high(&[windows.len()]));
    for n in 2..=windows.len().min(10) {
        let other = split(&wide, n);
        let more = high(&other);
        if h < c.most && more > h * WORTH_IT {
            (rows, h) = (other, more);
        }
    }
    let h = h.min(c.most).max(1.0).floor();
    let (deep, mut out, mut from) = (h + c.head + c.pad, vec![], 0);
    let mut y = room.cy() - (rows.len() as f32 * (deep + c.gap) - c.gap) / 2.0;
    for m in rows {
        let gaps = c.gap * (m as f32 - 1.0) + 2.0 * c.pad * m as f32;
        let mut row: Vec<f32> = wide[from..from + m].iter().map(|a| (a * h).max(c.least)).collect();
        // The narrow ones have taken more than there was.
        let k = ((room.w - gaps) / row.iter().sum::<f32>()).min(1.0);
        row.iter_mut().for_each(|w| *w = (*w * k).max(1.0).floor());
        let mut x = room.cx() - (row.iter().sum::<f32>() + gaps) / 2.0;
        for w in row {
            let card = rect(x.round(), y.round(), w + 2.0 * c.pad, deep);
            out.push((card, rect(card.x + c.pad, card.y + c.head, w, h)));
            x += card.w + c.gap;
        }
        y += deep + c.gap;
        from += m;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    const CARD: Card = Card { gap: 18.0, head: 38.0, pad: 9.0, least: 150.0, most: 460.0 };
    const ROOM: Rect = rect(40.0, 28.0, 1810.0, 820.0);

    #[test]
    fn nothing_overlaps_or_leaves_the_room() {
        let shapes = [(1920.0, 1040.0), (800.0, 600.0), (420.0, 900.0), (2400.0, 300.0), (300.0, 200.0)];
        for room in [ROOM, rect(0.0, 0.0, 700.0, 1100.0), rect(10.0, 10.0, 3000.0, 700.0)] {
            for n in 0..40 {
                let windows: Vec<_> = (0..n).map(|i| shapes[(i * 7 + n) % shapes.len()]).collect();
                let all = deal(&windows, room, &CARD);
                assert_eq!(all.len(), n);
                for (i, (card, shot)) in all.iter().enumerate() {
                    assert!(card.x >= room.x - 1.0 && card.right() <= room.right() + 1.0, "{n}: {card:?}");
                    assert!(n > 20 || card.y >= room.y - 1.0 && card.bottom() <= room.bottom() + 1.0, "{n}: {card:?}");
                    assert!(shot.x > card.x && shot.right() < card.right() && shot.y > card.y && shot.bottom() < card.bottom());
                    for (other, _) in &all[..i] {
                        assert!(card.x >= other.right() || other.x >= card.right() || card.y >= other.bottom() || other.y >= card.bottom(), "{n}: {card:?} {other:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn a_few_windows_stand_side_by_side_and_many_in_rows() {
        let rows = |n: usize| {
            let mut y: Vec<_> = deal(&vec![(1600.0, 1000.0); n], ROOM, &CARD).iter().map(|c| c.0.y as i32).collect();
            y.dedup();
            y.len()
        };
        assert_eq!([1, 2, 7, 18].map(rows), [1, 1, 2, 3]);
        // In the order they were given, from the left and from the top.
        let all = deal(&[(1600.0, 1000.0); 7], ROOM, &CARD);
        assert!(all.windows(2).all(|w| (w[0].0.y, w[0].0.x) < (w[1].0.y, w[1].0.x)));
    }
    #[test]
    fn a_picture_has_the_shape_of_its_window() {
        for (card, w) in deal(&[(1600.0, 1000.0), (1000.0, 1000.0)], ROOM, &CARD).iter().zip([1.6, 1.0]) {
            assert!((card.1.w / card.1.h - w).abs() < 0.01);
        }
        assert_eq!(deal(&[(1600.0, 1000.0)], ROOM, &CARD)[0].1.h, CARD.most, "one alone does not fill everything");
    }
    #[test]
    fn rows_are_equally_full() {
        assert_eq!(split(&[1.0; 6], 2), [3, 3]);
        assert_eq!(split(&[3.0, 1.0, 1.0, 1.0], 2), [1, 3]);
        assert_eq!(split(&[1.0, 1.0], 2), [1, 1]);
    }
}
