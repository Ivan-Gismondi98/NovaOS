//! Uso dei dispositivi, per i driver.

use core::ptr::{self, NonNull};

use nova_abi::{Call, CallError, PortRegister, ScreenMode};
pub use nova_abi::{DevicePort, KEYBOARD_CONTROLLER};

use crate::call;
use crate::ipc::{Event, Handle, simple};
use crate::memory::SharedMemory;

/// Dispositivo che si può usare.
#[derive(Debug)]
pub struct Device(pub Handle);

impl Device {
    /// Legge 32 bit di configurazione PCI. `offset` è un multiplo di 4.
    pub fn read_configuration(&self, offset: u16) -> Result<u32, CallError> {
        read_configuration(&self.0, offset)
    }

    /// Inizia l'uso esclusivo del dispositivo. Se un altro programma lo usa l'errore è
    /// [`CallError::Busy`].
    pub fn open(&self) -> Result<Control, CallError> {
        let number = simple(Call::OpenDevice, self.0.raw(), 0)?;
        Handle::from_raw(number)
            .map(Control)
            .ok_or(CallError::Handle)
    }
}

fn read_configuration(handle: &Handle, offset: u16) -> Result<u32, CallError> {
    simple(Call::ReadConfiguration, handle.raw(), offset.into()).map(|value| value as u32)
}

/// Uso esclusivo di un dispositivo. Registri e memoria restano accessibili fino alla fine del
/// programma, e con essi l'uso esclusivo.
#[derive(Debug)]
pub struct Control(pub Handle);

/// Memoria condivisa con un dispositivo.
#[derive(Clone, Copy, Debug)]
pub struct DeviceMemory {
    pub start: NonNull<u8>,
    pub length: usize,
    /// Indirizzo da comunicare al dispositivo.
    pub address: u64,
}

/// Registri di un dispositivo che si raggiungono con le porte, finché esiste il [`Control`] da cui vengono.
#[derive(Clone, Copy, Debug)]
pub struct DevicePorts {
    control: u64,
    region: u8,
}

impl DevicePorts {
    fn number(self, offset: u16, width: u8) -> u64 {
        let region = self.region;
        PortRegister {
            region,
            offset,
            width,
        }
        .number()
    }

    /// Legge un registro di `width` byte: 1, 2 o 4.
    pub fn read(self, offset: u16, width: u8) -> Result<u32, CallError> {
        let number = self.number(offset, width);
        simple(Call::ReadPort, self.control, number).map(|value| value as u32)
    }

    pub fn write(self, offset: u16, width: u8, value: u32) -> Result<(), CallError> {
        let arguments = [self.control, self.number(offset, width), value.into()];
        // SAFETY: il kernel non accede alla memoria del programma.
        unsafe { call(Call::WritePort as u64, arguments) }.map(drop)
    }
}

impl Control {
    pub fn read_configuration(&self, offset: u16) -> Result<u32, CallError> {
        read_configuration(&self.0, offset)
    }

    /// Rende accessibili i registri di una regione. Restituisce inizio e lunghezza. Ogni chiamata
    /// occupa nuovi indirizzi.
    pub fn map_registers(&self, region: u8) -> Result<(NonNull<u8>, usize), CallError> {
        let (start, length) = self.map(Call::MapRegisters, region.into())?;
        Ok((start, length as usize))
    }

    /// Registri di una regione che si raggiungono con le porte.
    #[must_use]
    pub fn ports(&self, region: u8) -> DevicePorts {
        DevicePorts {
            control: self.0.raw(),
            region,
        }
    }

    /// Legge un byte da una porta del controller PS/2.
    pub fn read_port(&self, port: DevicePort) -> Result<u8, CallError> {
        simple(Call::ReadPort, self.0.raw(), port as u64).map(|value| value as u8)
    }

    /// Scrive un byte in una porta del controller PS/2.
    pub fn write_port(&self, port: DevicePort, value: u8) -> Result<(), CallError> {
        let arguments = [self.0.raw(), port as u64, value.into()];
        // SAFETY: il kernel non accede alla memoria del programma.
        unsafe { call(Call::WritePort as u64, arguments) }.map(drop)
    }

    /// Forma dell'immagine lasciata dal firmware, sulla quale il kernel può ancora scrivere i suoi messaggi.
    pub fn screen_mode(&self) -> Result<ScreenMode, CallError> {
        let mut mode = [0; ScreenMode::LENGTH];
        let target = mode.as_mut_ptr().addr() as u64;
        // SAFETY: il kernel scrive soltanto in `mode`.
        unsafe { call(Call::MapScreen as u64, [self.0.raw(), target, 1]) }?;
        Ok(ScreenMode::decode(&mode))
    }

    /// Rende accessibile l'immagine lasciata dal firmware e ne restituisce inizio e forma. Dopo averla
    /// modificata serve una barriera, perché il processore può ritardare le scritture.
    pub fn map_screen(&self) -> Result<(NonNull<u8>, ScreenMode), CallError> {
        let mut mode = [0; ScreenMode::LENGTH];
        let target = mode.as_mut_ptr().addr() as u64;
        // SAFETY: il kernel aggiunge memoria e scrive soltanto in `mode`.
        let address = unsafe { call(Call::MapScreen as u64, [self.0.raw(), target, 0]) }?;
        let start = NonNull::new(ptr::with_exposed_provenance_mut(address as usize));
        Ok((start.ok_or(CallError::Memory)?, ScreenMode::decode(&mode)))
    }

    /// Chiede memoria azzerata e contigua. `length` è in byte, multiplo di 4096.
    pub fn map_memory(&self, length: usize) -> Result<DeviceMemory, CallError> {
        let (start, address) = self.map(Call::MapDeviceMemory, length as u64)?;
        Ok(DeviceMemory {
            start,
            length,
            address,
        })
    }

    fn map(&self, number: Call, argument: u64) -> Result<(NonNull<u8>, u64), CallError> {
        let mut value = 0_u64;
        let target = ptr::from_mut(&mut value).addr() as u64;
        // SAFETY: il kernel aggiunge memoria e scrive soltanto in `value`.
        let address = unsafe { call(number as u64, [self.0.raw(), argument, target]) }?;
        let start = NonNull::new(ptr::with_exposed_provenance_mut(address as usize));
        Ok((start.ok_or(CallError::Memory)?, value))
    }

    /// Consente al dispositivo di raggiungere memoria condivisa e restituisce l'indirizzo da
    /// comunicargli. Il dispositivo la può scrivere solo se l'handle ha [`nova_abi::Rights::WRITE`].
    pub fn attach(&self, memory: &SharedMemory) -> Result<u64, CallError> {
        simple(Call::AttachMemory, self.0.raw(), memory.0.raw())
    }

    /// Indirizzo per il dispositivo del byte `offset` della memoria collegata con [`Self::attach`], che
    /// ne ha restituito `address`. Vale fino alla fine del blocco di [`nova_abi::MEMORY_BLOCK`] byte.
    /// Serve solo per memoria più grande di [`nova_abi::CONTIGUOUS_MEMORY`].
    pub fn memory_address(&self, address: u64, offset: usize) -> Result<u64, CallError> {
        let arguments = [self.0.raw(), address, offset as u64];
        // SAFETY: il kernel non accede alla memoria del programma.
        unsafe { call(Call::GetMemoryAddress as u64, arguments) }
    }

    /// Toglie al dispositivo la memoria di [`Self::attach`], dall'indirizzo ricevuto allora. Il
    /// dispositivo deve aver concluso le richieste che la usano.
    pub fn detach(&self, address: u64) -> Result<(), CallError> {
        simple(Call::DetachMemory, self.0.raw(), address).map(drop)
    }

    /// Crea un evento segnalato a ogni interrupt del dispositivo con il numero indicato.
    pub fn connect_interrupt(&self, index: u16) -> Result<Event, CallError> {
        let number = simple(Call::ConnectInterrupt, self.0.raw(), index.into())?;
        Handle::from_raw(number).map(Event).ok_or(CallError::Handle)
    }
}
