//! Nomi con lettere non inglesi, che in un indirizzo si scrivono `xn--…`. Decodifica della RFC 3492.

const BASE: u32 = 36;
const LEAST: u32 = 1;
const MOST: u32 = 26;

fn adapt(delta: u32, count: u32, is_first: bool) -> u32 {
    let mut delta = if is_first { delta / 700 } else { delta / 2 };
    delta += delta / count;
    let mut steps = 0;
    while delta > ((BASE - LEAST) * MOST) / 2 {
        delta /= BASE - LEAST;
        steps += BASE;
    }
    steps + (BASE - LEAST + 1) * delta / (delta + 38)
}

/// Una parte di un nome, come la legge una persona. Assente se è scritta male.
pub(crate) fn decode(label: &str) -> Option<String> {
    let Some(text) = label.strip_prefix("xn--") else {
        return Some(label.into());
    };
    let (start, rest) = text.rsplit_once('-').unwrap_or(("", text));
    let mut letters: Vec<char> = start.chars().collect();
    let (mut code, mut place, mut bias) = (128_u32, 0_u32, 72);
    let mut digits = rest.bytes().peekable();
    while digits.peek().is_some() {
        let before = place;
        let (mut weight, mut step) = (1_u32, BASE);
        loop {
            let digit = match digits.next()? {
                letter @ b'a'..=b'z' => letter - b'a',
                number @ b'0'..=b'9' => number - b'0' + 26,
                _ => return None,
            };
            let digit = u32::from(digit);
            place = place.checked_add(digit.checked_mul(weight)?)?;
            let threshold = step.saturating_sub(bias).clamp(LEAST, MOST);
            if digit < threshold {
                break;
            }
            weight = weight.checked_mul(BASE - threshold)?;
            step += BASE;
        }
        let count = u32::try_from(letters.len()).ok()? + 1;
        bias = adapt(place - before, count, before == 0);
        code = code.checked_add(place / count)?;
        place %= count;
        letters.insert(place as usize, char::from_u32(code)?);
        place += 1;
    }
    Some(letters.into_iter().collect())
}
