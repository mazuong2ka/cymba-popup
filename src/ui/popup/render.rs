//! MayPods-EN's Cairo drawing, in logical pixels. Both status lines keep the
//! three component readings so a connection never hides the case's level.

use std::f64::consts::{FRAC_PI_2, TAU};

use gtk::cairo::{
    Context, Error, FontSlant, FontWeight, Gradient, LineCap, LinearGradient, RadialGradient,
};

const W: f64 = super::WIDTH as f64;
const H: f64 = super::HEIGHT as f64;
const PAD: f64 = super::PAD as f64;

fn rgb(color: u32) -> [f64; 3] {
    let [_, r, g, b] = color.to_be_bytes();
    [r, g, b].map(|v| f64::from(v) / 255.0)
}

fn source(cr: &Context, color: u32, alpha: f64) {
    let [r, g, b] = rgb(color);
    cr.set_source_rgba(r, g, b, alpha);
}

fn fill(cr: &Context, color: u32, alpha: f64) -> Result<(), Error> {
    source(cr, color, alpha);
    cr.fill()
}

fn gradient(cr: &Context, pattern: &Gradient, stops: &[(u32, f64)]) -> Result<(), Error> {
    for (i, &(color, alpha)) in stops.iter().enumerate() {
        let [r, g, b] = rgb(color);
        pattern.add_color_stop_rgba(i as f64 / (stops.len() - 1) as f64, r, g, b, alpha);
    }
    cr.set_source(pattern)?;
    cr.fill()
}

fn linear<const N: usize>(
    cr: &Context,
    [x, y, x2, y2]: [f64; 4],
    colors: [u32; N],
) -> Result<(), Error> {
    gradient(
        cr,
        &LinearGradient::new(x, y, x2, y2),
        &colors.map(|c| (c, 1.0)),
    )
}

fn roundbox(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_sub_path();
    cr.arc(x + w - r, y + r, r, -FRAC_PI_2, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, FRAC_PI_2);
    cr.arc(x + r, y + h - r, r, FRAC_PI_2, 2.0 * FRAC_PI_2);
    cr.arc(x + r, y + r, r, 2.0 * FRAC_PI_2, 3.0 * FRAC_PI_2);
    cr.close_path();
}

fn oval(cr: &Context, x: f64, y: f64, rx: f64, ry: f64) -> Result<(), Error> {
    cr.save()?;
    cr.translate(x, y);
    cr.scale(rx, ry);
    cr.new_sub_path();
    cr.arc(0.0, 0.0, 1.0, 0.0, TAU);
    cr.close_path();
    cr.restore()
}

fn earbud(cr: &Context, x: f64, y: f64, flip: f64, angle: f64, scale: f64) -> Result<(), Error> {
    cr.save()?;
    cr.translate(x, y);
    cr.rotate(angle.to_radians());
    cr.scale(scale * flip, scale);

    // Silicone tip and recessed opening.
    cr.save()?;
    cr.translate(13.0, 1.0);
    cr.rotate(-0.24);
    roundbox(cr, -6.0, -9.0, 18.0, 19.0, 6.0);
    linear(
        cr,
        [0.0, -10.0, 0.0, 10.0],
        [0xaeb8c6, 0xffffff, 0xe1e6ed, 0xa8b0bc, 0x7a8495],
    )?;
    oval(cr, 10.8, 0.4, 3.7, 7.8)?;
    linear(cr, [8.0, -6.0, 13.0, 5.0], [0xe9edf2, 0xffffff, 0xc9d0dc])?;
    oval(cr, 11.6, 0.1, 2.2, 5.6)?;
    linear(cr, [10.0, -6.0, 13.0, 6.0], [0x565c66, 0x939ca7, 0xcbd2dc])?;
    cr.restore()?;

    // Stem and polished contact.
    roundbox(cr, -14.0, -3.0, 11.8, 46.0, 5.6);
    linear(
        cr,
        [-14.0, 16.0, -2.2, 16.0],
        [0x979fab, 0xe7ecf2, 0xffffff, 0xf5f7f9, 0xcbd3e0, 0x9da7b6],
    )?;
    cr.move_to(-13.8, 38.5);
    cr.curve_to(-11.8, 40.0, -5.2, 40.0, -2.4, 38.5);
    cr.curve_to(-3.0, 44.5, -13.2, 44.5, -13.8, 38.5);
    linear(
        cr,
        [-14.0, 38.0, -2.0, 39.0],
        [0x6a7481, 0xdde1e8, 0x8f97a5, 0xf2f5f9, 0x707987],
    )?;
    roundbox(cr, -12.0, 16.0, 2.0, 15.0, 0.95);
    linear(cr, [-12.0, 22.0, -10.0, 22.0], [0xbdc6d2, 0xf5f8ff])?;

    cr.move_to(-14.0, 20.0);
    cr.curve_to(-13.0, 10.0, -20.0, 3.0, -14.0, -8.0);
    cr.curve_to(-9.0, -18.0, 7.0, -17.0, 13.0, -8.0);
    cr.curve_to(18.0, 0.0, 14.0, 10.0, 6.0, 13.0);
    cr.curve_to(2.0, 14.0, -1.0, 14.0, -2.2, 20.0);
    cr.close_path();
    gradient(
        cr,
        &RadialGradient::new(-5.0, -10.0, 1.0, 0.0, 0.0, 22.0),
        &[
            (0xffffff, 1.0),
            (0xfafbfd, 1.0),
            (0xedf1f8, 1.0),
            (0xccd3df, 1.0),
            (0x969faf, 1.0),
        ],
    )?;

    // Blend the housing into the stem.
    cr.save()?;
    roundbox(cr, -14.0, 11.0, 11.8, 13.0, 0.1);
    cr.clip();
    cr.rectangle(-14.0, 10.0, 12.0, 15.0);
    gradient(
        cr,
        &LinearGradient::new(-14.0, 14.0, -2.2, 14.0),
        &[
            (0x9ca9ba, 0.86),
            (0xfdfefe, 0.48),
            (0xf5f7fa, 0.44),
            (0xa4aebe, 0.9),
        ],
    )?;
    cr.restore()?;

    cr.save()?;
    cr.translate(-7.0, -4.0);
    cr.rotate(-0.82);
    roundbox(cr, -6.8, -2.9, 13.6, 5.8, 2.9);
    linear(
        cr,
        [0.0, -3.0, 0.0, 3.0],
        [0x68717b, 0x0b1016, 0x222937, 0x646b77],
    )?;
    roundbox(cr, -5.7, -1.95, 11.4, 3.9, 1.95);
    fill(cr, 0x11141c, 1.0)?;
    cr.restore()?;
    oval(cr, 7.0, 5.0, 1.6, 2.0)?;
    fill(cr, 0x242936, 1.0)?;
    oval(cr, -0.2, -12.2, 5.6, 1.2)?;
    fill(cr, 0xffffff, 0.8)?;
    oval(cr, -8.0, 41.0, 1.9, 0.7)?;
    fill(cr, 0x48505b, 1.0)?;
    cr.restore()
}

fn background(cr: &Context) -> Result<(), Error> {
    for i in 1..=18 {
        let a = f64::from(i);
        roundbox(
            cr,
            -a * 0.86,
            4.0 - a * 0.72,
            W + a * 1.72,
            H + a * 1.6,
            23.0 + a * 0.77,
        );
        fill(cr, 0x070910, 0.031 * (19.0 - a) / 18.0)?;
    }
    roundbox(cr, 0.0, 0.0, W, H, 23.0);
    cr.clip();
    cr.rectangle(0.0, 0.0, W, H);
    gradient(
        cr,
        &LinearGradient::new(48.0, -5.0, 126.0, 126.0),
        &[(0x323943, 0.965), (0x22262d, 0.965), (0x181c22, 0.965)],
    )?;
    cr.rectangle(0.0, 0.0, W, H);
    gradient(
        cr,
        &RadialGradient::new(43.0, 26.0, 2.0, 51.0, 49.0, 104.0),
        &[(0x88c8ff, 0.21), (0x76adc8, 0.08), (0x64a3bd, 0.0)],
    )?;

    oval(cr, 55.0, 89.0, 41.0, 12.0)?;
    cr.save()?;
    cr.translate(54.0, 88.0);
    cr.scale(1.0, 0.25);
    gradient(
        cr,
        &RadialGradient::new(0.0, 0.0, 0.0, 0.0, 0.0, 41.0),
        &[(0x000916, 0.5), (0x02050e, 0.0)],
    )?;
    cr.restore()?;
    earbud(cr, 29.0, 43.0, 1.0, -15.0, 0.88)?;
    earbud(cr, 78.0, 35.0, -1.0, 14.0, 0.92)
}

fn label(
    cr: &Context,
    x: f64,
    y: f64,
    text: &str,
    size: f64,
    weight: FontWeight,
    color: u32,
) -> Result<(), Error> {
    cr.select_font_face("sans-serif", FontSlant::Normal, weight);
    cr.set_font_size(size);
    source(cr, color, 1.0);
    cr.move_to(x, y);
    cr.show_text(text.split_once('\0').map_or(text, |(prefix, _)| prefix))
}

fn batteries(cr: &Context, levels: [Option<u8>; 3]) -> Result<(), Error> {
    let columns = [
        (108.0, "Left", 66.0),
        (184.0, "Right", 66.0),
        (265.0, "Case", 71.0),
    ];
    for ((x, tag, width), value) in columns.into_iter().zip(levels) {
        label(cr, x, 85.0, tag, 11.5, FontWeight::Normal, 0xb9c5d0)?;
        let n = x + cr.text_extents(tag)?.x_advance() + 4.0;
        let text = value.map_or_else(|| "—".to_owned(), |v| format!("{v}%"));
        let size = if value == Some(100) { 12.0 } else { 13.0 };
        label(cr, n, 85.0, &text, size, FontWeight::Bold, 0xeff7fd)?;
        roundbox(cr, x, 91.0, width, 2.7, 1.32);
        fill(cr, 0xc2d3ed, 0.22)?;
        if let Some(v) = value.filter(|&v| v > 0) {
            let length = width * f64::from(v) / 100.0;
            roundbox(cr, x, 91.0, length, 2.7, 1.32_f64.min(length / 2.0));
            fill(cr, if v > 20 { 0x67e5ba } else { 0xffbb75 }, 1.0)?;
        }
    }
    Ok(())
}

fn card(
    cr: &Context,
    title: &str,
    connected: bool,
    levels: [Option<u8>; 3],
    hover: bool,
) -> Result<(), Error> {
    cr.translate(PAD, PAD);
    cr.set_line_cap(LineCap::Round);
    background(cr)?;

    cr.save()?;
    cr.rectangle(106.0, 10.0, W - 145.0, 29.0);
    cr.clip();
    label(cr, 108.0, 33.0, title, 17.5, FontWeight::Bold, 0xfcfdff)?;
    cr.restore()?;
    let (status, dot) = if connected {
        ("Connected", 0x71efc2)
    } else {
        ("Case open", 0x8accff)
    };
    oval(cr, 112.0, 51.0, 3.35, 3.35)?;
    fill(cr, dot, 1.0)?;
    label(cr, 122.0, 55.0, status, 13.0, FontWeight::Normal, 0xd7e1ed)?;
    batteries(cr, levels)?;

    if hover {
        oval(cr, W - 23.0, 23.0, 10.0, 10.0)?;
        fill(cr, 0xf6f9ff, 0.13)?;
        source(cr, 0xffffff, 0.9);
        cr.set_line_width(1.4);
        for dx in [-1.0, 1.0] {
            cr.move_to(W - 23.0 + dx * 3.2, 19.8);
            cr.rel_line_to(-dx * 6.4, 6.4);
        }
        cr.stroke()?;
    }

    roundbox(cr, 0.65, 0.65, W - 1.3, H - 1.3, 22.5);
    cr.set_line_width(1.2);
    let border = LinearGradient::new(0.0, 0.0, 60.0, H);
    border.add_color_stop_rgba(0.0, 1.0, 1.0, 1.0, 0.28);
    border.add_color_stop_rgba(1.0, 1.0, 1.0, 1.0, 0.1);
    cr.set_source(&border)?;
    cr.stroke()
}

pub(super) fn draw(
    cr: &Context,
    title: &str,
    connected: bool,
    levels: [Option<u8>; 3],
    hover: bool,
) {
    if let Err(error) = cr.save().and_then(|()| {
        let result = card(cr, title, connected, levels, hover);
        result.and(cr.restore())
    }) {
        tracing::warn!(%error, "Could not render AirPods popup");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gtk::cairo::{Format, ImageSurface};

    fn render(connected: bool, left: Option<u8>, hover: bool) -> Vec<u32> {
        let image = ImageSurface::create(Format::ARgb32, 398, 148).unwrap();
        let cr = Context::new(&image).unwrap();
        draw(
            &cr,
            "AirPods Pro 3",
            connected,
            [left, Some(100), Some(10)],
            hover,
        );
        cr.status().unwrap();
        drop(cr);
        image
            .take_data()
            .unwrap()
            .chunks_exact(4)
            .map(|pixel| u32::from_ne_bytes(pixel.try_into().unwrap()))
            .collect()
    }

    #[test]
    fn zero_and_unknown_have_different_labels_and_connection_keeps_the_bars() {
        let unknown = render(false, None, false);
        let zero = render(false, Some(0), false);
        let connected = render(true, Some(0), true);
        let labels = 91 * 398..108 * 398;
        assert_ne!(unknown[labels.clone()], zero[labels]);
        assert_eq!(unknown[110 * 398..], zero[110 * 398..]);
        assert_eq!(zero[90 * 398..], connected[90 * 398..]);

        let bars = &connected[112 * 398..];
        assert_eq!(bars[267], 0xff67e5ba); // full right
        assert_eq!(bars[288], 0xffffbb75); // low case
        assert_ne!(bars[320], 0xffffbb75);
        assert_eq!(zero[71 * 398 + 132], 0xff8accff);
        assert_eq!(connected[71 * 398 + 132], 0xff71efc2);
        assert_ne!(zero[43 * 398 + 355], connected[43 * 398 + 355]);
    }
}
