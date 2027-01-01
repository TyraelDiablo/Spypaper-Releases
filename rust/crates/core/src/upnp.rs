//! Modemde port açma (UPnP IGD, core/portmap.py): modem ağda aranır, port bu bilgisayara yönlendirilir.
use crate::{Error, Result};
use regex::Regex;
use std::net::{IpAddr, Ipv4Addr, UdpSocket};
use std::sync::LazyLock;
use std::time::{Duration, Instant};
use ureq::Agent;

const WAIT: Duration = Duration::from_secs(4);
const TARGETS: [&str; 2] =
    ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2"];

fn service_type(t: &str) -> bool {
    let known = ["WANIPConnection:1", "WANIPConnection:2", "WANPPPConnection:1"];
    t.strip_prefix("urn:schemas-upnp-org:service:").is_some_and(|t| known.contains(&t))
}

/// Ağdaki modemlerin tanım adresleri.
fn discover() -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else { return out };
    for t in TARGETS {
        let ask = format!(
            "M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {t}\r\n\r\n"
        );
        let _ = s.send_to(ask.as_bytes(), "239.255.255.250:1900");
    }
    let end = Instant::now() + WAIT;
    let mut buf = [0; 4096];
    while let Some(left) = end.checked_duration_since(Instant::now()).filter(|d| !d.is_zero()) {
        let _ = s.set_read_timeout(Some(left));
        let Ok((n, from)) = s.recv_from(&mut buf) else { break };
        let text = String::from_utf8_lossy(&buf[..n]).into_owned();
        let found = text.lines().find_map(|l| {
            let (k, v) = l.split_once(':')?;
            k.eq_ignore_ascii_case("location").then(|| v.trim().to_owned())
        });
        // yalnızca yanıtı gönderen cihazın kendi adresi kabul edilir
        let own = |l: &String| host(l).is_some_and(|h| h.parse() == Ok(from.ip()));
        out.extend(found.filter(own).filter(|l| !out.contains(l)));
    }
    out
}

fn host(url: &str) -> Option<&str> {
    let rest = url.strip_prefix("http://")?;
    Some(rest.split(['/', ':']).next().unwrap_or(rest))
}

fn tag<'a>(xml: &'a str, name: &str) -> Option<&'a str> {
    let (_, rest) = xml.split_once(&format!("<{name}>"))?;
    Some(rest.split_once("</")?.0.trim())
}

/// Aygıt tanımından (servis türü, tam kontrol adresi).
fn service(xml: &str, location: &str) -> Option<(String, String)> {
    static SERVICE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<service>(.*?)</service>").unwrap());
    let found = SERVICE.captures_iter(xml).find_map(|c| {
        let body = c.get(1).unwrap().as_str();
        let kind = tag(body, "serviceType").filter(|t| service_type(t))?;
        Some((kind.to_owned(), tag(body, "controlURL")?.replace("&amp;", "&")))
    })?;
    let root = location.match_indices('/').nth(2).map_or(location, |(i, _)| &location[..i]);
    let control = match found.1.as_str() {
        u if u.starts_with("http://") => u.to_owned(),
        u if u.starts_with('/') => format!("{root}{u}"),
        u => format!("{}/{u}", location.rsplit_once('/').map_or(root, |x| x.0)),
    };
    // kontrol adresi modemin dışını gösteremez
    (host(&control) == host(location)).then_some((found.0, control))
}

struct Gateway {
    agent: Agent,
    kind: String,
    control: String,
    lan: IpAddr,
}

impl Gateway {
    fn open(location: &str) -> std::result::Result<Self, String> {
        // ev ağındaki cihaza vekil sunucudan gidilmez
        let agent = Agent::config_builder().proxy(None).timeout_global(Some(WAIT)).http_status_as_error(false).build();
        let agent = agent.new_agent();
        let xml =
            agent.get(location).call().and_then(|mut r| r.body_mut().read_to_string()).map_err(|e| e.to_string())?;
        let (kind, control) = service(&xml, location).ok_or("no WAN service")?;
        let s = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|e| e.to_string())?;
        s.connect((host(location).unwrap_or(""), 9)).map_err(|e| e.to_string())?;
        let lan = s.local_addr().map_err(|e| e.to_string())?.ip();
        Ok(Self { agent, kind, control, lan })
    }

    fn call(&self, action: &str, args: &[(&str, String)]) -> std::result::Result<String, String> {
        let body: String = args.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
        let xml = format!(
            "<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" \
             s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{}\">{body}\
             </u:{action}></s:Body></s:Envelope>",
            self.kind
        );
        let req = self.agent.post(&self.control).header("Content-Type", "text/xml; charset=\"utf-8\"");
        let req = req.header("SOAPAction", format!("\"{}#{action}\"", self.kind));
        let mut r = req.send(xml).map_err(|e| e.to_string())?;
        let text = r.body_mut().read_to_string().map_err(|e| e.to_string())?;
        if r.status().is_success() {
            return Ok(text);
        }
        Err(tag(&text, "errorDescription").map_or_else(|| format!("HTTP {}", r.status().as_u16()), str::to_owned))
    }
}

/// Portu modemde açar; dış IP'yi (öğrenilebildiyse) döndürür. `protocol`: "TCP" ya da "UDP"
pub fn open_port(port: u16, protocol: &str) -> Result<String> {
    open_with(&discover(), port, protocol)
}

#[doc(hidden)]
pub fn open_with(locations: &[String], port: u16, protocol: &str) -> Result<String> {
    let mut last = Error::new("Modem bulunamadı (UPnP kapalı olabilir).");
    for l in locations {
        let p = port.to_string();
        let done = Gateway::open(l).and_then(|g| {
            let args = [
                ("NewRemoteHost", String::new()),
                ("NewExternalPort", p.clone()),
                ("NewProtocol", protocol.to_owned()),
                ("NewInternalPort", p.clone()),
                ("NewInternalClient", g.lan.to_string()),
                ("NewEnabled", "1".into()),
                ("NewPortMappingDescription", "Spypaper".into()),
                ("NewLeaseDuration", "0".into()),
            ];
            g.call("AddPortMapping", &args)?;
            let ip = g.call("GetExternalIPAddress", &[]).unwrap_or_default();
            Ok(tag(&ip, "NewExternalIPAddress").unwrap_or("").to_owned())
        });
        match done {
            Ok(ip) => return Ok(ip),
            Err(e) if e == "no WAN service" => last = Error::new("Modemde port yönlendirme servisi bulunamadı."),
            Err(e) => last = Error::new("Modem portu açmadı: {e}").with("e", e),
        }
    }
    Err(last)
}
