//! Terreno: rilievo a creste, erosione idraulica, ombre e occlusione precalcolate.

use crate::math::{Vec3, fbm, hash, mix, noise, random, ridged, smooth, v3};
use crate::scene::Scene;

/// Lato del terreno in metri; x va da -SIZE/2 a SIZE/2, z da 0 a SIZE.
pub(crate) const SIZE: f32 = 16_000.0;

struct Grid {
    side: usize,
    data: Vec<f32>,
}

impl Grid {
    fn build(side: usize, f: impl Fn(usize, usize) -> f32) -> Self {
        let mut data = Vec::with_capacity(side * side);
        for j in 0..side {
            for i in 0..side {
                data.push(f(i, j));
            }
        }
        Self { side, data }
    }

    fn at(&self, i: i32, j: i32) -> f32 {
        let last = self.side as i32 - 1;
        self.data[(j.clamp(0, last) * self.side as i32 + i.clamp(0, last)) as usize]
    }

    fn bilinear(&self, x: f32, y: f32) -> f32 {
        let (xf, yf) = (x.floor(), y.floor());
        let (i, j, u, v) = (xf as i32, yf as i32, x - xf, y - yf);
        mix(
            mix(self.at(i, j), self.at(i + 1, j), u),
            mix(self.at(i, j + 1), self.at(i + 1, j + 1), u),
            v,
        )
    }

    /// B-spline cubica: evita le sfaccettature della griglia da vicino.
    fn bicubic(&self, x: f32, y: f32) -> f32 {
        let weights = |t: f32| {
            let s = 1.0 - t;
            [
                s * s * s / 6.0,
                (3.0 * t * t * t - 6.0 * t * t + 4.0) / 6.0,
                (3.0 * s * s * s - 6.0 * s * s + 4.0) / 6.0,
                t * t * t / 6.0,
            ]
        };
        let (xf, yf) = (x.floor(), y.floor());
        let (i, j) = (xf as i32, yf as i32);
        let (wx, wy) = (weights(x - xf), weights(y - yf));
        let mut sum = 0.0;
        for (n, b) in wy.iter().enumerate() {
            for (m, a) in wx.iter().enumerate() {
                sum += a * b * self.at(i + m as i32 - 1, j + n as i32 - 1);
            }
        }
        sum
    }
}

pub(crate) struct Terrain {
    height: Grid,
    shadow: Grid,
    occlusion: Grid,
    scale: f32,
    seed: u32,
    tree_line: f32,
}

fn relief(scene: &Scene, x: f32, z: f32) -> f32 {
    let seed = scene.seed;
    let warp_x = fbm(x / 2600.0, z / 2600.0, 4, seed + 40) * 900.0;
    let warp_z = fbm(x / 2600.0 + 31.0, z / 2600.0, 4, seed + 50) * 900.0;
    let (wx, wz) = (x + warp_x, z + warp_z);
    let crests = ridged(wx / 3400.0, wz / 3400.0, 7, seed);
    let shore = scene.shore
        + fbm(x / 1500.0, 0.0, 4, seed + 60) * scene.shore_noise
        + scene.shore_slant * x;
    let inland = z - shore;
    let mut h = crests * scene.range_height * smooth(0.0, scene.range_rise, inland);
    for peak in scene.peaks {
        let (dx, dz) = (x + warp_x * 0.45 - peak.x, z + warp_z * 0.45 - peak.z);
        let d = (dx * dx + dz * dz).sqrt() / peak.radius;
        // Profilo concavo, come nelle cime scavate dai ghiacciai.
        let cone = (-1.25 * d).exp() * (1.0 - smooth(1.6, 2.6, d));
        h += cone * peak.height * (0.50 + 0.80 * crests);
    }
    let mut spit = -40.0_f32;
    for land in scene.spits {
        let (dx, dz) = (
            (x + warp_x * 0.35 - land.x) / land.radius,
            (z + warp_z * 0.25 - land.z) / 420.0,
        );
        let d = (dx * dx + dz * dz).sqrt();
        spit = spit.max(mix(land.height, -40.0, smooth(0.0, 1.35, d)));
    }
    let bank = smooth(-60.0, 500.0, inland);
    let hills = (0.5 + fbm(x / 900.0, z / 900.0, 5, seed + 70)) * scene.hill_height;
    let main = h * smooth(0.0, 900.0, inland)
        + hills * bank
        + mix(-40.0, 4.0, smooth(-120.0, 30.0, inland));
    main.max(spit)
}

/// Erosione a gocce: ogni goccia scende, scava dove accelera e deposita dove rallenta.
fn erode(grid: &mut Grid, cell: f32, drops: u32, seed: u32) {
    let side = grid.side as f32;
    for drop in 0..drops {
        let mut x = random(drop as i32, 1, seed) * (side - 4.0) + 1.0;
        let mut y = random(drop as i32, 2, seed) * (side - 4.0) + 1.0;
        let (mut dx, mut dy, mut speed, mut water, mut load) =
            (0.0_f32, 0.0_f32, 1.0_f32, 1.0_f32, 0.0_f32);
        for _ in 0..70 {
            let (i, j) = (x as usize, y as usize);
            let (u, v) = (x - i as f32, y - j as f32);
            let k = j * grid.side + i;
            let (a, b) = (grid.data[k], grid.data[k + 1]);
            let (c, d) = (grid.data[k + grid.side], grid.data[k + grid.side + 1]);
            let gx = ((b - a) * (1.0 - v) + (d - c) * v) / cell;
            let gy = ((c - a) * (1.0 - u) + (d - b) * u) / cell;
            let old = mix(mix(a, b, u), mix(c, d, u), v) / cell;
            dx = dx * 0.08 - gx * 0.92;
            dy = dy * 0.08 - gy * 0.92;
            let length = (dx * dx + dy * dy).sqrt();
            if length < 1e-5 {
                break;
            }
            (dx, dy) = (dx / length, dy / length);
            (x, y) = (x + dx, y + dy);
            if x < 1.0 || y < 1.0 || x >= side - 2.0 || y >= side - 2.0 {
                break;
            }
            let new = grid.bilinear(x, y) / cell;
            if new * cell < -2.0 {
                break;
            }
            let fall = old - new;
            let capacity = (fall.max(0.01) * speed * water * 3.2_f32).max(0.0);
            let change = if fall < 0.0 {
                load.min(-fall)
            } else if load > capacity {
                (load - capacity) * 0.25
            } else {
                -((capacity - load) * 0.16).min(fall)
            };
            load -= change;
            let amount = change * cell;
            // Il materiale si distribuisce sui quattro nodi e, in parte, sui vicini.
            for (n, w) in [
                (k, (1.0 - u) * (1.0 - v)),
                (k + 1, u * (1.0 - v)),
                (k + grid.side, (1.0 - u) * v),
                (k + grid.side + 1, u * v),
            ] {
                grid.data[n] += amount * w * 0.6;
                for m in [
                    n.wrapping_sub(1),
                    n + 1,
                    n.wrapping_sub(grid.side),
                    n + grid.side,
                ] {
                    if let Some(value) = grid.data.get_mut(m) {
                        *value += amount * w * 0.1;
                    }
                }
            }
            speed = (speed * speed + fall * 4.0).max(0.0).sqrt().min(6.0);
            water *= 0.98;
        }
    }
}

/// Frana i pendii oltre la pendenza limite: toglie le guglie irreali lasciate dall'erosione.
fn relax(grid: &mut Grid, cell: f32, slope: f32, passes: u32) {
    let limit = slope * cell;
    let side = grid.side;
    for _ in 0..passes {
        for j in 0..side - 1 {
            for i in 0..side - 1 {
                let k = j * side + i;
                for m in [k + 1, k + side] {
                    let gap = grid.data[k] - grid.data[m];
                    let excess = (gap.abs() - limit).max(0.0) * 0.25 * gap.signum();
                    grid.data[k] -= excess;
                    grid.data[m] += excess;
                }
            }
        }
    }
}

impl Terrain {
    pub(crate) fn new(scene: &Scene, side: usize) -> Self {
        let half = side / 2;
        let cell = SIZE / half as f32;
        let mut coarse = Grid::build(half, |i, j| {
            relief(scene, i as f32 * cell - SIZE / 2.0, j as f32 * cell)
        });
        let drops = (half * half) as u32;
        erode(&mut coarse, cell, drops / 2, scene.seed + 1);
        relax(&mut coarse, cell, 1.3, 30);

        let cell = SIZE / side as f32;
        let mut height = Grid::build(side, |i, j| {
            let (x, z) = (i as f32 * cell, j as f32 * cell);
            let base = coarse.bicubic(i as f32 * 0.5, j as f32 * 0.5);
            let rough = smooth(60.0, 700.0, base);
            base + rough * 42.0 * (ridged(x / 260.0, z / 260.0, 4, scene.seed + 80) - 0.4)
        });
        erode(&mut height, cell, drops, scene.seed + 2);
        relax(&mut height, cell, 1.75, 6);

        let scale = 1.0 / cell;
        let sun = scene.light_dir.norm();
        let flat = (sun.x * sun.x + sun.z * sun.z).sqrt().max(1e-4);
        let (sx, sz, rise) = (sun.x / flat, sun.z / flat, sun.y / flat);
        let quarter = side / 2;
        let step = SIZE / quarter as f32;
        let shadow = Grid::build(quarter, |i, j| {
            let (x, z) = (i as f32 * step, j as f32 * step);
            let start = height.bilinear(x * scale, z * scale) + 4.0;
            let (mut light, mut t) = (1.0_f32, step * 1.5);
            while t < 6500.0 && light > 0.0 {
                let ground = height.bilinear((x + sx * t) * scale, (z + sz * t) * scale);
                light = light.min(0.5 + (start + rise * t - ground) / (t * 0.05));
                t *= 1.12;
            }
            light.clamp(0.0, 1.0)
        });
        let occlusion = Grid::build(quarter, |i, j| {
            let (x, z) = (i as f32 * step, j as f32 * step);
            let here = height.bilinear(x * scale, z * scale);
            let mut closed = 0.0;
            for k in 0..8 {
                let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let mut horizon = 0.0_f32;
                for t in [25.0, 60.0, 140.0, 320.0] {
                    let h = height.bilinear((x + c * t) * scale, (z + s * t) * scale);
                    horizon = horizon.max((h - here) / t);
                }
                closed += horizon / (1.0 + horizon * horizon).sqrt();
            }
            1.0 - closed / 8.0
        });
        Self {
            height,
            shadow,
            occlusion,
            scale,
            seed: scene.seed,
            tree_line: scene.tree_line,
        }
    }

    pub(crate) fn ground(&self, x: f32, z: f32) -> f32 {
        self.height
            .bicubic((x + SIZE / 2.0) * self.scale, z * self.scale)
    }

    /// Quota con le chiome: coni su celle irregolari, solo sotto il limite del bosco.
    pub(crate) fn surface(&self, x: f32, z: f32) -> f32 {
        let ground = self.ground(x, z);
        if ground > 1.5 && ground < self.tree_line + 80.0 {
            ground + self.trees(x, z, ground)
        } else {
            ground
        }
    }

    pub(crate) fn forest(&self, x: f32, z: f32, ground: f32) -> f32 {
        let limit = self.tree_line * (0.75 + 0.8 * noise(x / 420.0, z / 420.0, self.seed + 90));
        (1.0 - smooth(limit - 60.0, limit + 40.0, ground))
            * smooth(1.5, 6.0, ground)
            * smooth(-0.45, -0.1, noise(x / 230.0, z / 230.0, self.seed + 91))
    }

    fn trees(&self, x: f32, z: f32, ground: f32) -> f32 {
        const CELL: f32 = 11.0;
        let density = self.forest(x, z, ground);
        if density <= 0.0 {
            return 0.0;
        }
        let (i, j) = ((x / CELL).floor() as i32, (z / CELL).floor() as i32);
        let mut best = 0.0_f32;
        for b in -1..=1 {
            for a in -1..=1 {
                let h = hash(i + a, j + b, self.seed + 92);
                let cx = ((i + a) as f32 + (h & 255) as f32 / 255.0) * CELL;
                let cz = ((j + b) as f32 + (h >> 8 & 255) as f32 / 255.0) * CELL;
                let tall = 11.0 + 17.0 * (h >> 16 & 255) as f32 / 255.0;
                let d = ((x - cx) * (x - cx) + (z - cz) * (z - cz)).sqrt();
                best = best.max(tall * (1.0 - d / (tall * 0.27)));
            }
        }
        best * density
    }

    pub(crate) fn normal(&self, x: f32, z: f32, reach: f32) -> Vec3 {
        let dx = self.ground(x - reach, z) - self.ground(x + reach, z);
        let dz = self.ground(x, z - reach) - self.ground(x, z + reach);
        v3(dx, 2.0 * reach, dz).norm()
    }

    pub(crate) fn light(&self, x: f32, z: f32) -> (f32, f32) {
        let k = self.scale * 0.5;
        let (i, j) = ((x + SIZE / 2.0) * k, z * k);
        (self.shadow.bilinear(i, j), self.occlusion.bilinear(i, j))
    }

    /// Prima intersezione del raggio, come distanza dalla partenza.
    pub(crate) fn hit(&self, from: Vec3, dir: Vec3, near: f32, precision: f32) -> Option<f32> {
        let (mut t, mut previous) = (near, near);
        for _ in 0..420 {
            let p = from + dir * t;
            if p.z > SIZE - 200.0 || p.y > 3600.0 || p.x.abs() > SIZE / 2.0 {
                return None;
            }
            let gap = p.y - self.surface(p.x, p.z);
            if gap < 0.0 {
                let (mut low, mut high) = (previous, t);
                for _ in 0..9 {
                    let middle = 0.5 * (low + high);
                    let q = from + dir * middle;
                    if q.y < self.surface(q.x, q.z) {
                        high = middle;
                    } else {
                        low = middle;
                    }
                }
                return Some(high);
            }
            previous = t;
            t += (gap * 0.42).max(t * precision);
        }
        None
    }
}
