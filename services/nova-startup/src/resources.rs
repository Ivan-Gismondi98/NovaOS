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
use nova_sealed_volume::Seal;
use nova_supervision::system::{
    BOOT_PARTITION, DEVICE, MACHINE, MAX_OPTIONS, OPTIONS, PROGRAM, PROTOCOL, SECURE_BOOT, START,
    WITHOUT_UEFI,
};

use crate::Error;

/// Dispositivo del computer.
pub struct Owned {
    /// Diverso per ogni dispositivo ricevuto.
    pub number: u32,
    pub device: Device,
    /// Collegato a computer acceso.
    pub is_late: bool,
    /// Alloggiamento in cui si può collegare e togliere a computer acceso, comune a tutti i dispositivi di una scheda.
    /// Zero se è fisso.
    pub bay: u8,
    /// Il computer può limitare la memoria che raggiunge.
    pub is_isolated: bool,
}

impl Owned {
    /// Da un messaggio del kernel, vedere [`DEVICE`].
    fn read(number: u32, device: Handle, data: &[u8], is_late: bool) -> Option<Self> {
        let &[bay, is_isolated] = data else {
            return None;
        };
        Some(Self {
            number,
            device: Device(device),
            is_late,
            bay,
            is_isolated: is_isolated != 0,
        })
    }
}

pub struct Resources {
    /// Il kernel lo tiene aperto se possono arrivare altri dispositivi.
    kernel: Channel,
    is_open: Cell<bool>,
    programs: BTreeMap<String, Program>,
    devices: RefCell<Vec<Owned>>,
    /// Dispositivi ricevuti finora.
    received: Cell<u32>,
    /// Volume da cui leggere i programmi. Lo sceglie la configurazione di avvio: un altro disco
    /// collegato al computer non può sostituirlo.
    pub volume: Option<Guid>,
    /// Come controllare il volume del sistema. Sta nella configurazione di avvio, che Secure Boot protegge.
    pub seal: Option<Seal>,
    /// Partizione da cui viene il kernel.
    pub boot: Option<Guid>,
    /// Vero se il firmware impone Secure Boot, falso se non lo fa. Assente se non si sa.
    pub secure_boot: Option<bool>,
    /// Falso se il computer è partito con il firmware tradizionale: avvia sempre la prima versione del sistema.
    pub has_uefi: bool,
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
            received: Cell::new(0),
            volume: None,
            seal: None,
            boot: None,
            secure_boot: None,
            has_uefi: true,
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
                    let find = |name| {
                        let mut options = options.split_ascii_whitespace();
                        options.find_map(|option| option.strip_prefix(name))
                    };
                    resources.volume = find("volume=").and_then(Guid::parse);
                    resources.seal = find("sistema=").and_then(Seal::parse);
                }
                (PROTOCOL, BOOT_PARTITION, None) => {
                    let id = data.try_into().map_err(|_| Error::Reply)?;
                    resources.boot = Some(Guid(id));
                }
                (PROTOCOL, SECURE_BOOT, None) => {
                    let [is_active] = data else {
                        return Err(Error::Reply);
                    };
                    resources.secure_boot = Some(*is_active != 0);
                }
                (PROTOCOL, WITHOUT_UEFI, None) => resources.has_uefi = false,
                (PROTOCOL, PROGRAM, Some(program)) => {
                    let name = str::from_utf8(data).map_err(|_| Error::Reply)?;
                    resources.programs.insert(name.into(), Program(program));
                }
                (PROTOCOL, DEVICE, Some(device)) => {
                    let number = resources.received.replace(resources.received.get() + 1);
                    let device = Owned::read(number, device, data, false).ok_or(Error::Reply)?;
                    resources.devices.get_mut().push(device);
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
        let mut data = [0; 2];
        match self.kernel.receive(&mut data, Some(Duration::ZERO)) {
            Ok(received) => {
                let [device, ..] = received.handles;
                let is_device = (received.protocol, received.kind) == (PROTOCOL, DEVICE);
                let device = device.filter(|_| is_device);
                let number = self.received.replace(self.received.get().wrapping_add(1));
                let device = device
                    .and_then(|device| Owned::read(number, device, &data[..received.length], true));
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

    /// Vero se il dispositivo con questo numero c'è ancora e nessuno sta per toglierlo.
    pub fn is_present(&self, number: u32) -> bool {
        let devices = self.devices.borrow();
        let owned = devices.iter().find(|owned| owned.number == number);
        owned.is_some_and(|owned| wait(&[&owned.device.0], Some(Duration::ZERO)).is_err())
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
