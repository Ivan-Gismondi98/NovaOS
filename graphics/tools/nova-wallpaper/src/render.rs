//! Camera, materiali, lago e resa finale.

use std::sync::Mutex;

use crate::math::{Vec3, fbm, noise, random, smooth, v3};
use crate::scene::Scene;
use crate::sky::{gradient, sky};
use crate::terrain::Terrain;

const EYE_HEIGHT: f32 = 26.0;
/// Semilarghezza del campo visivo, come tangente: circa 50 gradi in tutto.
const HALF_WIDTH: f32 = 0.466;

pub(crate) struct Frame {
    pub(crate) width: usize,
    pub(crate) height: usize,
    /// Campioni per lato del pixel.
    pub(crate) samples: usize,
    pub(crate) threads: usize,
}

struct View<'a> {
    scene: &'a Scene,
    terrain: &'a Terrain,
    pixel: f32,
}

pub(crate) fn render(scene: &Scene, terrain: &Terrain, frame: &Frame) -> Vec<u8> {
    let mut pixels = vec![0_u8; frame.width * frame.height * 3];
    let view = View {
        scene,
        terrain,
        pixel: 2.0 * HALF_WIDTH / frame.width as f32,
    };
    let rows = Mutex::new(pixels.chunks_mut(frame.width * 3).enumerate());
    std::thread::scope(|scope| {
        for _ in 0..frame.threads.max(1) {
            scope.spawn(|| {
                loop {
                    let next = match rows.lock() {
                        Ok(mut rows) => rows.next(),
                        Err(_) => None,
                    };
                    let Some((y, row)) = next else { break };
                    view.row(frame, y, row);
                }
            });
        }
    });
    pixels
}

impl View<'_> {
    fn row(&self, frame: &Frame, y: usize, row: &mut [u8]) {
        let n = frame.samples.max(1);
        for (x, out) in row.as_chunks_mut::<3>().0.iter_mut().enumerate() {
            let mut sum = Vec3::ZERO;
            for sample in 0..n * n {
                let key = (x * n * n + sample) as i32;
                let jx = (sample % n) as f32 + random(key, y as i32, 1);
                let jy = (sample / n) as f32 + random(key, y as i32, 2);
                let u = (x as f32 + jx / n as f32) / frame.width as f32;
                let v = (y as f32 + jy / n as f32) / frame.height as f32;
                let px = (u - 0.5) * 2.0 * HALF_WIDTH;
                let aspect = frame.height as f32 / frame.width as f32;
                let py = (self.scene.horizon - v) * 2.0 * HALF_WIDTH * aspect;
                let color = self.trace(px, py, key.wrapping_mul(31) ^ y as i32);
                // La curva si applica per campione: smussa meglio i bordi luminosi.
                sum = sum + tone(color * self.scene.exposure);
            }
            let color = sum * (1.0 / (n * n) as f32);
            for (channel, value) in [color.x, color.y, color.z].into_iter().enumerate() {
                let salt = 10 + channel as u32 * 2;
                let (a, b) = (
                    random(x as i32, y as i32, salt),
                    random(x as i32, y as i32, salt + 1),
                );
                // Dithering triangolare: evita le bande nelle sfumature scure.
                out[channel] = (value * 255.0 + a + b - 0.5).clamp(0.0, 255.0) as u8;
            }
        }
    }

    fn trace(&self, px: f32, py: f32, key: i32) -> Vec3 {
        let eye = v3(0.0, EYE_HEIGHT, 0.0);
        let dir = v3(px, py, 1.0);
        let water = if py < 0.0 {
            EYE_HEIGHT / -py
        } else {
            f32::INFINITY
        };
        match self.terrain.hit(eye, dir, 600.0, 0.0011) {
            Some(t) if t < water => self.land(eye + dir * t, t, px, py),
            _ if water < 14_000.0 => self.lake(px, py, water, key),
            _ => sky(self.scene, px, py),
        }
    }

    fn land(&self, p: Vec3, t: f32, px: f32, py: f32) -> Vec3 {
        let scene = self.scene;
        let seed = scene.seed;
        let ground = self.terrain.ground(p.x, p.z);
        let reach = (t * self.pixel).clamp(2.5, 9.0);
        let broad = self.terrain.normal(p.x, p.z, reach);
        let bump = |ox: f32, oz: f32| {
            fbm(
                (p.x + ox) / 38.0,
                (p.z + oz) / 38.0 + p.y / 60.0,
                5,
                seed + 100,
            )
        };
        let here = bump(0.0, 0.0);
        let rugged = 1.0 - smooth(0.55, 0.9, broad.y);
        let k = 0.55 + 1.5 * rugged;
        let normal = (broad + v3(here - bump(4.0, 0.0), 0.0, here - bump(0.0, 4.0)) * k).norm();

        let layers = noise(p.x / 900.0, p.y / 34.0 + here * 1.2, seed + 110);
        let rock =
            v3(0.15, 0.15, 0.17).mix(v3(0.28, 0.265, 0.27), smooth(-0.5, 0.6, layers + here));
        let grass = v3(0.085, 0.115, 0.045).mix(v3(0.20, 0.16, 0.08), smooth(-0.3, 0.4, here));
        let mut albedo = grass.mix(rock, smooth(0.86, 0.66, broad.y + here * 0.12));
        let altitude = ground + 260.0 * fbm(p.x / 520.0, p.z / 520.0, 4, seed + 120);
        let snow = smooth(scene.snow_line - 160.0, scene.snow_line + 330.0, altitude)
            * smooth(
                0.54,
                0.70,
                normal.y + here * 0.20 + 0.07 * smooth(900.0, 2000.0, ground),
            );
        albedo = albedo.mix(v3(0.86, 0.89, 0.95), snow);

        let canopy = p.y - ground;
        let mut shade = 1.0;
        let mut facing = normal;
        if canopy > 0.6 {
            let top = smooth(0.0, 20.0, canopy);
            let hue = random((p.x / 11.0) as i32, (p.z / 11.0) as i32, seed + 130);
            albedo = v3(0.030, 0.052, 0.032).mix(v3(0.060, 0.080, 0.038), hue);
            shade = 0.25 + 0.75 * top;
            facing = (broad + v3(0.0, 0.3, 0.0)).norm();
        }
        let sun = scene.light_dir.norm();
        let (shadow, occlusion) = self.terrain.light(p.x, p.z);
        let direct = facing.dot(sun).max(0.0) * shadow;
        // La neve diffonde anche sotto la superficie: transizione più morbida.
        let soft = (facing.dot(sun) * 0.6 + 0.4).max(0.0) * shadow * snow * 0.16;
        let dome = (0.45 + 0.55 * facing.y) * occlusion * occlusion;
        let bounce = scene.low * (0.10 * (1.0 - facing.y).max(0.0));
        let light =
            scene.light * ((direct + soft) * shade) + scene.ambient * (dome * shade) + bounce;
        let color = albedo.tint(light);

        // Prospettiva aerea, più densa vicino all'acqua.
        let thick = 1.0 + 1.5 * (-p.y / 170.0).exp();
        let clear = (-t * thick / scene.fog_distance).exp();
        let haze = scene
            .haze
            .mix(gradient(scene, px, 0.12), smooth(0.0, 0.16, py) * 0.6);
        haze.mix(color, clear)
    }

    fn lake(&self, px: f32, py: f32, t: f32, key: i32) -> Vec3 {
        let scene = self.scene;
        let seed = scene.seed + 700;
        let (x, z) = (px * t, t);
        let origin = v3(x, 0.05, z);
        let calm = smooth(-0.25, 0.45, fbm(x / 420.0, z / 1300.0, 3, seed + 20));
        // Le increspature sotto il pixel diventano sfocatura, non rumore.
        let fade = 1.0 / (1.0 + t / 1800.0);
        let ripple = |sx: f32, sz: f32, salt: u32| fbm(x / sx, z / sz, 4, seed + salt);
        let tilt_z =
            (ripple(16.0, 7.0, 0) * 0.030 + ripple(3.1, 1.5, 5) * 0.016) * (0.35 + calm) * fade;
        let tilt_x = ripple(12.0, 10.0, 10) * 0.010 * (0.35 + calm) * fade;
        const RAYS: i32 = 5;
        let mut mirror = Vec3::ZERO;
        for n in 0..RAYS {
            let spread = (n as f32 + random(key, n, seed + 30)) / RAYS as f32 - 0.5;
            let up = (-py + tilt_z + spread * (0.010 + 0.014 * calm))
                .abs()
                .max(0.0008);
            let dir = v3(px + tilt_x, up, 1.0);
            mirror = mirror
                + match self.terrain.hit(origin, dir, 25.0, 0.0022) {
                    Some(d) => self.land(origin + dir * d, t + d, px, up),
                    None => sky(scene, dir.x, dir.y),
                };
        }
        mirror = mirror * (1.0 / RAYS as f32);
        let grazing = -py / (1.0 + px * px + py * py).sqrt();
        let fresnel = 0.03 + 0.97 * (1.0 - (grazing + tilt_z.max(0.0)).clamp(0.0, 1.0)).powi(4);
        let body = scene.water + scene.ambient * 0.035;
        let color = body.mix(mirror, fresnel);
        let mist = (1.0 - (-t / (scene.fog_distance * 1.3)).exp()) * 0.8;
        color.mix(scene.haze, mist)
    }
}

/// Curva filmica (approssimazione ACES) e conversione in sRGB.
fn tone(c: Vec3) -> Vec3 {
    let curve = |x: f32| {
        let x = x.max(0.0) * 0.62;
        let y = ((x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)).clamp(0.0, 1.0);
        if y <= 0.003_130_8 {
            12.92 * y
        } else {
            1.055 * y.powf(1.0 / 2.4) - 0.055
        }
    };
    v3(curve(c.x), curve(c.y), curve(c.z))
}
