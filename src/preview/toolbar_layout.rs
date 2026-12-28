/// 坐标均为屏幕物理像素，允许副显示器的原点为负。
pub(super) fn position(
    [left, top, right, bottom]: [i32; 4],
    [xmin, ymin, xmax, ymax]: [i32; 4],
    size: (usize, usize),
    gap: i32,
) -> (i32, i32) {
    let (w, h) = (size.0 as i32, size.1 as i32);
    let x = left + (right - left - w) / 2;
    let below = bottom + gap;
    let above = top - gap - h;
    let y = if below + h <= ymax {
        below
    } else if above >= ymin {
        above
    } else {
        bottom - gap - h
    };
    (
        x.clamp(xmin, (xmax - w).max(xmin)),
        y.clamp(ymin, (ymax - h).max(ymin)),
    )
}

#[cfg(test)]
mod tests {
    use super::position;

    #[test]
    fn follows_owner_and_avoids_work_area_edges() {
        let place = |owner| position(owner, [-1200, 0, 0, 900], (460, 40), 8);
        assert_eq!(place([-800, 200, -400, 500]), (-830, 508));
        assert_eq!(place([-1200, 200, -1150, 890]), (-1200, 152));
        assert_eq!(place([-90, 200, -10, 890]), (-460, 152));
        assert_eq!(place([-1200, 0, 0, 900]), (-830, 852));
    }
}
