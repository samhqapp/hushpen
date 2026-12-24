//! GIF search at KLIPY (https://klipy.com), once the person turned it on. KLIPY gets the words typed
//! into the search and, like every server, the phone's network address. It gets no user id, no
//! language and no report of what was sent.

use crate::MobileError;
use hushpen_store::net::client::{Answer, Client, Failure};
use hushpen_store::net::policy::Policy;
use serde_json::Value;
use std::sync::Arc;

const API: &str = "https://api.klipy.com/api/v1";
const PAGE_BYTES: u64 = 1024 * 1024;
const FILE_BYTES: u64 = 8 * 1024 * 1024;
/// A preview above this size is too slow for a tile. The next smaller one takes its place, and one
/// that turns out larger than KLIPY said is not loaded to its end.
const PREVIEW_BYTES: u32 = 600 * 1024;
const BLUR: &str = "data:image/jpeg;base64,";

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GifFile {
    pub url: String,
    /// 0 when KLIPY did not say.
    pub bytes: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct Gif {
    pub id: String,
    pub title: String,
    pub width: u32,
    pub height: u32,
    /// A very small JPEG in Base64, to show until the preview is here.
    pub blur: Option<String>,
    /// A moving WebP for the grid.
    pub preview: Option<GifFile>,
    /// The GIF to send: one that loads fast, and a sharper one.
    pub small: Option<GifFile>,
    pub sharp: Option<GifFile>,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Record)]
pub struct GifPage {
    /// In KLIPY's order, which a list must keep.
    pub gifs: Vec<Gif>,
    pub more: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, uniffi::Error)]
pub enum GifError {
    /// No connection, or no answer in time.
    Unreachable,
    /// KLIPY did not take the key.
    Refused,
    /// Too many requests for now.
    Busy {
        seconds: u32,
    },
    Failed,
}

impl std::fmt::Display for GifError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unreachable => formatter.write_str("KLIPY did not answer"),
            Self::Refused => formatter.write_str("KLIPY refused the key"),
            Self::Busy { seconds } => write!(formatter, "KLIPY asks to wait {seconds} s"),
            Self::Failed => formatter.write_str("KLIPY sent no usable answer"),
        }
    }
}

impl std::error::Error for GifError {}

/// Keep one while the search is open, so its connections serve the next request too.
#[derive(uniffi::Object)]
pub struct GifSearch {
    client: Client,
    base: String,
}

#[uniffi::export]
impl GifSearch {
    #[uniffi::constructor]
    pub fn new(key: String) -> Result<Arc<Self>, MobileError> {
        Self::at(API, &key, Policy::gif_search())
    }

    /// The first page is 1. Without words it brings what is popular now.
    pub fn page(&self, query: String, page: u32) -> Result<GifPage, GifError> {
        let query = query.trim();
        let page = page.to_string();
        let mut fields = vec![
            ("page", page.as_str()),
            ("per_page", "24"),
            ("content_filter", "high"),
            ("format_filter", "webp,gif"),
        ];
        let list = if query.is_empty() {
            "trending"
        } else {
            fields.push(("q", query));
            "search"
        };
        let url = format!("{}/gifs/{list}", self.base);
        parse(&body(self.client.get(&url, &fields, None, PAGE_BYTES))?)
    }

    /// Loads the picture of a tile. The URL comes from a page and stays as it is.
    pub fn preview(&self, url: String) -> Result<Vec<u8>, GifError> {
        self.load(&url, PREVIEW_BYTES.into())
    }

    /// Loads a GIF to send.
    pub fn file(&self, url: String) -> Result<Vec<u8>, GifError> {
        self.load(&url, FILE_BYTES)
    }
}

impl GifSearch {
    fn load(&self, url: &str, most: u64) -> Result<Vec<u8>, GifError> {
        match body(self.client.get(url, &[], None, most)) {
            Ok(bytes) if is_picture(&bytes) => Ok(bytes),
            // A file that is gone says nothing about the key.
            Ok(_) | Err(GifError::Refused) => Err(GifError::Failed),
            Err(error) => Err(error),
        }
    }

    fn at(api: &str, key: &str, hosts: Policy) -> Result<Arc<Self>, MobileError> {
        let fits = (8..=128).contains(&key.len())
            && key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'));
        if !fits {
            return Err(MobileError::invalid("The KLIPY key is not valid."));
        }
        Ok(Arc::new(Self {
            client: Client::gifs(hosts),
            base: format!("{api}/{key}"),
        }))
    }
}

fn body(answer: Result<Answer, Failure>) -> Result<Vec<u8>, GifError> {
    let answer = answer.map_err(|failure| match failure {
        Failure::Timeout | Failure::Unreachable => GifError::Unreachable,
        Failure::Blocked | Failure::TooLarge => GifError::Failed,
    })?;
    match answer.status {
        200..300 => Ok(answer.body),
        // The key is part of the address, so KLIPY answers 404 to a wrong one.
        401 | 403 | 404 => Err(GifError::Refused),
        429 => Err(GifError::Busy {
            seconds: answer.retry_after.unwrap_or(60).clamp(1, 3600),
        }),
        _ => Err(GifError::Failed),
    }
}

fn parse(body: &[u8]) -> Result<GifPage, GifError> {
    let value: Value = serde_json::from_slice(body).map_err(|_| GifError::Failed)?;
    if value.get("result").and_then(Value::as_bool) == Some(false) {
        return Err(GifError::Refused);
    }
    let page = value.get("data").ok_or(GifError::Failed)?;
    let items = page
        .get("data")
        .and_then(Value::as_array)
        .ok_or(GifError::Failed)?;
    Ok(GifPage {
        gifs: items.iter().filter_map(gif).collect(),
        more: page.get("has_next").and_then(Value::as_bool) == Some(true),
    })
}

fn gif(item: &Value) -> Option<Gif> {
    let files = item.get("file")?;
    let of = |size: &str, format: &str| files.get(size)?.get(format).cloned();
    let (width, height) = ["sm", "xs", "md", "hd"]
        .iter()
        .flat_map(|size| [of(size, "webp"), of(size, "gif")])
        .flatten()
        .map(|entry| (number(&entry, "width"), number(&entry, "height")))
        .find(|(width, height)| *width > 0 && *height > 0)
        .unwrap_or((1, 1));
    Some(Gif {
        id: match item.get("id")? {
            Value::String(id) => id.clone(),
            id => id.to_string(),
        },
        title: item
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(120)
            .collect(),
        width,
        height,
        blur: item
            .get("blur_preview")
            .and_then(Value::as_str)
            .and_then(|blur| blur.strip_prefix(BLUR))
            .map(str::to_owned),
        preview: ["sm", "xs"]
            .iter()
            .filter_map(|size| file(&of(size, "webp")?))
            .find(|file| file.bytes <= PREVIEW_BYTES),
        small: ["sm", "xs"].iter().find_map(|size| file(&of(size, "gif")?)),
        sharp: of("md", "gif").and_then(|entry| file(&entry)),
    })
}

fn file(entry: &Value) -> Option<GifFile> {
    Some(GifFile {
        url: entry.get("url")?.as_str()?.to_owned(),
        bytes: number(entry, "size"),
    })
}

fn number(entry: &Value, name: &str) -> u32 {
    entry
        .get(name)
        .and_then(Value::as_u64)
        .and_then(|number| u32::try_from(number).ok())
        .unwrap_or(0)
}

fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(b"GIF8")
        || (bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP".as_slice()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use hushpen_store::net::test_server::{TestServer, respond};
    use serde_json::json;

    const KEY: &str = "test-key_1234";

    fn search(server: &TestServer) -> Arc<GifSearch> {
        GifSearch::at(&server.url("/api/v1"), KEY, Policy::loopback()).unwrap()
    }

    fn entry(url: &str, side: u32, size: u32) -> Value {
        json!({ "url": url, "width": side, "height": side / 2, "size": size })
    }

    fn item(id: u32, webp: u32) -> Value {
        json!({
            "id": id, "slug": "a-cat", "title": "A cat", "type": "gif",
            "blur_preview": "data:image/jpeg;base64,/9j/4AAQ",
            "file": {
                "hd": { "gif": entry("hd.gif", 498, 2_600_000) },
                "md": { "gif": entry("md.gif", 498, 1_400_000) },
                "sm": { "gif": entry("sm.gif", 220, 200_000), "webp": entry("sm.webp", 220, webp) },
                "xs": { "gif": entry("xs.gif", 90, 60_000), "webp": entry("xs.webp", 90, 35_000) },
            },
        })
    }

    fn page(items: &[Value], more: bool) -> Vec<u8> {
        json!({ "result": true, "data": { "data": items, "current_page": 1, "per_page": 24, "has_next": more } })
            .to_string()
            .into_bytes()
    }

    #[test]
    fn a_search_sends_the_words_and_nothing_about_the_person() {
        let server =
            TestServer::start(|_, stream| respond(stream, "200 OK", &[], &page(&[], false)));
        let gifs = search(&server);
        gifs.page("  happy birthday & más ".into(), 2).unwrap();
        gifs.page(" ".into(), 1).unwrap();
        let seen = server.seen();
        let same = "per_page=24&content_filter=high&format_filter=webp%2Cgif";
        assert_eq!(
            seen.iter()
                .map(|request| request.path.as_str())
                .collect::<Vec<_>>(),
            [
                format!(
                    "/api/v1/{KEY}/gifs/search?page=2&{same}&q=happy%20birthday%20%26%20m%C3%A1s"
                ),
                format!("/api/v1/{KEY}/gifs/trending?page=1&{same}"),
            ]
        );
        for request in &seen {
            let mut names: Vec<_> = request.headers.iter().map(|(name, _)| name).collect();
            names.sort();
            assert_eq!(names, ["accept", "accept-encoding", "host", "user-agent"]);
            assert_eq!(request.header("user-agent"), Some("Hushpen"));
        }
    }

    #[test]
    fn a_page_keeps_the_order_and_picks_a_file_for_each_use() {
        let body = page(
            &[
                item(7, 117_000),
                item(3, 900_000),
                json!({ "id": 5, "file": {} }),
            ],
            true,
        );
        let page = parse(&body).unwrap();
        assert!(page.more);
        let ids: Vec<_> = page.gifs.iter().map(|gif| gif.id.as_str()).collect();
        assert_eq!(ids, ["7", "3", "5"]);
        let of = |file: &Option<GifFile>| file.clone().map(|file| (file.url, file.bytes));
        let first = &page.gifs[0];
        assert_eq!((first.width, first.height), (220, 110));
        assert_eq!(first.title, "A cat");
        assert_eq!(first.blur.as_deref(), Some("/9j/4AAQ"));
        assert_eq!(of(&first.preview), Some(("sm.webp".into(), 117_000)));
        assert_eq!(of(&first.small), Some(("sm.gif".into(), 200_000)));
        assert_eq!(of(&first.sharp), Some(("md.gif".into(), 1_400_000)));
        assert_eq!(
            of(&page.gifs[1].preview),
            Some(("xs.webp".into(), 35_000)),
            "a slow preview"
        );
        let bare = &page.gifs[2];
        assert_eq!((bare.width, bare.height), (1, 1));
        assert_eq!(
            (&bare.preview, &bare.small, &bare.blur),
            (&None, &None, &None)
        );
    }

    #[test]
    fn each_refusal_says_what_the_keyboard_can_do() {
        for (status, body, error) in [
            ("404 Not Found", r#"{"result":false}"#, GifError::Refused),
            ("200 OK", r#"{"result":false}"#, GifError::Refused),
            ("429 Too Many Requests", "", GifError::Busy { seconds: 60 }),
            ("500 Internal Server Error", "", GifError::Failed),
            ("200 OK", "<html>", GifError::Failed),
        ] {
            let server =
                TestServer::start(move |_, stream| respond(stream, status, &[], body.as_bytes()));
            assert_eq!(
                search(&server).page("cat".into(), 1).unwrap_err(),
                error,
                "{status} {body}"
            );
        }
        let gone = TestServer::start(|_, _| ());
        assert_eq!(
            search(&gone).page("cat".into(), 1).unwrap_err(),
            GifError::Unreachable
        );
    }

    #[test]
    fn a_file_must_be_a_picture_from_klipy() {
        let server = TestServer::start(|request, stream| {
            let (status, body): (_, &[u8]) = match request.path.as_str() {
                "/a.gif?x=1" => ("200 OK", b"GIF89a..."),
                "/a.webp" => ("200 OK", b"RIFF\x10\0\0\0WEBPVP8X"),
                "/gone.gif" => ("404 Not Found", b""),
                _ => ("200 OK", b"<html>sign in to this Wi-Fi</html>"),
            };
            respond(stream, status, &[], body);
        });
        let gifs = search(&server);
        assert_eq!(gifs.file(server.url("/a.gif?x=1")).unwrap(), b"GIF89a...");
        assert!(gifs.file(server.url("/a.webp")).is_ok());
        for path in ["/page", "/gone.gif"] {
            assert_eq!(
                gifs.file(server.url(path)).unwrap_err(),
                GifError::Failed,
                "{path}"
            );
        }
        let real = GifSearch::new(KEY.into()).unwrap();
        assert_eq!(
            real.file(server.url("/a.gif")).unwrap_err(),
            GifError::Failed
        );
        assert_eq!(server.seen().len(), 4);
    }

    #[test]
    fn a_preview_larger_than_klipy_said_is_not_loaded() {
        let server = TestServer::start(|request, stream| {
            let more = usize::from(request.path == "/large.webp");
            let mut body = b"RIFF\x10\0\0\0WEBPVP8X".to_vec();
            body.resize(PREVIEW_BYTES as usize + more, 0);
            respond(stream, "200 OK", &[], &body);
        });
        let gifs = search(&server);
        assert!(gifs.preview(server.url("/fits.webp")).is_ok());
        assert_eq!(
            gifs.preview(server.url("/large.webp")).unwrap_err(),
            GifError::Failed
        );
        assert!(gifs.file(server.url("/large.webp")).is_ok());
    }

    #[test]
    fn a_key_with_other_characters_never_reaches_a_url() {
        for key in [
            "",
            "short",
            "../../../etc/passwd",
            "key?with=query",
            "key with space",
        ] {
            assert!(GifSearch::new(key.into()).is_err(), "{key}");
        }
    }
}
