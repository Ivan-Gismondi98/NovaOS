//! File, pacchetti e testi.

use nova_accounts::Accounts;
use nova_app_manifest::{Manifest, Version};
use nova_audit_log as audit;
use nova_backup::{CopyId, RecoveryKey};
use nova_boot_slots::State;
use nova_elf::Program;
use nova_linux_abi::{self as linux, Executable, Machine, Question};
use nova_package::{File, Package, PublicKey, SIGNATURE, SecretKey};
use nova_passwords::Origin;
use nova_permissions::Choices;
use nova_permissions::firewall::Firewall;
use nova_preferences::Preferences;
use nova_repository::{Entry, Index};
use nova_secrets::Vault;
use nova_secrets_protocol::Key;
use nova_system_image::{Announcement, Image, Processor};
use nova_system_sounds::{Catalog, Preferences as Sounds, Wave};

use super::Target;

pub(super) const TARGETS: &[Target] = &[
    Target {
        name: "manifesto",
        seeds: || vec![MANIFEST.into(), "1.2.3".into()],
        run: manifest,
        is_fixed: false,
    },
    Target {
        name: "pacchetto",
        seeds: || package().into_iter().collect(),
        run: read_package,
        is_fixed: false,
    },
    Target {
        name: "indice",
        seeds: || index().into_iter().collect(),
        run: read_index,
        is_fixed: false,
    },
    Target {
        name: "immagine-sistema",
        seeds: system_images,
        run: system_image,
        is_fixed: false,
    },
    Target {
        name: "stato-versioni",
        seeds: slots,
        run: read_slots,
        is_fixed: true,
    },
    Target {
        name: "elf",
        seeds: || vec![program(3)],
        run: elf,
        is_fixed: false,
    },
    Target {
        name: "elf-linux",
        seeds: || vec![program(2), program(3)],
        run: linux_program,
        is_fixed: false,
    },
    Target {
        name: "dati-linux",
        seeds: || {
            vec![
                QUESTION.into(),
                vec![2, 0, 0, 80, 10, 0, 2, 2],
                vec![10; 28],
            ]
        },
        run: linux_data,
        is_fixed: false,
    },
    Target {
        name: "testi",
        seeds: texts,
        run: read_texts,
        is_fixed: false,
    },
    Target {
        name: "suoni",
        seeds: sounds,
        run: read_sounds,
        is_fixed: false,
    },
];

const SECTOR: usize = nova_partition::SECTOR;

const MANIFEST: &str = "\
# commento
identificativo = editor
nome = Editor di testo
versione = 1.2.3
editore = Anna
descrizione = Prova
sistema = 0.1.0
piattaforma = nova
richiede = motore 1.0.0
permesso = rete Scarica i dizionari
";

fn text(data: &[u8]) -> Option<&str> {
    str::from_utf8(data).ok()
}

fn manifest(data: &[u8]) {
    let Some(text) = text(data) else { return };
    let _ = Manifest::parse(text);
    if let Some(version) = Version::parse(text) {
        assert_eq!(Version::parse(&version.to_string()), Some(version));
    }
}

fn key() -> SecretKey {
    SecretKey::new(&[1; 32])
}

/// Firma di nuovo tutto ciò che precede gli ultimi byte: senza, quasi nessuna modifica supererebbe la firma.
fn sign_end(data: &[u8]) -> Vec<u8> {
    let mut data = data.to_vec();
    if let Some((content, signature)) = data.split_last_chunk_mut::<SIGNATURE>() {
        *signature = key().sign(content);
    }
    data
}

fn package() -> Option<Vec<u8>> {
    let mut files = ["programma", "dati/uno", "dati/due"].map(|path| File {
        path: path.into(),
        length: 12,
        fingerprint: [3; 32],
    });
    let manifest = "identificativo = a\nnome = A\nversione = 1.0.0\neditore = B\n";
    nova_package::build(manifest, &mut files, &key()).ok()
}

fn read_package(data: &[u8]) {
    let mut data = data.to_vec();
    if let Some(target) = data.get_mut(nova_package::PREFIX..nova_package::PREFIX + 32) {
        target.copy_from_slice(&key().public().0);
    }
    if let Ok(package) = Package::parse(&sign_end(&data)) {
        let _ = package.content_length();
    }
}

fn index() -> Option<Vec<u8>> {
    let manifest_text = "identificativo = a\nnome = A\nversione = 1.0.0\neditore = B\n";
    let entry = Entry {
        manifest: Manifest::parse(manifest_text).ok()?,
        manifest_text: manifest_text.into(),
        key: key().public(),
        length: 1000,
        path: "a-1.0.0.nova".into(),
    };
    let mut index = Index {
        name: "Prova".into(),
        number: 7,
        expires: 2000,
        entries: vec![entry],
    };
    index.build(&key()).ok()
}

fn read_index(data: &[u8]) {
    const START: usize = nova_repository::MAGIC.len();
    let mut data = data.to_vec();
    if data.len() >= START + SIGNATURE {
        let signed = [&data[..START], &data[START + SIGNATURE..]].concat();
        data[START..START + SIGNATURE].copy_from_slice(&key().sign(&signed));
    }
    if let Ok(mut index) = Index::parse(&data, &key().public(), 0, 0) {
        let again = index.build(&key());
        let again = again.map(|data| Index::parse(&data, &key().public(), 0, 0));
        assert_eq!(again, Ok(Ok(index)));
    }
}

fn system_images() -> Vec<Vec<u8>> {
    let mut seeds = Vec::new();
    if let Ok(mut image) =
        nova_system_image::build([1, 2, 3], Processor::X86_64, [&[1; 100], &[2; 100]], &key())
    {
        // Solo l'intestazione.
        image.truncate(nova_system_image::PREFIX + 2 * 32 + SIGNATURE);
        seeds.push(image);
    }
    let announcement = Announcement {
        processor: Processor::Arm64,
        version: [1, 2, 3],
        expires: 5,
        length: 10,
    };
    seeds.push(announcement.build(&key()).into());
    seeds
}

fn system_image(data: &[u8]) {
    let data = sign_end(data);
    if let Ok(image) = Image::parse(&data, &key().public()) {
        let _ = (image.content_length(), image.matches(1, 0, &[0; 512]));
    }
    if let Some(data) = data.first_chunk() {
        let announcement = Announcement::parse(data, &key().public(), 0);
        if let Ok(announcement) = announcement {
            assert_eq!(announcement.build(&key()), *data);
        }
    }
}

fn slots() -> Vec<Vec<u8>> {
    use nova_partition::Guid;
    let id = Guid::new;
    let mut state = State::new([(id(1), id(2)), (id(3), id(4))], [1, 0, 0], id(5));
    let first = state.next_copy().1.to_vec();
    let _ = state.begin_update();
    let _ = state.finish_update([1, 1, 0]);
    vec![first, state.next_copy().1.to_vec()]
}

fn read_slots(data: &[u8]) {
    let mut sector = [0; SECTOR];
    let length = data.len().min(SECTOR);
    sector[..length].copy_from_slice(&data[..length]);
    // La somma di controllo sta negli ultimi byte.
    let sum = nova_partition::crc32(0, &sector[..SECTOR - 4]);
    sector[SECTOR - 4..].copy_from_slice(&sum.to_le_bytes());
    let state = State::read(|_, target| {
        *target = sector;
        Ok::<_, ()>(())
    });
    if let Ok(mut state) = state {
        let _ = state.next_copy();
        let chosen = state.choose();
        let _ = state.confirm(chosen);
        let _ = state.begin_update();
        let _ = state.finish_update([9, 9, 9]);
        let _ = state.switch();
        state.stop();
        let _ = state.next_copy();
    }
}

/// Programma minimo: una parte da eseguire e una da modificare.
fn program(kind: u16) -> Vec<u8> {
    let mut data = vec![0; 0x200];
    let mut put = |at: usize, bytes: &[u8]| data[at..at + bytes.len()].copy_from_slice(bytes);
    put(0, b"\x7fELF\x02\x01\x01");
    put(16, &kind.to_le_bytes());
    put(18, &62_u16.to_le_bytes());
    put(20, &1_u32.to_le_bytes());
    let base = if kind == 2 { 0x40_0000_u64 } else { 0 };
    put(24, &(base + 0x100).to_le_bytes());
    put(32, &64_u64.to_le_bytes());
    put(52, &64_u16.to_le_bytes());
    put(54, &56_u16.to_le_bytes());
    put(56, &2_u16.to_le_bytes());
    // Eseguibile, poi modificabile.
    for (index, flags, address, size) in [(0, 5_u32, 0, 0x180_u64), (1, 6, 0x1000, 0x2000)] {
        let at = 64 + 56 * index;
        put(at, &1_u32.to_le_bytes());
        put(at + 4, &flags.to_le_bytes());
        put(at + 16, &(base + address).to_le_bytes());
        put(at + 32, &size.min(0x180).to_le_bytes());
        put(at + 40, &size.to_le_bytes());
        put(at + 48, &0x1000_u64.to_le_bytes());
    }
    data
}

fn elf(data: &[u8]) {
    if let Ok(program) = Program::parse(data) {
        for segment in program.segments() {
            assert!(
                segment.data.len() as u64 <= segment.size,
                "parte troppo lunga"
            );
            assert!(
                segment.address + segment.size <= program.size,
                "parte fuori posto"
            );
        }
        for (position, _) in program.relocations() {
            assert!(
                position + 8 <= program.size,
                "correzione fuori dal programma"
            );
        }
    }
}

fn linux_program(data: &[u8]) {
    let limits = 0x1_0000..0x7fff_0000_0000;
    let head = &data[..data.len().min(Executable::HEAD)];
    if let Ok(program) = Executable::parse(head, data.len() as u64, limits, Machine::X86_64) {
        assert!(program.pages().is_some());
    }
}

/// Domanda per un nome, come la invia `getaddrinfo`.
const QUESTION: &[u8] = b"\x12\x34\x01\0\0\x01\0\0\0\0\0\0\x05prova\x04nova\0\0\x01\0\x01";

fn linux_data(data: &[u8]) {
    if let Some(question) = Question::read(data) {
        let address = [std::net::Ipv4Addr::LOCALHOST.into()];
        let _ = question.answer(Ok(&address));
    }
    if let Some(address) = linux::read_address(data) {
        let mut buffer = [0; linux::MAX_ADDRESS];
        let length = linux::write_address(address, address.is_ipv6(), &mut buffer);
        assert_eq!(linux::read_address(&buffer[..length]), Some(address));
    }
    let _ = linux::address_family(data);
}

fn texts() -> Vec<Vec<u8>> {
    let (salt, hash) = ("a5".repeat(16), "00".repeat(32));
    let password = format!("argon2id,8,1,{salt},{hash}");
    let mut texts = vec![
        format!(
            "nova-account 1 1003\nutente 1000 mario amministratore {password}\n\
             utente 1001 anna standard {password}\ngruppo 1002 casa 1000,1001\n"
        ),
        "nova-permessi 1\n1000 standard editor documenti consenti\n1000 ristretto a rete nega\n"
            .into(),
        "nova-firewall 1\nprivata 02:00:00:00:00:01\nblocca * ingresso privata udp ::/0 *\n\
         blocca standard/a uscita * tcp 192.0.2.0/24 80-443\n"
            .into(),
        Preferences::default().to_string(),
        "http://prova.nova:8080/cartella/uno".into(),
        "https://sotto.prova.it/pagina?a=1#b".into(),
        key().public().to_string(),
        "000000000000000000000000".into(),
        "12345678-9abc-def0-1234-56789abcdef0".into(),
    ];
    let vault = Vault::create(1000, &Key::default(), &mut |data| {
        data.fill(5);
        Ok(())
    });
    let vault = vault.and_then(|vault| {
        vault.write(&mut |data| {
            data.fill(6);
            Ok(())
        })
    });
    texts.extend(vault);
    let recovery = RecoveryKey::generate(&mut |data| {
        data.fill(7);
        Ok(())
    });
    texts.extend(recovery.map(|key| key.text().to_string()));
    texts.into_iter().map(String::into_bytes).collect()
}

fn read_texts(data: &[u8]) {
    if let Some(event) = audit::Event::decode(data) {
        let mut buffer = [0; audit::MAX_EVENT];
        assert!(event.encode(&mut buffer).is_some());
    }
    let Some(text) = text(data) else { return };
    if let Some(accounts) = Accounts::parse(text) {
        assert_eq!(Accounts::parse(&accounts.write()), Some(accounts));
    }
    if let Some(choices) = Choices::parse(text) {
        let text = choices.write();
        let again = Choices::parse(&text).map(|choices| choices.write());
        assert_eq!(again, Some(text));
    }
    if let Some(firewall) = Firewall::parse(text) {
        assert_eq!(Firewall::parse(&firewall.write()), Some(firewall));
    }
    if let Ok(preferences) = Preferences::parse(text) {
        assert_eq!(
            Preferences::parse(&preferences.to_string()),
            Ok(preferences)
        );
    }
    let _ = Preferences::default().changed(text);
    let _ = Vault::open(1000, &Key::default(), text);
    let _ = nova_repository_client::Address::parse(text);
    let _ = Origin::parse(text);
    let _ = RecoveryKey::parse(text);
    if let Some(key) = PublicKey::parse(text) {
        assert_eq!(PublicKey::parse(&key.to_string()), Some(key));
    }
    if let Some(copy) = CopyId::parse(text) {
        assert_eq!(CopyId::parse(&copy.to_string()), Some(copy));
    }
    let _ = nova_partition::Guid::parse(text);
}

fn sounds() -> Vec<Vec<u8>> {
    let mut wave =
        b"RIFF\x34\0\0\0WAVEfmt \x10\0\0\0\x01\0\x02\0\x80\xbb\0\0\0\xee\x02\0\x04\0\x10\0"
            .to_vec();
    wave.extend(b"data\x10\0\0\0");
    wave.extend([1; 16]);
    vec![
        wave,
        b"rete.persa = system/a.wav standard\n# commento\nrete.b = system/b.wav minimal\n".into(),
        Sounds::default().encode().into(),
        b"nova-suoni 1\nprofilo personalizzato\nvolume 50\nmuto no\nbase standard\nacceso a.b\nsostituito a.c\n".into(),
    ]
}

fn read_sounds(data: &[u8]) {
    let _ = Wave::parse(data);
    let Some(text) = text(data) else { return };
    let _ = Catalog::parse(text);
    if let Ok(preferences) = Sounds::parse(text) {
        assert_eq!(Sounds::parse(&preferences.encode()), Ok(preferences));
    }
}
