use crate::{Frame, Rect, View};

fn sample() -> Frame {
    Frame::from_rgba(
        2,
        &[
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 255,
        ],
    )
}

#[test]
fn magnification_fills_pixels_even_during_pan() {
    let mut view = View::default();
    view.zoom(50.0);
    let mut dst = vec![0; 100 * 100];
    view.translate(10.0, -5.0);
    view.render(&sample(), (100, 100), &mut dst);
    for (i, pixel) in dst.iter().enumerate() {
        let expected = match (i % 100 < 60, i / 100 < 45) {
            (true, true) => 0xff0000,
            (false, true) => 0x00ff00,
            (true, false) => 0x0000ff,
            (false, false) => 0xffffff,
        };
        assert_eq!(*pixel, expected);
    }
}

#[test]
fn fractional_zoom_and_clipping_match_reference() {
    let frame = Frame {
        width: 13,
        pixels: (0..13 * 9).collect(),
    };
    for steps in [-4.0, -1.5, 0.0, 1.0, 3.2, 12.0, 28.4] {
        for dx in [-222.5, -6.25, 0.0, 2.0, 12.0, 100.0] {
            let mut view = View::default();
            view.zoom(steps);
            view.translate(dx, -1.5);
            for (w, h) in [(31, 17), (8, 6), (3, 1), (16, 12)] {
                let mut dst = vec![0xdeadbeef; w * h];
                view.render(&frame, (w, h), &mut dst);
                let scale = 1.1_f64.powf(steps);
                for (i, pixel) in dst.iter().enumerate() {
                    let x = ((i % w) as f64 + 0.5 - (w as f64 - 13.0 * scale) / 2.0 - dx) / scale;
                    let y = ((i / w) as f64 + 0.5 - (h as f64 - 9.0 * scale) / 2.0 + 1.5) / scale;
                    let expected = if (0.0..13.0).contains(&x) && (0.0..9.0).contains(&y) {
                        y as u32 * 13 + x as u32
                    } else {
                        0x202020
                    };
                    assert_eq!(*pixel, expected, "steps={steps},dx={dx},w={w},h={h},i={i}");
                }
            }
        }
    }
}

#[test]
fn zoom_and_resize_keep_the_center() {
    let mut view = View::default();
    view.translate(7.0, 13.0);
    for step in [0.0, 24.0, -5.0, 100.0] {
        view.zoom(step);
        for window in [(320, 240), (800, 600)] {
            let center = (window.0 as i32 / 2, window.1 as i32 / 2);
            assert_eq!(view.image_point(center, (100, 100), window), (43, 37));
        }
    }
}

#[test]
fn extreme_zoom_keeps_tiny_images_visible() {
    let mut view = View::default();
    let mut dst = [0; 64];
    view.zoom(-500.0);
    view.render(&sample(), (8, 8), &mut dst);
    assert_eq!(dst.iter().filter(|&&color| color != 0x202020).count(), 1);
    view.zoom(500.0);
    view.render(&sample(), (8, 8), &mut dst);
    assert!(!dst.contains(&0x202020));
    view.render(&sample(), (0, 0), &mut []);
}

#[test]
fn crop_reverses_clips_and_rejects_empty_selections() {
    let frame = sample();
    let rect = Rect::clipped((1, 4), (-3, -1), frame.size()).unwrap();
    assert_eq!(frame.crop(rect).to_rgba(), [255, 0, 0, 255, 0, 0, 255, 255]);
    assert!(Rect::clipped((-10, 0), (-2, 2), frame.size()).is_none());
    assert!(Rect::clipped((1, 0), (1, 2), frame.size()).is_none());
    let mut dst = vec![0; 4];
    frame.paint_selection(&mut dst, false, None, None);
    assert_eq!(dst, [0x7f0000, 0x007f00, 0x00007f, 0x7f7f7f]);
    frame.reveal(&mut dst, rect);
    assert_eq!(dst, [0xff0000, 0x007f00, 0x0000ff, 0x7f7f7f]);
}

#[test]
fn annotations_preserve_the_inside_and_clipboard_colors() {
    let mut frame = Frame::from_rgba(3, &[255; 36]);
    frame.annotate(Rect::clipped((3, 3), (0, 0), (3, 3)).unwrap(), 0xff0000);
    let bytes = frame.to_rgba();
    for (i, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
        assert_eq!(pixel, if i == 4 { &[255; 4] } else { &[255, 0, 0, 255] });
    }
}

#[test]
fn selection_damage_matches_full_raster_for_every_drag_on_a_small_screen() {
    let frame = Frame {
        width: 5,
        pixels: (0..20).map(|p| p * 0x070503 + 0x271303).collect(),
    };
    let mut choices = vec![None];
    for top in 0..4 {
        for bottom in top + 1..=4 {
            for left in 0..5 {
                for right in left + 1..=5 {
                    choices.push(Some(Rect {
                        left,
                        top,
                        right,
                        bottom,
                    }));
                }
            }
        }
    }
    for &new in &choices {
        let mut expected = [0; 20];
        for (i, p) in expected.iter_mut().enumerate() {
            let (x, y) = (i % 5, i / 5);
            let src = frame.pixels()[i];
            *p = match new {
                Some(r) if (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y) => {
                    if x == r.left || x + 1 == r.right || y == r.top || y + 1 == r.bottom {
                        0xffffff
                    } else {
                        src
                    }
                }
                _ => (src & 0xfefefe) >> 1,
            };
        }
        for &old in &choices {
            let mut dst = [0xdeadbeef; 20];
            frame.paint_selection(&mut dst, false, None, old);
            frame.paint_selection(&mut dst, true, old, new);
            assert_eq!(dst, expected, "{old:?} -> {new:?}");
        }
    }
}

mod annotations {
    use crate::{Annotation, Document, Edit, Frame, Rect, TextMask};

    fn blank() -> Document {
        Document::new(Frame::from_rgba(20, &[0; 20 * 16 * 4]))
    }
    fn mask(_: &str) -> Result<TextMask, String> {
        Ok(TextMask {
            width: 2,
            alpha: vec![255, 128, 0, 255],
        })
    }
    fn rect() -> Annotation {
        Annotation::Rectangle {
            rect: Rect {
                left: 0,
                top: 0,
                right: 20,
                bottom: 16,
            },
            color: 0xff0000,
        }
    }
    fn arrow() -> Annotation {
        Annotation::Arrow {
            from: (0, 0),
            to: (19, 15),
            color: 0x123456,
        }
    }

    #[test]
    fn batches_clear_undo_redo_and_branch() {
        let mut d = blank();
        d.edit(Edit::Add(vec![rect(), arrow()]), mask).unwrap();
        let both = d.image().pixels().to_vec();
        assert_eq!(both[319], 0x123456);
        assert_eq!(both[19], 0xff0000);
        assert_eq!(d.original().pixels(), &[0; 320]);
        d.edit(Edit::Clear, mask).unwrap();
        assert_eq!(d.image().pixels(), d.original().pixels());
        d.edit(Edit::Undo, mask).unwrap();
        assert_eq!(d.image().pixels(), both);
        d.edit(Edit::Undo, mask).unwrap();
        assert_eq!(d.annotations().count(), 0);
        d.edit(Edit::Redo, mask).unwrap();
        assert_eq!(d.image().pixels(), both);
        d.edit(Edit::Add(vec![rect()]), mask).unwrap();
        assert!(d.edit(Edit::Redo, mask).is_err());
        assert_eq!(d.image().pixels()[319], 0xff0000);
        d.edit(Edit::Undo, mask).unwrap();
        assert_eq!(d.image().pixels(), both);
    }

    #[test]
    fn invalid_batch_does_not_change_pixels_or_history() {
        let mut d = blank();
        d.edit(Edit::Add(vec![arrow()]), mask).unwrap();
        d.edit(Edit::Undo, mask).unwrap();
        for bad in [
            Annotation::Arrow {
                from: (-1, 1),
                to: (1, 0),
                color: 1,
            },
            Annotation::Rectangle {
                rect: Rect {
                    left: 12,
                    top: 1,
                    right: 10,
                    bottom: 3,
                },
                color: 1,
            },
            Annotation::Text {
                at: (2, 4),
                text: " ".into(),
                color: 1,
            },
            Annotation::Text {
                at: (2, 4),
                text: "多".repeat(257),
                color: 1,
            },
        ] {
            assert!(d.edit(Edit::Add(vec![rect(), bad]), mask).is_err());
        }
        let text = Annotation::Text {
            at: (5, 5),
            text: "标题".into(),
            color: 1,
        };
        assert!(
            d.edit(Edit::Add(vec![rect(), text]), |_| Err("font".into()))
                .is_err()
        );
        assert_eq!(d.annotations().count(), 0);
        assert_eq!(d.image().pixels(), d.original().pixels());
        d.edit(Edit::Redo, mask).unwrap();
        assert_eq!(d.annotations().next(), Some(&arrow()));
    }

    #[test]
    fn text_blends_and_clips_at_canvas_edges() {
        let mut d = blank();
        let text = |at| Annotation::Text {
            at,
            text: "中文".into(),
            color: 0xffffff,
        };
        d.edit(Edit::Add(vec![text((0, 0)), text((19, 15))]), mask)
            .unwrap();
        let px = d.image().pixels();
        assert_eq!(
            [px[0], px[1], px[20], px[21], px[319]],
            [0xffffff, 0x808080, 0, 0xffffff, 0xffffff]
        );
        assert_eq!(d.image().size(), (20, 16));
    }
}
