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
    BOOT_PARTITION, DEVICE, MAX_OPTIONS, OPTIONS, PROGRAM, PROTOCOL, START,
};

use crate::Problem;

pub(crate) struct Resources {
    programs: BTreeMap<String, Program>,
    pub(crate) devices: Vec<Device>,
    /// Volume da cui leggere i programmi. Lo sceglie la configurazione di avvio: un altro disco
    /// collegato al computer non può sostituirlo.
    pub(crate) volume: Option<Guid>,
    /// Partizione da cui viene il kernel.
    pub(crate) boot: Option<Guid>,
    pub(crate) pages: u64,
}

impl Resources {
    pub(crate) fn receive(kernel: &Channel) -> Result<Self, Problem> {
        let mut resources = Self {
            programs: BTreeMap::new(),
            devices: Vec::new(),
            volume: None,
            boot: None,
            pages: 0,
        };
        let mut buffer = [0; MAX_OPTIONS];
        loop {
            let received = kernel.receive(&mut buffer, None)?;
            let data = &buffer[..received.length];
            let [handle, ..] = received.handles;
            match (received.protocol, received.kind, handle) {
                (PROTOCOL, OPTIONS, None) => {
                    let options = str::from_utf8(data).map_err(|_| Problem::Reply)?;
                    let mut options = options.split_ascii_whitespace();
                    let volume = options.find_map(|option| option.strip_prefix("volume="));
                    resources.volume = volume.and_then(Guid::parse);
                }
                (PROTOCOL, BOOT_PARTITION, None) => {
                    let id = data.try_into().map_err(|_| Problem::Reply)?;
                    resources.boot = Some(Guid(id));
                }
                (PROTOCOL, PROGRAM, Some(program)) => {
                    let name = str::from_utf8(data).map_err(|_| Problem::Reply)?;
                    resources.programs.insert(name.into(), Program(program));
                }
                (PROTOCOL, DEVICE, Some(device)) => resources.devices.push(Device(device)),
                (PROTOCOL, START, None) => {
                    let pages = data.try_into().map_err(|_| Problem::Reply)?;
                    resources.pages = u64::from_le_bytes(pages);
                    return Ok(resources);
                }
                _ => return Err(Problem::Reply),
            }
        }
    }

    pub(crate) fn program(&self, name: &'static str) -> Result<&Program, Problem> {
        self.programs.get(name).ok_or(Problem::Missing(name))
    }

    /// Copia da consegnare a un componente, che può solo avviare il programma.
    pub(crate) fn share(&self, name: &'static str) -> Result<Handle, Problem> {
        let program = self.program(name)?;
        Ok(program.0.duplicate(Rights::START | Rights::TRANSFER)?)
    }
}
