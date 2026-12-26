use alloc::vec::Vec;

/// Tratto di una riga che lascia ancora vedere ciò che sta sotto.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Span {
    pub(crate) start: i32,
    pub(crate) end: i32,
    /// Non contiene ancora nulla: basta copiare.
    pub(crate) is_empty: bool,
}

/// Parti di una riga ancora da completare, da sinistra a destra. Si disegna dalla finestra più vicina,
/// quindi un tratto opaco non si tocca più.
#[derive(Debug, Default)]
pub(crate) struct Spans {
    spans: Vec<Span>,
    next: Vec<Span>,
}

impl Spans {
    pub(crate) fn reset(&mut self, start: i32, end: i32) {
        self.spans.clear();
        self.spans.push(Span {
            start,
            end,
            is_empty: true,
        });
    }

    pub(crate) fn is_done(&self) -> bool {
        self.spans.is_empty()
    }

    /// Chiama `draw` per le parti incomplete da `start` a `end`. Con `is_opaque` sono poi complete.
    pub(crate) fn cover(
        &mut self,
        start: i32,
        end: i32,
        is_opaque: bool,
        mut draw: impl FnMut(Span),
    ) {
        if start >= end {
            return;
        }
        self.next.clear();
        for span in self.spans.drain(..) {
            let (left, right) = (span.start.max(start), span.end.min(end));
            if left >= right {
                self.next.push(span);
                continue;
            }
            let covered = Span {
                start: left,
                end: right,
                ..span
            };
            draw(covered);
            let before = Span { end: left, ..span };
            let after = Span {
                start: right,
                ..span
            };
            let covered = (!is_opaque).then_some(Span {
                is_empty: false,
                ..covered
            });
            let parts = [Some(before), covered, Some(after)].into_iter().flatten();
            self.next
                .extend(parts.filter(|part: &Span| part.start < part.end));
        }
        core::mem::swap(&mut self.spans, &mut self.next);
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec;

    use super::*;

    #[test]
    fn every_point_is_drawn_until_it_is_opaque() {
        let mut spans = Spans::default();
        spans.reset(0, 100);
        let mut drawn = Vec::new();
        let mut cover = |spans: &mut Spans, start, end, is_opaque| {
            drawn.clear();
            spans.cover(start, end, is_opaque, |span| {
                drawn.push((span.start, span.end, span.is_empty));
            });
            drawn.clone()
        };
        assert_eq!(cover(&mut spans, 40, 60, true), vec![(40, 60, true)]);
        assert_eq!(
            cover(&mut spans, 30, 70, false),
            vec![(30, 40, true), (60, 70, true)]
        );
        assert_eq!(
            cover(&mut spans, -5, 65, true),
            vec![(0, 30, true), (30, 40, false), (60, 65, false)]
        );
        assert_eq!(cover(&mut spans, 0, 60, true), vec![]);
        assert_eq!(cover(&mut spans, 80, 80, true), vec![]);
        assert!(!spans.is_done());
        assert_eq!(
            cover(&mut spans, 0, 100, true),
            vec![(65, 70, false), (70, 100, true)]
        );
        assert!(spans.is_done());
    }
}
