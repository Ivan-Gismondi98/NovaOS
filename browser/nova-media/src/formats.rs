//! Che cosa si può riprodurre.

/// Risposta a `canPlayType`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Support {
    No,
    /// Il contenitore si legge, ma il tipo non dice che cosa contiene.
    Maybe,
    Yes,
}

const VIDEO: [&str; 2] = ["vp9", "vp09"];

fn is_known(codec: &str, sound: &[&str]) -> bool {
    let codec = codec.trim().to_ascii_lowercase();
    // `vp09.00.50.08`: il nome finisce al primo punto. I profili sopra lo 0 sono rari, e si leggono lo stesso.
    let name = codec.split('.').next().unwrap_or_default();
    VIDEO.contains(&name) || sound.contains(&codec.as_str())
}

/// Dice se un tipo come `video/webm; codecs="vp9, opus"` si può riprodurre.
#[must_use]
pub fn support(kind: &str) -> Support {
    let (container, parameters) = kind.split_once(';').unwrap_or((kind, ""));
    // I contenuti possibili, e se basta il nome del contenitore.
    let (sound, is_plain): (&[&str], _) = match container.trim().to_ascii_lowercase().as_str() {
        "video/webm" | "audio/webm" | "video/x-matroska" => (&["opus", "vorbis"], true),
        "audio/ogg" | "application/ogg" => (&["opus", "vorbis", "flac"], true),
        "audio/mpeg" | "audio/mp3" => (&["mp3"], true),
        "audio/flac" | "audio/x-flac" => (&["flac"], true),
        "audio/wav" | "audio/x-wav" | "audio/wave" | "audio/vnd.wave" => (&["1"], true),
        // Quasi tutti contengono H.264 e AAC: senza il contenuto scritto, la risposta giusta è no.
        "video/mp4" | "audio/mp4" => (&["opus", "flac", "mp3", "mp4a.6b", "mp4a.69"], false),
        _ => return Support::No,
    };
    let codecs = parameters.split(';').find_map(|part| {
        let (name, value) = part.split_once('=')?;
        name.trim()
            .eq_ignore_ascii_case("codecs")
            .then(|| value.trim().trim_matches('"'))
    });
    match codecs {
        Some(codecs) if codecs.split(',').all(|codec| is_known(codec, sound)) => Support::Yes,
        None if is_plain => Support::Maybe,
        _ => Support::No,
    }
}

/// Che cosa conterrà un film consegnato dalla pagina.
pub(crate) struct Contents {
    pub(crate) has_video: bool,
    pub(crate) has_sound: bool,
    pub(crate) is_mp4: bool,
}

/// Assente se non si può riprodurre.
///
/// Qui il sito sceglie tra molte versioni secondo la risposta: si accetta solo ciò che si riproduce davvero.
pub(crate) fn source_contents(kind: &str) -> Option<Contents> {
    let mut parts = kind.split(';').map(str::trim);
    let container = parts.next()?.to_ascii_lowercase();
    let (is_video, is_mp4) = match container.as_str() {
        "video/webm" => (true, false),
        "audio/webm" => (false, false),
        "video/mp4" => (true, true),
        "audio/mp4" => (false, true),
        _ => return None,
    };
    let mut contents = None;
    // Larghezza, altezza e immagini al secondo.
    let mut sizes = [None; 3];
    for part in parts {
        let (name, value) = part.split_once('=')?;
        let value = value.trim().trim_matches('"').to_ascii_lowercase();
        // Un numero scritto male non è un limite rispettato.
        let is_within = |limit: f64| value.parse::<f64>().is_ok_and(|value| value <= limit);
        let mut is_size = |place: usize, limit| {
            sizes[place] = value.parse::<f64>().ok();
            is_within(limit)
        };
        let is_good = match name.trim().to_ascii_lowercase().as_str() {
            "codecs" => {
                let mut found = (false, false);
                for codec in value.split(',').map(str::trim) {
                    match codec {
                        "opus" => found.1 = true,
                        "vorbis" if !is_mp4 => found.1 = true,
                        "vp9" | "vp9.0" if !is_mp4 => found.0 = true,
                        // Il primo numero è il profilo: quelli sopra lo zero hanno più colori di quanti se ne mostrano.
                        _ if codec.starts_with("vp09.00.") => found.0 = true,
                        _ => return None,
                    }
                }
                contents = Some(found);
                true
            }
            "width" => is_size(0, 1920.0),
            "height" => is_size(1, 1088.0),
            "framerate" => is_size(2, 60.0),
            "channels" => is_within(8.0),
            "eotf" => value == "bt709",
            _ => true,
        };
        if !is_good {
            return None;
        }
    }
    // Le immagini si decodificano senza la scheda grafica: a 60 al secondo si arriva a 1280x720.
    if let [Some(width), Some(height), Some(rate)] = sizes
        && width * height * rate > 1920.0 * 1088.0 * 30.0
    {
        return None;
    }
    // Quasi tutti i film in MP4 contengono H.264: vale solo chi dice che cosa contiene.
    let assumed = (!is_mp4).then_some((is_video, true));
    let (has_video, has_sound) = contents.or(assumed)?;
    (is_video || !has_video).then_some(Contents {
        has_video,
        has_sound,
        is_mp4,
    })
}

/// Dice se la pagina può consegnare un film di questo tipo, un tratto alla volta.
#[must_use]
pub fn source_support(kind: &str) -> bool {
    source_contents(kind).is_some()
}
