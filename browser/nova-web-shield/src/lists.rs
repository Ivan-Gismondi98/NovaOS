//! I servizi più diffusi che una pagina chiama per conto di altri.
//!
//! L'elenco è scritto per NOVA OS, dai nomi che le aziende stesse documentano per chi installa i loro servizi: gli elenchi
//! pubblici hanno licenze che ne limitano l'uso. È breve, e non può essere completo.

use crate::Kind;
use crate::Kind::{Ads, Loaders, Social, Statistics};

pub(crate) struct Entry {
    /// Vale anche per le sue parti.
    pub(crate) name: &'static str,
    pub(crate) kind: Kind,
    /// Altri siti della stessa azienda, che senza non funzionerebbero.
    pub(crate) owners: &'static [&'static str],
}

const fn entry(name: &'static str, kind: Kind, owners: &'static [&'static str]) -> Entry {
    Entry { name, kind, owners }
}

const GOOGLE: &[&str] = &["google.com", "google.it", "youtube.com"];
const META: &[&str] = &[
    "facebook.com",
    "instagram.com",
    "messenger.com",
    "threads.net",
    "whatsapp.com",
];
const X: &[&str] = &["x.com", "twitter.com"];
const MICROSOFT: &[&str] = &[
    "microsoft.com",
    "bing.com",
    "live.com",
    "msn.com",
    "office.com",
];
const AMAZON: &[&str] = &["amazon.com", "amazon.it"];
const YANDEX: &[&str] = &["yandex.ru", "yandex.com"];
const TIKTOK: &[&str] = &["tiktok.com"];
const LINKEDIN: &[&str] = &["linkedin.com"];

pub(crate) const LIST: &[Entry] = &[
    // Pubblicità.
    entry("doubleclick.net", Ads, GOOGLE),
    entry("googlesyndication.com", Ads, GOOGLE),
    entry("googleadservices.com", Ads, GOOGLE),
    entry("googletagservices.com", Ads, GOOGLE),
    entry("adservice.google.com", Ads, GOOGLE),
    entry("2mdn.net", Ads, GOOGLE),
    entry("amazon-adsystem.com", Ads, AMAZON),
    entry("bat.bing.com", Ads, MICROSOFT),
    entry("adnxs.com", Ads, MICROSOFT),
    entry("ads-twitter.com", Ads, X),
    entry("ads.linkedin.com", Ads, LINKEDIN),
    entry("analytics.tiktok.com", Ads, TIKTOK),
    entry("adsrvr.org", Ads, &[]),
    entry("criteo.com", Ads, &[]),
    entry("criteo.net", Ads, &[]),
    entry("taboola.com", Ads, &[]),
    entry("outbrain.com", Ads, &[]),
    entry("outbrainimg.com", Ads, &[]),
    entry("rubiconproject.com", Ads, &[]),
    entry("pubmatic.com", Ads, &[]),
    entry("openx.net", Ads, &[]),
    entry("casalemedia.com", Ads, &[]),
    entry("indexww.com", Ads, &[]),
    entry("smartadserver.com", Ads, &[]),
    entry("teads.tv", Ads, &[]),
    entry("adform.net", Ads, &[]),
    entry("bidswitch.net", Ads, &[]),
    entry("lijit.com", Ads, &[]),
    entry("sharethrough.com", Ads, &[]),
    entry("3lift.com", Ads, &[]),
    entry("yieldmo.com", Ads, &[]),
    entry("media.net", Ads, &[]),
    entry("gumgum.com", Ads, &[]),
    entry("adroll.com", Ads, &[]),
    entry("rlcdn.com", Ads, &[]),
    entry("bluekai.com", Ads, &[]),
    entry("demdex.net", Ads, &["adobe.com"]),
    entry("everesttech.net", Ads, &["adobe.com"]),
    entry("mathtag.com", Ads, &[]),
    entry("turn.com", Ads, &[]),
    entry("id5-sync.com", Ads, &[]),
    entry("360yield.com", Ads, &[]),
    entry("seedtag.com", Ads, &[]),
    entry("4dex.io", Ads, &[]),
    entry("popads.net", Ads, &[]),
    entry("popcash.net", Ads, &[]),
    entry("propellerads.com", Ads, &[]),
    entry("exoclick.com", Ads, &[]),
    entry("revcontent.com", Ads, &[]),
    entry("mgid.com", Ads, &[]),
    // Statistiche.
    entry("google-analytics.com", Statistics, GOOGLE),
    entry("analytics.google.com", Statistics, GOOGLE),
    entry("clarity.ms", Statistics, MICROSOFT),
    entry("mc.yandex.ru", Statistics, YANDEX),
    entry("hotjar.com", Statistics, &[]),
    entry("hotjar.io", Statistics, &[]),
    entry("scorecardresearch.com", Statistics, &[]),
    entry("quantserve.com", Statistics, &[]),
    entry("quantcount.com", Statistics, &[]),
    entry("chartbeat.com", Statistics, &[]),
    entry("chartbeat.net", Statistics, &[]),
    entry("imrworldwide.com", Statistics, &[]),
    entry("mixpanel.com", Statistics, &[]),
    entry("mxpnl.com", Statistics, &["mixpanel.com"]),
    entry("amplitude.com", Statistics, &[]),
    entry("fullstory.com", Statistics, &[]),
    entry("mouseflow.com", Statistics, &[]),
    entry("crazyegg.com", Statistics, &[]),
    entry("luckyorange.com", Statistics, &[]),
    entry("inspectlet.com", Statistics, &[]),
    entry("smartlook.com", Statistics, &[]),
    entry("contentsquare.net", Statistics, &["contentsquare.com"]),
    entry("omtrdc.net", Statistics, &["adobe.com"]),
    entry("2o7.net", Statistics, &["adobe.com"]),
    entry("statcounter.com", Statistics, &[]),
    entry("histats.com", Statistics, &[]),
    entry("shinystat.com", Statistics, &[]),
    entry("webtrekk.net", Statistics, &[]),
    entry("piano.io", Statistics, &[]),
    entry("permutive.com", Statistics, &[]),
    entry("krxd.net", Statistics, &["salesforce.com"]),
    entry("parsely.com", Statistics, &[]),
    // Un sito inventato, per le prove: `.prova` non esiste su Internet.
    entry("tracce.prova", Statistics, &[]),
    // Social network, dentro alle pagine degli altri.
    entry("facebook.net", Social, META),
    entry("facebook.com", Social, META),
    entry("platform.twitter.com", Social, X),
    entry("syndication.twitter.com", Social, X),
    entry("platform.linkedin.com", Social, LINKEDIN),
    entry(
        "assets.pinterest.com",
        Social,
        &["pinterest.com", "pinterest.it"],
    ),
    entry("addthis.com", Social, &[]),
    entry("addtoany.com", Social, &[]),
    entry("sharethis.com", Social, &[]),
    entry("disqus.com", Social, &[]),
    // Programmi di altri.
    entry("googletagmanager.com", Loaders, GOOGLE),
    entry("tiqcdn.com", Loaders, &["tealium.com"]),
    entry("adobedtm.com", Loaders, &["adobe.com"]),
    entry("ensighten.com", Loaders, &[]),
    entry("commander1.com", Loaders, &[]),
    entry("segment.com", Loaders, &[]),
    entry("segment.io", Loaders, &["segment.com"]),
];

/// La voce più precisa per questo server.
pub(crate) fn find(host: &str) -> Option<&'static Entry> {
    let found = LIST
        .iter()
        .filter(|entry| crate::is_within(host, entry.name));
    found.max_by_key(|entry| entry.name.len())
}
