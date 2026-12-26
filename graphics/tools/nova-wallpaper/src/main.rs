//! Genera gli sfondi di NOVA OS. Stesso codice e stessi argomenti danno la stessa immagine.

mod math;
mod png;
mod render;
mod scene;
mod sky;
mod terrain;

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use render::Frame;
use scene::SCENES;
use terrain::Terrain;

const USAGE: &str = "Uso: nova-wallpaper <pure|cosmic|deep-blue|tutti> <cartella> [larghezza] [campioni per lato] [thread]";
/// Lato della griglia del terreno.
const GRID: usize = 2048;

fn main() -> ExitCode {
    match run(&std::env::args().skip(1).collect::<Vec<_>>()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let [name, folder, options @ ..] = args else {
        return Err(USAGE.to_owned());
    };
    let number = |index: usize, default: usize, range: std::ops::RangeInclusive<usize>| {
        let Some(text) = options.get(index) else {
            return Ok(default);
        };
        text.parse()
            .ok()
            .filter(|value| range.contains(value))
            .ok_or_else(|| format!("Valore non valido: {text}\n{USAGE}"))
    };
    let width = number(0, 3840, 16..=7680)?;
    let frame = Frame {
        width,
        height: width * 9 / 16,
        samples: number(1, 2, 1..=8)?,
        threads: number(2, 3, 1..=64)?,
    };
    let chosen: Vec<_> = SCENES
        .iter()
        .filter(|scene| name == "tutti" || name == scene.name)
        .collect();
    if chosen.is_empty() {
        return Err(format!("Tema sconosciuto: {name}\n{USAGE}"));
    }
    let folder = PathBuf::from(folder);
    std::fs::create_dir_all(&folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    for scene in chosen {
        let start = Instant::now();
        let terrain = Terrain::new(scene, GRID);
        let pixels = render::render(scene, &terrain, &frame);
        let path = folder.join(format!("{}.png", scene.name));
        std::fs::write(&path, png::encode(frame.width, frame.height, &pixels))
            .map_err(|error| format!("{}: {error}", path.display()))?;
        println!(
            "{} in {:.1} s",
            path.display(),
            start.elapsed().as_secs_f32()
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn small(threads: usize) -> Vec<Vec<u8>> {
        let frame = Frame {
            width: 64,
            height: 36,
            samples: 1,
            threads,
        };
        SCENES
            .iter()
            .map(|scene| render::render(scene, &Terrain::new(scene, 128), &frame))
            .collect()
    }

    #[test]
    fn output_is_repeatable_and_does_not_depend_on_threads() {
        let first = small(1);
        assert_eq!(first, small(3));
        for image in first {
            assert_eq!(image.len(), 64 * 36 * 3);
            // Un'immagine uniforme indicherebbe una scena vuota.
            assert!(image.iter().max() > image.iter().min());
        }
    }

    #[test]
    fn wrong_arguments_are_rejected() {
        let args = |list: &[&str]| list.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert!(run(&args(&["pure"])).is_err());
        assert!(run(&args(&["inesistente", "."])).is_err());
        assert!(run(&args(&["pure", ".", "zero"])).is_err());
    }
}
