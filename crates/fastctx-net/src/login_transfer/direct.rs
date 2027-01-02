//! A maintenance connection, on the source's direct port while its node
//! is stopped. TLS and member proofs are the same primitives as a peer
//! connection. No environment proxy, relay, hub data channel or fallback.
use crate::sign::{Digest, Domain, PublicKey, SecretKey, Signature};
use rustls::{ClientConnection, ServerConnection, StreamOwned};
use std::{
    io::{self, Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::Arc,
    time::Duration,
};

const AUTH: Duration = Duration::from_secs(6);
const IO: Duration = Duration::from_secs(90);
const PROTOCOL: &[u8] = b"fastctx-login/1";

/// In addition to TLS channel binding, the statement names the exact
/// operation and speaking role. A proof from another connection, the
/// other direction or a normal data link cannot be substituted.
fn statement(session: &Digest, binding: &[u8; 32], source: bool) -> [u8; 65] {
    let mut out = [0; 65];
    out[0] = u8::from(source);
    out[1..33].copy_from_slice(&session.0);
    out[33..].copy_from_slice(binding);
    out
}

fn configure(tcp: &TcpStream, duration: Duration) -> io::Result<()> {
    tcp.set_read_timeout(Some(duration))?;
    tcp.set_write_timeout(Some(duration))?;
    tcp.set_nodelay(true)
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

pub struct Port {
    socket: TcpListener,
    config: Arc<rustls::ServerConfig>,
}

impl Port {
    /// Use the same address family and port as a registered direct
    /// listener, not the externally advertised IP behind a NAT.
    pub fn bind(at: SocketAddr) -> io::Result<Self> {
        use socket2::{Domain, Protocol, Socket, Type};
        let socket = Socket::new(Domain::for_address(at), Type::STREAM, Some(Protocol::TCP))?;
        let bind = if at.is_ipv6() {
            socket.set_only_v6(true)?;
            SocketAddr::from(([0u16; 8], at.port()))
        } else {
            SocketAddr::from(([0; 4], at.port()))
        };
        socket.set_reuse_address(true)?;
        socket.bind(&bind.into())?;
        socket.listen(32)?;
        socket.set_nonblocking(true)?;
        let mut config = crate::peer::listener_tls().map_err(io::Error::other)?;
        Arc::make_mut(&mut config).alpn_protocols = vec![PROTOCOL.to_vec()];
        Ok(Self { socket: socket.into(), config })
    }

    pub fn accept(&self, key: &SecretKey, receiver: &PublicKey, session: &Digest) -> io::Result<Channel> {
        let (tcp, _) = self.socket.accept()?;
        tcp.set_nonblocking(false)?;
        configure(&tcp, AUTH)?;
        let session_key = ServerConnection::new(self.config.clone()).map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(session_key, tcp);
        let deadline = std::time::Instant::now() + AUTH;
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
            if std::time::Instant::now() > deadline {
                return Err(invalid("TLS handshake expired"));
            }
        }
        if stream.conn.alpn_protocol() != Some(PROTOCOL) {
            return Err(invalid("another protocol"));
        }
        let binding = stream
            .conn
            .export_keying_material([0u8; 32], crate::wire::EXPORTER_LABEL, None)
            .map_err(io::Error::other)?;
        prove(&mut stream, false, key, receiver, session, &binding)?;
        configure(&stream.sock, IO)?;
        Ok(Channel(Verified::Outgoing(Box::new(stream))))
    }
}

/// A connection can't be constructed by the caller out of an unverified
/// socket. The receiver proves its identity before the sender replies.
pub struct Channel(Verified);

enum Verified {
    Incoming(Box<StreamOwned<ClientConnection, TcpStream>>),
    Outgoing(Box<StreamOwned<ServerConnection, TcpStream>>),
}

impl Channel {
    pub fn connect(at: SocketAddr, key: &SecretKey, source: &PublicKey, session: &Digest) -> io::Result<Self> {
        let tcp = TcpStream::connect_timeout(&at, AUTH)?;
        configure(&tcp, AUTH)?;
        let mut config = crate::tls::client_config(None);
        Arc::make_mut(&mut config).alpn_protocols = vec![PROTOCOL.to_vec()];
        let server = rustls::pki_types::ServerName::IpAddress(at.ip().into());
        let client = ClientConnection::new(config, server).map_err(io::Error::other)?;
        let mut stream = StreamOwned::new(client, tcp);
        let deadline = std::time::Instant::now() + AUTH;
        while stream.conn.is_handshaking() {
            stream.conn.complete_io(&mut stream.sock)?;
            if std::time::Instant::now() > deadline {
                return Err(invalid("TLS handshake expired"));
            }
        }
        if stream.conn.alpn_protocol() != Some(PROTOCOL) {
            return Err(invalid("the source has not opened the transfer yet"));
        }
        let binding = stream
            .conn
            .export_keying_material([0u8; 32], crate::wire::EXPORTER_LABEL, None)
            .map_err(io::Error::other)?;
        prove(&mut stream, true, key, source, session, &binding)?;
        configure(&stream.sock, IO)?;
        Ok(Self(Verified::Incoming(Box::new(stream))))
    }
}

fn prove(
    stream: &mut (impl Read + Write),
    dialling: bool,
    key: &SecretKey,
    peer: &PublicKey,
    session: &Digest,
    binding: &[u8; 32],
) -> io::Result<()> {
    if key.public() == *peer {
        return Err(invalid("identical transfer endpoints"));
    }
    let proof = key.sign(Domain::LoginCourier, &statement(session, binding, !dialling)).to_bytes();
    if dialling {
        stream.write_all(&proof)?;
        stream.flush()?;
    }
    let mut received = [0; 64];
    stream.read_exact(&mut received)?;
    peer.verify(Domain::LoginCourier, &statement(session, binding, dialling), &Signature::from_bytes(received))
        .map_err(|_| invalid("the peer did not prove the expected device and transfer"))?;
    if !dialling {
        stream.write_all(&proof)?;
        stream.flush()?;
    }
    Ok(())
}

impl Read for Channel {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match &mut self.0 {
            Verified::Incoming(s) => s.read(buf),
            Verified::Outgoing(s) => s.read(buf),
        }
    }
}

impl Write for Channel {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        match &mut self.0 {
            Verified::Incoming(s) => s.write(buf),
            Verified::Outgoing(s) => s.write(buf),
        }
    }
    fn flush(&mut self) -> io::Result<()> {
        match &mut self.0 {
            Verified::Incoming(s) => s.flush(),
            Verified::Outgoing(s) => s.flush(),
        }
    }
}
