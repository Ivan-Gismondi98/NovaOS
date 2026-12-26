use nova_display_protocol::{
    Area, Configuration, Damage, EventKind, Image, Images, Layout, PIXEL_LENGTH, Panel, Request,
    Scale, Size, Title, WindowId,
};
use nova_rt::Rights;
use nova_rt::memory::{Mapping, SharedMemory};

use crate::{Display, Error};

/// Finestra di un programma, con la memoria in cui la disegna.
///
/// Ogni evento va passato a [`Self::handle`]. Quando [`Self::drawable`] indica un'immagine la si può
/// scrivere con [`Self::write`] e mostrare con [`Self::present`].
#[derive(Debug)]
pub struct Window {
    id: WindowId,
    /// Ciò che serve per aprirla di nuovo.
    size: Size,
    minimum: Size,
    title: Title,
    /// Superficie della scrivania, invece di una finestra.
    panel: Option<Panel>,
    /// Assente finché il servizio non indica le dimensioni.
    canvas: Option<Canvas>,
}

#[derive(Debug)]
struct Canvas {
    configuration: Configuration,
    layout: Layout,
    memory: Mapping,
    images: Images,
}

impl Window {
    /// Chiede una finestra. `id` non va mai riusato.
    pub fn open(
        display: &Display,
        id: WindowId,
        size: Size,
        minimum: Size,
        title: &str,
    ) -> Result<Self, Error> {
        let mut window = Self {
            id,
            size,
            minimum,
            title: Title::new(title),
            panel: None,
            canvas: None,
        };
        window.reopen(display)?;
        Ok(window)
    }

    /// Chiede una superficie della scrivania, che può essere trasparente. `size` comprende il bordo.
    pub fn open_panel(
        display: &Display,
        id: WindowId,
        panel: Panel,
        size: Size,
    ) -> Result<Self, Error> {
        let mut window = Self {
            id,
            size,
            minimum: size,
            title: Title::new(""),
            panel: Some(panel),
            canvas: None,
        };
        window.reopen(display)?;
        Ok(window)
    }

    /// Chiede altre dimensioni, che il servizio può non accettare.
    pub fn resize(&mut self, display: &Display, size: Size) -> Result<(), Error> {
        self.size = size;
        display.send(&Request::Resize(self.id, size), None)
    }

    /// Apre di nuovo la finestra su un altro canale, dopo che il servizio si è interrotto. Mantiene titolo e
    /// dimensioni; la posizione la sceglie il servizio, e tutto il contenuto è da ridisegnare.
    pub fn reopen(&mut self, display: &Display) -> Result<(), Error> {
        self.canvas = None;
        let request = match self.panel {
            Some(panel) => Request::OpenPanel {
                window: self.id,
                panel,
                size: self.size,
            },
            None => Request::Open {
                window: self.id,
                size: self.size,
                minimum: self.minimum,
                title: self.title,
            },
        };
        display.send(&request, None)
    }

    pub fn set_title(&mut self, display: &Display, title: &str) -> Result<(), Error> {
        self.title = Title::new(title);
        display.send(&Request::SetTitle(self.id, self.title), None)
    }

    #[must_use]
    pub fn id(&self) -> WindowId {
        self.id
    }

    /// Aggiorna la memoria dopo un evento di questa finestra. Dopo [`EventKind::Configured`] tutto il
    /// contenuto è da ridisegnare.
    pub fn handle(&mut self, display: &Display, event: EventKind) -> Result<(), Error> {
        match event {
            EventKind::Configured(configuration) => self.configure(display, configuration),
            EventKind::Released {
                image,
                configuration,
            } => {
                if let Some(canvas) = &mut self.canvas
                    && canvas.configuration.number == configuration
                {
                    canvas.images.release(image);
                }
                Ok(())
            }
            EventKind::Ping => display.send(&Request::Pong, None),
            _ => Ok(()),
        }
    }

    fn configure(&mut self, display: &Display, configuration: Configuration) -> Result<(), Error> {
        self.size = configuration.size;
        let size = configuration.size.scaled(configuration.scale);
        let layout = Layout::new(size.ok_or(Error::Closed)?);
        // La memoria precedente non serve più: liberarla prima ne riduce il massimo.
        self.canvas = None;
        let shared = SharedMemory::new(layout.length()).map_err(|_| Error::Memory)?;
        let memory = shared.map(true).map_err(|_| Error::Memory)?;
        // Il servizio non ha motivo di scriverci.
        let handle = shared.0.duplicate(Rights::READ | Rights::TRANSFER);
        let handle = handle.map_err(|_| Error::Memory)?;
        display.send(
            &Request::Attach(self.id, configuration.number),
            Some(handle),
        )?;
        self.canvas = Some(Canvas {
            configuration,
            layout,
            memory,
            images: Images::default(),
        });
        Ok(())
    }

    /// Dimensioni in pixel e ingrandimento.
    #[must_use]
    pub fn size(&self) -> Option<(Size, Scale)> {
        let canvas = self.canvas.as_ref()?;
        Some((canvas.layout.size(), canvas.configuration.scale))
    }

    /// Un'immagine che il servizio non sta usando. Contiene ciò che vi era stato disegnato l'ultima volta.
    #[must_use]
    pub fn drawable(&self) -> Option<Image> {
        self.canvas.as_ref()?.images.drawable()
    }

    /// Scrive pixel consecutivi di una riga: rosso, verde, blu e opacità, premoltiplicati.
    ///
    /// # Panics
    ///
    /// Se escono dalla riga o dall'immagine, oppure se la finestra non ha ancora dimensioni.
    pub fn write(&self, image: Image, x: u32, y: u32, pixels: &[u8]) {
        let canvas = self.canvas.as_ref();
        let Some(Canvas { layout, memory, .. }) = canvas else {
            panic!("finestra senza dimensioni");
        };
        let start = x as usize * PIXEL_LENGTH;
        assert!(
            start + pixels.len() <= layout.stride() && y < layout.size().height(),
            "pixel fuori dalla finestra"
        );
        let offset = layout.offset(image) + y as usize * layout.stride() + start;
        memory.write(offset, pixels);
    }

    /// Mostra un'immagine, che poi non va modificata finché il servizio non la restituisce. `areas` sono le
    /// zone diverse dall'ultima presentata.
    pub fn present(
        &mut self,
        display: &Display,
        image: Image,
        areas: &[Area],
    ) -> Result<(), Error> {
        let Some(canvas) = &mut self.canvas else {
            return Ok(());
        };
        let damage = Damage::new(areas, canvas.layout.size());
        // Il servizio chiuderebbe il canale: è un errore di chi chiama.
        assert!(
            canvas.images.present(image).is_ok(),
            "immagine già presentata"
        );
        display.send(&Request::Present(self.id, image, damage), None)
    }

    /// Chiude la finestra. Quelle non chiuse spariscono con il canale.
    pub fn close(self, display: &Display) -> Result<(), Error> {
        display.send(&Request::Close(self.id), None)
    }
}
