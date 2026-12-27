//! Risorse ricevute dal kernel.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use nova_partition::Guid;
use nova_rt::Rights;
use nova_rt::device::Device;
use nova_rt::ipc::{Channel, Handle};
use nova_rt::process::Program;
use nova_supervision::system::{
    BOOT_PARTITION, DEVICE, MACHINE, MAX_OPTIONS, OPTIONS, PROGRAM, PROTOCOL, START,
};

use crate::Error;

pub struct Resources {
    programs: BTreeMap<String, Program>,
    pub devices: Vec<Device>,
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
    pub fn receive(kernel: &Channel) -> Result<Self, Error> {
        let mut resources = Self {
            programs: BTreeMap::new(),
            devices: Vec::new(),
            volume: None,
            boot: None,
            machine: None,
            pages: 0,
        };
        let mut buffer = [0; MAX_OPTIONS];
        loop {
            let received = kernel.receive(&mut buffer, None)?;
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
                (PROTOCOL, DEVICE, Some(device)) => resources.devices.push(Device(device)),
                (PROTOCOL, MACHINE, Some(machine)) => resources.machine = Some(machine),
                (PROTOCOL, START, None) => {
                    let pages = data.try_into().map_err(|_| Error::Reply)?;
                    resources.pages = u64::from_le_bytes(pages);
                    return Ok(resources);
                }
                _ => return Err(Error::Reply),
            }
        }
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
