use alloc::sync::Arc;
use alloc::vec::Vec;

use nova_display_protocol::{
    Area, Configuration, Cursor, Damage, Image, Images, Layout, Panel, Place, Previews, Scale,
    Size, Title,
};

use crate::geometry::{sides, size};
use crate::{Bounds, DrawnTitle, MemoryId, Style, WindowKey};

/// Zone cambiate conservate per una finestra; oltre si ridisegna tutta.
const MAX_CHANGES: usize = 32;

/// Immagine visibile di una finestra.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Content {
    pub memory: MemoryId,
    pub image: Image,
    pub layout: Layout,
    /// Dimensioni in punti per cui è stata disegnata.
    pub size: Size,
    pub scale: Scale,
}

/// Parte dello spazio libero che una finestra occupa.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Fill {
    #[default]
    Whole,
    LeftHalf,
    RightHalf,
    /// Tutto lo schermo, anche dove stanno barra e dock.
    Screen,
}

/// Ultima memoria consegnata.
#[derive(Debug)]
struct Attached {
    configuration: u32,
    memory: MemoryId,
    layout: Layout,
    size: Size,
    scale: Scale,
    images: Images,
    /// Presentata e non ancora disegnata.
    pending: Option<Image>,
}

/// Finestra, come la vede chi la disegna.
#[derive(Debug)]
pub struct Window {
    pub(crate) key: WindowKey,
    /// Non si ripete, nemmeno tra programmi diversi.
    pub(crate) number: u64,
    /// Superficie della scrivania, con le dimensioni che ha chiesto.
    pub(crate) panel: Option<(Panel, Size)>,
    /// Desktop virtuale. Per una superficie della scrivania non conta.
    pub(crate) desktop: u8,
    /// Ridotta a icona: resta aperta, ma non si vede.
    pub(crate) is_minimized: bool,
    pub(crate) title: Title,
    /// Disegnato dalla scrivania, per questo titolo.
    pub(crate) drawn_title: Option<Arc<DrawnTitle>>,
    pub(crate) minimum: Size,
    pub(crate) cursor: Cursor,
    /// Contenuto che si vuole ottenere, senza barra del titolo.
    pub(crate) target: Bounds,
    /// Lati che restano fermi mentre il programma si adegua alle nuove dimensioni.
    pub(crate) holds_right: bool,
    /// Aperta quando non c'era uno schermo: il suo posto va ancora scelto.
    pub(crate) needs_place: bool,
    /// Aperta prima della scrivania e mai spostata: il suo posto si sceglie di nuovo quando la scrivania arriva.
    pub(crate) precedes_desktop: bool,
    pub(crate) holds_bottom: bool,
    /// Posizione da riprendere quando non è più ingrandita o affiancata.
    pub(crate) restored: Option<Bounds>,
    /// Vale se c'è una posizione da riprendere.
    pub(crate) fill: Fill,
    /// Parte che occupava prima di passare a schermo intero.
    pub(crate) previous: Option<Fill>,
    /// A schermo intero la barra del titolo si vede solo quando l'utente la richiama, e sta sopra al contenuto: a
    /// questa distanza dal bordo, sotto alla barra della scrivania.
    pub(crate) title_drop: Option<i32>,
    /// Ultima configurazione inviata.
    sent: Option<Configuration>,
    /// Il programma deve ancora consegnare la memoria per `sent`.
    is_waiting: bool,
    attached: Option<Attached>,
    content: Option<Content>,
    changes: Vec<Area>,
    pub(crate) awaits_shown: bool,
    /// Anteprime da mostrare in una superficie della scrivania.
    pub(crate) previews: Previews,
    /// La scrivania vuole darle la tastiera appena si vede.
    pub(crate) awaits_keyboard: bool,
}

/// Il programma non ha rispettato il protocollo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Misuse;

/// Immagine che il programma può riprendere.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Released {
    pub(crate) image: Image,
    pub(crate) configuration: u32,
}

impl Window {
    pub(crate) fn new(
        key: WindowKey,
        number: u64,
        title: Title,
        minimum: Size,
        target: Bounds,
    ) -> Self {
        Self {
            key,
            number,
            panel: None,
            desktop: 0,
            is_minimized: false,
            title,
            drawn_title: None,
            minimum,
            cursor: Cursor::default(),
            target,
            holds_right: false,
            needs_place: false,
            precedes_desktop: false,
            holds_bottom: false,
            restored: None,
            fill: Fill::Whole,
            previous: None,
            title_drop: None,
            sent: None,
            is_waiting: false,
            attached: None,
            content: None,
            changes: Vec::new(),
            awaits_shown: false,
            previews: Previews::default(),
            awaits_keyboard: false,
        }
    }

    pub fn key(&self) -> WindowKey {
        self.key
    }

    /// Superficie della scrivania, come l'ha chiesta il programma.
    pub fn panel(&self) -> Option<Panel> {
        self.panel.map(|(panel, _)| panel)
    }

    /// Superficie della scrivania: niente barra del titolo, cornice né angoli, e può essere trasparente.
    pub fn is_panel(&self) -> bool {
        self.panel.is_some()
    }

    /// Parte di una superficie che riceve i clic.
    pub(crate) fn useful_bounds(&self) -> Bounds {
        let border = self.panel.map_or(0, |(panel, _)| i32::from(panel.border));
        self.content_bounds().grown(-border)
    }

    pub fn title(&self) -> &str {
        self.title.as_str()
    }

    /// Il titolo come lo ha disegnato la scrivania, se lo ha fatto.
    pub fn drawn_title(&self) -> Option<&Arc<DrawnTitle>> {
        self.drawn_title.as_ref()
    }

    /// Ingrandimento dell'ultima configurazione.
    pub(crate) fn scale(&self) -> Scale {
        self.sent.map_or(Scale::NORMAL, |sent| sent.scale)
    }

    /// Occupa tutto lo spazio libero, o tutto lo schermo.
    pub fn is_maximized(&self) -> bool {
        matches!(self.fill(), Some(Fill::Whole | Fill::Screen))
    }

    /// Occupa anche il posto di barra e dock.
    pub fn is_full_screen(&self) -> bool {
        self.fill() == Some(Fill::Screen)
    }

    /// Barra del titolo: sopra al contenuto, o davanti ai suoi primi punti se la finestra è a schermo intero. È alta zero
    /// se non c'è o non si vede.
    #[must_use]
    pub fn title_bounds(&self, style: Style) -> Bounds {
        let content = self.content_bounds();
        let (y, height) = match (self.is_panel(), self.is_full_screen(), self.title_drop) {
            (true, ..) | (_, true, None) => (content.y, 0),
            (_, true, Some(drop)) => (content.y + drop, style.title_height),
            (_, false, _) => (content.y - style.title_height, style.title_height),
        };
        Bounds {
            y,
            height,
            ..content
        }
    }

    /// Ridotta a icona dall'utente.
    pub fn is_minimized(&self) -> bool {
        self.is_minimized
    }

    /// Parte dello spazio libero che occupa, se è ingrandita o affiancata.
    pub fn fill(&self) -> Option<Fill> {
        self.restored.map(|_| self.fill)
    }

    /// `None` finché il programma non ha presentato la prima immagine: la finestra non è visibile.
    pub fn content(&self) -> Option<Content> {
        self.content
    }

    /// Contenuto, con le dimensioni dell'immagine visibile: mentre si ridimensiona possono essere
    /// diverse da quelle richieste.
    pub fn content_bounds(&self) -> Bounds {
        let (width, height) = self
            .content
            .map_or((self.target.width, self.target.height), |content| {
                sides(content.size)
            });
        let mut bounds = Bounds::new(self.target.x, self.target.y, width, height);
        if let Some((panel, _)) = self.panel {
            // Mentre cambia dimensioni resta attaccata al suo lato.
            if matches!(panel.place, Place::Bottom | Place::PreviewsAbove { .. }) {
                bounds.x += (self.target.width - width) / 2;
            }
            if matches!(
                panel.place,
                Place::Bottom | Place::MenuAbove { .. } | Place::PreviewsAbove { .. }
            ) {
                bounds.y = self.target.bottom() - height;
            }
            return bounds;
        }
        if self.holds_right {
            bounds.x = self.target.right() - width;
        }
        if self.holds_bottom {
            bounds.y = self.target.bottom() - height;
        }
        bounds
    }

    /// Contenuto richiesto quando la finestra non è ingrandita né affiancata.
    pub fn normal_bounds(&self) -> Bounds {
        self.restored.unwrap_or(self.target)
    }

    /// Finestra intera, con la barra del titolo.
    pub fn bounds(&self, style: Style) -> Bounds {
        let content = self.content_bounds();
        let top = self.title_bounds(style).y.min(content.y);
        Bounds::new(content.x, top, content.width, content.bottom() - top)
    }

    /// Configurazione da inviare, se quella attuale non basta più e il programma ha già risposto alla
    /// precedente.
    pub(crate) fn configure(&mut self, scale: Scale) -> Option<Configuration> {
        let size = size(self.target.width, self.target.height);
        // Con l'ingrandimento l'immagine può diventare troppo grande: si preferisce mostrarla sfocata.
        let scale = if size.scaled(scale).is_some() {
            scale
        } else {
            Scale::NORMAL
        };
        let is_current = self
            .sent
            .is_some_and(|sent| sent.size == size && sent.scale == scale);
        if self.is_waiting || is_current {
            return None;
        }
        let configuration = Configuration {
            number: self.sent.map_or(1, |sent| sent.number.wrapping_add(1)),
            size,
            scale,
        };
        self.sent = Some(configuration);
        self.is_waiting = true;
        Some(configuration)
    }

    /// La memoria per la configurazione `number`, lunga `length` byte.
    pub(crate) fn attach(
        &mut self,
        number: u32,
        memory: MemoryId,
        length: usize,
    ) -> Result<(), Misuse> {
        let sent = self
            .sent
            .filter(|sent| self.is_waiting && sent.number == number);
        let sent = sent.ok_or(Misuse)?;
        let layout = Layout::new(sent.size.scaled(sent.scale).ok_or(Misuse)?);
        if length < layout.length() {
            return Err(Misuse);
        }
        self.is_waiting = false;
        self.changes.clear();
        self.attached = Some(Attached {
            configuration: number,
            memory,
            layout,
            size: sent.size,
            scale: sent.scale,
            images: Images::default(),
            pending: None,
        });
        Ok(())
    }

    /// Restituisce l'immagine sostituita prima di essere stata disegnata.
    pub(crate) fn present(
        &mut self,
        image: Image,
        damage: &Damage,
    ) -> Result<Option<Released>, Misuse> {
        let attached = self.attached.as_mut().ok_or(Misuse)?;
        attached.images.present(image).map_err(|_| Misuse)?;
        let size = attached.layout.size();
        self.changes
            .extend(damage.areas().filter_map(|area| area.within(size)));
        if self.changes.len() > MAX_CHANGES {
            self.changes.clear();
            self.changes.push(Area::whole(size));
        }
        let replaced = attached.pending.replace(image);
        if let Some(replaced) = replaced {
            attached.images.release(replaced);
        }
        Ok(replaced.map(|image| Released {
            image,
            configuration: attached.configuration,
        }))
    }

    /// Rende visibile l'ultima immagine presentata. Restituisce le zone cambiate e l'immagine che il
    /// programma può riprendere.
    pub(crate) fn compose(&mut self) -> Option<(Vec<Area>, Option<Released>)> {
        let attached = self.attached.as_mut()?;
        let image = attached.pending.take()?;
        let previous = self
            .content
            .filter(|content| content.memory == attached.memory);
        if let Some(previous) = previous {
            attached.images.release(previous.image);
        }
        self.content = Some(Content {
            memory: attached.memory,
            image,
            layout: attached.layout,
            size: attached.size,
            scale: attached.scale,
        });
        self.awaits_shown = true;
        let mut changes = core::mem::take(&mut self.changes);
        if previous.is_none() {
            changes = alloc::vec![Area::whole(attached.layout.size())];
        }
        let released = previous.map(|content| Released {
            image: content.image,
            configuration: attached.configuration,
        });
        Some((changes, released))
    }

    pub(crate) fn uses(&self, memory: MemoryId) -> bool {
        self.content.is_some_and(|content| content.memory == memory)
            || self
                .attached
                .as_ref()
                .is_some_and(|attached| attached.memory == memory)
    }
}
