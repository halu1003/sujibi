//! Sound-driven portraits. Both poses share the original 1672 × 941 artboard
//! so that the ear hinges and the surrounding meter stay in the same place.
use std::{f32::consts::TAU, time::Instant};
use windows_sys::Win32::Graphics::Gdi::*;

const SIDE: usize = 610;
const CENTER: (f32, f32) = (1220., 416.);
const RADII: usize = 100;

/// Ten 10 ms RMS samples per capture buffer. Ignore the noise floor and compress
/// the remaining dynamic range so that ordinary conversation is readable.
pub fn envelope(pcm: &[i16]) -> [f32; 10] {
    let mut levels = [0.; 10];
    for (slot, chunk) in levels.iter_mut().zip(pcm.chunks(160)) {
        let power = chunk
            .iter()
            .map(|&s| (s as f32 / 32768.).powi(2))
            .sum::<f32>()
            / chunk.len() as f32;
        *slot = ((10. * power.max(1e-10).log10() + 52.) / 38.).clamp(0., 1.);
    }
    levels
}

#[derive(Default)]
struct Joint {
    angle: f32,
    speed: f32,
}

impl Joint {
    fn step(&mut self, target: f32, dt: f32, spring: f32) {
        // A damped torsional spring. Use short substeps after a delayed frame.
        let steps = (dt / 0.008).ceil().max(1.) as i32;
        for _ in 0..steps {
            let step = dt / steps as f32;
            self.speed += ((target - self.angle) * spring - 24. * self.speed) * step;
            self.angle += self.speed * step;
        }
    }
}

pub struct Motion {
    recent: [f32; RADII],
    bars: [f32; RADII],
    ears: [Joint; 2],
    target: [f32; 2],
    last: Instant,
    received: Instant,
    listening: bool,
    pub moving: bool,
}
impl Default for Motion {
    fn default() -> Self {
        let now = Instant::now();
        Self {
            recent: [0.; RADII],
            bars: [0.; RADII],
            ears: Default::default(),
            target: [0.; 2],
            last: now,
            received: now,
            listening: false,
            moving: false,
        }
    }
}
impl Motion {
    pub fn input(&mut self, samples: [f32; 10]) {
        self.received = Instant::now();
        self.recent.rotate_left(10);
        self.recent[RADII - 10..].copy_from_slice(&samples);
        // Require five audible 10 ms intervals in a 100 ms buffer. The UI
        // resets Motion on pause/stop, not in gaps between words.
        self.listening |= samples.iter().filter(|&&v| v >= 0.13).count() >= 5;
        let rms = (samples.iter().map(|x| x * x).sum::<f32>() / 10.).sqrt();
        let onset = (rms - self.target[0]).max(0.);
        self.target = [
            (rms + 0.36 * onset).min(1.),
            (0.78 * rms + 0.22 * self.target[0]).min(1.),
        ];
        self.moving |= self.recent.iter().any(|&v| v > 0.);
    }
    pub fn tick(&mut self) -> bool {
        let dt = self.last.elapsed().as_secs_f32().min(0.06);
        self.last = Instant::now();
        if !self.moving {
            return false;
        }
        if self.received.elapsed().as_secs_f32() > 0.32 {
            self.target = [0.; 2];
            self.recent.fill(0.);
        }
        self.advance(dt);
        true
    }
    fn advance(&mut self, dt: f32) {
        self.ears[0].step(self.target[0] * 0.30, dt, 505.);
        self.ears[1].step(self.target[1] * 0.26, dt, 380.);
        let k = 1. - (-dt * 21.).exp();
        for (i, bar) in self.bars.iter_mut().enumerate() {
            let level = self.recent[i] * 0.6
                + self.recent[(i + 1) % RADII] * 0.2
                + self.recent[(i + RADII - 1) % RADII] * 0.2;
            *bar += (level - *bar) * k;
        }
        self.moving =
            self.bars.iter().any(|&b| b > 0.003) || self.ears.iter().any(|e| e.angle.abs() > 0.001);
    }
}

fn smooth(v: f32) -> f32 {
    let t = v.clamp(0., 1.);
    t * t * (3. - 2. * t)
}
fn mix(a: u32, b: u32, t: f32) -> u32 {
    if t <= 0. {
        return a;
    }
    if t >= 1. {
        return b;
    }
    let w = (t * 256.) as u32;
    let rb = ((a & 0xff00ff) * (256 - w) + (b & 0xff00ff) * w) >> 8;
    let g = ((a & 0xff00) * (256 - w) + (b & 0xff00) * w) >> 8;
    (rb & 0xff00ff) | (g & 0xff00)
}

// Inverse rotation about each ear's hinge. The falloff pins the cheek, hair,
// and the waving hand, while allowing an increasing bend towards each tip.
fn ear_uv(x: f32, y: f32, angles: [(f32, f32); 2]) -> (f32, f32) {
    let (dx, dy, power, (s, c)) = if x < 990. && y < 535. {
        (
            x - 986.,
            y - 408.,
            smooth((986. - x) / 208.) * smooth((y - 132.) / 100.),
            angles[0],
        )
    } else if x > 1424. && y < 390. {
        (
            x - 1448.,
            y - 294.,
            smooth((x - 1424.) / 140.) * smooth((390. - y) / 64.),
            angles[1],
        )
    } else {
        return (x, y);
    };
    (
        x + power * (dx * (c - 1.) + dy * s),
        y + power * (dy * (c - 1.) - dx * s),
    )
}

#[derive(Clone, Copy)]
struct Texel {
    color: u32,
    alpha: f32,
}
struct Pixel {
    background: u32,
    bar: usize,
    radius: f32,
    coverage: f32,
    color: u32,
    x: f32,
    y: f32,
    sprite: Texel,
    ear: bool,
}
pub struct Portrait {
    textures: [Vec<Texel>; 2],
    listening: bool,
    pixels: Vec<Pixel>,
    frame: Vec<u32>,
    size: usize,
    dark: bool,
}

impl Portrait {
    fn listening_texture() -> Vec<Texel> {
        let bytes = include_bytes!("../assets/listening.png");
        let mut decoder = png::Decoder::new(&bytes[..]);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().expect("embedded listening portrait");
        let mut data = vec![0; reader.output_buffer_size()];
        let info = reader
            .next_frame(&mut data)
            .expect("listening portrait pixels");
        assert_eq!(
            (info.width, info.height, info.color_type),
            (1254, 1254, png::ColorType::Rgba)
        );
        let mut texture = Vec::with_capacity(SIDE * 470);
        for row in 0..470 {
            for col in 0..SIDE {
                // Align the tips and brow with the waving pose. Downsample in
                // premultiplied alpha so the edge stays clean in either theme.
                let x = ((col as f32 * 2. + 452. - 678.) / 0.79).round() as i32;
                let y = ((row as f32 * 2. + 12.) / 0.79).round() as i32;
                if !(0..1253).contains(&x) || !(0..1253).contains(&y) {
                    texture.push(Texel {
                        color: 0,
                        alpha: 0.,
                    });
                    continue;
                }
                let mut rgb = [0u32; 3];
                let mut alpha = 0u32;
                for delta in [0, 1, 1254, 1255] {
                    let i = 4 * ((y * 1254 + x) as usize + delta);
                    let a = data[i + 3] as u32;
                    alpha += a;
                    for j in 0..3 {
                        rgb[j] += data[i + j] as u32 * a;
                    }
                }
                let [r, g, b] = rgb.map(|v| v / alpha.max(1));
                texture.push(Texel {
                    color: (r << 16) | (g << 8) | b,
                    alpha: alpha as f32 / 1020.,
                });
            }
        }
        texture
    }

    pub fn new() -> Self {
        let bytes = include_bytes!("../assets/character-source.png");
        let mut decoder = png::Decoder::new(&bytes[..]);
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().expect("embedded portrait");
        let mut data = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut data).expect("portrait pixels");
        let channels = info.color_type.samples();
        assert_eq!((info.width, info.height), (1672, 941));
        // Texture atlas coordinates omit the surrounding lettering and icons.
        // Keep interior whites (eye reflections, badge) opaque.
        let mut texture = Vec::with_capacity(SIDE * 470);
        for row in 0..470 {
            for col in 0..SIDE {
                let x = col * 2 + 452;
                let y = row * 2;
                let mut rgb = [0u32; 3];
                for i in [0, 1, 1672, 1673] {
                    let off = (y * 1672 + x + i) * channels;
                    for j in 0..3 {
                        rgb[j] += data[off + j] as u32
                    }
                }
                let [r, g, b] = rgb.map(|v| v / 4);
                let visible = if y < 272 {
                    x > 862
                } else if y < 416 {
                    x > 660 + (y - 272) * 2 / 3 - 12 && !(x > 1570 && g > r)
                } else if y < 520 {
                    x > 736 + (y - 416) * 3 / 4 && !(x > 1570 && g > r)
                } else {
                    x > 890
                };
                let interior = ((1020..1410).contains(&x) && (250..407).contains(&y))
                    || ((1180..1390).contains(&x) && y > 558);
                let alpha = if !visible {
                    0.
                } else if interior {
                    1.
                } else {
                    smooth((249. - r.min(g).min(b) as f32) / 29.)
                };
                texture.push(Texel {
                    color: (r << 16) | (g << 8) | b,
                    alpha,
                });
            }
        }
        Self {
            textures: [texture, Self::listening_texture()],
            listening: false,
            pixels: Vec::new(),
            frame: Vec::new(),
            size: 0,
            dark: false,
        }
    }
    fn sample(&self, x: f32, y: f32) -> Texel {
        let u = (x - 452.) * 0.5;
        let v = y * 0.5;
        if u < 0. || v < 0. || u >= 609. || v >= 469. {
            return Texel {
                alpha: 0.,
                color: 0,
            };
        }
        let i = v as usize * SIDE + u as usize;
        let texture = &self.textures[self.listening as usize];
        let (a, b, c, d) = (
            texture[i],
            texture[i + 1],
            texture[i + SIDE],
            texture[i + SIDE + 1],
        );
        let (f, g) = (u.fract(), v.fract());
        let color = mix(mix(a.color, b.color, f), mix(c.color, d.color, f), g);
        let alpha =
            (a.alpha * (1. - f) + b.alpha * f) * (1. - g) + (c.alpha * (1. - f) + d.alpha * f) * g;
        Texel { color, alpha }
    }
    fn cache(&mut self, size: usize, dark: bool) {
        self.dark = dark;
        self.size = size;
        self.frame.resize(size * size, 0);
        self.pixels.clear();
        let scale = 1220. / size as f32;
        let (base, inside, a, b) = if dark {
            (0x101d2c, 0x184545, 0x68efcd, 0x519afc)
        } else {
            (0xeaf5f4, 0xc7eae6, 0x007865, 0x285cb7)
        };
        for row in 0..size {
            for col in 0..size {
                let dx = (col as f32 + 0.5) * scale - 610.;
                let dy = (row as f32 + 0.5) * scale - 610.;
                let (x, y) = (dx + CENTER.0, dy + CENTER.1);
                let r = dx.hypot(dy);
                let arc = dy.atan2(dx) / TAU * RADII as f32 + RADII as f32;
                let bar = arc.round() as usize % RADII;
                let side = (arc - arc.round()).abs() * r * (TAU / RADII as f32);
                let coverage = ((6.1 - side) / scale + 0.5).clamp(0., 1.);
                let color = mix(a, b, ((dx + dy) * 0.00065 + 0.48).clamp(0., 1.));
                let bg = mix(base, inside, smooth((430. - r) / scale + 0.5));
                let background = mix(
                    bg,
                    color,
                    0.45 * smooth((3.8 - (r - 432.).abs()) / scale + 0.5),
                );
                let mut sprite = self.sample(x, y);
                if y > 505. {
                    sprite.alpha *= smooth((429. - r) / scale + 0.5);
                }
                let ear = (x < 990. && y > 128. && y < 505.) || (x > 1424. && y < 386.);
                self.pixels.push(Pixel {
                    background,
                    bar,
                    radius: r,
                    coverage,
                    color,
                    x,
                    y,
                    sprite,
                    ear,
                });
            }
        }
    }
    fn render(&mut self, size: usize, dark: bool, motion: &Motion) {
        if self.size != size || self.dark != dark || self.listening != motion.listening {
            self.listening = motion.listening;
            self.cache(size, dark)
        }
        let scale = size as f32 / 1220.;
        let angles = [
            motion.ears[0].angle.sin_cos(),
            (-motion.ears[1].angle).sin_cos(),
        ];
        let mut bars = [0.; RADII];
        for (i, b) in bars.iter_mut().enumerate() {
            let v = motion.bars[i];
            *b = 482. + v * 112.;
        }
        for (i, p) in self.pixels.iter().enumerate() {
            let mut bg = p.background;
            if p.coverage > 0. && p.radius > 448. {
                let t = motion.bars[p.bar];
                let span = (p.radius - 455.).min(bars[p.bar] - p.radius);
                let opacity = p.coverage * (span * scale + 0.5).clamp(0., 1.) * (0.60 + 0.4 * t);
                bg = mix(bg, p.color, opacity);
            }
            self.frame[i] = if p.ear && motion.moving {
                let (x, y) = ear_uv(p.x, p.y, angles);
                let sample = self.sample(x, y);
                mix(bg, sample.color, sample.alpha)
            } else {
                mix(bg, p.sprite.color, p.sprite.alpha)
            };
        }
    }
    pub fn draw(&mut self, dc: HDC, x: i32, y: i32, size: i32, dark: bool, motion: &Motion) {
        if size <= 0 {
            return;
        }
        // Cap the backing bitmap for large DPI displays and stretch only at blit.
        let n = size.min(448);
        self.render(n as usize, dark, motion);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: n,
                biHeight: -n,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        unsafe {
            StretchDIBits(
                dc,
                x,
                y,
                size,
                size,
                0,
                0,
                n,
                n,
                self.frame.as_ptr().cast(),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listening_needs_sound_and_stays_between_phrases() {
        let mut m = Motion::default();
        m.input(envelope(&[0; 1600]));
        let mut click = [0; 1600];
        click[900] = i16::MAX;
        m.input(envelope(&click));
        assert!(!m.listening);
        m.input(envelope(&[700; 1600]));
        assert!(m.listening);
        for _ in 0..50 {
            m.input([0.; 10]);
            m.advance(0.1);
        }
        assert!(m.listening && !m.moving);
        let mut portrait = Portrait::new();
        for dark in [true, false] {
            portrait.render(260, dark, &Motion::default());
            let waving = portrait.frame.clone();
            portrait.render(260, dark, &m);
            assert_ne!(portrait.frame[165 * 260 + 144], waving[165 * 260 + 144]);
            portrait.render(260, dark, &Motion::default());
            assert_eq!(portrait.frame, waving);
        }
    }
    #[test]
    fn audio_drives_tips_but_not_face() {
        let mut motion = Motion::default();
        motion.input(envelope(&[0; 1600]));
        assert!(!motion.moving);
        motion.input(envelope(&[6000; 1600]));
        for _ in 0..4 {
            motion.advance(0.033)
        }
        let angles = [
            motion.ears[0].angle.sin_cos(),
            (-motion.ears[1].angle).sin_cos(),
        ];
        assert!(motion.bars[96] > 0.65);
        // When the ear lifts, a screen pixel samples a lower point in the source.
        assert!(ear_uv(720., 315., angles).1 > 350.);
        assert!(ear_uv(1620., 136., angles).1 > 162.);
        let mut portrait = Portrait::new();
        portrait.render(
            260,
            true,
            &Motion {
                listening: true,
                ..Motion::default()
            },
        );
        let resting = portrait.frame.clone();
        portrait.render(260, true, &motion);
        let different = |x: usize, y: usize| resting[y * 260 + x] != portrait.frame[y * 260 + x];
        assert!((18..74).any(|x| (85..144).any(|y| different(x, y))));
        assert!((190..225).any(|x| (45..100).any(|y| different(x, y))));
        assert!((95..170).all(|x| (91..140).all(|y| !different(x, y))));
        for (x, y) in [(1130., 330.), (1320., 320.), (1540., 445.)] {
            assert_eq!(ear_uv(x, y, angles), (x, y));
        }
        for _ in 0..15 {
            motion.input([0.; 10]);
            motion.advance(0.1);
        }
        assert!(!motion.moving);
    }
}
