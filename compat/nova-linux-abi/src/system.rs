//! File in cui Linux descrive il processo e il computer. Qui esistono solo quelli che i programmi leggono davvero.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use crate::Area;

/// Ciò che un processo può sapere di sé.
#[derive(Clone, Debug, Default)]
pub struct ProcessRecord<'a> {
    pub number: u64,
    pub parent: u64,
    pub group: u64,
    pub session: u64,
    pub threads: u64,
    /// Percorso del programma.
    pub program: &'a [u8],
    /// Pagine occupate davvero, e tutte quelle chieste.
    pub present: u64,
    pub pages: u64,
    /// Tempo del processore, in centesimi di secondo.
    pub time: u64,
    /// Processori del computer.
    pub processors: u64,
}

/// Riporta a `/proc/self` i percorsi con cui il processo `number` può indicare se stesso. `path` è assoluto.
#[must_use]
pub fn own_path(path: Vec<u8>, number: u64) -> Vec<u8> {
    let stream = match path.as_slice() {
        b"/dev/stdin" => Some("0"),
        b"/dev/stdout" => Some("1"),
        b"/dev/stderr" => Some("2"),
        _ => None,
    };
    if let Some(stream) = stream {
        return format!("/proc/self/fd/{stream}").into_bytes();
    }
    let own = format!("/proc/{number}/");
    for (start, new) in [
        (own.as_str(), "/proc/self/"),
        ("/dev/fd/", "/proc/self/fd/"),
    ] {
        if let Some(rest) = path.strip_prefix(start.as_bytes()) {
            return [new.as_bytes(), rest].concat();
        }
    }
    path
}

/// Descrittore indicato da un percorso di [`own_path`].
#[must_use]
pub fn descriptor(path: &[u8]) -> Option<u64> {
    let number = path.strip_prefix(b"/proc/self/fd/")?;
    if !number.iter().all(u8::is_ascii_digit) {
        return None;
    }
    core::str::from_utf8(number).ok()?.parse().ok()
}

/// Contenuto di un file che descrive il processo o il computer, se esiste. `path` viene da [`own_path`].
#[must_use]
pub fn system_file(path: &[u8], process: &ProcessRecord<'_>) -> Option<String> {
    let ProcessRecord {
        number,
        parent,
        group,
        session,
        threads,
        present,
        pages,
        time,
        processors,
        ..
    } = process;
    Some(match path {
        b"/proc/version" => String::from("Linux version 6.1.0-nova (NOVA OS)\n"),
        // Le cartelle osservate non hanno un limite proprio: è il valore di un Linux recente.
        b"/proc/sys/fs/inotify/max_user_watches" => String::from("65536\n"),
        b"/proc/self/statm" => format!("{pages} {present} 0 0 0 {pages} 0\n"),
        b"/proc/self/stat" => {
            let name = process.program.rsplit(|byte| *byte == b'/').next()?;
            // Linux conserva solo i primi 15 byte del nome.
            let name = String::from_utf8_lossy(&name[..name.len().min(15)]);
            let bytes = pages * crate::PAGE;
            // Dopo la dimensione, i 28 campi che NOVA OS non conosce o non rivela, come gli indirizzi.
            let rest = " 0".repeat(28);
            format!(
                "{number} ({name}) R {parent} {group} {session} 0 -1 0 0 0 0 0 {time} 0 0 0 20 0 {threads} 0 0 \
                 {bytes} {present}{rest}\n"
            )
        }
        b"/sys/devices/system/cpu/online" => match processors {
            0 | 1 => String::from("0\n"),
            _ => format!("0-{}\n", processors - 1),
        },
        _ => return None,
    })
}

/// Contenuto di `/proc/self/maps`: `glibc` vi cerca i limiti dello stack. Dei file non si dice il nome.
#[must_use]
pub fn memory_map(areas: &[Area]) -> String {
    let mut text = String::new();
    for Area { range, access, .. } in areas {
        let letter = |is_allowed, letter| if is_allowed { letter } else { '-' };
        let line = format!(
            "{:x}-{:x} {}{}{}p 00000000 00:00 0 \n",
            range.start,
            range.end,
            letter(access.read, 'r'),
            letter(access.write, 'w'),
            letter(access.execute, 'x'),
        );
        text.push_str(&line);
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Access;

    const PROCESS: ProcessRecord<'_> = ProcessRecord {
        number: 7,
        parent: 3,
        group: 7,
        session: 1,
        threads: 2,
        program: b"/usr/bin/un-nome-molto-lungo",
        present: 10,
        pages: 30,
        time: 250,
        processors: 4,
    };

    #[test]
    fn a_process_finds_itself() {
        for (path, expected) in [
            ("/proc/7/stat", "/proc/self/stat"),
            ("/proc/77/stat", "/proc/77/stat"),
            ("/dev/fd/12", "/proc/self/fd/12"),
            ("/dev/stderr", "/proc/self/fd/2"),
            ("/dati/proc/7/stat", "/dati/proc/7/stat"),
        ] {
            assert_eq!(own_path(path.into(), 7), expected.as_bytes());
        }
        assert_eq!(descriptor(b"/proc/self/fd/12"), Some(12));
        for path in ["/proc/self/fd/", "/proc/self/fd/+1", "/proc/self/fd/1/2"] {
            assert_eq!(descriptor(path.as_bytes()), None);
        }
    }

    #[test]
    fn files_have_the_fields_of_linux() {
        let read = |path: &str| system_file(path.as_bytes(), &PROCESS);
        assert_eq!(read("/proc/self/statm").unwrap(), "30 10 0 0 0 30 0\n");
        let stat = read("/proc/self/stat").unwrap();
        let fields: Vec<_> = stat.split_whitespace().collect();
        assert_eq!(fields.len(), 52);
        assert_eq!(fields[..6], ["7", "(un-nome-molto-l)", "R", "3", "7", "1"]);
        assert_eq!((fields[13], fields[19]), ("250", "2"));
        assert_eq!((fields[22], fields[23]), ("122880", "10"));
        assert_eq!(read("/sys/devices/system/cpu/online").unwrap(), "0-3\n");
        assert_eq!(read("/proc/self/environ"), None);
        let area = |start: u64, access| Area {
            range: start * crate::PAGE..(start + 2) * crate::PAGE,
            access,
            is_present: true,
        };
        let code = Access {
            read: true,
            execute: true,
            ..Access::default()
        };
        assert_eq!(
            memory_map(&[area(1, code), area(16, Access::default())]),
            "1000-3000 r-xp 00000000 00:00 0 \n10000-12000 ---p 00000000 00:00 0 \n"
        );
    }
}
