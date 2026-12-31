//! La shell di NOVA OS, finta: la riga da scrivere è quella vera, i comandi rispondono come nel sistema solo a ciò che
//! scrivono gli utenti dello scenario.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

use nova_line_editor::{Editor, Event};
use rusty_terminal::{Ending, Program};

/// Una riga letta dalla tastiera da un programma avviato.
const READ: &str = "brush leggi";
/// `rm` chiede una conferma per una cartella.
const REMOVE: &str = "rm -r vecchie";
const PAUSE: &str = "sleep 300";
const LETTER: &str =
    "Gentile Anna,\n\nti scrivo per raccontarti del viaggio a Lisbona.\n\nA presto,\nMario\n";
/// I segni `|` si vedono in colonna: ogni ideogramma occupa due celle. Lo stesso testo è in `tools/nova-dev`,
/// `writings.rs`: vanno cambiati insieme.
const LANGUAGES: &str = "東京の桜は、とても美しい。|\n我们在北京见面吧。        |\n臺北的骨頭湯 ㄊㄤ         |\n서울에서 만나요 直接      |\nCiao                      |\n";
const LOOP: &str = "while true; do true; done";
const COLUMNS: usize = 80;

thread_local! {
    /// Cronologia di ogni utente, che resta anche dopo aver chiuso la finestra.
    static HISTORY: RefCell<BTreeMap<String, Vec<String>>> = RefCell::default();
}

/// Ciò che la shell e NOVA Assistant chiedono alla scrivania di aprire, vedere [`nova_app_protocol::Opening`].
pub(crate) type Wanted = Rc<RefCell<Vec<String>>>;

/// Solo il suo scenario la prova.
pub(crate) fn is_installed() -> bool {
    let scenario = std::env::args().nth(2);
    matches!(
        scenario.as_deref(),
        Some(
            "shell-dal-vivo"
                | "appunti-condivisi"
                | "cronologia-appunti"
                | "consigli"
                | "scritture-scrivania"
        )
    )
}

/// Ciò che sta eseguendo.
#[derive(PartialEq, Eq)]
enum Running {
    /// Finisce con la prima riga scritta.
    Reading,
    /// Finisce solo con Ctrl+C.
    Endless,
}

pub(crate) struct Live {
    editor: Editor,
    shown: String,
    user: String,
    /// L'utente ha concesso di modificare i documenti.
    can_change: bool,
    has_started: bool,
    running: Option<Running>,
    ending: Option<Ending>,
    wanted: Wanted,
}

impl Live {
    pub(crate) fn new(user: &str, can_change: bool, wanted: Wanted) -> Self {
        let history = HISTORY.with_borrow(|all| all.get(user).cloned().unwrap_or_default());
        Self {
            editor: Editor::new(COLUMNS, history),
            shown: String::new(),
            user: user.into(),
            can_change,
            has_started: false,
            running: None,
            ending: None,
            wanted,
        }
    }

    fn prompt(&mut self, follows_output: bool) {
        self.editor.start("\x1b[32m~\x1b[0m $ ", follows_output);
        self.shown += &self.editor.take_output();
    }

    fn execute(&mut self, line: &str) {
        if self.editor.remember(line) {
            let history = self.editor.history().to_vec();
            HISTORY.with_borrow_mut(|all| all.insert(self.user.clone(), history));
        }
        let output = match line {
            "appunti" | "ricette" => {
                self.wanted.borrow_mut().push(line.into());
                ""
            }
            "rustyshot" => {
                "error: failed to execute command 'rustyshot': si apre solo dalla scrivania\n"
            }
            "wordcraft" => "error: command not found: wordcraft\n",
            "exit" => {
                self.ending = Some(Ending::Exited(0));
                return;
            }
            READ => {
                self.running = Some(Running::Reading);
                return;
            }
            REMOVE => {
                self.shown += "rm: eliminare per sempre vecchie? Le cartelle si eliminano con tutto ciò che contengono. [s/N] ";
                self.running = Some(Running::Reading);
                return;
            }
            LOOP | PAUSE => {
                self.running = Some(Running::Endless);
                return;
            }
            "echo prova riuscita" => "prova riuscita\n",
            "echo però, da fuori" => "però, da fuori\n",
            "echo primo; echo secondo" => "primo\nsecondo\n",
            "echo primo" => "primo\n",
            "echo secondo" => "secondo\n",
            "echo prova > nuovo.txt" if !self.can_change => {
                "error: failed to redirect to /documenti/nuovo.txt: permission denied (os error 256)\n"
            }
            "head -n 1 lettera.txt; tail -n 1 lettera.txt; sort bilancio.csv; wc -l lettera.txt" => {
                "Gentile Anna,\nMario\ngennaio;120\nmese;euro\n6 lettera.txt\n"
            }
            "date > ora.txt; wc -l ora.txt; mkdir vuota; rmdir vuota; rm ora.txt" => "1 ora.txt\n",
            "ls" => "Ricette\nViaggi\nbilancio.csv\nleggi\nlettera.txt\nnota.txt\nprove\n",
            "cat prove/copia.txt" | "cat lettera.txt" => LETTER,
            "ls viaggio" => "北京.txt\n東京.txt\n서울.txt\n",
            "cat lingue.txt" => LANGUAGES,
            // Come lo scenario `scritture-scrivania`: il programma cambia il titolo della finestra.
            "cat titolo.txt" => "\x1b]0;旅行ノート 여행 臺北\x07",
            "touch vuoto.txt" => "touch: vuoto.txt: permesso negato\n",
            "rm lettera.txt" if !self.can_change => "rm: lettera.txt: permesso negato\n",
            "/applicazione/programma" => {
                "error: failed to execute command '/applicazione/programma': permission denied\n"
            }
            _ => "",
        };
        self.shown += &output.replace('\n', "\r\n");
        self.prompt(true);
    }

    fn edit(&mut self, byte: u8) {
        let event = self.editor.feed(byte);
        let line = match event {
            Some(Event::Enter) => Some(self.editor.accept()),
            Some(Event::Complete) => {
                self.complete();
                None
            }
            _ => None,
        };
        self.shown += &self.editor.take_output();
        if event == Some(Event::Interrupted) {
            self.prompt(false);
        }
        if let Some(line) = line {
            self.execute(&line);
        }
    }

    fn complete(&mut self) {
        let (line, cursor) = self.editor.line();
        let start = line[..cursor].rfind(' ').map_or(0, |space| space + 1);
        if &line[start..cursor] == "let" {
            self.editor.replace(start, "lettera.txt ");
        }
    }
}

impl Program for Live {
    fn take_shown(&mut self) -> Vec<u8> {
        if !self.has_started {
            self.has_started = true;
            self.prompt(false);
        }
        std::mem::take(&mut self.shown).into_bytes()
    }

    fn type_bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            match (&self.running, byte) {
                (None, _) => self.edit(*byte),
                (Some(_), 0x03) => {
                    self.running = None;
                    self.shown += "^C";
                    self.prompt(true);
                }
                (Some(running), b'\r') => {
                    self.shown += "\r\n";
                    if *running == Running::Reading {
                        self.running = None;
                        self.prompt(true);
                    }
                }
                // La mostra il terminale, non il programma.
                (Some(_), _) => self.shown.push(char::from(*byte)),
            }
        }
    }

    fn resize(&mut self, _rows: usize, columns: usize, _pixels: (u16, u16)) {
        self.editor.resize(columns);
        self.shown += &self.editor.take_output();
    }

    fn ending(&mut self) -> Option<Ending> {
        self.ending
    }

    fn is_busy(&self) -> bool {
        self.running.is_some()
    }

    fn hang_up(&mut self) {}
}
