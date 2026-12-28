//! Immagini dello schermo: RustyShot riceve quello disegnato qui, e ciò che salva davvero si confronta con quello.

use std::fs::{self, File};
use std::io::BufReader;
use std::path::Path;

use nova_ui::core::{Rect, Role, SemanticNode};
use rusty_shot::{Picture, Places, Shot};

use crate::Outcome;
use crate::comune::Desk;

const WIDTH: usize = 1280;
const HEIGHT: usize = 800;
/// Righe che si confrontano: la barra contiene l'ora, e il dock può già indicare che RustyShot è aperto, o mostrarne
/// il nome.
const FIRST: usize = 48;
const LAST: usize = 620;

/// La finestra, con ciò che lo schermo mostra adesso.
pub(crate) fn open(
    desk: &mut Desk,
    output: &Path,
    user: &str,
    places: Box<dyn Places>,
) -> Outcome<Shot> {
    let path = output.join("schermata.bgrx");
    desk.save(&path)?;
    let pixels = fs::read(&path)?;
    fs::remove_file(path)?;
    let picture = Picture::new(WIDTH as u32, HEIGHT as u32, |y, row| {
        let start = y as usize * row.len();
        row.copy_from_slice(&pixels[start..start + row.len()]);
        for pixel in row.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
        }
    })?;
    // Ogni utente ha i propri documenti, e la prima immagine di ognuno è la numero 1.
    let folder = output.join("immagini").join(user);
    fs::create_dir_all(&folder)?;
    Ok(Shot::new(Ok(vec![picture]), folder, places))
}

/// Parte di un componente di RustyShot che dipende dall'ora. Le misure di un riquadro invece non ne dipendono.
pub(crate) fn measured(node: &SemanticNode) -> Option<Rect> {
    (node.role == Role::Image || node.name.contains(" pixel, ") && !node.name.contains(", da "))
        .then_some(node.bounds)
}

/// Confronta un'immagine salvata su NOVA OS con lo schermo che doveva mostrare. `part` è il riquadro scelto
/// dall'utente: `sinistra,alto,larghezza,altezza`.
pub(crate) fn check(saved: &Path, expected: &Path, part: Option<&str>) -> Outcome {
    let part = part.map_or(Ok(vec![0, 0, WIDTH, HEIGHT]), |part| {
        part.split(',').map(str::parse).collect()
    })?;
    let [left, top, width, height] = part[..] else {
        return Err("riquadro non valido".into());
    };
    let mut reader = png::Decoder::new(BufReader::new(File::open(saved)?)).read_info()?;
    let mut pixels = vec![
        0;
        reader
            .output_buffer_size()
            .ok_or("immagine troppo grande")?
    ];
    let info = reader.next_frame(&mut pixels)?;
    if (info.width as usize, info.height as usize) != (width, height) {
        return Err(format!("dimensioni inattese: {} x {}", info.width, info.height).into());
    }
    let expected = fs::read(expected)?;
    let expected = expected.as_chunks::<4>().0;
    let saved = pixels.as_chunks::<3>().0.iter().enumerate();
    let different = saved.filter(|(index, [r, g, b])| {
        let y = top + index / width;
        let [blue, green, red, _] = &expected[y * WIDTH + left + index % width];
        (FIRST..LAST).contains(&y) && [r, g, b] != [red, green, blue]
    });
    match different.count() {
        0 => Ok(()),
        count => Err(format!("{count} punti diversi nell'immagine salvata").into()),
    }
}
