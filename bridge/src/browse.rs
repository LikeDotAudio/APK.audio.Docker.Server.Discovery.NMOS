// Part of the APK.audio project — http://APK.audio — made by Anthony Kuzub
// MIT Licence. Free, for everyone, for ever. Full text in LICENSE at the root.
//! The same JSON, rendered so a person can walk the tree by clicking.
//!
//! # What this module owns
//!
//! One pure function — `render` — turning a `(path, status, body)` that
//! `nodeapi::route` already decided into an HTML page, and `wants_html`, the
//! one bit of `Accept` parsing that chooses between the two representations.
//! It renders; it never routes, and it must not: a link this file draws that
//! `route` would 404 is a bug in this file, not a new endpoint.
//!
//! # Why it exists
//!
//! `nmos-cpp` content-negotiates every one of its APIs — ask for `text/html`
//! and the registry, the Query API and the mock node all answer with the JSON
//! marked up, child paths as anchors. A browser pointed at any of them crawls.
//! This node answered `application/json` to everything, so the one API on the
//! bench that describes OUR bench was the one you could not click through, and
//! the discovery ladder it goes to the trouble of serving had to be walked by
//! retyping the address bar.
//!
//! # Two rules beyond what nmos-cpp does, and why
//!
//! `nmos-cpp` links exactly two things: a listing entry ending in `/`, and a
//! string that is already a URI. Those are here. The third is ours: an IS-04
//! resource is a graph held together by `device_id`, `flow_id`, `source_id`,
//! `parents` and `subscription`, and a reader following that graph by hand is
//! copying a UUID into the address bar every hop. Those fields are anchors
//! here, which is the difference between a page you read and a crawler.
//!
//! The collection an id belongs to comes from the FIELD NAME, never from the
//! value — a UUID does not say what it identifies. `parents` is the exception
//! that proves it: the same field name means source ids on a Source and flow
//! ids on a Flow, so it resolves against the collection being rendered.
//!
//! # No templating, and no styling worth the name
//!
//! Same argument as `nodeapi`'s hand-written HTTP: the Dockerfile builds with
//! `context: .` and every dependency has to be fetchable at image-build time.
//! This is a debugging surface for whoever is standing at the bench, not a
//! front end — `APK:FrontEnd` is where a designed view of this data belongs.

use serde_json::Value;

/// Does this request want the page rather than the document?
///
/// Deliberately crude. A browser sends `text/html` first in a long q-list; a
/// controller, `curl` and the AMWA testing tool send `application/json` or
/// `*/*`. Ranking the q-values would change no answer any client on this bench
/// actually produces, and `*/*` MUST stay JSON — that is what a client with no
/// opinion gets, and every automated reader here has no opinion.
pub fn wants_html(accept: &str) -> bool {
    accept
        .split(',')
        .map(|part| part.split(';').next().unwrap_or_default().trim())
        .any(|media| media.eq_ignore_ascii_case("text/html"))
}

/// Where the ids in one field lead, given the collection being rendered.
///
/// `None` means "not a reference" — the vast majority of fields, including
/// every label, tag and transport parameter.
fn target_collection<'a>(key: &str, here: Option<&'a str>) -> Option<&'a str> {
    match key {
        "device_id" => Some("devices"),
        "source_id" => Some("sources"),
        "flow_id" => Some("flows"),
        "sender_id" => Some("senders"),
        "receiver_id" => Some("receivers"),
        // A resource's own id is a link only from the collection listing, where
        // it is the way in to the single-resource view. On that view it would
        // be a link to the page you are on.
        "id" | "parents" => here,
        _ => None,
    }
}

/// The context a value is rendered in: enough to turn a string into an href.
struct Where {
    /// The request path with exactly one trailing slash, so a relative listing
    /// entry is `dir + entry`.
    dir: String,
    /// `/x-nmos/node/vX.Y`, the root every id reference is resolved against.
    base: String,
    /// The collection this path is inside, if any. `self` is not one.
    here: Option<String>,
}

impl Where {
    fn of(path: &str) -> Where {
        let base = format!("/x-nmos/node/{}", crate::nmos::API_VERSION);
        let trimmed = path.trim_end_matches('/');
        let here = trimmed
            .strip_prefix(&base)
            .map(|rest| rest.trim_start_matches('/'))
            .and_then(|rest| rest.split('/').next())
            .filter(|name| crate::nodeapi::COLLECTIONS.contains(name))
            .map(str::to_string);
        Where { dir: format!("{trimmed}/"), base, here }
    }

    /// The href for a string value, or `None` if it is just text.
    fn href(&self, key: Option<&str>, value: &str) -> Option<String> {
        // Already a URI: the `controls` and `endpoints` hrefs, and the `ws://`
        // one an IS-07 device offers. Externality is tested on `://` and never
        // on the scheme — see CLAUDE.md §1, a repo path parses as one.
        if value.contains("://") {
            return Some(value.to_string());
        }
        // A listing entry: the discovery ladder's rungs and the collection
        // names under the versioned root. Relative, exactly as served.
        if value.ends_with('/') && !value.starts_with('/') {
            return Some(format!("{}{}", self.dir, value));
        }
        let key = key?;
        // The node is `self/`, not a collection — an id would 404.
        if key == "node_id" {
            return Some(format!("{}/self", self.base));
        }
        let collection = target_collection(key, self.here.as_deref())?;
        // A null `sender_id` arrives as Value::Null and never reaches here; an
        // empty string would produce a link to the collection, which is a lie
        // about a resource existing.
        if value.is_empty() {
            return None;
        }
        Some(format!("{}/{}/{}", self.base, collection, value))
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(c),
        }
    }
    out
}

/// One JSON value, pretty-printed into `out` with anchors where `Where` says.
///
/// `key` is the field this value was found under — the only thing that decides
/// whether a UUID is a link — and it survives one level down into an array so
/// that `parents` and `endpoints` are resolved on their entries.
fn value(v: &Value, key: Option<&str>, depth: usize, place: &Where, out: &mut String) {
    let pad = "  ".repeat(depth + 1);
    let close = "  ".repeat(depth);
    match v {
        Value::String(s) => {
            let text = escape(s);
            match place.href(key, s) {
                Some(href) => out.push_str(&format!(
                    "<span class=\"s\">\"<a href=\"{}\">{}</a>\"</span>",
                    escape(&href),
                    text
                )),
                None => out.push_str(&format!("<span class=\"s\">\"{text}\"</span>")),
            }
        }
        Value::Null => out.push_str("<span class=\"k\">null</span>"),
        Value::Bool(b) => out.push_str(&format!("<span class=\"k\">{b}</span>")),
        Value::Number(n) => out.push_str(&format!("<span class=\"n\">{n}</span>")),
        Value::Array(items) if items.is_empty() => out.push_str("[]"),
        Value::Array(items) => {
            out.push_str("[\n");
            for (i, item) in items.iter().enumerate() {
                out.push_str(&pad);
                value(item, key, depth + 1, place, out);
                if i + 1 < items.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&close);
            out.push(']');
        }
        Value::Object(fields) if fields.is_empty() => out.push_str("{}"),
        Value::Object(fields) => {
            out.push_str("{\n");
            for (i, (name, field)) in fields.iter().enumerate() {
                out.push_str(&pad);
                out.push_str(&format!("<span class=\"f\">\"{}\"</span>: ", escape(name)));
                value(field, Some(name), depth + 1, place, out);
                if i + 1 < fields.len() {
                    out.push(',');
                }
                out.push('\n');
            }
            out.push_str(&close);
            out.push('}');
        }
    }
}

/// The path itself, as links — the way back up, which the JSON never carries.
fn breadcrumb(path: &str) -> String {
    let mut out = String::from("<a href=\"/\">/</a>");
    let mut walked = String::new();
    for segment in path.trim_matches('/').split('/').filter(|s| !s.is_empty()) {
        walked.push('/');
        walked.push_str(segment);
        out.push_str(&format!(
            "<a href=\"{}/\">{}</a>/",
            escape(&walked),
            escape(segment)
        ));
    }
    out
}

/// The whole page. `status` is shown rather than only sent, because a 404 that
/// renders as a styled document otherwise looks like a resource.
pub fn render(path: &str, status: u16, body: &Value) -> String {
    let place = Where::of(path);
    let mut json = String::new();
    value(body, None, 0, &place, &mut json);
    format!(
        "<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\
<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\
<title>{title} — APK:audio NMOS Node</title><style>\
:root {{ color-scheme: light dark; }}\
body {{ font-family: ui-monospace, Menlo, Consolas, monospace; margin: 1.5rem; line-height: 1.45; }}\
nav {{ font-size: 1.1rem; padding-bottom: .5rem; border-bottom: 1px solid rgba(128,128,128,.35); }}\
nav a {{ text-decoration: none; }}\
nav a:hover {{ text-decoration: underline; }}\
.status {{ float: right; color: {status_colour}; font-size: .9rem; }}\
pre {{ margin-top: 1rem; white-space: pre-wrap; word-break: break-word; }}\
.f {{ color: #8250df; }} .s {{ color: #a2431f; }} .n, .k {{ color: #0a58ca; }}\
@media (prefers-color-scheme: dark) {{ .f {{ color: #d2a8ff; }} .s {{ color: #ffa657; }} .n, .k {{ color: #79c0ff; }} }}\
</style></head><body>\n\
<nav><span class=\"status\">{status} {reason}</span>{crumbs}</nav>\n\
<pre>{json}</pre>\n</body></html>\n",
        title = escape(path),
        status_colour = if status == 200 { "#1a7f37" } else { "#cf222e" },
        reason = crate::nodeapi::reason(status),
        crumbs = breadcrumb(path),
        json = json,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_browser_gets_html_and_everything_else_gets_json() {
        // The exact strings: Firefox's, curl's, and what a Query API client
        // sends. Only the first is a person.
        assert!(wants_html("text/html,application/xhtml+xml,application/xml;q=0.9,*/*;q=0.8"));
        assert!(!wants_html("*/*"));
        assert!(!wants_html("application/json"));
        assert!(!wants_html(""));
    }

    #[test]
    fn the_ladder_rungs_are_relative_links() {
        // What the screenshot of `/` was missing: `["x-nmos/"]` as an anchor.
        let page = render("/", 200, &json!(["x-nmos/"]));
        assert!(page.contains("<a href=\"/x-nmos/\">x-nmos/</a>"), "{page}");
        let page = render("/x-nmos/node/v1.3/", 200, &json!(["self/", "devices/"]));
        assert!(page.contains("href=\"/x-nmos/node/v1.3/devices/\""), "{page}");
    }

    #[test]
    fn a_collection_listing_links_each_resource_by_its_own_id() {
        let page = render(
            "/x-nmos/node/v1.3/devices",
            200,
            &json!([{ "id": "dev-1", "label": "APK:audio:HAL_Fader" }]),
        );
        assert!(page.contains("href=\"/x-nmos/node/v1.3/devices/dev-1\""), "{page}");
    }

    #[test]
    fn a_resource_does_not_link_its_own_id_from_its_own_page() {
        // `here` is the collection, so `id` would resolve — to this page. A
        // link back to itself is how a crawler looks finished when it is not.
        let page = render("/x-nmos/node/v1.3/devices/dev-1", 200, &json!({ "id": "dev-1" }));
        assert!(!page.contains("<a href=\"/x-nmos/node/v1.3/devices/dev-1/dev-1\""), "{page}");
    }

    #[test]
    fn the_graph_between_resources_is_walkable() {
        let page = render(
            "/x-nmos/node/v1.3/senders/snd-1",
            200,
            &json!({
                "device_id": "dev-1",
                "flow_id": "flw-1",
                "subscription": { "receiver_id": "rcv-1", "active": true }
            }),
        );
        for href in [
            "/x-nmos/node/v1.3/devices/dev-1",
            "/x-nmos/node/v1.3/flows/flw-1",
            "/x-nmos/node/v1.3/receivers/rcv-1",
        ] {
            assert!(page.contains(&format!("href=\"{href}\"")), "missing {href} in {page}");
        }
    }

    #[test]
    fn parents_resolve_against_the_collection_being_read() {
        // The same field name, two meanings. A Flow's parents are Flows.
        let page = render(
            "/x-nmos/node/v1.3/flows/flw-2",
            200,
            &json!({ "parents": ["flw-1"] }),
        );
        assert!(page.contains("href=\"/x-nmos/node/v1.3/flows/flw-1\""), "{page}");
    }

    #[test]
    fn the_node_reference_goes_to_self_and_not_to_a_collection() {
        // There is no `/nodes/` on a Node API. Linking one would 404 every
        // resource's first field.
        let page = render("/x-nmos/node/v1.3/devices/dev-1", 200, &json!({ "node_id": "node-1" }));
        assert!(page.contains("href=\"/x-nmos/node/v1.3/self\""), "{page}");
        assert!(!page.contains("/nodes/"), "{page}");
    }

    #[test]
    fn a_null_subscription_is_not_a_link() {
        let page = render(
            "/x-nmos/node/v1.3/receivers/rcv-1",
            200,
            &json!({ "subscription": { "sender_id": null, "active": false } }),
        );
        assert!(!page.contains("/senders/"), "{page}");
    }

    #[test]
    fn a_label_that_looks_like_markup_cannot_become_markup() {
        // Labels come off the bus, and the bus is written by whatever is on it.
        let page = render(
            "/x-nmos/node/v1.3/devices",
            200,
            &json!([{ "label": "<script>alert(1)</script>" }]),
        );
        assert!(!page.contains("<script>alert"), "{page}");
        assert!(page.contains("&lt;script&gt;"), "{page}");
    }

    #[test]
    fn every_path_offers_the_way_back_up() {
        let page = render("/x-nmos/node/v1.3/devices/dev-1", 404, &json!({ "code": 404 }));
        assert!(page.contains("href=\"/x-nmos/node/\""), "{page}");
        assert!(page.contains("404 Not Found"), "{page}");
    }
}
