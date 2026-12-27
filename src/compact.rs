//! Passive Now Playing artwork/waveform, split around the native bar's center.
use super::*;
use gtk::cairo::{Context, RectangleInt, Region};
use gtk::gdk_pixbuf::Pixbuf;

const CARD: i32 = 36;
const GAP: i32 = 11;
const EDGES: i32 = 8;

pub fn input_region(width: i32, height: i32, trigger: i32, open: bool, bar: i32) -> Region {
    let top = RectangleInt::new((width - trigger) / 2, 0, trigger, 3);
    let below = if open {
        RectangleInt::new(0, bar, width, (height - bar).max(0))
    } else {
        RectangleInt::new((width - trigger) / 2, bar, trigger, 3)
    };
    Region::create_rectangles(&[top, below])
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
enum Mode {
    #[default]
    Hidden,
    Still,
    Animated,
}

impl Mode {
    fn new(playing: bool, alpha: f64, reduced: bool) -> Self {
        if !playing || alpha >= 1. {
            Self::Hidden
        } else if reduced {
            Self::Still
        } else {
            Self::Animated
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Placement {
    left: i32,
    right: i32,
}

fn placement(width: i32, desks: usize, stride: i32, extra: i32, minimum: i32) -> Option<Placement> {
    let count = i32::try_from(desks).ok()?;
    let protected = (count.checked_mul(stride)?.checked_add(extra)?).max(minimum);
    let half = protected.div_euclid(2) + protected.rem_euclid(2);
    let left = width / 2 - half - GAP - CARD;
    let right = width / 2 + half + GAP;
    (left >= EDGES && right + CARD + EDGES <= width).then_some(Placement { left, right })
}

fn plate(c: &Context, x: i32, y: f64, h: f64) {
    // Rounded by a pill cap, independently drawn with Cairo arcs.
    let r = h / 2.;
    let x = x as f64;
    c.new_sub_path();
    c.arc(
        x + CARD as f64 - r,
        y + r,
        r,
        -std::f64::consts::FRAC_PI_2,
        std::f64::consts::FRAC_PI_2,
    );
    c.arc(
        x + r,
        y + r,
        r,
        std::f64::consts::FRAC_PI_2,
        3. * std::f64::consts::FRAC_PI_2,
    );
    c.close_path();
    c.set_source_rgb(0.065, 0.065, 0.074);
    let _ = c.fill();
}

fn paint(
    c: &Context,
    pos: Placement,
    height: i32,
    mode: Mode,
    art: Option<&Pixbuf>,
    color: (u8, u8, u8),
    t: f64,
) {
    if mode == Mode::Hidden {
        return;
    }
    let middle = height as f64 / 2.;
    let _ = c.save();
    c.translate((pos.left + CARD / 2) as f64, middle);
    design::paint_cover(c, art, 22., 5., 0.);
    let _ = c.restore();
    plate(c, pos.right, middle - 11., 22.);
    let _ = c.save();
    c.translate((pos.right + 1) as f64, middle - 10.);
    extras::waveform(c, color, Some(if mode == Mode::Still { 0.8 } else { t }));
    let _ = c.restore();
}

// Use the expanded panel's own reveal progress, not a separate timer.
// Group the artwork and waveform so their overlapping pixels fade together.
fn with_opacity(c: &Context, opacity: f64, draw: impl FnOnce()) {
    if opacity <= 0. {
        return;
    }
    if opacity >= 1. {
        draw();
        return;
    }
    let _ = c.save();
    c.push_group();
    draw();
    if c.pop_group_to_source().is_ok() {
        let _ = c.paint_with_alpha(opacity);
    }
    let _ = c.restore();
}

type Frame = Option<(Mode, Placement, f64)>;

pub fn surface(
    monitor: &gdk::Monitor,
    s: &Services,
    feed: Option<workspaces::Feed>,
) -> (gtk::Window, impl FnMut(bool, f64, bool)) {
    let w = gtk::Window::new(gtk::WindowType::Toplevel);
    w.set_decorated(false);
    w.set_app_paintable(true);
    w.set_accept_focus(false);
    w.set_visual(
        gtk::prelude::GtkWindowExt::screen(&w)
            .and_then(|s| s.rgba_visual())
            .as_ref(),
    );
    // GTK keeps the window and monitor alive for these synchronous layer-shell calls.
    unsafe {
        let ptr = w.to_glib_none().0;
        gtk_layer_init_for_window(ptr);
        gtk_layer_set_namespace(ptr, c"boring-notch-media".as_ptr());
        gtk_layer_set_monitor(ptr, monitor.to_glib_none().0);
        gtk_layer_set_layer(ptr, 3);
        gtk_layer_set_anchor(ptr, 2, 1);
        gtk_layer_set_exclusive_zone(ptr, -1);
    }
    let height = workspaces::bar_height();
    let mut width = monitor.geometry().width().min(1400);
    w.set_default_size(width, height);
    w.set_size_request(width, height);
    let empty_input = |window: &gtk::Window| {
        if let Some(s) = window.window() {
            s.input_shape_combine_region(&Region::create(), 0, 0);
        }
    };
    w.connect_size_allocate(move |w, _| empty_input(w));
    let state = Rc::new(Cell::<Frame>::new(None));
    let at_draw = state.clone();
    let art = s.art.clone();
    let tint = s.color.clone();
    let start = Instant::now();
    w.connect_draw(move |_, c| {
        let _ = c.save();
        c.set_operator(gtk::cairo::Operator::Clear);
        let _ = c.paint();
        let _ = c.restore();
        if let Some((mode, pos, opacity)) = at_draw.get() {
            with_opacity(c, opacity, || {
                paint(
                    c,
                    pos,
                    height,
                    mode,
                    art.borrow().as_ref(),
                    tint.get(),
                    start.elapsed().as_secs_f64(),
                );
            });
        }
        glib::Propagation::Proceed
    });
    let monitor = monitor.clone();
    let window = w.clone();
    let revision = s.art_revision.clone();
    let mut last = (revision.get(), Instant::now());
    let stride = pref("NOTCH_WORKSPACE_CELL", 28, 18, 96);
    let padding = pref("NOTCH_WORKSPACE_PADDING", 68, 32, 300);
    let minimum = pref("NOTCH_WORKSPACE_MIN_GAP", 0, 0, 1400);
    let fallback = pref("NOTCH_WORKSPACE_FALLBACK_COUNT", -1, -1, 128);

    (w, move |playing, alpha, reduced| {
        let actual = monitor.geometry().width().min(1400);
        if width != actual {
            width = actual;
            window.set_size_request(width, height);
            window.resize(width, height);
        }
        let mode = Mode::new(playing, alpha, reduced);
        let count = feed
            .as_ref()
            .and_then(workspaces::Feed::count)
            .or_else(|| usize::try_from(fallback).ok());
        let next = if mode == Mode::Hidden {
            None
        } else {
            count
                .and_then(|n| placement(width, n, stride, padding, minimum))
                .map(|p| (mode, p, 1. - alpha))
        };
        let previous = state.replace(next);
        if next.is_none() && previous.is_some() {
            window.hide();
        } else if next.is_some() && previous.is_none() {
            window.show_all();
            empty_input(&window);
        }
        if next.is_some()
            && (next != previous
                || revision.get() != last.0
                || (mode == Mode::Animated && last.1.elapsed() >= Duration::from_millis(40)))
        {
            window.queue_draw();
            last = (revision.get(), Instant::now());
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::cairo::{Format, ImageSurface};

    #[test]
    fn expanded_and_collapsed_leave_the_native_button_row_clickable() {
        for width in [688, 719, 800] {
            let c = width / 2;
            for open in [true, false] {
                let region = input_region(width, 246, 180, open, 30);
                assert!(region.contains_point(c, 1));
                assert!(region.contains_point(c, 31));
                assert!(!region.contains_point(c, 10));
                assert!(!region.contains_point(c - 60, 22));
                assert_eq!(region.contains_point(30, 200), open);
            }
        }
    }

    #[test]
    fn outward_motion_preserves_symmetry_and_no_overlap() {
        for w in [720, 960, 1400] {
            let mut prev = None;
            for n in [5, 6, 10, 12, 18] {
                let Some(p) = placement(w, n, 28, 68, 0) else {
                    continue;
                };
                let center = w / 2;
                assert!(p.left + CARD < center - (n as i32 * 28 + 68) / 2);
                assert!(p.right > center + (n as i32 * 28 + 68) / 2);
                assert_eq!(center - p.left - CARD, p.right - center);
                if let Some(last) = prev {
                    assert!(p.left < last);
                }
                prev = Some(p.left);
            }
        }
        assert!(placement(200, 18, 28, 68, 0).is_none());
        assert!(placement(960, usize::MAX, 28, 68, 0).is_none());
    }

    #[test]
    fn compact_player_crossfades_through_intermediate_notch_frames() {
        let sample = |progress: f64| {
            let mut surface = ImageSurface::create(Format::ARgb32, 4, 4).unwrap();
            let c = Context::new(&surface).unwrap();
            with_opacity(&c, 1. - progress, || {
                // Paint twice to catch fading each element separately.
                c.set_source_rgb(1., 1., 1.);
                c.paint().unwrap();
                c.paint().unwrap();
            });
            drop(c);
            let data = surface.data().unwrap();
            u32::from_ne_bytes(data[0..4].try_into().unwrap()) >> 24
        };
        let frames = [0., 0.18, 0.36, 0.54, 0.72, 0.90, 1.];
        let opacity = frames.map(sample);
        assert_eq!(opacity[0], 255);
        assert_eq!(opacity[6], 0);
        assert!(opacity.windows(2).all(|pair| pair[0] > pair[1]));
        assert_eq!(Mode::new(true, 0.45, false), Mode::Animated);
        assert_eq!(Mode::new(true, 0.45, true), Mode::Still);
    }

    #[test]
    fn cairo_frames_leave_center_clear_with_or_without_art() {
        let art = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 48, 24).unwrap();
        art.fill(0x23be45ff);
        let w = 480;
        let h = 30;
        let pos = placement(w, 5, 28, 68, 0).unwrap();
        let frame = |mode, t, art| {
            let mut surface = ImageSurface::create(Format::ARgb32, w, h).unwrap();
            paint(
                &Context::new(&surface).unwrap(),
                pos,
                h,
                mode,
                art,
                (240, 185, 140),
                t,
            );
            let p = surface.data().unwrap().to_vec();
            p
        };
        let a = frame(Mode::Animated, 0., Some(&art));
        let b = frame(Mode::Animated, 0.35, Some(&art));
        let i = ((h / 2 * w + pos.left + CARD / 2) * 4) as usize;
        assert_eq!(&a[i..i + 4], &0xff23be45u32.to_ne_bytes());
        assert_ne!(a, b);
        for y in 0..h {
            let left = ((y * w + pos.left + CARD) * 4) as usize;
            let right = ((y * w + pos.right) * 4) as usize;
            assert!(a[left..right].iter().all(|&x| x == 0));
            assert_eq!(
                &a[((y * w) * 4) as usize..right],
                &b[((y * w) * 4) as usize..right]
            );
        }
        assert_ne!(a, frame(Mode::Animated, 0., None));
        assert_eq!(
            frame(Mode::Still, 0., Some(&art)),
            frame(Mode::Still, 0.35, Some(&art))
        );
        assert!(frame(Mode::new(false, 0., false), 0., Some(&art))
            .iter()
            .all(|&v| v == 0));
        assert_eq!(Mode::new(true, 1., false), Mode::Hidden);
    }
}
