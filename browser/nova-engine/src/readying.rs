//! Prepara i programmi con cui si disegna, prima che servano.
//!
//! Le librerie grafiche li compilano la prima volta che una pagina ne ha bisogno, e la pagina intanto si ferma. Il motore
//! disegna allora una pagina propria, che nessuno vede, mentre l'utente sceglie dove andare. Vedere anche `programs`.

use std::cell::Cell;
use std::rc::Rc;

use servo::{Servo, WebView, WebViewBuilder, WebViewDelegate};
use url::Url;

use crate::drawing::Canvas;

const PAGE: &str = include_str!("pronto.html");

#[derive(Default)]
struct Sample {
    has_changed: Cell<bool>,
    is_complete: Cell<bool>,
}

impl WebViewDelegate for Sample {
    fn notify_new_frame_ready(&self, _: WebView) {
        self.has_changed.set(true);
    }

    fn notify_page_title_changed(&self, _: WebView, _: Option<String>) {
        self.is_complete.set(true);
    }
}

pub(crate) struct Readying {
    view: WebView,
    sample: Rc<Sample>,
}

impl Readying {
    pub(crate) fn begin(servo: &Servo, canvas: &Canvas) -> Option<Self> {
        let mut address = Url::parse("data:text/html;charset=utf-8,").ok()?;
        let encoded: String = PAGE.bytes().map(|byte| format!("%{byte:02x}")).collect();
        address.set_path(&format!("text/html;charset=utf-8,{encoded}"));
        let sample = Rc::new(Sample::default());
        let view = WebViewBuilder::new(servo, canvas.context())
            .url(address)
            .delegate(sample.clone())
            .build();
        view.show();
        Some(Self { view, sample })
    }

    /// Falso quando ha finito.
    pub(crate) fn work(&mut self) -> bool {
        if self.sample.has_changed.take() {
            self.view.paint();
        }
        !self.sample.is_complete.get()
    }
}
