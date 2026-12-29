use crate::encoding::{AVAILABLE, Encoding};
use http::{HeaderMap, header::ACCEPT_ENCODING};

/// The encoding to use, following RFC 9110, section 12.5.3.
pub fn preferred(headers: &HeaderMap) -> Option<Encoding> {
    let accepted = || {
        let values = headers.get_all(ACCEPT_ENCODING).iter();
        values
            .filter_map(|value| value.to_str().ok())
            .flat_map(|value| value.split(','))
            .map(weighted)
    };
    let weight = |is: &dyn Fn(&str) -> bool| accepted().find(|(name, _)| is(name)).map(|w| w.1);

    let others = weight(&|name| name == "*");
    let mut best = None;
    for &encoding in AVAILABLE {
        let weight = weight(&|name| encoding.is(name)).or(others).unwrap_or(0);
        // On a tie, the first one stays.
        if weight > best.map_or(0, |(_, best)| best) {
            best = Some((encoding, weight));
        }
    }
    let plain = weight(&|name| name.eq_ignore_ascii_case("identity")).unwrap_or(0);
    best.filter(|(_, weight)| *weight >= plain).map(|(e, _)| e)
}

/// The name and its weight, in thousandths. What makes no sense weighs nothing.
fn weighted(item: &str) -> (&str, u16) {
    let mut parts = item.split(';');
    let name = parts.next().unwrap_or_default().trim();
    let weight = parts.find_map(|parameter| {
        let (key, value) = parameter.split_once('=')?;
        key.trim()
            .eq_ignore_ascii_case("q")
            .then(|| thousandths(value.trim()))
    });
    (name, weight.unwrap_or(1000))
}

fn thousandths(value: &str) -> u16 {
    let (whole, decimals) = value.split_once('.').unwrap_or((value, ""));
    if decimals.len() > 3 || !decimals.bytes().all(|b| b.is_ascii_digit()) {
        return 0;
    }
    let decimals = format!("{decimals:0<3}").parse().unwrap_or(0);
    match whole {
        "0" => decimals,
        "1" if decimals == 0 => 1000,
        _ => 0,
    }
}

#[cfg(all(test, feature = "gzip", feature = "zstd"))]
mod tests {
    use super::{Encoding::*, *};
    use http::HeaderValue;

    fn check(values: &[&'static str]) -> Option<Encoding> {
        let mut headers = HeaderMap::new();
        for value in values {
            headers.append(ACCEPT_ENCODING, HeaderValue::from_static(value));
        }
        preferred(&headers)
    }

    #[test]
    fn chooses_what_the_client_prefers() {
        for (expected, values) in [
            (Some(Zstd), &["gzip, deflate, br, zstd"][..]),
            (Some(Gzip), &["gzip, deflate, br"]),
            (Some(Gzip), &["GZip"]),
            (Some(Gzip), &["x-gzip"]),
            (Some(Gzip), &["zstd;q=0.5, gzip;q=0.8"]),
            (Some(Gzip), &["zstd; q=0.5 , gzip ; Q=0.501"]),
            (Some(Zstd), &["gzip;q=1.000", "zstd"]),
            (Some(Zstd), &["*"]),
            (Some(Gzip), &["zstd;q=0, *;q=0.1"]),
            (Some(Gzip), &["gzip;q=0.5, identity;q=0.5"]),
            (Some(Zstd), &["br, zstd;q=0.001"]),
        ] {
            assert_eq!(check(values), expected, "{values:?}");
        }
    }

    #[test]
    fn does_not_impose_an_encoding() {
        for values in [
            &[][..],
            &[""],
            &["br, deflate"],
            &["identity"],
            &["gzip;q=0"],
            &["gzip;q=0.000, zstd;q=0"],
            &["*;q=0"],
            &["identity, gzip;q=0.5"],
            &["gzip;q=2"],
            &["gzip;q=-1"],
            &["gzip;q=0.12345"],
            &["gzip;q=+1"],
            &["gzip;q="],
            &["gzipped, zstandard"],
            &[",;,;q=1"],
        ] {
            assert_eq!(check(values), None, "{values:?}");
        }
    }
}
