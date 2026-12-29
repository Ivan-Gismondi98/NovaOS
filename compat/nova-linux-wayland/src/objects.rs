//! Oggetti che il programma conosce, e ciò che può chiedere a ognuno.

use alloc::rc::Rc;

use crate::clipboard::Copied;
use crate::drag::Offered;
use crate::surface::{Buffer, Pool, Positioner, Region};

/// `wl_display`, che esiste dall'inizio.
pub(crate) const DISPLAY: u32 = 1;
/// Da qui in poi i numeri li sceglie il servizio.
pub(crate) const LAST: u32 = 0xfeff_ffff;
/// Oggetti di un programma, al massimo.
pub(crate) const MAX_OBJECTS: usize = 1 << 16;

pub(crate) enum Object<F> {
    Display,
    Registry,
    Compositor,
    Subcompositor,
    SharedMemory,
    Pool(Rc<Pool<F>>),
    Buffer(Rc<Buffer<F>>),
    Region(Region),
    /// I dati sono in `Server::surfaces`, con lo stesso numero.
    Surface,
    /// Numero della superficie.
    Part(u32),
    Seat,
    Pointer,
    Keyboard,
    Touch,
    Output,
    WindowBase,
    Positioner(Positioner),
    /// `xdg_surface`, con il numero della superficie. Come i due successivi.
    WindowSurface(u32),
    Window(u32),
    Popup(u32),
    DecorationManager,
    /// Con il numero dell'`xdg_toplevel`.
    Decoration(u32),
    /// Lo stesso accordo sulla cornice, nella forma usata da GTK.
    FrameManager,
    Frame,
    ShapeManager,
    Shape,
    /// Appunti e trascinamenti. I secondi non escono dal programma.
    DataManager,
    DataSource(Copied),
    DataDevice,
    /// Gli appunti, offerti al programma.
    DataOffer,
    /// Gli appunti per chi non ha finestre, o li usa a parte. Le sorgenti sono le stesse, con altri numeri di richiesta.
    ControlManager,
    ControlSource(Copied),
    ControlDevice,
    ControlOffer,
    /// Dati trascinati sopra una superficie.
    DragOffer(Offered),
}

/// Ciò che il programma può creare dal registro: nome, versione e oggetto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Global {
    Compositor,
    Subcompositor,
    SharedMemory,
    Seat,
    Output,
    WindowBase,
    DecorationManager,
    FrameManager,
    ShapeManager,
    DataManager,
    ControlManager,
}

impl Global {
    pub(crate) const ALL: [Self; 11] = [
        Self::Compositor,
        Self::Subcompositor,
        Self::SharedMemory,
        Self::Seat,
        Self::Output,
        Self::WindowBase,
        Self::DecorationManager,
        Self::FrameManager,
        Self::ShapeManager,
        Self::DataManager,
        Self::ControlManager,
    ];

    pub(crate) fn interface(self) -> (&'static str, u32) {
        match self {
            Self::Compositor => ("wl_compositor", 5),
            Self::Subcompositor => ("wl_subcompositor", 1),
            Self::SharedMemory => ("wl_shm", 1),
            Self::Seat => ("wl_seat", 5),
            Self::Output => ("wl_output", 3),
            Self::WindowBase => ("xdg_wm_base", 3),
            Self::DecorationManager => ("zxdg_decoration_manager_v1", 1),
            Self::FrameManager => ("org_kde_kwin_server_decoration_manager", 1),
            Self::ShapeManager => ("wp_cursor_shape_manager_v1", 1),
            Self::DataManager => ("wl_data_device_manager", 3),
            Self::ControlManager => ("ext_data_control_manager_v1", 1),
        }
    }

    pub(crate) fn object<F>(self) -> Object<F> {
        match self {
            Self::Compositor => Object::Compositor,
            Self::Subcompositor => Object::Subcompositor,
            Self::SharedMemory => Object::SharedMemory,
            Self::Seat => Object::Seat,
            Self::Output => Object::Output,
            Self::WindowBase => Object::WindowBase,
            Self::DecorationManager => Object::DecorationManager,
            Self::FrameManager => Object::FrameManager,
            Self::ShapeManager => Object::ShapeManager,
            Self::DataManager => Object::DataManager,
            Self::ControlManager => Object::ControlManager,
        }
    }
}
