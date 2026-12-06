//! Choosing the cell grid size from the terminal, the source and the user's wishes.

/// Grid size in cells. `avail` is the space we may use, `src` the video size in pixels,
/// `want` the user's --width / --height, and `cell_aspect` a cell's width over its height.
/// A cell grid of `cols` x `rows` shows the video undistorted when
/// `rows = cols * cell_aspect * src_h / src_w`. The result is at least 1x1.
pub fn fit(
    avail: (usize, usize),
    src: (usize, usize),
    want: (Option<u16>, Option<u16>),
    cell_aspect: f32,
) -> (usize, usize) {
    let avail = (avail.0.max(1), avail.1.max(1));
    if src.0 == 0 || src.1 == 0 {
        return avail;
    }
    // rows per column for an undistorted picture
    let k = cell_aspect as f64 * src.1 as f64 / src.0 as f64;
    let round = |v: f64| (v.round() as usize).max(1);
    let (cols, rows) = match want {
        (Some(w), Some(h)) => (w as usize, h as usize),
        (Some(w), None) => (w as usize, round(w as f64 * k)),
        (None, Some(h)) => (round(h as f64 / k), h as usize),
        (None, None) => {
            let rows = round(avail.0 as f64 * k);
            if rows <= avail.1 {
                (avail.0, rows)
            } else {
                (round(avail.1 as f64 / k).min(avail.0), avail.1)
            }
        }
    };
    (cols.max(1), rows.max(1))
}

/// Offset that centers a `size` grid inside `avail`.
pub fn center(avail: (usize, usize), size: (usize, usize)) -> (usize, usize) {
    (
        avail.0.saturating_sub(size.0) / 2,
        avail.1.saturating_sub(size.1) / 2,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_wide_video_to_terminal_width() {
        // 16:9 at 0.5 cell aspect: rows = 160 * 0.5 * 9 / 16 = 45
        assert_eq!(fit((160, 50), (1920, 1080), (None, None), 0.5), (160, 45));
    }

    #[test]
    fn fits_tall_video_to_terminal_height() {
        // 9:16 in 160x50: rows 50, cols = 50 * (9/16) / 0.5 = 56.25
        assert_eq!(fit((160, 50), (1080, 1920), (None, None), 0.5), (56, 50));
    }

    #[test]
    fn explicit_width_derives_height_and_both_are_respected() {
        assert_eq!(fit((80, 24), (640, 480), (Some(100), None), 0.5), (100, 38));
        assert_eq!(fit((80, 24), (640, 480), (None, Some(10)), 0.5), (27, 10));
        assert_eq!(fit((80, 24), (640, 480), (Some(7), Some(9)), 0.5), (7, 9));
    }

    #[test]
    fn clamps_tiny_terminal() {
        assert_eq!(fit((1, 1), (1920, 1080), (None, None), 0.5), (1, 1));
        assert_eq!(fit((0, 0), (1920, 1080), (None, None), 0.5), (1, 1));
        assert_eq!(fit((80, 24), (0, 0), (None, None), 0.5), (80, 24));
    }

    #[test]
    fn centers() {
        assert_eq!(center((100, 40), (80, 30)), (10, 5));
        assert_eq!(center((10, 10), (20, 20)), (0, 0));
    }
}
