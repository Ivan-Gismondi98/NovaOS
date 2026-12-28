//! Su NOVA OS mostra l'applicazione di prova. Su Linux disegna le immagini attese e scrive le azioni che portano
//! a ciascuna: le usa lo scenario `componenti` di `cargo nova`.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    if let Err(error) = program::run() {
        println!("Componenti: {error}");
        std::process::exit(1);
    }
}

#[cfg(not(target_os = "nova"))]
fn main() -> std::process::ExitCode {
    let arguments: Vec<_> = std::env::args_os().skip(1).collect();
    let [output] = arguments.as_slice() else {
        eprintln!("Uso: nova-ui-test <cartella>");
        return std::process::ExitCode::from(2);
    };
    match reference::write(output.as_ref()) {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("Errore: {error}");
            std::process::ExitCode::FAILURE
        }
    }
}

#[cfg(not(target_os = "nova"))]
mod reference {
    use std::path::Path;

    use nova_ui_test::script::{Outcome, Script};
    use nova_ui_test::{CONTRAST, SIZE, tour};
    use tiny_skia::{IntSize, Pixmap};

    pub(crate) fn write(output: &Path) -> Outcome {
        std::fs::create_dir_all(output)?;
        let mut script = Script::new()?;
        script.look("aperta")?;
        // Ogni giro si svolge in un tema e termina scegliendo il successivo.
        tour::mouse(&mut script, 1)?;
        tour::keyboard(&mut script, 2)?;
        tour::touch(&mut script, 0)?;
        script.interrupt()?;
        script.look("ritrovata")?;
        script.tap(CONTRAST)?;
        script.look("dopo-il-guasto")?;
        script.save(output)?;
        // Le stesse immagini, da guardare.
        for (name, pixels) in script.images() {
            let size = IntSize::from_wh(SIZE.0, SIZE.1).ok_or("dimensioni")?;
            let image = Pixmap::from_vec(pixels.clone(), size).ok_or("immagine")?;
            image.save_png(output.join(format!("{name}.png")))?;
        }
        Ok(())
    }
}

#[cfg(target_os = "nova")]
mod program {
    use std::os::nova::take_service;

    use nova_display_client::{Access, Control, Door, Program, SERVICE, Size};
    use nova_rt::ipc::{Channel, Handle};
    use nova_ui::Options;
    use nova_ui_test::script::Outcome;
    use nova_ui_test::settings::Connection;
    use nova_ui_test::{MINIMUM, OPAQUE, SIZE, Shopping, TITLE};

    pub(crate) fn run() -> Outcome {
        let service = take_service(SERVICE).and_then(Handle::from_raw);
        let door = Door(Channel(service.ok_or("servizio grafico assente")?));
        let size = |(width, height)| Size::new(width, height).ok_or("dimensioni");
        let options = Options {
            title: TITLE,
            size: size(SIZE)?,
            minimum: size(MINIMUM)?,
            portable: true,
        };
        let mut settings = Connection::open()?;
        settings.change(OPAQUE);
        let mut app = Shopping::new(Box::new(move |text| settings.change(text)))?;
        // Come sessione riceve il canale di chi avvia i programmi, non quello di un'applicazione.
        let mut connect = || {
            let control = Control(door.open()?);
            control.share(Access::Windows(Program::new(TITLE)))
        };
        let mut is_new = true;
        nova_ui::run(&mut connect, &options, &mut app, &mut |_| {
            if std::mem::take(&mut is_new) {
                println!("Componenti pronti");
            }
        })?;
        println!("Componenti chiusi con {} voci", app.items().len());
        Ok(())
    }
}
