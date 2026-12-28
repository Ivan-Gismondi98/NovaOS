//! Un registratore: dal microfono a un file, e di nuovo in cuffia. Il permesso `microfono` è in `applicazione.txt`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use std::{fs, io};

use nova_app::sound::{self, Playing, Recording, Sound};
use nova_app::ui::core::{Action, ButtonStyle, Layer, Node, Rect, Surface, TextRole, WidgetId};
use nova_app::ui::theme::{ResolvedTheme, base};
use nova_app::{Application, Error, Window, folders};

const WINDOW: WidgetId = WidgetId::new("finestra");
const RECORD: WidgetId = WidgetId::new("registra");
const PLAY: WidgetId = WidgetId::new("ascolta");

const LIMIT: Duration = Duration::from_secs(60);

struct Recorder {
    file: PathBuf,
    sound: Option<Sound>,
    recording: Option<Recording>,
    playing: Option<Playing>,
    message: String,
}

impl Recorder {
    fn open(folder: &Path) -> Self {
        let mut recorder = Self {
            file: folder.join("registrazione.wav"),
            sound: None,
            recording: None,
            playing: None,
            message: String::new(),
        };
        match fs::read(&recorder.file) {
            Ok(file) => match Sound::from_wave(&file) {
                Ok(sound) => recorder.sound = Some(sound),
                Err(error) => recorder.report("Registrazione non letta", &error),
            },
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => recorder.report("Registrazione non letta", &error),
        }
        recorder
    }

    /// Mostra un problema, e lo scrive anche nel registro del sistema.
    fn report(&mut self, problem: &str, error: &dyn std::error::Error) {
        self.message = format!("{problem}: {error}");
        eprintln!("{}", self.message);
    }

    fn keep(&mut self, sound: Sound) {
        match sound.to_wave().map(|file| fs::write(&self.file, file)) {
            Ok(Ok(())) => {}
            Ok(Err(error)) => self.report("Registrazione non salvata", &error),
            Err(error) => self.report("Registrazione non salvata", &error),
        }
        self.sound = Some(sound);
    }

    fn finish(&mut self, recording: Recording) {
        match recording.finish() {
            Ok(sound) => self.keep(sound),
            Err(error) => self.report("Registrazione interrotta", &error),
        }
    }
}

impl Application for Recorder {
    fn layers(&self, _: &ResolvedTheme, width: f32, height: f32) -> Vec<Layer> {
        let (record, state) = if self.recording.is_some() {
            ("Ferma", "Registrazione in corso…".into())
        } else if let Some(sound) = &self.sound {
            let seconds = sound.duration().as_secs_f32();
            ("Registra", format!("Durata: {seconds:.1} secondi"))
        } else {
            ("Registra", "Nessuna registrazione".into())
        };
        let play = if self.playing.is_some() {
            "Ferma"
        } else {
            "Ascolta"
        };
        let has_sound = self.sound.is_some() && self.recording.is_none();
        let content = Node::column([
            Node::text("Registratore", TextRole::Heading),
            Node::text(state, TextRole::Title),
            Node::row([
                Node::button(RECORD, record, ButtonStyle::Primary)
                    .disabled(self.playing.is_some()),
                Node::button(PLAY, play, ButtonStyle::Secondary).disabled(!has_sound),
            ])
            .gap(base::SPACE_2),
            Node::paragraph(&self.message, TextRole::Body),
        ])
        .gap(base::SPACE_3)
        .padding(base::SPACE_4)
        .surface(Surface::Window);
        let area = Rect::new(0.0, 0.0, width, height);
        vec![Layer::new(WINDOW, "Registratore", area, content)]
    }

    fn act(&mut self, action: Action) {
        self.message.clear();
        match action {
            Action::Activate(RECORD) => {
                if let Some(recording) = self.recording.take() {
                    return self.finish(recording);
                }
                match sound::record(LIMIT) {
                    Ok(recording) => self.recording = Some(recording),
                    Err(Error::Denied) => {
                        self.report("Consenti il microfono nelle Impostazioni", &Error::Denied);
                    }
                    Err(error) => self.report("Il microfono non si apre", &error),
                }
            }
            Action::Activate(PLAY) => {
                // Lasciare un suono in corso lo ferma.
                if self.playing.take().is_some() {
                    return;
                }
                if let Some(sound) = &self.sound {
                    match sound::play(sound) {
                        Ok(playing) => self.playing = Some(playing),
                        Err(error) => self.report("Il suono non parte", &error),
                    }
                }
            }
            _ => {}
        }
    }

    /// Mentre si registra o si ascolta il sistema chiama `work` ogni decimo di secondo.
    fn pause(&self) -> Option<Duration> {
        let is_busy = self.recording.is_some() || self.playing.is_some();
        is_busy.then_some(Duration::from_millis(100))
    }

    fn work(&mut self) -> bool {
        if self.playing.as_ref().is_some_and(Playing::is_finished) {
            self.playing = None;
            return true;
        }
        // Al limite di durata la registrazione finisce da sola.
        let recording = self.recording.take_if(|recording| recording.is_finished());
        let is_finished = recording.is_some();
        if let Some(recording) = recording {
            self.finish(recording);
        }
        is_finished
    }
}

fn main() -> ExitCode {
    let window = Window {
        title: "Registratore",
        size: (460, 280),
        minimum: (380, 240),
    };
    let mut recorder = Recorder::open(Path::new(folders::DATA));
    match nova_app::run(&window, &mut recorder) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_recording_is_kept() {
        let folder = std::env::temp_dir().join(format!("registratore-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let sound = Sound::new(&[[100, -100]; 480], sound::RATE).unwrap();
        Recorder::open(&folder).keep(sound.clone());
        assert_eq!(Recorder::open(&folder).sound, Some(sound));
        fs::remove_dir_all(&folder).unwrap();
    }
}
