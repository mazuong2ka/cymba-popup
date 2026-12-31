//! The card's drawing, in logical pixels: the name above the pods and the
//! case, each with its level below.

use std::cell::OnceCell;
use std::f64::consts::{FRAC_PI_2, TAU};

use gtk::cairo::{
    Context, Error, Filter, FontOptions, Format, HintMetrics, HintStyle, ImageSurface, LineCap,
    LinearGradient,
};
use gtk::gdk;
use gtk::prelude::*;
use pango::{FontDescription, Layout, Weight};

use super::{CLOSE_INSET, CLOSE_RADIUS};

const W: f64 = super::WIDTH as f64;
const H: f64 = super::HEIGHT as f64;
const PAD: f64 = super::PAD as f64;
const RADIUS: f64 = 42.0;
/// Apple's own font where the user has installed it, else the closest free
/// ones: Adwaita Sans, which `install.sh` brings, is Inter. Where a family
/// comes as a file per size, the name takes the one for large text.
const LARGE: &str =
    "SF Pro Display,SF Pro,Adwaita Sans,Inter Display,Inter Variable,Inter,sans-serif";
const SMALL: &str = "SF Pro Text,SF Pro,Adwaita Sans,Inter Variable,Inter,sans-serif";

const PODS: [&str; 2] = ["left_airpod_pro3.png", "right_airpod_pro3.png"];
const POD_WIDTH: f64 = 92.0;
/// The columns' centers: each pod, the two together, and the case.
const POD_X: [f64; 2] = [74.0, 168.0];
const PAIR_X: f64 = 121.0;
const CASE_X: f64 = 290.0;
/// The middle of the artwork and the levels' baseline.
const ART_Y: f64 = 166.0;
const LEVEL_Y: f64 = 274.0;
/// Pods this close in level share one reading, the lower of the two.
const TOGETHER: u8 = 5;

const TITLE_LIMIT: f64 = W - 130.0;
const TEXT: u32 = 0x000000;
const SECONDARY: u32 = 0x6e6e73;
const GREEN: u32 = 0x34c759;
const RED: u32 = 0xff3b30;

fn channels(color: u32) -> [f64; 3] {
    let [_, r, g, b] = color.to_be_bytes().map(|v| f64::from(v) / 255.0);
    [r, g, b]
}

fn source(cr: &Context, color: u32, alpha: f64) {
    let [r, g, b] = channels(color);
    cr.set_source_rgba(r, g, b, alpha);
}

fn fill(cr: &Context, color: u32, alpha: f64) -> Result<(), Error> {
    source(cr, color, alpha);
    cr.fill()
}

/// Fills the path with a gradient along the line, stops as (offset, color).
fn shade(cr: &Context, line: [f64; 4], stops: &[(f64, u32)]) -> Result<(), Error> {
    let gradient = LinearGradient::new(line[0], line[1], line[2], line[3]);
    for &(offset, color) in stops {
        let [r, g, b] = channels(color);
        gradient.add_color_stop_rgb(offset, r, g, b);
    }
    cr.set_source(&gradient)?;
    cr.fill()
}

/// A box with one radius for its top corners and one for its bottom ones.
fn tab(cr: &Context, [x, y, w, h]: [f64; 4], top: f64, bottom: f64) {
    cr.new_sub_path();
    cr.arc(x + w - top, y + top, top, -FRAC_PI_2, 0.0);
    cr.arc(x + w - bottom, y + h - bottom, bottom, 0.0, FRAC_PI_2);
    cr.arc(x + bottom, y + h - bottom, bottom, FRAC_PI_2, TAU / 2.0);
    cr.arc(x + top, y + top, top, TAU / 2.0, 3.0 * FRAC_PI_2);
    cr.close_path();
}

fn roundbox(cr: &Context, area: [f64; 4], r: f64) {
    tab(cr, area, r, r);
}

/// A bundled image as a Cairo surface: GDK's download format is Cairo's.
fn load(name: &str) -> Result<ImageSurface, Error> {
    let texture = gdk::Texture::from_resource(&format!("{}/{name}", crate::APP_PATH));
    let mut surface = ImageSurface::create(Format::ARgb32, texture.width(), texture.height())?;
    let stride = surface.stride() as usize;
    if let Ok(mut data) = surface.data() {
        texture.download(&mut data, stride);
    }
    Ok(surface)
}

fn pod(cr: &Context, index: usize) -> Result<(), Error> {
    thread_local! {
        static IMAGES: [OnceCell<ImageSurface>; 2] = const { [const { OnceCell::new() }; 2] };
    }
    let image = IMAGES.with(|images| {
        if let Some(image) = images[index].get() {
            return Ok::<_, Error>(image.clone());
        }
        let image = load(PODS[index])?;
        Ok(images[index].get_or_init(|| image).clone())
    })?;
    let scale = POD_WIDTH / f64::from(image.width());
    cr.save()?;
    cr.translate(
        POD_X[index] - POD_WIDTH / 2.0,
        ART_Y - f64::from(image.height()) * scale / 2.0,
    );
    cr.scale(scale, scale);
    cr.set_source_surface(&image, 0.0, 0.0)?;
    cr.source().set_filter(Filter::Best);
    cr.paint()?;
    cr.restore()
}

/// The open case from the front. Drawn, as the bundled image of it is only
/// 92 pixels wide.
fn case(cr: &Context) -> Result<(), Error> {
    cr.save()?;
    cr.translate(CASE_X - 66.0, ART_Y - 57.0);

    // The lid, seen from inside, with a well for each pod's stem.
    tab(cr, [1.0, 0.0, 130.0, 47.0], 21.0, 19.0);
    shade(
        cr,
        [0.0, 0.0, 0.0, 47.0],
        &[(0.0, 0xf7f7f9), (0.5, 0xe9e9ed), (1.0, 0xd6d6db)],
    )?;
    tab(cr, [6.0, 3.5, 120.0, 40.0], 18.0, 16.0);
    shade(
        cr,
        [0.0, 3.0, 0.0, 44.0],
        &[(0.0, 0xd3d3d8), (0.35, 0xe2e2e6), (1.0, 0xf1f1f4)],
    )?;
    for x in [10.0, 69.0] {
        tab(cr, [x, 6.0, 53.0, 32.0], 15.0, 15.0);
        shade(
            cr,
            [0.0, 6.0, 0.0, 38.0],
            &[(0.0, 0xb4b4bb), (0.45, 0xcacad0), (1.0, 0xe6e6ea)],
        )?;
    }

    // The hinge between lid and body.
    roundbox(cr, [37.0, 40.0, 58.0, 8.0], 2.0);
    shade(
        cr,
        [0.0, 40.0, 0.0, 48.0],
        &[(0.0, 0xd9d9dd), (0.4, 0xa9a9b0), (1.0, 0x8e8e96)],
    )?;

    // The body, darker toward its sides and its bottom edge.
    let body = [0.0, 47.0, 132.0, 67.0];
    tab(cr, body, 3.0, 35.0);
    shade(
        cr,
        [0.0, 47.0, 0.0, 114.0],
        &[
            (0.0, 0xfdfdfe),
            (0.6, 0xf4f4f7),
            (0.88, 0xe7e7ec),
            (1.0, 0xd2d2d9),
        ],
    )?;
    tab(cr, body, 3.0, 35.0);
    let sides = LinearGradient::new(0.0, 0.0, 132.0, 0.0);
    for (offset, alpha) in [
        (0.0, 0.13),
        (0.09, 0.02),
        (0.5, 0.0),
        (0.91, 0.02),
        (1.0, 0.13),
    ] {
        sides.add_color_stop_rgba(offset, 0.35, 0.35, 0.42, alpha);
    }
    cr.set_source(&sides)?;
    cr.fill()?;
    // The rim's edge, and the shadow the lid leaves on it.
    cr.rectangle(3.0, 47.0, 126.0, 1.2);
    fill(cr, 0x9a9aa3, 0.45)?;

    cr.new_sub_path();
    cr.arc(66.0, 64.0, 1.7, 0.0, TAU);
    fill(cr, GREEN, 1.0)?;
    cr.restore()
}

/// One line of text, and its width. Not hinted, so that the letters keep their
/// shapes and distances, and with the font's drawing for `optical`, the size
/// the text is meant for: a smaller drawing is wider.
fn line(
    cr: &Context,
    text: &str,
    size: f64,
    optical: f64,
    weight: Weight,
) -> Result<(Layout, f64), Error> {
    let layout = pangocairo::functions::create_layout(cr);
    let context = layout.context();
    let mut options = FontOptions::new()?;
    options.set_hint_style(HintStyle::None);
    options.set_hint_metrics(HintMetrics::Off);
    pangocairo::functions::context_set_font_options(&context, Some(&options));
    context.set_round_glyph_positions(false);
    let families = if optical < 20.0 { SMALL } else { LARGE };
    let mut font = FontDescription::from_string(&format!("{families} @opsz={optical}"));
    font.set_weight(weight);
    font.set_absolute_size(size * f64::from(pango::SCALE));
    layout.set_font_description(Some(&font));
    layout.set_single_paragraph_mode(true);
    layout.set_text(text);
    let width = f64::from(layout.size().0) / f64::from(pango::SCALE);
    Ok((layout, width))
}

/// Shows a line with its baseline's start at the point.
fn show(cr: &Context, layout: &Layout, x: f64, baseline: f64) {
    let ascent = f64::from(layout.baseline()) / f64::from(pango::SCALE);
    cr.move_to(x, baseline - ascent);
    pangocairo::functions::show_layout(cr, layout);
}

/// The name, made smaller where it would run into the close button.
fn heading(cr: &Context, text: &str) -> Result<(), Error> {
    const SIZE: f64 = 28.0;
    let text = text.split('\0').next().unwrap_or_default();
    let (layout, width) = line(cr, text, SIZE, SIZE, Weight::Semibold)?;
    // Scale the measured layout itself. A second font size can change glyph spacing.
    let scale = TITLE_LIMIT / width.max(TITLE_LIMIT);
    cr.save()?;
    cr.translate(W / 2.0, 56.0);
    cr.scale(scale, scale);
    source(cr, TEXT, 1.0);
    show(cr, &layout, -width / 2.0, 0.0);
    cr.restore()
}

/// A level and its battery side by side, centered on `x`. An unknown one is
/// a dash alone.
fn reading(cr: &Context, x: f64, level: Option<u8>) -> Result<(), Error> {
    const WIDTH: f64 = 25.0;
    const HEIGHT: f64 = 12.0;
    const SPACE: f64 = 6.0;
    const EDGE: f64 = 2.0;
    source(cr, SECONDARY, 1.0);
    let text = level.map_or_else(|| "—".to_owned(), |v| format!("{v}%"));
    let (layout, width) = line(cr, &text, 15.0, 15.0, Weight::Medium)?;
    let Some(level) = level else {
        show(cr, &layout, x - width / 2.0, LEVEL_Y);
        return Ok(());
    };
    let start = x - (width + SPACE + WIDTH + 2.6) / 2.0;
    show(cr, &layout, start, LEVEL_Y);

    let (left, top) = ((start + width + SPACE).round(), LEVEL_Y - 11.0);
    roundbox(cr, [left + 0.5, top + 0.5, WIDTH - 1.0, HEIGHT - 1.0], 3.6);
    source(cr, SECONDARY, 0.6);
    cr.set_line_width(1.0);
    cr.stroke()?;
    roundbox(cr, [left + WIDTH + 1.0, top + 4.0, 1.6, 4.0], 0.8);
    fill(cr, SECONDARY, 0.6)?;
    // Clipped to the full bar's shape, so a low level keeps its corners.
    let full = WIDTH - 2.0 * EDGE;
    cr.save()?;
    roundbox(
        cr,
        [left + EDGE, top + EDGE, full, HEIGHT - 2.0 * EDGE],
        2.2,
    );
    cr.clip();
    let length = full * f64::from(level.min(100)) / 100.0;
    cr.rectangle(left + EDGE, top, length, HEIGHT);
    fill(cr, if level > 20 { GREEN } else { RED }, 1.0)?;
    cr.restore()
}

/// The one level that stands for both pods, if one can: `Some(None)` when
/// neither is known, `None` when each needs its own.
fn shared(left: Option<u8>, right: Option<u8>) -> Option<Option<u8>> {
    match (left, right) {
        (Some(l), Some(r)) if l.abs_diff(r) <= TOGETHER => Some(Some(l.min(r))),
        (None, None) => Some(None),
        _ => None,
    }
}

fn background(cr: &Context) -> Result<(), Error> {
    // A soft shadow, kept inside the window's padding.
    let steps = super::PAD - 6;
    for i in 1..=steps {
        let a = f64::from(i);
        roundbox(cr, [-a, 5.0 - a, W + 2.0 * a, H + 2.0 * a], RADIUS + a);
        fill(cr, 0x000000, 0.022 * (1.0 - a / f64::from(steps + 1)))?;
    }
    roundbox(cr, [0.0, 0.0, W, H], RADIUS);
    fill(cr, 0xffffff, 1.0)
}

fn close(cr: &Context, hover: bool) -> Result<(), Error> {
    let (x, y) = (W - f64::from(CLOSE_INSET), f64::from(CLOSE_INSET));
    cr.new_sub_path();
    cr.arc(x, y, CLOSE_RADIUS, 0.0, TAU);
    fill(cr, if hover { 0xdcdcdf } else { 0xeeeeef }, 1.0)?;
    source(cr, 0x7f7f84, 1.0);
    cr.set_line_width(2.3);
    cr.set_line_cap(LineCap::Round);
    for dx in [-1.0, 1.0] {
        cr.move_to(x + dx * 4.6, y - 4.6);
        cr.rel_line_to(-dx * 9.2, 9.2);
    }
    cr.stroke()
}

fn card(
    cr: &Context,
    title: &str,
    [left, right, in_case]: [Option<u8>; 3],
    hover: bool,
) -> Result<(), Error> {
    cr.translate(PAD, PAD);
    background(cr)?;
    heading(cr, title)?;
    pod(cr, 0)?;
    pod(cr, 1)?;
    case(cr)?;
    if let Some(level) = shared(left, right) {
        reading(cr, PAIR_X, level)?;
    } else {
        reading(cr, POD_X[0], left)?;
        reading(cr, POD_X[1], right)?;
    }
    reading(cr, CASE_X, in_case)?;
    close(cr, hover)
}

pub(super) fn draw(cr: &Context, title: &str, levels: [Option<u8>; 3], hover: bool) {
    if let Err(error) = cr.save().and_then(|()| {
        let result = card(cr, title, levels, hover);
        result.and(cr.restore())
    }) {
        tracing::warn!(%error, "Could not render AirPods popup");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MARGIN: usize = super::super::PAD as usize;
    const STRIDE: usize = super::super::WIDTH as usize + 2 * MARGIN;

    fn render(levels: [Option<u8>; 3]) -> Vec<u32> {
        render_named("AirPods Pro 3", levels)
    }

    fn render_named(title: &str, levels: [Option<u8>; 3]) -> Vec<u32> {
        crate::ui::register_resources();
        let height = super::super::HEIGHT + 2 * super::super::PAD;
        let image = ImageSurface::create(Format::ARgb32, STRIDE as i32, height).unwrap();
        let cr = Context::new(&image).unwrap();
        draw(&cr, title, levels, false);
        cr.status().unwrap();
        drop(cr);
        let data = image.take_data().unwrap();
        let (pixels, _) = data.as_chunks::<4>();
        pixels.iter().map(|p| u32::from_ne_bytes(*p)).collect()
    }

    /// Whether `color` is anywhere in the level row within `half` of `x`.
    fn level_row_has(pixels: &[u32], x: f64, half: usize, color: u32) -> bool {
        let (x, y) = (x as usize + MARGIN, LEVEL_Y as usize + MARGIN);
        (y - 12..y + 4)
            .any(|y| pixels[y * STRIDE + x - half..y * STRIDE + x + half].contains(&color))
    }

    #[test]
    fn close_levels_share_the_lower_reading_and_others_stay_apart() {
        assert_eq!(shared(Some(86), Some(88)), Some(Some(86)));
        assert_eq!(shared(Some(90), Some(80)), None);
        assert_eq!(shared(Some(90), None), None);
        assert_eq!(shared(None, None), Some(None));
    }

    #[test]
    fn a_low_level_is_red_and_an_unknown_one_has_no_battery() {
        const ON: u32 = 0xff34c759;
        const LOW: u32 = 0xffff3b30;
        let pixels = render([Some(100), Some(10), None]);
        assert!(level_row_has(&pixels, POD_X[0], 42, ON));
        assert!(level_row_has(&pixels, POD_X[1], 42, LOW));
        assert!(!level_row_has(&pixels, CASE_X, 42, ON));
        assert!(!level_row_has(&pixels, CASE_X, 42, LOW));
        assert_ne!(pixels, render([Some(100), Some(10), Some(0)]));
    }

    #[test]
    fn a_long_name_stays_clear_of_the_close_button() {
        let pixels = render_named("A pair with a very long name of its own", [None; 3]);
        let edge = MARGIN + ((W + TITLE_LIMIT) / 2.0) as usize + 2;
        let close = MARGIN + (W - f64::from(CLOSE_INSET) - CLOSE_RADIUS) as usize - 1;
        for y in MARGIN + 30..MARGIN + 70 {
            let gap = &pixels[y * STRIDE + edge..y * STRIDE + close];
            assert!(gap.iter().all(|p| *p == 0xffffffff), "row {y}");
        }
    }

    #[test]
    fn the_artwork_is_on_a_white_card() {
        let pixels = render([None; 3]);
        let row = (ART_Y as usize + MARGIN) * STRIDE + MARGIN;
        assert_eq!(pixels[row + 12], 0xffffffff);
        for x in [POD_X[0], POD_X[1], CASE_X] {
            let x = row + x as usize;
            assert!(pixels[x - 30..x + 30].iter().any(|p| *p != 0xffffffff));
        }
    }
}
