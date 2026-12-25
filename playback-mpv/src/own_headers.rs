//! Some sources only play for who sends certain headers along. Stremio leaves that to its server
//! on this computer: `http://127.0.0.1:11470/proxy/d=ORIGIN&h=NAME%3AVALUE/path?query`. Ours
//! decodes such a link before it takes it apart, and then says it's none. But MPV can send
//! headers too, also with every part of a playlist, so it gets the real link and the headers.

use url::form_urlencoded;

use crate::actor::is_remote;

/// The real link behind one to our own server, and the headers for it.
pub(crate) fn direct(url: &str) -> Option<(String, Vec<String>)> {
    let (server, rest) = url.split_once("/proxy/")?;
    if is_remote(server) || server.strip_prefix("http://")?.contains('/') {
        return None;
    }
    let (how, path) = rest.split_once('/')?;
    let mut origin = None;
    let mut headers = Vec::new();
    for (key, value) in form_urlencoded::parse(how.as_bytes()) {
        match key.as_ref() {
            "d" => origin = Some(value.into_owned()),
            "h" => headers.extend(header(&value)),
            _ => {}
        }
    }
    Some((format!("{}/{path}", origin?), headers))
}

/// One of them as FFmpeg wants it. Which part of a file it asks for stays its own business.
fn header(text: &str) -> Option<String> {
    const FFMPEGS_OWN: [&str; 6] = [
        "range",
        "host",
        "connection",
        "accept-encoding",
        "content-length",
        "transfer-encoding",
    ];
    let (name, value) = text.split_once(':')?;
    let (name, value) = (name.trim(), value.trim());
    let fine = !name.is_empty()
        && !text.contains(['\r', '\n', '\0'])
        && !FFMPEGS_OWN.contains(&name.to_ascii_lowercase().as_str());
    fine.then(|| format!("{name}: {value}"))
}

/// The link for somebody who takes nothing but a link, VLC or a television: one that our server
/// understands after it was decoded.
pub fn for_others(url: &str) -> String {
    if direct(url).is_none() {
        return url.to_owned();
    }
    match url.split_once('?') {
        Some((path, query)) => format!("{}?{query}", path.replace('%', "%25")),
        None => url.replace('%', "%25"),
    }
}

#[cfg(test)]
mod tests {
    use super::{direct, for_others};
    use crate::is_remote;

    const LINK: &str = "http://127.0.0.1:11470/proxy/d=https%3A%2F%2Fa.example%3A8443&h=User-Agent%3AMozilla%2F5.0+%28KHTML%2C+like+Gecko%29&h=Referer%3Ahttps%3A%2F%2Fb.example%2F%3Fx%3D1%26y%3D2&h=Range%3Abytes%3D0-&r=Content-Type%3Avideo%2Fmp4/a%20film/1%2F2.mkv?d=1&t=a%2Bb";

    #[test]
    fn a_source_with_headers_is_asked_directly() {
        let (link, headers) = direct(LINK).unwrap();
        assert_eq!(link, "https://a.example:8443/a%20film/1%2F2.mkv?d=1&t=a%2Bb");
        assert_eq!(
            headers,
            [
                "User-Agent: Mozilla/5.0 (KHTML, like Gecko)",
                "Referer: https://b.example/?x=1&y=2",
            ]
        );
        assert!(is_remote(LINK));
    }

    #[test]
    fn other_links_stay_what_they_are() {
        for link in [
            "https://a.example/proxy/d=https%3A%2F%2Fb.example/film.mkv",
            "https://a.example/proxy/stream?d=https%3A%2F%2Fb.example",
            "http://127.0.0.1:11470/0123456789abcdef0123456789abcdef01234567/0",
            "http://127.0.0.1:11470/a/proxy/d=x/1",
            "C:\\films\\proxy\\d=1\\film.mkv",
        ] {
            assert!(direct(link).is_none(), "{link}");
            assert_eq!(for_others(link), link);
        }
    }

    #[test]
    fn nobody_adds_a_header_of_his_own() {
        let link = "http://127.0.0.1:11470/proxy/d=https%3A%2F%2Fa.example&h=A%3Ab%0D%0AX%3Ay&h=%3Ab/f";
        assert_eq!(direct(link), Some(("https://a.example/f".to_owned(), Vec::new())));
    }

    #[test]
    fn our_server_gets_back_what_it_was_sent() {
        let link = for_others(LINK);
        // It decodes the path once, and leaves what comes after the question mark.
        assert_eq!(link.replace("%25", "%"), LINK);
        assert!(link.contains("d=https%253A%252F%252Fa.example"));
        assert!(link.ends_with("?d=1&t=a%2Bb"));
    }
}
