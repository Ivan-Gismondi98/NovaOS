//! I comandi, eseguiti davvero in una cartella temporanea e solo su nomi che contiene. Dove esiste un comando di GNU
//! uguale, i risultati coincidono.

#![cfg(target_os = "linux")]
// `allow-unwrap-in-tests` non comprende le funzioni comuni di un file di prove.
#![allow(clippy::unwrap_used)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, UNIX_EPOCH};

struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("nova-comandi-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn write(&self, name: &str, content: impl AsRef<[u8]>) {
        let path = self.0.join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, content).unwrap();
    }

    fn read(&self, name: &str) -> String {
        fs::read_to_string(self.0.join(name)).unwrap()
    }

    fn has(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }

    fn execute(&self, program: &Path, arguments: &[&str], input: &str) -> Output {
        let mut child = Command::new(program)
            .args(arguments)
            .current_dir(&self.0)
            .env("LC_ALL", "C.UTF-8")
            .env("TZ", "UTC")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // Chi non legge l'ingresso può essere già finito.
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn run(&self, line: &str, input: &str) -> Output {
        let words: Vec<_> = line.split(' ').collect();
        self.execute(own(words[0]), &words[1..], input)
    }

    /// Riesce senza scrivere nulla.
    fn succeeds(&self, line: &str) {
        let output = self.run(line, "");
        let is_silent = output.stdout.is_empty() && output.stderr.is_empty();
        assert!(output.status.success() && is_silent, "{line}: {output:?}");
    }

    fn fails(&self, line: &str, reason: &str) {
        let output = self.run(line, "");
        let text = String::from_utf8(output.stderr).unwrap();
        assert!(
            !output.status.success() && text.contains(reason),
            "{line}: {text}"
        );
    }

    /// Nessuna copia incompleta resta indietro.
    fn has_no_leftovers(&self) {
        let mut waiting = vec![self.0.clone()];
        while let Some(folder) = waiting.pop() {
            for entry in fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                assert!(!name.contains("incompleto"), "{name}");
                if path.is_dir() {
                    waiting.push(path);
                }
            }
        }
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn own(name: &str) -> &'static Path {
    Path::new(match name {
        "cat" => env!("CARGO_BIN_EXE_cat"),
        "cp" => env!("CARGO_BIN_EXE_cp"),
        "date" => env!("CARGO_BIN_EXE_date"),
        "head" => env!("CARGO_BIN_EXE_head"),
        "ls" => env!("CARGO_BIN_EXE_ls"),
        "mkdir" => env!("CARGO_BIN_EXE_mkdir"),
        "mv" => env!("CARGO_BIN_EXE_mv"),
        "rm" => env!("CARGO_BIN_EXE_rm"),
        "rmdir" => env!("CARGO_BIN_EXE_rmdir"),
        "sleep" => env!("CARGO_BIN_EXE_sleep"),
        "sort" => env!("CARGO_BIN_EXE_sort"),
        "tail" => env!("CARGO_BIN_EXE_tail"),
        "touch" => env!("CARGO_BIN_EXE_touch"),
        "wc" => env!("CARGO_BIN_EXE_wc"),
        _ => panic!("{name}"),
    })
}

#[test]
fn results_are_those_of_gnu() {
    let folder = Folder::new();
    folder.write("uno.txt", "pane\nlatte e uova\n\nè pronto");
    let numbers: String = (1..=40).map(|number| format!("{number}\n")).collect();
    folder.write("due.txt", numbers);
    folder.write("numeri", "10\n9\n-3\n2.5\nuno\n9\n 7\n");
    folder.write("vuoto", "");
    folder.write("grande", "riga di prova\n".repeat(20_000));
    folder.write("Viaggi/Lisbona/orari", "28\n");
    folder.write("Viaggi/.nascosto", "x");
    folder.write("Viaggi/spese", "y".repeat(3000));
    for line in [
        "cat uno.txt due.txt",
        "cat - uno.txt",
        "cat",
        "cat -n uno.txt due.txt",
        "cat grande",
        "wc uno.txt",
        "wc -l uno.txt",
        "wc -lw uno.txt due.txt vuoto",
        "wc -m uno.txt",
        "wc -c uno.txt grande",
        "wc",
        "wc -l",
        "wc -w -",
        "head due.txt",
        "head -n 3 due.txt uno.txt",
        "head -5 due.txt",
        "head -c 7 due.txt",
        "head -q -n1 due.txt uno.txt",
        "head -n2",
        "head -n 0 due.txt",
        "tail due.txt",
        "tail -n 2 due.txt uno.txt",
        "tail -c 5 due.txt",
        "tail -n 100 due.txt",
        "tail -v -n 1 grande",
        "tail -3",
        "sort due.txt",
        "sort -n numeri",
        "sort -r numeri",
        "sort -nr numeri",
        "sort -u numeri uno.txt",
        "sort -nu numeri",
        "ls",
        "ls -a Viaggi",
        "ls -A Viaggi",
        "ls -1 Viaggi uno.txt vuoto",
        "ls -r",
        "ls -R",
        "ls -d Viaggi",
        "ls -p",
        "ls -S uno.txt due.txt grande vuoto",
        "date +%Y-%m-%d%n%j%t%A,%B%e%%%y%C%u%w%D%F%h%b%a%Z%z",
        "date -u +%I%p%k",
        "sleep 0",
    ] {
        let words: Vec<_> = line.split(' ').collect();
        let input = "a b\nc\n\nd e f\n";
        let expected = Path::new("/usr/bin").join(words[0]);
        let expected = folder.execute(&expected, &words[1..], input);
        let output = folder.run(line, input);
        let text = |output: &Output| String::from_utf8_lossy(&output.stdout).into_owned();
        assert_eq!(text(&output), text(&expected), "{line}");
        assert_eq!(output.status.code(), expected.status.code(), "{line}");
        assert!(output.stderr.is_empty(), "{line}: {output:?}");
    }
}

#[test]
fn every_date_is_right() {
    let folder = Folder::new();
    folder.write("file", "");
    // Fino al 2134, compresi gli anni bisestili e il 2100, che non lo è.
    for days in (0..60_000_u64).step_by(371) {
        let seconds = days * 86_400 + 45_296;
        let path = folder.0.join("file");
        let file = fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + Duration::from_secs(seconds))
            .unwrap();
        let shown = folder.run("ls -l file", "").stdout;
        let format = "+- 0 %F %H:%M file";
        let date = Command::new("/usr/bin/date")
            .args(["-u", "-d", &format!("@{seconds}"), format])
            .output();
        let expected = String::from_utf8(date.unwrap().stdout).unwrap();
        assert_eq!(String::from_utf8(shown).unwrap(), expected);
    }
}

#[test]
fn folders_and_dates() {
    let folder = Folder::new();
    folder.succeeds("mkdir a b");
    folder.succeeds("mkdir -p a c/d/e");
    folder.fails("mkdir a", "a: esiste già");
    folder.fails("mkdir x/y", "x/y: non esiste");
    folder.succeeds("rmdir b c/d/e");
    folder.fails("rmdir c", "c: la cartella non è vuota");
    folder.succeeds("touch nuovo");
    folder.succeeds("touch -c assente");
    assert!(folder.has("nuovo") && !folder.has("assente") && !folder.has("c/d/e"));
    folder.write("vecchio", "testo");
    let path = folder.0.join("vecchio");
    let file = fs::File::options().write(true).open(&path).unwrap();
    file.set_modified(UNIX_EPOCH).unwrap();
    folder.succeeds("touch vecchio");
    let time = fs::metadata(&path).unwrap().modified().unwrap();
    assert!(time.elapsed().unwrap().as_secs() < 60);
    assert_eq!(folder.read("vecchio"), "testo");
}

#[test]
fn copies_are_complete_or_absent() {
    let folder = Folder::new();
    let long = "0123456789".repeat(100_000);
    folder.write("lungo", &long);
    folder.write("breve", "ciao\n");
    folder.write("cartella/interna/file", "dentro");
    folder.write("cartella/altro", "altro");
    folder.write("arrivo/esiste", "x");
    folder.succeeds("cp lungo copia");
    assert_eq!(folder.read("copia"), long);
    folder.succeeds("cp breve copia");
    assert_eq!(folder.read("copia"), "ciao\n");
    folder.succeeds("cp breve lungo arrivo");
    folder.succeeds("cp -r cartella arrivo");
    folder.succeeds("cp -r cartella nuova");
    assert_eq!(folder.read("arrivo/cartella/interna/file"), "dentro");
    assert_eq!(folder.read("nuova/interna/file"), "dentro");
    // Una cartella che esiste si unisce.
    folder.write("arrivo/cartella/resta", "resta");
    folder.write("cartella/altro", "nuovo");
    folder.succeeds("cp -r cartella arrivo");
    assert_eq!(folder.read("arrivo/cartella/altro"), "nuovo");
    assert_eq!(folder.read("arrivo/cartella/resta"), "resta");
    folder.succeeds("cp -n lungo copia");
    folder.run("cp -i lungo copia", "n\n");
    assert_eq!(folder.read("copia"), "ciao\n");
    folder.run("cp -i lungo copia", "s\n");
    assert_eq!(folder.read("copia"), long);
    for (line, reason) in [
        ("cp cartella altra", "serve -r"),
        ("cp assente altra", "assente: non esiste"),
        ("cp breve ./breve", "sono lo stesso file"),
        ("cp -r cartella cartella/interna", "dentro a sé stessa"),
        ("cp breve assente/x", "assente: non esiste"),
        ("cp breve lungo copia", "copia: non è una cartella"),
        ("cp breve", "destinazione"),
        ("cp -x a b", "opzione sconosciuta: -x"),
    ] {
        folder.fails(line, reason);
    }
    assert_eq!(folder.read("breve"), "ciao\n");
    assert!(!folder.has("altra") && !folder.has("cartella/interna/cartella"));
    folder.has_no_leftovers();
}

fn check_moves(folder: &Folder, other: &str) {
    folder.write("file", "uno");
    folder.write("cartella/interna/file", "dentro");
    folder.write("cartella/altro", "altro");
    folder.succeeds(&format!("mv file {other}/altrove"));
    assert_eq!(folder.read(&format!("{other}/altrove")), "uno");
    folder.succeeds(&format!("mv cartella {other}"));
    let inside = format!("{other}/cartella/interna/file");
    assert_eq!(folder.read(&inside), "dentro");
    assert!(!folder.has("file") && !folder.has("cartella"));
    folder.write("file", "due");
    folder.succeeds(&format!("mv -n file {other}/altrove"));
    assert_eq!(folder.read(&format!("{other}/altrove")), "uno");
    folder.succeeds(&format!("mv file {other}/altrove"));
    assert_eq!(folder.read(&format!("{other}/altrove")), "due");
    folder.write("cartella/nuovo", "x");
    folder.fails(&format!("mv cartella {other}"), "la cartella non è vuota");
    folder.fails("mv assente x", "assente: non esiste");
    folder.fails("mv cartella cartella/nuova", "dentro a sé stessa");
    assert_eq!(folder.read("cartella/nuovo"), "x");
    folder.has_no_leftovers();
}

#[test]
fn moves_on_one_disk() {
    let folder = Folder::new();
    folder.succeeds("mkdir arrivo");
    check_moves(&folder, "arrivo");
}

#[test]
fn moves_between_two_disks() {
    // Su Linux di solito è un disco in memoria.
    let other = PathBuf::from(format!("/dev/shm/nova-comandi-{}", std::process::id()));
    if fs::create_dir(&other).is_err() {
        return;
    }
    let other = Folder(other);
    let folder = Folder::new();
    check_moves(&folder, other.0.to_str().unwrap());
    other.has_no_leftovers();
}

#[test]
fn removal_is_careful() {
    let folder = Folder::new();
    for name in ["a", "b", "c", "d", "cartella/interna/x", "cartella/y", "z"] {
        folder.write(name, "");
    }
    folder.fails("rm cartella", "serve -r");
    folder.fails("rm assente", "assente: non esiste");
    folder.succeeds("rm -f assente");
    folder.fails("rm", "manca il nome");
    // Senza una risposta non si elimina nulla.
    for input in ["", "n\n", "forse\n"] {
        folder.run("rm -I a b c d", input);
        folder.run("rm -I -r cartella", input);
        folder.run("rm -i a", input);
        folder.run("rm -ri cartella", input);
        let mut names = ["a", "b", "c", "d", "cartella/interna/x"].iter();
        assert!(names.all(|name| folder.has(name)), "{input}");
    }
    folder.succeeds("rm -I a b c");
    assert!(!folder.has("a") && !folder.has("c") && folder.has("d"));
    // L'ultima opzione vale.
    folder.succeeds("rm -I -f d");
    let output = folder.run("rm -rI cartella", "sì\n");
    let text = String::from_utf8(output.stderr).unwrap();
    assert!(text.contains("tutto ciò che contengono"), "{text}");
    assert!(output.status.success() && !folder.has("cartella") && folder.has("z"));
}

#[test]
fn a_link_is_removed_without_following_it() {
    let folder = Folder::new();
    folder.write("fuori/prezioso", "x");
    folder.succeeds("mkdir dentro");
    let inside = folder.0.join("dentro/collegamento");
    std::os::unix::fs::symlink(folder.0.join("fuori"), inside).unwrap();
    folder.succeeds("rm -r dentro");
    assert!(folder.has("fuori/prezioso") && !folder.has("dentro"));
}

#[test]
fn names_cannot_command_the_terminal() {
    let folder = Folder::new();
    folder.write("a\x1b[2Jb", "");
    assert_eq!(folder.run("ls", "").stdout, b"a?[2Jb\n");
}

#[test]
fn wrong_uses_are_refused() {
    let folder = Folder::new();
    for line in [
        "ls -Z",
        "head -n tre file",
        "tail -n",
        "date +%Q",
        "date 2020",
        "sleep",
        "sleep presto",
        "sleep -1",
        "touch",
        "wc --fantasia",
        "sort --reverse=si",
    ] {
        let output = folder.run(line, "");
        assert_eq!(output.status.code(), Some(2), "{line}: {output:?}");
    }
    folder.fails("cat assente", "assente: non esiste");
    folder.fails("cat .", ".: è una cartella");
    folder.fails("ls assente", "assente: non esiste");
}
