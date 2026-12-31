//! Caratteri installati a parte, che ogni applicazione con finestre riceve all'avvio.
//!
//! La sessione ne tiene una sola copia e la presta in sola lettura: qui si usano da quella, senza copiarli. Pesano da 10
//! a 18 MB ciascuno, e per scrivere una parola ne serve una piccola parte.

#![cfg(target_os = "nova")]

use std::os::nova::take_service;

use nova_app_protocol::FONTS;
use nova_rt::ipc::Handle;
use nova_rt::memory::SharedMemory;

/// Prende i file OpenType ricevuti, seguiti da zeri fino alla fine della pagina. La seconda volta non ne trova.
#[must_use]
pub fn take() -> Vec<&'static [u8]> {
    let handles = FONTS.into_iter().map_while(take_service);
    let memories = handles.filter_map(Handle::from_raw).map(SharedMemory);
    memories
        // SAFETY: questi nomi li consegna solo il gestore delle applicazioni, dopo che il servizio dei pacchetti ha finito
        // di scrivere e ha lasciato la memoria. Il gestore non conserva il diritto di scriverla: vedere il suo
        // `fonts.rs`.
        .filter_map(|memory| unsafe { memory.into_constant() }.ok())
        .collect()
}
