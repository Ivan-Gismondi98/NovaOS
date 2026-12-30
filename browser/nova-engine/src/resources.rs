//! Risorse che una pagina chiede. Le scarica il browser: il motore non ha la rete.

use std::collections::HashMap;

use http::{HeaderMap, HeaderName, HeaderValue, StatusCode};
use nova_engine_protocol::{Event, Header, MAX_ADDRESS, MAX_HEADER, MAX_HEADERS};
use servo::{WebResourceLoad, WebResourceResponse};

/// Risorse chieste e non ancora arrivate. Oltre, una pagina ne riceve un errore.
const MAX_PENDING: usize = 256;

/// Consegna a Servo una parte della risposta, oppure la interrompe. Servo non esporta il tipo della risposta: qui sta in
/// una funzione.
type Answer = Box<dyn FnMut(Option<Vec<u8>>)>;

enum Pending {
    /// Nessuna risposta.
    Asked(WebResourceLoad),
    /// È arrivato l'inizio. Eliminarla vale come fine della risposta.
    Started(Answer),
}

#[derive(Default)]
pub(crate) struct Resources {
    last: u32,
    pending: HashMap<u32, Pending>,
}

pub(crate) fn refuse(load: WebResourceLoad) {
    let address = load.request.url.clone().into_url();
    let is_page = load.request.is_for_main_frame;
    let response = WebResourceResponse::new(address);
    if is_page {
        // Dopo un errore Servo aspetterebbe per sempre quella pagina. Una risposta senza contenuto lascia la precedente.
        load.intercept(response.status_code(StatusCode::NO_CONTENT));
    } else {
        load.intercept(response).cancel();
    }
}

impl Resources {
    /// Restituisce la richiesta da mandare al browser, e il suo numero.
    pub(crate) fn add(&mut self, load: WebResourceLoad) -> Option<(u32, Event)> {
        let address = load.request.url.as_str().to_owned();
        if self.pending.len() >= MAX_PENDING || address.len() > MAX_ADDRESS {
            refuse(load);
            return None;
        }
        let headers = load.request.headers.iter();
        let headers = headers
            .filter(|(_, value)| value.len() <= MAX_HEADER)
            .take(MAX_HEADERS)
            .map(|(name, value)| (name.as_str().to_owned(), value.as_bytes().to_vec()));
        self.last = self.last.wrapping_add(1);
        let event = Event::Request {
            request: self.last,
            is_page: load.request.is_for_main_frame,
            method: load.request.method.to_string(),
            address,
            headers: headers.collect(),
        };
        self.pending.insert(self.last, Pending::Asked(load));
        Some((self.last, event))
    }

    /// Trattiene la richiesta di una pagina finché il browser non la lascia partire. Restituisce il suo numero.
    pub(crate) fn hold(&mut self, load: WebResourceLoad) -> Option<u32> {
        if self.pending.len() >= MAX_PENDING {
            refuse(load);
            return None;
        }
        self.last = self.last.wrapping_add(1);
        self.pending.insert(self.last, Pending::Asked(load));
        Some(self.last)
    }

    /// La lascia partire: Servo la chiede da sé quando nessuno risponde al suo posto.
    pub(crate) fn go(&mut self, request: u32) {
        if let Some(Pending::Asked(load)) = self.pending.remove(&request) {
            drop(load);
        }
    }

    pub(crate) fn respond(&mut self, request: u32, status: u16, headers: Vec<Header>) {
        let Some(Pending::Asked(load)) = self.pending.remove(&request) else {
            return;
        };
        let Ok(status) = StatusCode::from_u16(status) else {
            return refuse(load);
        };
        let mut map = HeaderMap::new();
        for (name, value) in headers {
            // Un'intestazione non valida si tralascia, come se il server non l'avesse mandata.
            if let (Ok(name), Ok(value)) =
                (HeaderName::try_from(name), HeaderValue::from_bytes(&value))
            {
                map.append(name, value);
            }
        }
        let address = load.request.url.clone().into_url();
        let response = WebResourceResponse::new(address)
            .status_code(status)
            .status_message(status.canonical_reason().unwrap_or_default().into())
            .headers(map);
        let mut load = Some(load.intercept(response));
        let answer = Box::new(move |part: Option<Vec<u8>>| match (part, &mut load) {
            (Some(data), Some(load)) => load.send_body_data(data),
            _ => drop(load.take().map(|load| load.cancel())),
        });
        self.pending.insert(request, Pending::Started(answer));
    }

    pub(crate) fn part(&mut self, request: u32, data: Vec<u8>) {
        if let Some(Pending::Started(answer)) = self.pending.get_mut(&request) {
            answer(Some(data));
        }
    }

    pub(crate) fn complete(&mut self, request: u32) {
        // Senza un inizio non c'è una risposta da finire.
        if let Some(Pending::Asked(load)) = self.pending.remove(&request) {
            refuse(load);
        }
    }

    /// Rinuncia a una richiesta. Falso se era già finita.
    pub(crate) fn abandon(&mut self, request: u32) -> bool {
        let is_pending = self.pending.contains_key(&request);
        self.refuse(request);
        is_pending
    }

    pub(crate) fn refuse(&mut self, request: u32) {
        match self.pending.remove(&request) {
            Some(Pending::Asked(load)) => refuse(load),
            Some(Pending::Started(mut answer)) => answer(None),
            None => {}
        }
    }
}
