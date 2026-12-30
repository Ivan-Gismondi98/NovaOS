//! Progetti: creazione da un modello, compilazione e prove.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::{env, fs};

use nova_app_manifest::{FILE, Manifest, PROGRAM, Processor};

use crate::Error;
use crate::kit::{APPLICATION_LIBRARY, Kit, LOCK, quote, target};

/// File che un'applicazione porta con sé, in una cartella del progetto.
const FILES: &str = "file";
/// Cartella del progetto con l'applicazione pronta per il pacchetto.
const OUTPUT: &str = "target/applicazione";

/// Un modello: nome, descrizione e file.
#[derive(Debug)]
pub struct Template {
    pub name: &'static str,
    pub description: &'static str,
    program: &'static str,
    /// Riga in più del manifesto.
    line: Option<&'static str>,
}

pub const TEMPLATES: [Template; 7] = [
    Template {
        name: "finestra",
        description: "una finestra con un pulsante, che ricorda il proprio stato",
        program: include_str!("../templates/finestra.rs"),
        line: None,
    },
    Template {
        name: "file",
        description: "apre un file scelto dall'utente, ne conta le parole e salva il risultato",
        program: include_str!("../templates/file.rs"),
        line: None,
    },
    Template {
        name: "suono",
        description: "registra dal microfono, conserva e riproduce",
        program: include_str!("../templates/suono.rs"),
        line: Some("permesso = microfono: Registrare la tua voce"),
    },
    Template {
        name: "schermo",
        description: "legge lo schermo e ne copia il colore negli appunti",
        program: include_str!("../templates/schermo.rs"),
        line: Some("permesso = schermo: Trovare il colore di ciò che vedi"),
    },
    Template {
        name: "servizio",
        description: "senza finestra, conta le parole per le applicazioni che lo richiedono",
        program: include_str!("../templates/servizio.rs"),
        line: Some("tipo = servizio"),
    },
    Template {
        name: "cliente",
        description: "usa il servizio creato con il modello precedente, che si chiama conta-parole",
        program: include_str!("../templates/cliente.rs"),
        line: Some("richiede = conta-parole 0.1.0"),
    },
    Template {
        name: "domanda",
        description: "fa una domanda al modello linguistico del computer",
        program: include_str!("../templates/domanda.rs"),
        line: Some("permesso = intelligenza: Rispondere alle tue domande"),
    },
];

/// Crea un progetto in una cartella nuova. Il nome della cartella è l'identificativo dell'applicazione.
pub fn create(kit: &Kit, folder: &Path, template: &Template) -> Result<(), Error> {
    let name = folder.file_name().and_then(|name| name.to_str());
    let name = name.ok_or("indica la cartella del nuovo progetto")?;
    let mut title: String = name.replace('-', " ");
    if let Some(first) = title.get_mut(..1) {
        first.make_ascii_uppercase();
    }
    let mut manifest = format!(
        "identificativo = {name}\n\
         nome = {title}\n\
         versione = 0.1.0\n\
         editore = Il tuo nome\n\
         descrizione = Che cosa fa la tua applicazione\n"
    );
    if let Some(line) = template.line {
        manifest += &format!("{line}\n");
    }
    // Controlla anche il nome, che Cargo accetta con le stesse regole.
    Manifest::parse(&manifest).map_err(|_| {
        format!("«{name}» non va bene: servono lettere minuscole, cifre e trattini, fino a 32")
    })?;
    if name.starts_with(|first: char| !first.is_ascii_lowercase()) {
        return Err("il nome deve cominciare con una lettera".into());
    }
    fs::create_dir(folder).map_err(|error| format!("{}: {error}", folder.display()))?;
    fs::create_dir(folder.join("src"))?;
    let library = quote(&kit.0.join(APPLICATION_LIBRARY))?;
    let cargo = format!(
        "[package]\n\
         name = \"{name}\"\n\
         version = \"0.1.0\"\n\
         edition = \"2024\"\n\
         publish = false\n\
         \n\
         [dependencies]\n\
         nova-app = {{ path = {library} }}\n\
         \n\
         # Un progetto a sé, anche dentro un'altra cartella di Cargo.\n\
         [workspace]\n"
    );
    for (path, content) in [
        ("Cargo.toml", &*cargo),
        (FILE, &manifest),
        ("src/main.rs", template.program),
        (".gitignore", "/target\n*.nova\n"),
    ] {
        fs::write(folder.join(path), content)?;
    }
    // Le versioni con cui il kit è stato provato. Cargo toglie quelle che non servono.
    fs::copy(kit.0.join(LOCK), folder.join(LOCK))?;
    Ok(())
}

/// Manifesto di un progetto.
pub fn manifest(project: &Path) -> Result<Manifest, Error> {
    parse(project, &read_manifest(project)?)
}

fn read_manifest(project: &Path) -> Result<String, Error> {
    let path = project.join(FILE);
    fs::read_to_string(&path).map_err(|error| format!("{}: {error}", path.display()).into())
}

fn parse(project: &Path, text: &str) -> Result<Manifest, Error> {
    Manifest::parse(text).map_err(|error| {
        let path = project.join(FILE);
        format!("{}: manifesto errato: {error:?}", path.display()).into()
    })
}

/// Lo stesso manifesto, per un altro processore: un progetto solo basta per tutti.
fn for_processor(text: &str, processor: Processor) -> String {
    const KEY: &str = "processore";
    let is_other = |line: &&str| {
        let key = line.split_once('=').map(|(key, _)| key.trim());
        key != Some(KEY)
    };
    let mut lines: Vec<_> = text.lines().filter(is_other).collect();
    let line = format!("{KEY} = {}", processor.name());
    // Quello predefinito si può sottintendere.
    if processor != Processor::default() {
        lines.push(&line);
    }
    lines.join("\n") + "\n"
}

/// Compila l'applicazione per un processore e ne restituisce la cartella, completa di manifesto e file.
pub fn build(
    kit: &Kit,
    project: &Path,
    processor: Processor,
    is_online: bool,
) -> Result<PathBuf, Error> {
    let project = &project.canonicalize()?;
    let text = for_processor(&read_manifest(project)?, processor);
    parse(project, &text)?;
    let arguments = [
        "build",
        "--release",
        "--bins",
        "--message-format",
        "json-render-diagnostics",
    ];
    let output = kit
        .nova(&arguments, project, processor, is_online)?
        .current_dir(project)
        .stderr(Stdio::inherit())
        .output()?;
    if !output.status.success() {
        return Err("compilazione non riuscita".into());
    }
    let programs = executables(&String::from_utf8(output.stdout)?, target(processor));
    let [program] = programs.as_slice() else {
        return Err(format!("serve un solo programma, trovati {}", programs.len()).into());
    };
    let folder = project.join(OUTPUT);
    if folder.exists() {
        fs::remove_dir_all(&folder)?;
    }
    let files = project.join(FILES);
    if files.is_dir() {
        copy_folder(&files, &folder)?;
    }
    fs::create_dir_all(&folder)?;
    fs::write(folder.join(FILE), text)?;
    fs::copy(program, folder.join(PROGRAM))?;
    Ok(folder)
}

/// Esegue sul computer di chi sviluppa le prove del progetto.
pub fn test(kit: &Kit, project: &Path, is_online: bool) -> Result<(), Error> {
    run(kit, project, &["test"], is_online, "prove non riuscite")
}

/// Prepara la documentazione delle librerie del kit e ne restituisce la prima pagina.
pub fn document(kit: &Kit, project: &Path, is_online: bool) -> Result<PathBuf, Error> {
    let mut arguments = vec!["doc", "--no-deps"];
    for library in ["nova-app", "nova-ui", "nova-ui-core", "nova-theme"] {
        arguments.extend(["--package", library]);
    }
    run(
        kit,
        project,
        &arguments,
        is_online,
        "documentazione non riuscita",
    )?;
    let folder = env::var_os("CARGO_TARGET_DIR").map(PathBuf::from);
    let folder = folder.unwrap_or_else(|| project.join("target"));
    Ok(folder.join("doc/nova_app/index.html"))
}

fn run(
    kit: &Kit,
    project: &Path,
    arguments: &[&str],
    is_online: bool,
    problem: &str,
) -> Result<(), Error> {
    let mut command = kit.host(arguments, is_online)?;
    let status = command.current_dir(project).status()?;
    status.success().then_some(()).ok_or_else(|| problem.into())
}

/// Programmi nei messaggi di Cargo, che sono in formato JSON.
fn executables(messages: &str, target: &str) -> Vec<PathBuf> {
    const KEY: &str = "\"executable\":\"";
    let messages = messages
        .lines()
        .filter(|line| line.contains(r#""reason":"compiler-artifact""#));
    let paths = messages.filter_map(|line| {
        let (_, rest) = line.split_once(KEY)?;
        let (path, _) = rest.split_once('"')?;
        Some(PathBuf::from(path.replace("\\\\", "\\")))
    });
    paths
        .filter(|path| path.components().any(|part| part.as_os_str() == target))
        .collect()
}

/// Copia una cartella, con ciò che contiene.
pub fn copy_folder(from: &Path, to: &Path) -> Result<(), Error> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)? {
        let entry = entry?;
        let target = to.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_folder(&entry.path(), &target)?;
        } else {
            fs::copy(entry.path(), target)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::process;

    use super::*;

    #[test]
    fn a_project_is_for_any_processor() {
        let text = "nome = Editor\nprocessore = x86-64\nversione = 1.0.0";
        let plain = "nome = Editor\nversione = 1.0.0\n";
        assert_eq!(for_processor(text, Processor::X86_64), plain);
        let other = for_processor(text, Processor::Arm64);
        assert_eq!(other, format!("{plain}processore = arm64\n"));
        assert_eq!(for_processor(&other, Processor::Arm64), other);
    }

    #[test]
    fn every_template_makes_a_valid_project() {
        let root = env::temp_dir().join(format!("nova-progetti-{}", process::id()));
        fs::create_dir_all(&root).unwrap();
        fs::write(root.join(LOCK), "").unwrap();
        let kit = Kit(root.clone());
        for template in &TEMPLATES {
            let project = root.join(format!("mia-{}", template.name));
            create(&kit, &project, template).unwrap();
            assert_eq!(manifest(&project).unwrap().version.to_string(), "0.1.0");
            // Non si scrive sopra a un progetto che c'è già.
            assert!(create(&kit, &project, template).is_err());
        }
        for name in ["Mia", "mia app", "9nove", "è"] {
            let project = root.join(name);
            assert!(create(&kit, &project, &TEMPLATES[0]).is_err(), "{name}");
            assert!(!project.exists());
        }
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn only_programs_for_nova_are_found() {
        let messages = r#"{"reason":"compiler-artifact","executable":"/p/target/release/build/x"}
{"reason":"compiler-artifact","executable":null}
{"reason":"compiler-artifact","executable":"/p/target/x86_64-unknown-nova/release/mia"}
{"reason":"build-finished","success":true}"#;
        assert_eq!(
            executables(messages, target(Processor::X86_64)),
            [Path::new("/p/target/x86_64-unknown-nova/release/mia")]
        );
    }
}
