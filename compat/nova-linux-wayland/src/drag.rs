//! Trascinamento di dati dentro il programma: da una parte all'altra delle sue finestre, dei suoi menu e delle sue
//! schede. Finché dura, puntatore e dito non arrivano al programma come al solito, ma come passaggi sopra ciò che può
//! ricevere i dati.
//!
//! I dati passano da un flusso che il programma apre con sé stesso: NOVA OS non li legge, e non escono dal programma.

use core::time::Duration;

use nova_display_protocol::{Cursor, Point, WindowId};

use crate::objects::Object;
use crate::pixels::Rect;
use crate::server::{Action, Failure, Server};
use crate::surface::Role;
use crate::wire::Event;

/// Azioni che chi trascina e chi riceve possono accettare.
const COPY: u32 = 1;
const MOVE: u32 = 2;
/// Copia, spostamento e domanda all'utente.
const ACTIONS: u32 = 7;

/// Con cosa trascina l'utente.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Holder {
    Pointer,
    Finger(u16),
}

/// Il trascinamento in corso. Nei numeri degli oggetti, zero indica che non c'è.
pub(crate) struct Drag {
    device: u32,
    /// Senza, il programma riconosce da sé ciò che trascina.
    source: u32,
    /// Superficie che segue il puntatore.
    icon: u32,
    holder: Holder,
    window: WindowId,
    position: Point,
    /// Superficie sotto il puntatore, e ciò che le si offre.
    target: u32,
    offer: u32,
    cursor: Cursor,
    /// Annullato: si attende solo che l'utente rilasci.
    is_over: bool,
}

/// Dati offerti a una superficie durante un trascinamento.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Offered {
    /// Zero quando non si possono più chiedere.
    source: u32,
    is_accepted: bool,
    /// Azioni che chi riceve può eseguire, e quella che preferisce.
    actions: u32,
    preferred: u32,
    /// L'azione scelta, o zero.
    action: u32,
    is_dropped: bool,
}

impl Offered {
    fn can_drop(&self) -> bool {
        self.is_accepted && self.action != 0
    }
}

impl<F> Server<F> {
    /// Il programma comincia a trascinare. Può farlo solo mentre l'utente preme.
    pub(crate) fn start_drag(
        &mut self,
        device: u32,
        source: u32,
        icon: u32,
    ) -> Result<(), Failure> {
        const ROLE: u32 = 0;
        if let Some(surface) = self.surfaces.get(&icon)
            && (surface.role != Role::None || surface.shell.is_some())
        {
            return Err(Failure::new(device, ROLE, "superficie già usata"));
        }
        let held = self.input.held();
        let window = held.and_then(|(_, window, _)| self.find_window(window));
        let is_source = matches!(self.objects.get(&source), Some((_, Object::DataSource(_))));
        let (Some((holder, id, position)), Some(window), None, true) = (
            held,
            window,
            &self.drag,
            source == 0 || is_source && self.selection != Some(source),
        ) else {
            if is_source {
                self.send(Event::new(source, 2));
            }
            return Ok(());
        };
        let mut drag = Drag {
            device,
            source,
            icon: 0,
            holder,
            window: id,
            position,
            target: 0,
            offer: 0,
            cursor: Cursor::Arrow,
            is_over: false,
        };
        if let Some(surface) = self.surfaces.get_mut(&icon) {
            surface.role = Role::Icon { parent: window };
            drag.icon = icon;
            if let Some(window) = self.surfaces.get_mut(&window) {
                window.above.push(icon);
            }
        }
        self.drag = Some(drag);
        self.input.release(holder);
        if holder == Holder::Pointer {
            self.enter(None);
        }
        self.move_drag(position, self.now);
        self.show_answer();
        Ok(())
    }

    pub(crate) fn is_dragging(&self, holder: Holder) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.holder == holder)
    }

    pub(crate) fn move_drag(&mut self, position: Point, time: Duration) {
        let Some(drag) = self.drag.as_mut().filter(|drag| !drag.is_over) else {
            return;
        };
        drag.position = position;
        let (window, device, old) = (drag.window, drag.device, drag.target);
        self.place_icon();
        let target = self.find(window, position);
        if target.map_or(0, |(surface, _)| surface) != old {
            self.leave_target();
            if let Some((surface, position)) = target {
                self.enter_target(surface, position);
            }
            self.show_answer();
        } else if let Some((_, position)) = target {
            let event = Event::new(device, 3).number(time.as_millis() as u32);
            self.send(event.signed(position.x).signed(position.y));
        }
    }

    /// Mette l'immagine sotto il puntatore, con lo spostamento scelto dal programma.
    pub(crate) fn place_icon(&mut self) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (icon, position) = (drag.icon, drag.position);
        let Some(Role::Icon { parent }) = self.surfaces.get(&icon).map(|icon| &icon.role) else {
            return;
        };
        let Some(geometry) = (self.surfaces.get(parent)).map(|parent| parent.window_geometry())
        else {
            return;
        };
        self.damage_icon(icon);
        if let Some(surface) = self.surfaces.get_mut(&icon) {
            let place = |position: i32, start: i32, offset: i32| {
                let position = position.div_euclid(Point::UNIT);
                position.saturating_add(start).saturating_add(offset)
            };
            surface.position = (
                place(position.x, geometry.x, surface.offset.0),
                place(position.y, geometry.y, surface.offset.1),
            );
        }
        self.damage_icon(icon);
    }

    fn damage_icon(&mut self, icon: u32) {
        let Some(surface) = self.surfaces.get(&icon) else {
            return;
        };
        if !surface.above.is_empty() || !surface.below.is_empty() {
            self.damage_whole(icon);
            return;
        }
        let (width, height) = surface.size();
        if (width, height) == (0, 0) {
            return;
        }
        if let Some((window, x, y)) = self.window_of(icon) {
            self.damage(window, Rect::sized(width, height).moved(x, y));
        }
    }

    fn enter_target(&mut self, surface: u32, position: Point) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (device, source) = (drag.device, drag.source);
        let offer = self.offer_dragged(device, source);
        if let Some(drag) = &mut self.drag {
            (drag.target, drag.offer) = (surface, offer);
        }
        let serial = self.next_serial();
        let event = Event::new(device, 1).number(serial).number(surface);
        let event = event.signed(position.x).signed(position.y);
        self.send(event.number(offer));
        self.choose_action();
    }

    /// Offre al programma i dati della sorgente: zero se non c'è, o se gli oggetti sono troppi.
    fn offer_dragged(&mut self, device: u32, source: u32) -> u32 {
        let Some((_, Object::DataSource(copied))) = self.objects.get(&source) else {
            return 0;
        };
        let formats = copied.formats.clone();
        let version = self.objects.get(&device).map_or(1, |(version, _)| *version);
        // Prima della versione 3 si poteva soltanto copiare.
        let actions = if version < 3 { COPY } else { 0 };
        let offered = Offered {
            source,
            actions,
            ..Offered::default()
        };
        let offer = self.new_offer(version, Object::DragOffer(offered));
        let Some(offer) = offer else {
            return 0;
        };
        self.send(Event::new(device, 0).number(offer));
        for format in formats {
            self.send(Event::new(offer, 0).bytes(&format));
        }
        if version >= 3 {
            let actions = self.source_actions(source);
            self.send(Event::new(offer, 1).number(actions));
        }
        offer
    }

    fn source_actions(&self, source: u32) -> u32 {
        match self.objects.get(&source) {
            Some((3.., Object::DataSource(copied))) => copied.actions,
            Some((_, Object::DataSource(_))) => COPY,
            _ => 0,
        }
    }

    /// Un evento per chi trascina, se lo conosce.
    fn tell_source(&mut self, source: u32, version: u32, event: Event) {
        if self.objects.get(&source).is_some_and(
            |(known, object)| matches!(object, Object::DataSource(_) if *known >= version),
        ) {
            self.send(event);
        }
    }

    /// Il puntatore non è più sopra a chi poteva ricevere i dati.
    fn leave_target(&mut self) {
        let Some(drag) = self.drag.as_mut().filter(|drag| drag.target != 0) else {
            return;
        };
        let (device, source, offer) = (drag.device, drag.source, drag.offer);
        (drag.target, drag.offer) = (0, 0);
        self.send(Event::new(device, 2));
        if let Some((_, Object::DragOffer(offered))) = self.objects.get_mut(&offer) {
            let old = core::mem::take(offered);
            if old.is_accepted {
                self.tell_source(source, 1, Event::new(source, 0).number(0));
            }
            if old.action != 0 {
                self.tell_source(source, 3, Event::new(source, 5).number(0));
            }
        }
    }

    /// Con un divieto accanto al puntatore l'utente sa che qui non può lasciare.
    fn show_answer(&mut self) {
        let Some(drag) = &self.drag else {
            return;
        };
        let can_drop = match self.objects.get(&drag.offer) {
            Some((_, Object::DragOffer(offered))) => offered.can_drop(),
            _ => drag.source == 0 && drag.target != 0,
        };
        let cursor = if can_drop {
            Cursor::Arrow
        } else {
            Cursor::Forbidden
        };
        self.set_drag_cursor(cursor);
    }

    fn set_drag_cursor(&mut self, cursor: Cursor) {
        if let Some(drag) = &mut self.drag
            && drag.cursor != cursor
        {
            drag.cursor = cursor;
            self.actions
                .push_back(Action::SetCursor(drag.window, cursor));
        }
    }

    /// Sceglie l'azione tra quelle possibili per entrambi: Maiusc sposta e Ctrl copia, altrimenti decide chi riceve.
    pub(crate) fn choose_action(&mut self) {
        let offer = self.drag.as_ref().map_or(0, |drag| drag.offer);
        self.choose_for(offer);
    }

    fn choose_for(&mut self, offer: u32) {
        let modifiers = self.input.modifiers();
        let Some(&(version, Object::DragOffer(offered))) = self.objects.get(&offer) else {
            return;
        };
        let possible = offered.actions & self.source_actions(offered.source);
        let wanted = match (modifiers.control, modifiers.shift) {
            (true, false) => COPY,
            (false, true) => MOVE,
            _ => 0,
        };
        let action = [wanted, offered.preferred]
            .into_iter()
            .find(|action| action & possible != 0)
            .unwrap_or(possible.isolate_lowest_one());
        if action == offered.action {
            return;
        }
        if let Some((_, Object::DragOffer(offered))) = self.objects.get_mut(&offer) {
            offered.action = action;
        }
        let source = offered.source;
        self.tell_source(source, 3, Event::new(source, 5).number(action));
        if version >= 3 {
            self.send(Event::new(offer, 2).number(action));
        }
        self.show_answer();
    }

    /// Chi riceve accetta uno dei formati, oppure nessuno.
    pub(crate) fn accept(&mut self, offer: u32, format: Option<&[u8]>) {
        let Some((_, Object::DragOffer(offered))) = self.objects.get_mut(&offer) else {
            return;
        };
        if offered.is_dropped {
            return;
        }
        offered.is_accepted = format.is_some();
        let source = offered.source;
        let event = Event::new(source, 0);
        let event = match format {
            Some(format) => event.bytes(format),
            None => event.number(0),
        };
        self.tell_source(source, 1, event);
        self.show_answer();
    }

    pub(crate) fn set_offer_actions(&mut self, offer: u32, actions: u32, preferred: u32) {
        if let Some((_, Object::DragOffer(offered))) = self.objects.get_mut(&offer) {
            offered.actions = actions & ACTIONS;
            offered.preferred = if preferred.is_power_of_two() {
                preferred
            } else {
                0
            };
        }
        self.choose_for(offer);
    }

    /// Chiede a chi trascina di scrivere i dati nel flusso di chi riceve. Se non è possibile il flusso si chiude vuoto.
    pub(crate) fn request_dragged(&mut self, offer: u32, format: &[u8], file: F) {
        let Some((_, Object::DragOffer(offered))) = self.objects.get(&offer) else {
            return;
        };
        let source = offered.source;
        if let Some((_, Object::DataSource(copied))) = self.objects.get(&source)
            && copied.formats.iter().any(|known| known == format)
        {
            self.send(Event::new(source, 1).bytes(format));
            self.sent_files.push_back(file);
        }
    }

    /// Chi riceve ha finito. `is_done` è falso se ha rinunciato.
    pub(crate) fn finish_offer(&mut self, offer: u32, is_done: bool) {
        let Some((_, Object::DragOffer(offered))) = self.objects.get_mut(&offer) else {
            return;
        };
        if !offered.is_dropped {
            return;
        }
        let source = core::mem::take(offered).source;
        let event = Event::new(source, if is_done { 4 } else { 2 });
        self.tell_source(source, 3, event);
    }

    /// Il programma elimina un'offerta. Prima della versione 3 era il solo modo di dire che aveva finito.
    pub(crate) fn remove_offer(&mut self, offer: u32) {
        let is_old = matches!(self.objects.get(&offer), Some((..3, _)));
        self.finish_offer(offer, is_old);
        // Il numero è del servizio: il programma non deve riaverlo.
        self.objects.remove(&offer);
        if let Some(drag) = self.drag.as_mut().filter(|drag| drag.offer == offer) {
            drag.offer = 0;
        }
    }

    /// L'utente ha rilasciato.
    pub(crate) fn drop_dragged(&mut self) {
        let Some(drag) = &self.drag else {
            return;
        };
        let (device, source, target, offer) = (drag.device, drag.source, drag.target, drag.offer);
        if !drag.is_over {
            let is_dropped = match self.objects.get_mut(&offer) {
                Some((_, Object::DragOffer(offered))) if offered.can_drop() => {
                    offered.is_dropped = true;
                    true
                }
                _ => source == 0 && target != 0,
            };
            if is_dropped {
                self.send(Event::new(device, 4));
                self.tell_source(source, 3, Event::new(source, 3));
                // Chi riceve chiederà i dati ora: il trascinamento è finito, l'offerta no.
                if let Some(drag) = &mut self.drag {
                    (drag.source, drag.target, drag.offer) = (0, 0, 0);
                }
            }
        }
        self.cancel_drag();
        self.drag = None;
    }

    /// Annulla il trascinamento. Finché l'utente non rilascia, il programma non riceve il puntatore.
    pub(crate) fn cancel_drag(&mut self) {
        self.leave_target();
        self.set_drag_cursor(Cursor::Arrow);
        let Some(drag) = &mut self.drag else {
            return;
        };
        drag.is_over = true;
        let [source, icon] = [&mut drag.source, &mut drag.icon].map(core::mem::take);
        self.tell_source(source, 1, Event::new(source, 2));
        if icon != 0 {
            self.detach(icon);
        }
    }

    /// Una finestra si chiude: non arriverà più nemmeno il rilascio.
    pub(crate) fn forget_dragging_window(&mut self, window: WindowId) {
        if self.drag.as_ref().is_some_and(|drag| drag.window == window) {
            self.cancel_drag();
            self.drag = None;
        }
    }

    /// Una superficie, una sorgente o un dispositivo non esistono più.
    pub(crate) fn forget_dragged(&mut self, id: u32) {
        for (_, object) in self.objects.values_mut() {
            if let Object::DragOffer(offered) = object
                && offered.source == id
            {
                *offered = Offered::default();
            }
        }
        let Some(drag) = &mut self.drag else {
            return;
        };
        if drag.icon == id {
            drag.icon = 0;
        }
        if drag.target == id {
            self.leave_target();
        } else if drag.source == id || drag.device == id {
            self.cancel_drag();
        }
    }

    /// Superfici che seguono il puntatore, e quindi non lo ricevono.
    pub(crate) fn is_dragged(&self, surface: u32) -> bool {
        let icon = self.drag.as_ref().map_or(0, |drag| drag.icon);
        icon != 0 && self.chain(surface).contains(&icon)
    }
}
