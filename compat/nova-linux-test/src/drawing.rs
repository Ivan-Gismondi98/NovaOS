//! Contenuto della finestra di prova. Lo disegna anche `graphics/nova-desktop-test`, per sapere come deve apparire lo
//! schermo.

/// Dimensioni alla prima apertura, e le più piccole.
pub(crate) const SIZE: (i32, i32) = (480, 320);
pub(crate) const MINIMUM: (i32, i32) = (320, 200);
/// Il testo scritto dall'utente: posizione e dimensioni della striscia, un quadrato per lettera.
pub(crate) const TEXT: [i32; 4] = [8, 8, 300, 20];
pub(crate) const MENU: (i32, i32) = (96, 64);
/// L'immagine che segue il puntatore mentre si trascina il testo, e la sua distanza.
pub(crate) const DRAGGED: (i32, i32) = (48, 24);
pub(crate) const SHIFT: (i32, i32) = (6, 10);

const LETTER: i32 = 20;
const MARK: i32 = 12;

#[derive(Default)]
pub(crate) struct Drawing {
    pub(crate) marks: Vec<(i32, i32)>,
    pub(crate) text: String,
}

impl Drawing {
    /// Rosso, verde e blu di un punto della finestra, senza il testo.
    pub(crate) fn background(&self, x: i32, y: i32) -> [u8; 3] {
        let is_marked = self
            .marks
            .iter()
            .any(|mark| (x - mark.0).abs() < MARK && (y - mark.1).abs() < MARK);
        match (is_marked, (x / 16 + y / 16) % 2) {
            (true, _) => [226, 84, 54],
            (false, 0) => [28, 38, 66],
            (false, _) => [34, 46, 80],
        }
    }

    /// Un punto della striscia con il testo.
    pub(crate) fn letter(&self, x: i32, y: i32) -> [u8; 3] {
        let is_inside = x % LETTER < LETTER - 4 && y < LETTER - 4;
        let letter = self.text.chars().nth((x / LETTER) as usize);
        match letter.filter(|_| is_inside) {
            Some(letter) => {
                let code = u32::from(letter);
                [37, 91, 151].map(|factor| (code * factor % 192) as u8 + 63)
            }
            None => [12, 16, 28],
        }
    }

    pub(crate) fn menu(x: i32, y: i32) -> [u8; 3] {
        let (width, height) = MENU;
        let is_edge = x < 2 || y < 2 || x >= width - 2 || y >= height - 2;
        match (is_edge, y < height / 2) {
            (true, _) => [240, 196, 80],
            (false, true) => [70, 88, 130],
            (false, false) => [120, 60, 70],
        }
    }

    pub(crate) fn dragged(&self, x: i32, y: i32) -> [u8; 3] {
        let (width, height) = DRAGGED;
        let is_edge = x < 2 || y < 2 || x >= width - 2 || y >= height - 2;
        if is_edge {
            [90, 220, 170]
        } else {
            self.letter(x - 4, y - 4)
        }
    }

    /// Il testo lasciato in un punto si aggiunge a quello che c'è, e lascia un segno.
    pub(crate) fn drop_text(&mut self, place: (i32, i32), text: &str) {
        self.marks.push(place);
        self.text.push_str(text);
    }

    /// Lo stesso, da un'altra applicazione: di un documento si vede l'inizio, che il programma legge da sé.
    pub(crate) fn receive(&mut self, place: (i32, i32), text: &str, is_document: bool) {
        /// Caratteri di un documento.
        const SHOWN: usize = 8;
        let count = if is_document { SHOWN } else { usize::MAX };
        let text: String = text.chars().take(count).collect();
        self.drop_text(place, &text);
    }

    /// La metà inferiore del menu cancella tutto.
    pub(crate) fn choose(&mut self, y: i32) {
        if y >= MENU.1 / 2 {
            *self = Self::default();
        }
    }
}
