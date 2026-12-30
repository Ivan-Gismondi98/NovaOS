//! Processori di cui queste istruzioni non si usano ancora: [`is_available`] è falso, e il resto non si raggiunge.

use crate::{Block, KEYS, TOGETHER};

pub(crate) fn is_available() -> bool {
    false
}

pub(crate) fn substitute(word: u32) -> u32 {
    word
}

pub(crate) fn invert(_: &mut Block) {}

pub(crate) fn encrypt(_: &[Block; KEYS], _: &mut [Block; TOGETHER]) {}

pub(crate) fn decrypt(_: &[Block; KEYS], _: &mut [Block; TOGETHER]) {}
