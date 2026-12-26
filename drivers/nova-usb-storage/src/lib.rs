//! Dischi USB: messaggi con cui si trasportano i comandi (Bulk-Only Transport) e comandi SCSI necessari.
//!
//! Il crate non dipende dal sistema. Il disco può essere difettoso od ostile, quindi le sue risposte si
//! controllano prima dell'uso. I nomi tra parentesi sono quelli delle specifiche.

#![no_std]
#![forbid(unsafe_code)]

mod command;
mod response;

pub use command::{COMMAND_LENGTH, Command};
pub use response::{Capacity, STATUS_LENGTH, Sense, Status, is_disk, is_protected};

/// Classe, sottoclasse e protocollo delle interfacce supportate.
pub const CLASS: [u8; 3] = [0x08, 0x06, 0x50];

/// Byte di un settore, gli unici supportati.
pub const SECTOR: u32 = 512;

#[cfg(test)]
mod tests;
