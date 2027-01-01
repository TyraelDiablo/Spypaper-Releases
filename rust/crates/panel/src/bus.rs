//! Arayüze giden olaylar. Her olay hazır JSON metnidir; bütün açık pencereler ve tarayıcı sekmeleri aynısını alır.
use serde_json::{json, Value};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};

#[derive(Clone)]
pub struct BusEvent {
    /// Sunucunun içeriğini taşıyan olayda sunucu kimliği: PIN'ini açmamış oturuma gönderilmez.
    pub(crate) private: Option<Arc<str>>,
    pub json: Arc<str>,
}

#[derive(Default)]
pub struct Bus(Mutex<Vec<Sender<BusEvent>>>);

impl Bus {
    /// Alıcı bırakılınca abonelik kendiliğinden biter.
    pub fn subscribe(&self) -> Receiver<BusEvent> {
        let (tx, rx) = channel();
        self.0.lock().unwrap().push(tx);
        rx
    }

    /// Herkesin görebileceği olay.
    pub fn send(&self, event: &Value) {
        self.post(None, event);
    }

    /// Bir sunucunun içeriği (konsol satırı, hata…): `{"t": tür, "s": sunucu, …ek}`.
    pub fn send_private(&self, kind: &str, server: &str, extra: Value) {
        let mut e = json!({"t": kind, "s": server});
        if let (Value::Object(e), Value::Object(x)) = (&mut e, extra) {
            e.extend(x);
        }
        self.post(Some(server.into()), &e);
    }

    fn post(&self, private: Option<Arc<str>>, event: &Value) {
        let e = BusEvent { private, json: event.to_string().into() };
        self.0.lock().unwrap().retain(|s| s.send(e.clone()).is_ok());
    }
}
