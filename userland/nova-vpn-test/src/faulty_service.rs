//! Servizio della VPN vero che si interrompe quando riceve una richiesta sconosciuta. La invia `main.rs`.

#![forbid(unsafe_code)]

#[cfg(target_os = "nova")]
fn main() {
    nova_service::run::<faulty::Faulty>(nova_vpn_service::manager())
}

#[cfg(not(target_os = "nova"))]
fn main() {
    eprintln!("Questo programma funziona solo su NOVA OS.");
}

#[cfg(target_os = "nova")]
mod faulty {
    use std::time::Duration;

    use nova_rt::CallError;
    use nova_rt::ipc::Handle;
    use nova_service::{MAX_MESSAGE, Manager, Reply, Request, Resources, Service};
    use nova_vpn_protocol::Request as Question;
    use nova_vpn_service::Vpn;

    pub(super) struct Faulty(Vpn);

    impl Service for Faulty {
        const PROTOCOL: u32 = Vpn::PROTOCOL;
        const HAS_RESOURCES: bool = Vpn::HAS_RESOURCES;
        type Client = <Vpn as Service>::Client;
        type Error = CallError;

        fn start(manager: &mut Manager, resources: Resources) -> Result<Self, CallError> {
            Vpn::start(manager, resources).map(Self)
        }

        fn connect(&mut self, name: &str) -> Option<Self::Client> {
            self.0.connect(name)
        }

        fn handle(
            &mut self,
            manager: &mut Manager,
            client: &mut Self::Client,
            request: Request,
            buffer: &mut [u8; MAX_MESSAGE],
        ) -> Result<Reply<Self::Client>, CallError> {
            let question = Question::decode(request.kind, &buffer[..request.length]);
            assert!(question.is_some(), "guasto richiesto dalla prova");
            self.0.handle(manager, client, request, buffer)
        }

        fn events(&self) -> impl Iterator<Item = &Handle> {
            self.0.events()
        }

        fn timeout(&mut self) -> Option<Duration> {
            self.0.timeout()
        }

        fn update(&mut self, manager: &mut Manager) -> Result<(), CallError> {
            self.0.update(manager)
        }
    }
}
