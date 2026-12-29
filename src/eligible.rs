use http::{
    HeaderMap, HeaderName, HeaderValue, StatusCode,
    header::{ACCEPT_ENCODING, CACHE_CONTROL, CONTENT_ENCODING, CONTENT_RANGE, CONTENT_TYPE, VARY},
    response::Parts,
};

/// Whether everything but the body allows the response to be compressed.
pub fn is_eligible(response: &Parts) -> bool {
    let headers = &response.headers;
    // A digest is of the encoded content, so it would no longer match.
    let forbidden = [
        CONTENT_ENCODING,
        CONTENT_RANGE,
        HeaderName::from_static("content-digest"),
        HeaderName::from_static("repr-digest"),
        HeaderName::from_static("digest"),
    ];
    !response.status.is_informational()
        && response.status != StatusCode::PARTIAL_CONTENT
        && !forbidden.iter().any(|name| headers.contains_key(name))
        && headers.get(CONTENT_TYPE).is_some_and(is_text)
        && !lists(headers, &CACHE_CONTROL, "no-transform")
}

/// Tells caches that the response depends on what the client accepts.
pub fn vary(headers: &mut HeaderMap) {
    if !lists(headers, &VARY, "accept-encoding") && !lists(headers, &VARY, "*") {
        headers.append(VARY, HeaderValue::from(ACCEPT_ENCODING));
    }
}

fn lists(headers: &HeaderMap, name: &HeaderName, item: &str) -> bool {
    let values = headers.get_all(name).iter();
    values
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(','))
        .any(|listed| listed.trim().eq_ignore_ascii_case(item))
}

fn is_text(content_type: &HeaderValue) -> bool {
    let Ok(content_type) = content_type.to_str() else {
        return false;
    };
    let essence = content_type.split(';').next().unwrap_or_default().trim();
    let Some((kind, subtype)) = essence.split_once('/') else {
        return false;
    };
    let subtype = subtype.to_ascii_lowercase();
    match kind.to_ascii_lowercase().as_str() {
        "text" => subtype != "event-stream",
        "application" => {
            matches!(
                subtype.as_str(),
                "json" | "javascript" | "xml" | "wasm" | "x-ndjson" | "yaml"
            ) || structured(&subtype)
        }
        "image" | "model" => structured(&subtype),
        _ => false,
    }
}

fn structured(subtype: &str) -> bool {
    ["+json", "+xml", "+yaml"]
        .iter()
        .any(|suffix| subtype.ends_with(suffix))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_text_is_worth_compressing() {
        for yes in [
            "application/json",
            "Application/JSON; charset=utf-8",
            "application/problem+json",
            "text/html;charset=utf-8",
            "image/svg+xml",
            "application/wasm",
        ] {
            assert!(is_text(&HeaderValue::from_static(yes)), "{yes}");
        }
        for no in [
            "image/png",
            "text/event-stream",
            "application/octet-stream",
            "application/grpc",
            "application/zip",
            "video/mp4",
            "json",
            "",
        ] {
            assert!(!is_text(&HeaderValue::from_static(no)), "{no}");
        }
    }
}
