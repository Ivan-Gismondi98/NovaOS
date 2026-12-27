//! Configurazione: una voce per riga, `chiave = valore`. Le righe vuote e quelle che iniziano con `#` non
//! contano.
//!
//! ```text
//! kernel = /nova/kernel.elf
//! parametri = volume=…
//! schermo = 1280x800
//! posizione = fissa
//! modulo = sistema /nova/sistema.elf
//! ```

use nova_boot_protocol::{MAX_COMMAND_LINE, MAX_MODULE_NAME, MAX_MODULES};

/// Riga, a partire da uno, che non si può usare.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ConfigError(pub usize);

/// Configurazione controllata. I percorsi partono dall'inizio del volume.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Config<'a> {
    pub kernel: &'a str,
    pub command_line: &'a str,
    /// Larghezza e altezza da chiedere allo schermo. Senza, resta la scelta del firmware.
    pub screen: Option<(usize, usize)>,
    /// Kernel sempre allo stesso indirizzo, per il debugger.
    pub is_fixed: bool,
    modules: [(&'a str, &'a str); MAX_MODULES],
    count: usize,
}

impl<'a> Config<'a> {
    pub fn parse(text: &'a str) -> Result<Self, ConfigError> {
        let mut config = Self {
            kernel: "",
            command_line: "",
            screen: None,
            is_fixed: false,
            modules: [("", ""); MAX_MODULES],
            count: 0,
        };
        let mut lines = 0;
        for (index, line) in text.lines().enumerate() {
            lines = index + 1;
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            config.add(line).ok_or(ConfigError(lines))?;
        }
        if config.kernel.is_empty() {
            return Err(ConfigError(lines + 1));
        }
        Ok(config)
    }

    fn add(&mut self, line: &'a str) -> Option<()> {
        let is_text = |text: &str| text.bytes().all(|byte| matches!(byte, b' '..=b'~'));
        let (key, value) = line.split_once('=')?;
        let value = value.trim();
        match key.trim() {
            "kernel" if self.kernel.is_empty() => self.kernel = path(value)?,
            "parametri" if self.command_line.is_empty() => {
                let is_good = is_text(value) && value.len() <= MAX_COMMAND_LINE;
                self.command_line = is_good.then_some(value)?;
            }
            "schermo" if self.screen.is_none() => {
                let (width, height) = value.split_once('x')?;
                self.screen = Some((width.parse().ok()?, height.parse().ok()?));
            }
            "posizione" if value == "fissa" => self.is_fixed = true,
            "modulo" => {
                let (name, file) = value.split_once(' ')?;
                let is_good = is_text(name) && name.len() <= MAX_MODULE_NAME;
                let file = path(file.trim_start())?;
                *self.modules.get_mut(self.count)? = is_good.then_some((name, file))?;
                self.count += 1;
            }
            _ => return None,
        }
        Some(())
    }

    /// Nome e percorso dei moduli.
    pub fn modules(&self) -> impl Iterator<Item = (&'a str, &'a str)> {
        self.modules[..self.count].iter().copied()
    }
}

/// Percorso assoluto, con i soli caratteri che non hanno significati particolari per il firmware.
fn path(text: &str) -> Option<&str> {
    let is_allowed = |byte: u8| byte.is_ascii_alphanumeric() || b"/-_.".contains(&byte);
    let is_good = text.starts_with('/') && text.len() > 1 && text.bytes().all(is_allowed);
    is_good.then_some(text)
}
