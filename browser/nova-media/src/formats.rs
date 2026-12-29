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
