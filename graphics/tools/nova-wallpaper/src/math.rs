//! Vettori e rumore: solo aritmetica, nessuna sorgente casuale esterna.

use std::ops::{Add, Mul, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct Vec3 {
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) z: f32,
}

pub(crate) const fn v3(x: f32, y: f32, z: f32) -> Vec3 {
    Vec3 { x, y, z }
}

impl Vec3 {
    pub(crate) const ZERO: Self = v3(0.0, 0.0, 0.0);

    pub(crate) fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }

    pub(crate) fn norm(self) -> Self {
        self * (1.0 / self.dot(self).sqrt().max(1e-9))
    }

    /// Prodotto per componenti, usato per filtrare un colore con un altro.
    pub(crate) fn tint(self, o: Self) -> Self {
        v3(self.x * o.x, self.y * o.y, self.z * o.z)
    }

    pub(crate) fn mix(self, o: Self, t: f32) -> Self {
        self * (1.0 - t) + o * t
    }
}

impl Add for Vec3 {
    type Output = Self;
    fn add(self, o: Self) -> Self {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}

impl Sub for Vec3 {
    type Output = Self;
    fn sub(self, o: Self) -> Self {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}

impl Mul<f32> for Vec3 {
    type Output = Self;
    fn mul(self, k: f32) -> Self {
        v3(self.x * k, self.y * k, self.z * k)
    }
}

pub(crate) fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(crate) fn smooth(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn hash(x: i32, y: i32, seed: u32) -> u32 {
    let mut h = (x as u32)
        .wrapping_mul(0x9E37_79B1)
        .wrapping_add((y as u32).wrapping_mul(0x85EB_CA77))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE3D));
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Valore pseudocasuale in [0, 1).
pub(crate) fn random(x: i32, y: i32, seed: u32) -> f32 {
    (hash(x, y, seed) >> 8) as f32 / 16_777_216.0
}

/// Rumore a gradiente in circa [-1, 1].
pub(crate) fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (xf, yf) = (x.floor(), y.floor());
    let (xi, yi) = (xf as i32, yf as i32);
    let (fx, fy) = (x - xf, y - yf);
    let corner = |ox: i32, oy: i32| {
        let h = hash(xi.wrapping_add(ox), yi.wrapping_add(oy), seed);
        let gx = (h & 0xFFFF) as f32 / 32_767.5 - 1.0;
        let gy = (h >> 16) as f32 / 32_767.5 - 1.0;
        gx * (fx - ox as f32) + gy * (fy - oy as f32)
    };
    let fade = |t: f32| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (u, v) = (fade(fx), fade(fy));
    1.5 * mix(
        mix(corner(0, 0), corner(1, 0), u),
        mix(corner(0, 1), corner(1, 1), u),
        v,
    )
}

/// Somma di ottave; ogni ottava è ruotata per nascondere la griglia.
pub(crate) fn fbm(mut x: f32, mut y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude) = (0.0, 0.5);
    for octave in 0..octaves {
        sum += amplitude * noise(x, y, seed.wrapping_add(octave));
        (x, y) = (1.6 * x + 1.2 * y + 7.3, -1.2 * x + 1.6 * y + 3.1);
        amplitude *= 0.5;
    }
    sum
}

/// Rumore a creste, in circa [0, 1]: le ottave fini si concentrano sulle creste.
pub(crate) fn ridged(mut x: f32, mut y: f32, octaves: u32, seed: u32) -> f32 {
    let (mut sum, mut amplitude, mut weight, mut total) = (0.0, 0.5, 1.0, 0.0);
    for octave in 0..octaves {
        let crest = (1.0 - noise(x, y, seed.wrapping_add(octave)).abs()).max(0.0);
        let value = crest * crest * weight;
        weight = (value * 1.8).clamp(0.0, 1.0);
        sum += value * amplitude;
        total += amplitude;
        (x, y) = (1.6 * x + 1.2 * y + 5.7, -1.2 * x + 1.6 * y + 9.2);
        amplitude *= 0.48;
    }
    sum / total
}
