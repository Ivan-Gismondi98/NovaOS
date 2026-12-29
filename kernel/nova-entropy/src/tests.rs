extern crate std;

use std::time::Instant;
use std::vec;

use super::*;

/// Misure simulate: il contatore avanza ogni volta del valore indicato.
fn simulated(mut next: impl FnMut(u64) -> u64) -> Option<Seed> {
    let (mut time, mut count) = (0_u64, 0);
    collect(&mut [0; 64], || {
        count += 1;
        time = time.wrapping_add(next(count));
        time
    })
}

/// Valori diversi ma riproducibili.
fn varied(count: u64, start: u64) -> u64 {
    let value = (count + start).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    100 + (value ^ value >> 29) % 16
}

#[test]
fn blocks_match_the_standard() {
    // RFC 8439, cap. 2.3.2.
    let mut key = [0; 8];
    for (index, word) in key.iter_mut().enumerate() {
        let first = 4 * index as u8;
        *word = u32::from_le_bytes([first, first + 1, first + 2, first + 3]);
    }
    let words = block(&key, 1, [0x0900_0000, 0x4a00_0000, 0]);
    let expected = [
        0xe4e7_f110,
        0x1559_3bd1,
        0x1fdd_0f50,
        0xc471_20a3,
        0xc7f4_d1c7,
        0x0368_c033,
        0x9aaa_2204,
        0x4e6c_d4c3,
        0x4664_82d2,
        0x09aa_9f07,
        0x05d7_c214,
        0xa202_8bd9,
        0xd19c_12b5,
        0xb94e_16de,
        0xe883_d0cb,
        0x4e3c_50a2,
    ];
    assert_eq!(words, expected);
}

#[test]
fn regular_measures_are_refused() {
    assert_eq!(simulated(|_| 0), None, "contatore fermo");
    assert_eq!(simulated(|_| 100), None, "sempre uguale");
    assert_eq!(simulated(|count| count), None, "crescita costante");
    for period in [2, 3, 16] {
        let repeated = |count| varied(count % period, 0);
        assert_eq!(simulated(repeated), None, "sequenza di {period} misure");
    }
    // Una misura diversa ogni dieci non basta.
    let rare = |count: u64| {
        if count.is_multiple_of(10) {
            varied(count, 0)
        } else {
            100
        }
    };
    assert_eq!(simulated(rare), None, "quasi sempre uguale");
    assert_eq!(collect(&mut [], || 0), None);
}

#[test]
fn every_measure_changes_the_seed() {
    let first = simulated(|count| varied(count, 0)).unwrap();
    assert_eq!(simulated(|count| varied(count, 0)), Some(first));
    assert_ne!(simulated(|count| varied(count, 1)), Some(first));
    // Un solo ciclo di differenza, all'inizio o verso la fine.
    for changed in [2, SAMPLES as u64 - 10] {
        let seed = simulated(|count| varied(count, 0) + u64::from(count == changed));
        assert_ne!(seed.unwrap(), first);
    }
}

#[test]
fn a_real_computer_is_accepted() {
    let start = Instant::now();
    let mut memory = vec![0; 16 << 10];
    let mut seed = || collect(&mut memory, || start.elapsed().as_nanos() as u64).unwrap();
    assert_ne!(seed(), seed());
}

#[test]
fn numbers_do_not_repeat() {
    let mut generator = Generator::new([7; 8]);
    let [mut first, mut second] = [[0; 200]; 2];
    generator.fill(&mut first, 0);
    generator.fill(&mut second, 0);
    assert_ne!(first, second);
    assert_ne!(first[..64], first[64..128]);
    // Lo stesso seme dà la stessa sequenza, qualunque sia la lunghezza, ma non se cambia il valore aggiunto.
    let mut short = [0; 10];
    Generator::new([7; 8]).fill(&mut short, 0);
    assert_eq!(short, first[..10]);
    Generator::new([7; 8]).fill(&mut short, 1);
    assert_ne!(short, first[..10]);
    // Circa metà dei bit vale uno.
    let mut many = [0; 4096];
    generator.fill(&mut many, 0);
    let ones: u32 = many.iter().map(|byte| byte.count_ones()).sum();
    assert!((15_800..=16_968).contains(&ones), "{ones}");
}
