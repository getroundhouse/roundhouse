use std::io::{self, BufRead as _, BufReader, Read as _, Write as _};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use parking_lot::{Condvar, Mutex};
use public_address::{Address, AddressRequest, Answer, Refusal, SignedRequest};
use rcgen::{
    CertificateParams, CertificateSigningRequestParams, DistinguishedName, Issuer, KeyPair, PKCS_ECDSA_P384_SHA384,
    SerialNumber,
};
use rustls::pki_types::{CertificateDer, CertificateSigningRequestDer};

use super::clock::Clock;

pub(super) const LIFE: Duration = Duration::from_hours(90 * 24);

#[derive(Clone, Copy)]
pub(super) enum Says {
    Done,
    NotYet(u64),
    Refuses(Refusal),
    /// A certificate for a key that isn't the hub's.
    AnothersCertificate,
    Fails,
    /// Nothing, until the test has it say something else.
    Holds,
}

/// The certificate function, whose certificates only [`Function::root`] vouches for.
pub(super) struct Function {
    pub(super) url: String,
    pub(super) root: CertificateDer<'static>,
    asked: Arc<Mutex<Vec<AddressRequest>>>,
    says: Arc<(Mutex<Says>, Condvar)>,
}

impl Function {
    pub(super) fn start(says: Says, clock: Clock) -> Self {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let authority = Arc::new(Authority::new());
        let root = authority.root.clone();
        let (asked, says) = (Arc::new(Mutex::new(Vec::new())), Arc::new((Mutex::new(says), Condvar::new())));
        let (log, saying) = (asked.clone(), says.clone());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let (authority, log, saying, clock) = (authority.clone(), log.clone(), saying.clone(), clock.clone());
                std::thread::spawn(move || {
                    let request: SignedRequest = serde_json::from_slice(&read_body(&stream).unwrap()).unwrap();
                    let request = request.check(clock.now_ms().try_into().unwrap()).unwrap();
                    log.lock().push(request.clone());
                    let says = {
                        let mut says = saying.0.lock();
                        saying.1.wait_while(&mut says, |says| matches!(says, Says::Holds));
                        *says
                    };
                    // The hub may have stopped waiting.
                    let _unheard = authority.answer(&mut stream, says, request.address, &clock);
                });
            }
        });
        Self { url, root, asked, says }
    }

    pub(super) fn now_says(&self, says: Says) {
        *self.says.0.lock() = says;
        self.says.1.notify_all();
    }

    pub(super) fn asked(&self) -> Vec<AddressRequest> {
        self.asked.lock().clone()
    }

    /// The certificate request in each request that turned the address on, and `Off` for the others.
    pub(super) fn addresses(&self) -> Vec<Address> {
        self.asked.lock().iter().map(|request| request.address.clone()).collect()
    }
}

struct Authority {
    issuer: Issuer<'static, KeyPair>,
    root: CertificateDer<'static>,
}

impl Authority {
    fn new() -> Self {
        let key = KeyPair::generate().unwrap();
        let mut params = CertificateParams::default();
        params.is_ca = rcgen::IsCa::Ca(rcgen::BasicConstraints::Unconstrained);
        let root = params.self_signed(&key).unwrap().der().clone();
        Self { issuer: Issuer::new(params, key), root }
    }

    /// Each answer says the connection closes after it, or the hub could send its next request into one that's closing.
    fn answer(&self, stream: &mut TcpStream, says: Says, address: Address, clock: &Clock) -> io::Result<()> {
        let request = match address {
            Address::On { certificate_request } => certificate_request.map(|request| request.0),
            Address::Off => None,
        };
        let (status, answer) = match says {
            Says::Done => (200, Answer::Done { certificate: request.map(|request| self.certificate(request, clock)) }),
            Says::AnothersCertificate => (200, Answer::Done { certificate: Some(self.another()) }),
            Says::NotYet(ask_again_s) => (200, Answer::NotYet { ask_again_s }),
            Says::Refuses(why) => (403, Answer::Refused { why }),
            Says::Fails | Says::Holds => {
                return write!(stream, "HTTP/1.1 500 Error\r\nConnection: close\r\nContent-Length: 0\r\n\r\n");
            }
        };
        let answer = serde_json::to_string(&answer).unwrap();
        let length = answer.len();
        write!(stream, "HTTP/1.1 {status} Answer\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n{answer}")
    }

    fn certificate(&self, request: Vec<u8>, clock: &Clock) -> String {
        let mut request =
            CertificateSigningRequestParams::from_der(&CertificateSigningRequestDer::from(request)).unwrap();
        assert_eq!(request.public_key.algorithm(), &PKCS_ECDSA_P384_SHA384);
        assert_eq!(request.params.distinguished_name, DistinguishedName::new());
        let from = SystemTime::UNIX_EPOCH + Duration::from_millis(clock.now_ms().try_into().unwrap());
        request.params.serial_number = Some(SerialNumber::from_slice(&[1]));
        request.params.not_before = from.into();
        request.params.not_after = (from + LIFE).into();
        request.signed_by(&self.issuer).unwrap().pem()
    }

    fn another(&self) -> String {
        let params = CertificateParams::new(["hubs.example".to_owned()]).unwrap();
        params.signed_by(&KeyPair::generate().unwrap(), &self.issuer).unwrap().pem()
    }
}

fn read_body(stream: &TcpStream) -> io::Result<Vec<u8>> {
    let mut stream = BufReader::new(stream);
    let (mut line, mut length) = (String::new(), 0);
    while stream.read_line(&mut line)? > 2 {
        if let Some(given) = line.to_lowercase().strip_prefix("content-length:") {
            length = given.trim().parse().unwrap();
        }
        line.clear();
    }
    let mut body = vec![0; length];
    stream.read_exact(&mut body)?;
    Ok(body)
}
