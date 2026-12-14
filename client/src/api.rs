use serde::Deserialize;
use std::{
    io::{Read, Write},
    net::{TcpStream, ToSocketAddrs},
    time::Duration,
};
use url::Url;

#[derive(Clone, Deserialize, Debug, Default)]
pub struct Card {
    pub id: String,
    pub title: String,
    pub description: String,
    pub folder: String,
    pub format: String,
    pub url: String,
    pub cover: String,
    pub size: u64,
    pub duration: u64,
    pub height: u64,
    pub favorite: bool,
    pub position: u64,
    pub watched: u64,
}
impl Card {
    pub fn resume(&self) -> u64 {
        if self.duration > 0 && self.position >= self.duration {
            0
        } else {
            self.position
        }
    }
    pub fn details(&self) -> String {
        let mut v = vec![self.format.clone()];
        if self.height > 0 {
            v.push(format!("{}p", self.height))
        }
        if self.size > 16384 {
            v.push(if self.size > 1073741824 {
                format!("{:.1} ГБ", self.size as f64 / 1073741824.)
            } else {
                format!("{:.1} МБ", self.size as f64 / 1048576.)
            })
        }
        if !self.folder.is_empty() {
            v.push(self.folder.clone())
        }
        v.join("   ·   ")
    }
}
pub fn clock(t: u64) -> String {
    if t >= 3600 {
        format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60)
    } else {
        format!("{}:{:02}", t / 60, t % 60)
    }
}
pub fn link(s: &str) -> Result<String, String> {
    let u = Url::parse(s.trim()).map_err(|_| "Проверьте адрес")?;
    if !matches!(u.scheme(), "http" | "https")
        || !u.has_host()
        || !u.username().is_empty()
        || u.password().is_some()
    {
        return Err("Нужна прямая ссылка HTTP или HTTPS".into());
    }
    Ok(u.to_string())
}
pub fn base(s: &str) -> Result<String, String> {
    let u = Url::parse(&link(s)?).unwrap();
    if u.scheme() != "http"
        || u.query().is_some()
        || u.fragment().is_some()
        || u.path().trim_matches('/').is_empty()
    {
        return Err("Скопируйте полный адрес HTTP с ключом из окна сервера".into());
    }
    Ok(format!("{}/", u.as_str().trim_end_matches('/')))
}
fn request(server: &str, path: &str, post: bool) -> Result<Vec<u8>, String> {
    let url =
        Url::parse(&format!("{}{}", base(server)?, path)).map_err(|_| "Некорректный адрес")?;
    let host = url.host_str().ok_or("Нет адреса")?;
    let addr = format!("{}:{}", host, url.port_or_known_default().unwrap());
    let mut conn = addr
        .to_socket_addrs()
        .map_err(|_| "Не найден сервер")?
        .find_map(|a| TcpStream::connect_timeout(&a, Duration::from_secs(4)).ok())
        .ok_or("Сервер недоступен. Проверьте адрес и подключение к сети")?;
    let _ = conn.set_read_timeout(Some(Duration::from_secs(12)));
    let _ = conn.set_write_timeout(Some(Duration::from_secs(5)));
    let method = if post { "POST" } else { "GET" };
    write!(
        conn,
        "{method} {} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n",
        &url[url::Position::BeforePath..url::Position::AfterQuery]
    )
    .map_err(|_| "Ошибка запроса")?;
    let mut bytes = Vec::new();
    conn.take(32 * 1024 * 1024)
        .read_to_end(&mut bytes)
        .map_err(|_| "Сервер прервал передачу")?;
    let end = bytes
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Нет ответа сервера")?;
    let head = String::from_utf8_lossy(&bytes[..end]);
    if head.split_whitespace().nth(1) != Some("200") {
        return Err("Проверьте ключ подключения и адрес сервера".into());
    }
    Ok(bytes.split_off(end + 4))
}
pub fn fetch(server: &str) -> Result<Vec<Card>, String> {
    let mut cards: Vec<Card> = serde_json::from_slice(&request(server, "cards", false)?)
        .map_err(|_| "Не удалось прочитать карточки")?;
    for c in &mut cards {
        if c.id.len() != 32 || !c.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("Некорректная карточка".into());
        }
        c.url = if c.url == format!("stream/{}", c.id) {
            format!("{}{}", base(server)?, c.url)
        } else {
            link(&c.url)?
        };
        if !c.cover.starts_with(&format!("cover/{}?", c.id)) {
            c.cover.clear()
        }
    }
    Ok(cards)
}
pub fn picture(server: &str, path: &str) -> Option<egui::ColorImage> {
    let buf = request(server, path, false).ok()?;
    let mut img = image::ImageReader::new(std::io::Cursor::new(buf))
        .with_guessed_format()
        .ok()?;
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(96 * 1024 * 1024);
    img.limits(limits);
    let mut decoded = img.decode().ok()?;
    if decoded.width() > 960 || decoded.height() > 960 {
        decoded = decoded.thumbnail(960, 960)
    }
    let rgba = decoded.to_rgba8();
    Some(egui::ColorImage::from_rgba_unmultiplied(
        [rgba.width() as _, rgba.height() as _],
        &rgba,
    ))
}
pub fn update(
    server: &str,
    id: &str,
    key: &str,
    value: impl std::fmt::Display,
) -> Result<(), String> {
    if !id.is_empty() {
        request(server, &format!("state/{id}/{key}/{value}"), true)?;
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn urls() {
        assert_eq!(
            base("http://127.0.0.1:8741/abc").unwrap(),
            "http://127.0.0.1:8741/abc/"
        );
        assert!(link("file:///data").is_err());
        assert!(link("https://example.org/a.m3u8?q=2").is_ok());
        assert!(base("http://server").is_err());
    }
    #[test]
    fn timing() {
        assert_eq!(clock(3787), "1:03:07");
        assert_eq!(clock(93), "1:33")
    }
}
