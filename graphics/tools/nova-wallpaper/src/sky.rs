//! Fondale: cielo, nubi, stelle, nebulose, pianeta e città.
//!
//! Le coordinate sono quelle del piano dell'immagine (tangenti degli angoli):
//! così il riflesso nel lago usa la stessa funzione con la y invertita.

use crate::math::{Vec3, fbm, hash, mix, noise, random, ridged, smooth, v3};
use crate::scene::{City, Planet, Scene};

pub(crate) fn sky(scene: &Scene, x: f32, y: f32) -> Vec3 {
    let mut color = gradient(scene, x, y);
    if scene.nebula > 0.0 {
        color = color + nebula(scene, x, y);
    }
    if scene.stars > 0.0 {
        color = color + stars(x, y, scene.seed) * scene.stars;
    }
    if scene.clouds > 0.0 {
        color = clouds(scene, x, y, color);
    }
    if let Some(planet) = &scene.planet {
        color = draw_planet(planet, x, y, color, scene.seed);
    }
    // Foschia bassa: lega pianeta e stelle all'orizzonte.
    let haze = (-y.max(0.0) / 0.045).exp();
    color = color.mix(gradient(scene, x, y), haze * 0.8);
    if let Some(city) = &scene.city {
        color = draw_city(city, x, y, color, scene.seed);
    }
    color
}

/// Solo la sfumatura: serve anche come colore della foschia.
pub(crate) fn gradient(scene: &Scene, x: f32, y: f32) -> Vec3 {
    let y = y.max(0.0);
    let base = scene
        .low
        .mix(scene.middle, 1.0 - (-y / 0.075).exp())
        .mix(scene.zenith, smooth(0.08, 0.46, y));
    let side = scene.light_dir.x.signum();
    let toward = smooth(-0.55, 0.65, x * side);
    base + scene.sun_glow * (toward * toward * (-y / 0.13).exp())
}

fn clouds(scene: &Scene, x: f32, y: f32, back: Vec3) -> Vec3 {
    // Proiezione su un piano orizzontale: verso l'orizzonte le nubi si assottigliano.
    let depth = 1.0 / (y.max(0.0) + 0.10);
    let (u, v) = (x * depth * 0.85, depth * 1.7);
    let bend = fbm(u * 0.7, v * 0.7, 4, scene.seed + 200);
    let wisps = fbm(
        u * 0.8 + bend * 1.6,
        v * 2.0 + bend * 0.8,
        7,
        scene.seed + 210,
    );
    let cover = smooth(
        -0.08,
        0.55,
        wisps + 0.18 * noise(u * 0.4, v * 0.5, scene.seed + 220),
    );
    let alpha = cover * scene.clouds * smooth(0.0, 0.05, y) * (1.0 - 0.55 * smooth(0.18, 0.40, y));
    let lit = scene
        .cloud_color
        .mix(v3(1.35, 1.36, 1.5), smooth(0.1, 0.36, y));
    back.mix(lit, alpha * 0.72)
}

fn stars(x: f32, y: f32, seed: u32) -> Vec3 {
    let mut sum = Vec3::ZERO;
    for (layer, (cells, chance, size)) in [(95.0, 0.10, 0.00055), (230.0, 0.13, 0.00034)]
        .into_iter()
        .enumerate()
    {
        let (i, j) = ((x * cells).floor() as i32, (y * cells).floor() as i32);
        let s = seed + 300 + layer as u32 * 10;
        if random(i, j, s) > chance {
            continue;
        }
        let cx = (i as f32 + 0.2 + 0.6 * random(i, j, s + 1)) / cells;
        let cy = (j as f32 + 0.2 + 0.6 * random(i, j, s + 2)) / cells;
        let d2 = (x - cx) * (x - cx) + (y - cy) * (y - cy);
        let power = random(i, j, s + 3).powi(5);
        let radius = size * (0.8 + 1.1 * power);
        let tint = v3(0.75, 0.85, 1.0).mix(v3(1.0, 0.86, 0.80), random(i, j, s + 4).powi(2));
        let glow =
            (-d2 / (radius * radius)).exp() + 0.10 * power * (-d2 / (radius * radius * 8.0)).exp();
        // L'alone svanisce prima del bordo della cella, altrimenti la stella appare squadrata.
        let edge = 1.0 - smooth(0.08, 0.2, d2.sqrt() * cells);
        sum = sum + tint * (glow * edge * (0.16 + 2.3 * power));
    }
    sum * smooth(0.02, 0.16, y)
}

fn nebula(scene: &Scene, x: f32, y: f32) -> Vec3 {
    let seed = scene.seed + 400;
    // Fascia diagonale, dal basso a sinistra verso l'alto.
    let along = 0.80 * x + 0.60 * y;
    let across = -0.60 * x + 0.80 * y;
    let (wx, wy) = (
        fbm(along * 3.1, across * 3.1, 5, seed),
        fbm(along * 3.1 + 9.0, across * 3.1 + 4.0, 5, seed + 10),
    );
    let (u, v) = (along * 2.6 + wx * 1.5, across * 5.0 + wy * 1.5);
    let body = smooth(-0.30, 0.65, fbm(u, v, 7, seed + 20));
    let strands = ridged(u * 1.3 + 3.0, v * 1.1, 7, seed + 30);
    let dust = smooth(0.0, 0.55, fbm(u * 1.7 + 5.0, v * 1.7, 6, seed + 40));
    let center = across - 0.31 + 0.09 * wx;
    let band = (-center * center / 0.012).exp() + 0.16 * (-center * center / 0.09).exp();
    let amount = band * body * (0.35 + 1.5 * strands * strands) * (1.0 - 0.72 * dust);
    let hue = smooth(
        -0.35,
        0.4,
        fbm(along * 2.2 + 2.0, across * 3.2, 3, seed + 50) - 0.25 * x,
    );
    let core = v3(0.9, 0.62, 1.0) * (amount * amount * 0.28);
    (scene.nebula_colors[0].mix(scene.nebula_colors[1], hue) * amount + core) * scene.nebula
}

fn draw_planet(planet: &Planet, x: f32, y: f32, back: Vec3, seed: u32) -> Vec3 {
    let (dx, dy) = (
        (x - planet.x) / planet.radius,
        (y - planet.y) / planet.radius,
    );
    let r = (dx * dx + dy * dy).sqrt();
    let sun = planet.sun.norm();
    let facing = (dx * sun.x + dy * sun.y) / r.max(1e-4);
    let rim_light = smooth(-0.35, 0.95, facing);
    if r >= 1.0 {
        let out = r - 1.0;
        let halo =
            1.5 * (-out / 0.010).exp() + 0.42 * (-out / 0.055).exp() + 0.12 * (-out / 0.22).exp();
        return back + planet.air * (halo * rim_light * rim_light * planet.glow);
    }
    let nz = -(1.0 - r * r).sqrt();
    let normal = v3(dx, dy, nz);
    let sunlight = normal.dot(sun);
    let day = smooth(-0.10, 0.75, sunlight);
    // Coordinate ruotate sulla sfera: la trama si comprime verso il bordo.
    let (lon, lat) = (
        dx.atan2(-nz) + 0.4,
        (dy * 0.92 + dx * 0.18).clamp(-1.0, 1.0).asin(),
    );
    let swirl = fbm(lon * 1.6, lat * 3.0, 4, seed + 500);
    let land = smooth(-0.05, 0.22, fbm(lon * 1.7 + 4.0, lat * 1.7, 7, seed + 510));
    let cloud = smooth(
        -0.02,
        0.5,
        fbm(lon * 2.4 + swirl * 1.5, lat * 6.0 + swirl, 7, seed + 520),
    );
    let ground = planet
        .surface
        .mix(planet.surface.tint(v3(1.9, 1.2, 0.62)), land * 0.8);
    let lit = ground.mix(v3(0.34, 0.50, 0.85), cloud * 0.30) * (day * 1.1);
    let edge = (1.0 + nz).clamp(0.0, 1.0);
    let air = planet.air * (edge.powi(5) * 0.75 + edge.powi(20) * 1.6) * (rim_light * rim_light);
    let night = planet.surface * (0.055 + 0.03 * land);
    (lit + air + night) * planet.glow
}

/// Torri a gradoni con guglia; ogni fila lontana è più chiara per la foschia.
fn draw_city(city: &City, x: f32, y: f32, back: Vec3, seed: u32) -> Vec3 {
    let mut color = back;
    if y < 0.0 || x < city.from - 0.03 || x > city.to + 0.03 || y > city.height * 1.4 {
        return color;
    }
    for row in 0..3 {
        let salt = seed + 600 + row * 20;
        // Dalla fila più lontana alla più vicina.
        let depth = row as f32 / 2.0;
        let count = city.towers;
        let step = (city.to - city.from) / count as f32;
        let nearest = ((x - city.from) / step).floor() as i32;
        let mut alpha = 0.0_f32;
        let mut glow = Vec3::ZERO;
        for n in nearest - 2..=nearest + 2 {
            if !(0..count).contains(&n) {
                continue;
            }
            let center = city.from + (n as f32 + 0.2 + 0.6 * random(n, 1, salt)) * step;
            let place = (n as f32 + 0.5) / count as f32;
            let envelope = (-((place - 0.52) / 0.24).powi(2)).exp();
            let pick = random(n, 2, salt);
            let tall = city.height
                * (0.10 + 0.22 * pick + envelope * (0.22 + 0.62 * pick.powi(2)))
                * mix(0.72, 1.0, depth);
            let wide = step * mix(0.30, 0.95, random(n, 3, salt).powi(2));
            let offset = (x - center).abs();
            let level = y / tall;
            if level > 1.32 {
                continue;
            }
            let tiers = 3.0 + (hash(n, 4, salt) % 3) as f32;
            let tier = (level * tiers).floor() / tiers;
            let half = if level < 1.0 {
                wide * (1.0 - 0.72 * tier * tier) * mix(1.0, 0.86, level)
            } else {
                wide * 0.10 * (1.32 - level) / 0.32
            };
            let cover = smooth(half + 0.00022, half - 0.00022, offset);
            if cover <= 0.0 {
                continue;
            }
            alpha = alpha.max(cover);
            // Il lato rivolto al bordo luminoso del pianeta è più chiaro.
            let turn = ((center - x) / half.max(1e-5) + 1.0) * 0.5;
            glow = glow + city.haze * (0.22 * turn * smooth(0.05, 0.8, level) * cover);
            // Finestre accese, in colonne sottili; poche e deboli.
            let (cx, cy) = ((x / 0.00085).floor() as i32, (y / 0.0013).floor() as i32);
            let (fx, fy) = ((x / 0.00085).rem_euclid(1.0), (y / 0.0013).rem_euclid(1.0));
            let lamp = random(cx, cy, salt + 5);
            if level < 0.97 && lamp > 0.86 && (0.2..0.8).contains(&fx) && (0.25..0.75).contains(&fy)
            {
                glow = glow + city.lights * ((lamp - 0.86) * 3.0 * mix(0.35, 1.0, depth) * cover);
            }
            let side = if x < center { 1.0 } else { 0.25 };
            let rim = smooth(half - 0.0007, half, offset) * smooth(0.1, 0.9, level) * side;
            glow = glow + city.haze * (rim * 0.9 * cover);
            if level > 1.27 {
                glow = glow + city.lights * 0.8;
            }
        }
        let fog = (-y / (city.height * 0.22)).exp();
        let body = city
            .haze
            .mix(city.body, 0.62 + 0.34 * depth)
            .mix(city.haze, fog * mix(0.80, 0.40, depth));
        color = color.mix(body + glow, alpha);
    }
    color
}
