//! Testler için küçük bir HTTP sunucusu. `Net::with_mirror` ile `https://site/yol` istekleri buraya gelir.
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::thread;

#[derive(Clone)]
pub struct Page {
    pub body: Vec<u8>,
    /// Bildirilen boyut; gövdeden büyükse bağlantı yarıda kopmuş gibi olur.
    pub length: usize,
}

impl From<Vec<u8>> for Page {
    fn from(body: Vec<u8>) -> Self {
        Self { length: body.len(), body }
    }
}

pub struct Web {
    pub base: String,
    /// Gelen isteklerin başlıkları ve gövdeleri.
    #[allow(dead_code)] // her test dosyası kullanmıyor
    pub seen: Arc<Mutex<Vec<String>>>,
}

/// `pages`: tam adres -> yanıt; olmayan adrese 404.
pub fn serve(pages: HashMap<String, Page>) -> Web {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let (pages, seen) = (Arc::new(pages), Arc::new(Mutex::new(Vec::new())));
    let log = seen.clone();
    thread::spawn(move || {
        for sock in listener.incoming().flatten() {
            let (pages, log) = (pages.clone(), log.clone());
            thread::spawn(move || {
                let mut r = BufReader::new(sock.try_clone().unwrap());
                let mut head = String::new();
                while r.read_line(&mut head).unwrap_or(0) > 2 {}
                let size = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length: ")?.parse().ok());
                let mut body = vec![0; size.unwrap_or(0)];
                let _ = r.read_exact(&mut body);
                let path = head.split(' ').nth(1).unwrap_or("").trim_start_matches('/').to_owned();
                log.lock().unwrap().push(head + &String::from_utf8_lossy(&body));
                let (mut w, close) = (sock, "Connection: close\r\n\r\n");
                let _ = match pages.get(&format!("https://{path}")) {
                    Some(p) => w
                        .write_all(format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n{close}", p.length).as_bytes())
                        .and_then(|()| w.write_all(&p.body)),
                    None => w.write_all(format!("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n{close}").as_bytes()),
                };
            });
        }
    });
    Web { base, seen }
}
