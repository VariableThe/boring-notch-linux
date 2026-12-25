//! Top-edge playback view. Uses the same art and motion settings as Media,
//! without marking the panel open or starting unrelated services.
use super::*;
use gtk::cairo::{Context, RectangleInt, Region};
use gtk::gdk_pixbuf::Pixbuf;

const WIDTH: i32 = 92;
const HEIGHT: i32 = 32;

pub fn input_region(
    width: i32,
    height: i32,
    trigger: i32,
    open: bool,
    playing: bool,
    strip_height: i32,
) -> Region {
    if open {
        if strip_height > 0 {
            let top = strip_height;
            return Region::create_rectangles(&[
                RectangleInt::new((width - trigger) / 2, 0, trigger, top),
                RectangleInt::new(0, top, width, (height - top).max(0)),
            ]);
        }
        return Region::create_rectangle(&RectangleInt::new(0, 0, width, height));
    }
    let strip = RectangleInt::new((width - trigger) / 2, 0, trigger, 3);
    if playing {
        let badge = RectangleInt::new((width - WIDTH) / 2 + 6, 0, WIDTH - 12, HEIGHT);
        Region::create_rectangles(&[strip, badge])
    } else {
        Region::create_rectangle(&strip)
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub enum Mode {
    #[default]
    Hidden,
    Still,
    Animated,
}
impl Mode {
    pub fn new(playing: bool, alpha: f64, reduced: bool) -> Self {
        if !playing || alpha > 0. {
            Self::Hidden
        } else if reduced {
            Self::Still
        } else {
            Self::Animated
        }
    }
}

fn paint(c: &Context, width: i32, mode: Mode, art: Option<&Pixbuf>, color: (u8, u8, u8), t: f64) {
    if mode == Mode::Hidden {
        return;
    }
    let _ = c.save();
    c.translate(((width - WIDTH) / 2) as f64, 0.);
    c.move_to(0., 0.);
    c.curve_to(6., 0., 7., 4., 7., 9.);
    c.line_to(7., 18.);
    c.curve_to(7., 27., 12., 32., 21., 32.);
    c.line_to(71., 32.);
    c.curve_to(80., 32., 85., 27., 85., 18.);
    c.line_to(85., 9.);
    c.curve_to(85., 4., 86., 0., 92., 0.);
    c.close_path();
    c.set_source_rgb(0.008, 0.008, 0.012);
    let _ = c.fill();
    let _ = c.save();
    c.translate(26., 16.);
    design::paint_cover(c, art, 22., 5., 0.);
    let _ = c.restore();
    c.translate(44., 6.);
    extras::waveform(c, color, Some(if mode == Mode::Still { 0.8 } else { t }));
    let _ = c.restore();
}

pub fn connect(w: &gtk::Window, s: &Services) -> impl FnMut(&gtk::Window, Mode) {
    let state = Rc::new(Cell::new(Mode::Hidden));
    let mode = state.clone();
    let art = s.art.clone();
    let tint = s.color.clone();
    let start = Instant::now();
    w.connect_draw(move |win, c| {
        if mode.get() != Mode::Hidden {
            paint(
                c,
                win.allocated_width(),
                mode.get(),
                art.borrow().as_ref(),
                tint.get(),
                start.elapsed().as_secs_f64(),
            );
        }
        glib::Propagation::Proceed
    });
    let revision = s.art_revision.clone();
    let mut last = (0, Instant::now());
    move |win, next| {
        if state.replace(next) != next
            || (next != Mode::Hidden && revision.get() != last.0)
            || (next == Mode::Animated && last.1.elapsed() >= Duration::from_millis(40))
        {
            last = (revision.get(), Instant::now());
            win.queue_draw_area((win.allocated_width() - WIDTH) / 2, 0, WIDTH, HEIGHT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::cairo::{Format, ImageSurface};
    #[test]
    fn play_collapse_pause_and_reopen() {
        for _ in 0..4 {
            assert_eq!(Mode::new(true, 0., false), Mode::Animated);
            assert_eq!(Mode::new(true, 0.01, false), Mode::Hidden);
            assert_eq!(Mode::new(true, 1., true), Mode::Hidden);
            assert_eq!(Mode::new(true, 0., true), Mode::Still);
            assert_eq!(Mode::new(false, 0., false), Mode::Hidden);
        }
    }
    #[test]
    fn restricted_hitbox_on_each_monitor() {
        for width in [688, 800, 871] {
            let center = width / 2;
            let (idle, playing, open) = (
                input_region(width, 214, 180, false, false, 0),
                input_region(width, 214, 180, false, true, 36),
                input_region(width, 214, 180, true, true, 36),
            );
            assert!(idle.contains_point(center + 85, 1));
            assert!(!idle.contains_point(center, 3));
            assert!(playing.contains_point(center - 20, 16));
            assert!(playing.contains_point(center + 27, 16));
            assert!(!playing.contains_point(center + 50, 16));
            assert!(!playing.contains_point(center, 32));
            assert!(open.contains_point(1, 210));
            assert!(open.contains_point(center, 35));
            assert!(!open.contains_point(center - 110, 35));
            assert!(open.contains_point(center - 110, 36));
        }
    }
    #[test]
    fn real_cairo_frames_with_synthetic_art() {
        let art = Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 48, 24).unwrap();
        art.fill(0x23be45ff);
        let frame = |mode, time, art| {
            let mut surface = ImageSurface::create(Format::ARgb32, WIDTH, HEIGHT).unwrap();
            paint(
                &Context::new(&surface).unwrap(),
                WIDTH,
                mode,
                art,
                (240, 185, 140),
                time,
            );
            let pixels = surface.data().unwrap().to_vec();
            pixels
        };
        let a = frame(Mode::Animated, 0., Some(&art));
        let b = frame(Mode::Animated, 0.35, Some(&art));
        let i = (16 * WIDTH as usize + 26) * 4;
        assert_eq!(&a[i..i + 4], &0xff23be45u32.to_ne_bytes());
        assert_ne!(a, b);
        for y in 0..HEIGHT as usize {
            let row = y * WIDTH as usize * 4;
            assert_eq!(&a[row..row + 42 * 4], &b[row..row + 42 * 4]);
        }
        assert_ne!(a, frame(Mode::Animated, 0., None));
        assert_eq!(
            frame(Mode::Still, 0., Some(&art)),
            frame(Mode::Still, 0.35, Some(&art))
        );
        assert!(frame(Mode::Hidden, 0., Some(&art)).iter().all(|&v| v == 0));
    }
}
