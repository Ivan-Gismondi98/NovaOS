//! Impronte di ciò che compone il sistema: chi compila lo stesso codice può controllare di avere ottenuto gli stessi file.

use crate::architecture::Architecture;
use crate::{Error, image, limine, scenario, std_library};

/// Compila il sistema completo e scrive le impronte, una per riga, senza altro sull'uscita principale.
pub(crate) fn print() -> Result<(), Error> {
    let boot = image::create(&scenario::PORTABLE)?;
    let mut files = vec![
        ("avvio.img", image::selector_path(&boot)),
        ("sistema.img", boot),
    ];
    files.extend(std_library::programs(Architecture::X86_64)?);
    files.push((
        "servizio-grafico",
        std_library::graphics_server(Architecture::X86_64),
    ));
    files.push(("voce", std_library::voice(Architecture::X86_64)));
    files.push(("voce-naturale", std_library::natural_voice()?));
    files.push(("modello-linguistico", std_library::model_runner()?));
    for (name, path) in files {
        println!("{}  {name}", limine::sha256(&path)?);
    }
    Ok(())
}
