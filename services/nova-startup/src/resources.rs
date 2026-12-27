//! Risorse ricevute dal kernel.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::{Cell, Ref, RefCell};
use core::time::Duration;

use nova_partition::Guid;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle, wait};
use nova_rt::process::Program;
use nova_rt::{CallError, Rights};
use nova_supervision::system::{
    BOOT_PARTITION, DEVICE, MACHINE, MAX_OPTIONS, OPTIONS, PROGRAM, PROTOCOL, START,
};

use crate::Error;

/// Dispositivo del computer.
pub struct Owned {
    pub device: Device,
    /// Collegato a computer acceso.
    pub is_late: bool,
}

pub struct Resources {
    /// Il kernel lo tiene aperto se possono arrivare altri dispositivi.
    kernel: Channel,
    is_open: Cell<bool>,
    programs: BTreeMap<String, Program>,
    devices: RefCell<Vec<Owned>>,
    /// Volume da cui leggere i programmi. Lo sceglie la configurazione di avvio: un altro disco
    /// collegato al computer non può sostituirlo.
    pub volume: Option<Guid>,
    /// Partizione da cui viene il kernel.
    pub boot: Option<Guid>,
    /// Permette di sapere quante risorse del computer sono in uso.
    pub machine: Option<Handle>,
    pub pages: u64,
}

impl Resources {
    pub fn receive(kernel: Channel) -> Result<Self, Error> {
        let mut resources = Self {
            kernel,
            is_open: Cell::new(false),
            programs: BTreeMap::new(),
            devices: RefCell::default(),
            volume: None,
            boot: None,
            machine: None,
            pages: 0,
        };
        let mut buffer = [0; MAX_OPTIONS];
        loop {
            let received = resources.kernel.receive(&mut buffer, None)?;
            let data = &buffer[..received.length];
            let [handle, ..] = received.handles;
            match (received.protocol, received.kind, handle) {
                (PROTOCOL, OPTIONS, None) => {
                    let options = str::from_utf8(data).map_err(|_| Error::Reply)?;
                    let mut options = options.split_ascii_whitespace();
                    let volume = options.find_map(|option| option.strip_prefix("volume="));
                    resources.volume = volume.and_then(Guid::parse);
                }
                (PROTOCOL, BOOT_PARTITION, None) => {
                    let id = data.try_into().map_err(|_| Error::Reply)?;
                    resources.boot = Some(Guid(id));
                }
                (PROTOCOL, PROGRAM, Some(program)) => {
                    let name = str::from_utf8(data).map_err(|_| Error::Reply)?;
                    resources.programs.insert(name.into(), Program(program));
                }
                (PROTOCOL, DEVICE, Some(device)) => {
                    let device = Device(device);
                    let is_late = false;
                    resources.devices.get_mut().push(Owned { device, is_late });
                }
                (PROTOCOL, MACHINE, Some(machine)) => resources.machine = Some(machine),
                (PROTOCOL, START, None) => {
                    let Some((pages, [has_slots])) = data.split_first_chunk() else {
                        return Err(Error::Reply);
                    };
                    resources.pages = u64::from_le_bytes(*pages);
                    resources.is_open.set(*has_slots != 0);
                    return Ok(resources);
                }
                _ => return Err(Error::Reply),
            }
        }
    }

    /// Dispositivi del computer.
    pub fn devices(&self) -> Ref<'_, Vec<Owned>> {
        self.devices.borrow()
    }

    /// Da attendere per sapere quando chiamare [`Self::receive_device`]. `None` se il computer non ha alloggiamenti in
    /// cui collegare dispositivi mentre è acceso.
    pub fn news(&self) -> Option<&Handle> {
        self.is_open.get().then_some(&self.kernel.0)
    }

    /// Riceve un dispositivo collegato a computer acceso, se c'è, e lo aggiunge in fondo a [`Self::devices`].
    pub fn receive_device(&self) -> bool {
        if !self.is_open.get() {
            return false;
        }
        match self.kernel.receive(&mut [], Some(Duration::ZERO)) {
            Ok(received) => {
                let [device, ..] = received.handles;
                let is_device = (received.protocol, received.kind) == (PROTOCOL, DEVICE);
                let device = device.filter(|_| is_device).map(|device| Owned {
                    device: Device(device),
                    is_late: true,
                });
                let is_new = device.is_some();
                self.devices.borrow_mut().extend(device);
                is_new
            }
            Err(CallError::TimedOut) => false,
            Err(_) => {
                self.is_open.set(false);
                false
            }
        }
    }

    /// Dimentica i dispositivi tolti dal computer.
    pub fn forget_removed(&self) {
        let is_here = |owned: &Owned| wait(&[&owned.device.0], Some(Duration::ZERO)).is_err();
        self.devices.borrow_mut().retain(is_here);
    }

    pub fn program(&self, name: &'static str) -> Result<&Program, Error> {
        self.programs.get(name).ok_or(Error::Missing(name))
    }

    /// Copia da consegnare a un componente, che può solo avviare il programma.
    pub fn share(&self, name: &'static str) -> Result<Handle, Error> {
        let program = self.program(name)?;
        Ok(program.0.duplicate(Rights::START | Rights::TRANSFER)?)
    }
}
