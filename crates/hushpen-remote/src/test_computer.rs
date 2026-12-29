//! A computer on loopback that a phone can pair with and connect to, for tests in other crates.

use crate::{Identity, PairOffer, RemoteStream};
use std::net::TcpListener;
use std::thread::JoinHandle;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub struct TestComputer {
    pub identity: Identity,
    pub port: u16,
    listener: TcpListener,
}

impl TestComputer {
    pub fn open() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
        Self {
            identity: Identity::generate().expect("a new identity"),
            port: listener.local_addr().expect("local address").port(),
            listener,
        }
    }

    /// For a test that answers the phone itself.
    pub fn listener(&self) -> TcpListener {
        self.listener.try_clone().expect("the same listener")
    }

    /// An open pairing window under the name "Studio Mac".
    pub fn offer(&self) -> PairOffer {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("a clock after 1970");
        let mut offer = PairOffer::new(
            "127.0.0.1".into(),
            self.port,
            self.identity.public(),
            now.as_secs() + 120,
        )
        .expect("a pairing offer");
        offer.open_window("Studio Mac").expect("a pairing window");
        offer
    }

    /// Takes one connection and gives the key of the phone it let in.
    pub fn accept(
        &self,
        pins: Vec<[u8; 32]>,
        mut offer: Option<PairOffer>,
    ) -> JoinHandle<Option<[u8; 32]>> {
        let listener = self.listener();
        let identity = Identity::from_private(self.identity.private()).expect("the same identity");
        std::thread::spawn(move || {
            let (socket, _) = listener.accept().expect("a connection");
            RemoteStream::accept(
                socket,
                &identity,
                &pins,
                offer.as_mut(),
                Duration::from_secs(3),
            )
            .ok()
            .map(|session| session.peer_key)
        })
    }
}
