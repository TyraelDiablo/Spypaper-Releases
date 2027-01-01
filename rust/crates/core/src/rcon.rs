//! Minecraft RCON istemcisi.
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Mutex;
use std::time::Duration;

const AUTH: i32 = 3;
const COMMAND: i32 = 2;
/// Sunucu tek okumada en çok bu kadar komut baytı kabul eder; uzununda bağlantıyı keser.
const MAX_COMMAND: usize = 1446;
/// Uzun yanıtlar bu boyda parçalara bölünür.
const CHUNK: usize = 4096;
const MAX_PACKET: usize = 1 << 20;

pub struct Rcon {
    addr: SocketAddr,
    password: String,
    timeout: Duration,
    conn: Mutex<Option<Conn>>,
}

struct Conn {
    sock: TcpStream,
    id: i32,
}

impl Conn {
    fn send(&mut self, kind: i32, body: &str) -> io::Result<i32> {
        self.id = self.id.wrapping_add(1).max(1);
        let size = i32::try_from(body.len() + 10).map_err(|_| io::ErrorKind::InvalidInput)?;
        let mut p = Vec::with_capacity(body.len() + 14);
        for n in [size, self.id, kind] {
            p.extend(n.to_le_bytes());
        }
        p.extend(body.as_bytes());
        p.extend([0, 0]);
        self.sock.write_all(&p)?; // tek parça: sunucu bölünmüş paketi okuyamaz
        Ok(self.id)
    }

    fn read(&mut self) -> io::Result<(i32, Vec<u8>)> {
        let mut head = [0u8; 4];
        self.sock.read_exact(&mut head)?;
        let size = usize::try_from(i32::from_le_bytes(head)).unwrap_or(0);
        if !(10..=MAX_PACKET).contains(&size) {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "rcon paketi geçersiz"));
        }
        let mut data = vec![0u8; size];
        self.sock.read_exact(&mut data)?;
        let id = i32::from_le_bytes(data[..4].try_into().unwrap());
        Ok((id, data[8..size - 2].to_vec()))
    }

    fn command(&mut self, cmd: &str) -> io::Result<String> {
        let id = self.send(COMMAND, cmd)?;
        let (_, mut body) = self.read()?;
        if body.len() >= CHUNK {
            // Yanıtın bittiği bildirilmez: ardından geçersiz türde bir paket yollanır, onun yanıtı gelene kadar okunur.
            let end = self.send(100, "")?;
            debug_assert_ne!(id, end);
            loop {
                let (rid, more) = self.read()?;
                if rid == end {
                    break;
                }
                body.extend(more);
            }
        }
        Ok(String::from_utf8_lossy(&body).into_owned())
    }
}

impl Rcon {
    /// Bağlanır ve parolayı doğrular. Yanlış parolada `PermissionDenied`.
    pub fn connect(addr: SocketAddr, password: &str, timeout: Duration) -> io::Result<Self> {
        let r = Self { addr, password: password.to_owned(), timeout, conn: Mutex::new(None) };
        *r.conn.lock().unwrap() = Some(r.open()?);
        Ok(r)
    }

    fn open(&self) -> io::Result<Conn> {
        let sock = TcpStream::connect_timeout(&self.addr, self.timeout)?;
        sock.set_read_timeout(Some(self.timeout))?;
        sock.set_write_timeout(Some(self.timeout))?;
        sock.set_nodelay(true)?;
        let mut c = Conn { sock, id: 0 };
        c.send(AUTH, &self.password)?;
        if c.read()?.0 == -1 {
            return Err(io::Error::new(io::ErrorKind::PermissionDenied, "rcon parolası yanlış"));
        }
        Ok(c)
    }

    /// Komutu gönderir, yanıtını döndürür. Bağlantı eskimişse bir kez yeniden bağlanır.
    pub fn command(&self, cmd: &str) -> io::Result<String> {
        if cmd.len() > MAX_COMMAND {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "komut çok uzun"));
        }
        let mut guard = self.conn.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(c) = guard.as_mut() {
            match c.command(cmd) {
                Ok(r) => return Ok(r),
                // zaman aşımında komut çalışmış olabilir: yinelenmez
                Err(e) if matches!(e.kind(), io::ErrorKind::TimedOut | io::ErrorKind::WouldBlock) => {
                    *guard = None;
                    return Err(e);
                }
                Err(_) => *guard = None,
            }
        }
        let mut c = self.open()?;
        let r = c.command(cmd)?;
        *guard = Some(c);
        Ok(r)
    }
}
