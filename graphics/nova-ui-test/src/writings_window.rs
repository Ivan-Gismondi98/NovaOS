//! Su NOVA OS mostra i testi di `writings.rs`, come applicazione installata. Su Linux disegna la finestra attesa.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use std::os::nova::take_service;

    use nova_display_client::{Door, SERVICE, Size};
    use nova_rt::ipc::{Channel, Handle};
    use nova_ui_test::writings::{TITLE, Writings};
    use nova_ui_test::{MINIMUM, SIZE};

    let service = take_service(SERVICE).and_then(Handle::from_raw);
    let door = Door(Channel(service.ok_or("servizio grafico assente")?));
    let size = |(width, height)| Size::new(width, height).ok_or("dimensioni");
    let options = nova_ui::Options {
        title: TITLE,
        size: size(SIZE)?,
        minimum: size(MINIMUM)?,
        portable: true,
    };
    let mut is_new = true;
    nova_ui::run(
        &mut || door.open(),
        &options,
        &mut Writings::default(),
        &mut |_| {
            if std::mem::take(&mut is_new) {
                println!("Scritture pronte");
            }
        },
    )
}

/// Argomenti: la cartella delle immagini, poi i file dei caratteri.
#[cfg(not(target_os = "nova"))]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    use nova_ui_test::SIZE;
    use tiny_skia::{IntSize, Pixmap};

    let mut arguments = std::env::args_os().skip(1);
    let output = std::path::PathBuf::from(arguments.next().ok_or("cartella assente")?);
    let fonts = arguments.map(|file| std::fs::read(file).map(|font| &*font.leak()));
    let pixels = nova_ui_test::writings::picture(fonts.collect::<Result<_, _>>()?)?;
    std::fs::create_dir_all(&output)?;
    std::fs::write(output.join("scritture.rgba"), &pixels)?;
    // La stessa immagine, da guardare.
    let size = IntSize::from_wh(SIZE.0, SIZE.1).ok_or("dimensioni")?;
    let image = Pixmap::from_vec(pixels, size).ok_or("immagine")?;
    Ok(image.save_png(output.join("scritture.png"))?)
}
