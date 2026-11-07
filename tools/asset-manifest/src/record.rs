//! Finds the list. A small loopback server hands a browser the built page and the client's whole
//! patch chain, and writes each name it is asked for to the manifest as it goes.
//!
//! It answers 404 for `__index`, which is the point: the engine then asks about every name by `HEAD`
//! or `GET` instead of from memory, so a `contains` that is never followed by a read is seen too.
//! Those names have to be in the export's index, or the engine would take the other branch.
//!
//! This is a development tool and serves the client's files, so it binds to 127.0.0.1 only.

use std::collections::BTreeSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{Ipv4Addr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use anyhow::{Context, Result};
use benilla_formats::Chain;

use crate::{INDEX_FILE, checked_name, parse_manifest, render_manifest};

/// What a recording says it is: the names one browser session asked for, to set beside the derived
/// list, never committed in its place (spec 01 §4.7).
const RECORDED_HEADER: &str = "Client files a browser asked for while `just asset-record` served it.\nNames only, nothing from the client. Compare with files.txt; README.md says how.";

/// Where a request's path leads.
#[derive(Debug, PartialEq, Eq)]
pub enum Route {
    /// A client file, in its one spelling.
    Client(String),
    /// The name list, which recording withholds.
    Index,
    /// A file of the built page, relative to its folder.
    Page(String),
    /// Nothing this server serves.
    Refused,
}

/// Reads a request's path, without its query string.
pub fn route(target: &str) -> Route {
    let path = target.split(['?', '#']).next().unwrap_or_default();
    let decoded = percent_decode(path);
    let Some(rest) = decoded.strip_prefix('/') else {
        return Route::Refused;
    };
    if let Some(name) = rest.strip_prefix("data/") {
        if name == INDEX_FILE {
            return Route::Index;
        }
        return checked_name(name).map_or(Route::Refused, Route::Client);
    }
    let page = if rest.is_empty() { "index.html" } else { rest };
    checked_name(page).map_or(Route::Refused, Route::Page)
}

fn percent_decode(path: &str) -> String {
    let bytes = path.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        let hex = (bytes[at] == b'%')
            .then(|| path.get(at + 1..at + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                at += 3;
            }
            None => {
                out.push(bytes[at]);
                at += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The type a module script and a streamed wasm insist on.
fn content_type(file: &str) -> &'static str {
    match file.rsplit('.').next() {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript",
        Some("wasm") => "application/wasm",
        _ => "application/octet-stream",
    }
}

struct Recording {
    chain: Chain,
    page: PathBuf,
    manifest: PathBuf,
    names: Mutex<BTreeSet<String>>,
}

impl Recording {
    /// Adds a name the client has. A name it lacks is a miss the index will answer, not a file.
    fn note(&self, name: &str) -> Result<()> {
        let mut names = self.names.lock().unwrap_or_else(PoisonError::into_inner);
        if names.insert(name.to_owned()) {
            println!("asset-manifest: {} files, new: {name}", names.len());
            fs::write(&self.manifest, render_manifest(RECORDED_HEADER, &names))
                .with_context(|| format!("writing {}", self.manifest.display()))?;
        }
        Ok(())
    }

    fn answer(&self, method: &str, target: &str, stream: &mut TcpStream) -> Result<()> {
        let body = match route(target) {
            Route::Client(name) if self.chain.contains(&name) => {
                self.note(&name)?;
                Some((self.chain.read(&name)?, "application/octet-stream"))
            }
            Route::Page(file) => fs::read(self.page.join(&file))
                .ok()
                .map(|body| (body, content_type(&file))),
            Route::Client(_) | Route::Index | Route::Refused => None,
        };
        let (status, length, kind) = match &body {
            Some((bytes, kind)) => ("200 OK", bytes.len(), *kind),
            None => ("404 Not Found", 0, "text/plain"),
        };
        write!(
            stream,
            "HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {length}\r\n\
             Cache-Control: no-store\r\nConnection: close\r\n\r\n"
        )?;
        if let Some((bytes, _)) = body
            && method != "HEAD"
        {
            stream.write_all(&bytes)?;
        }
        Ok(())
    }

    fn serve(&self, mut stream: TcpStream) -> Result<()> {
        let mut reader = BufReader::new(stream.try_clone()?);
        let mut request = String::new();
        reader.read_line(&mut request)?;
        // The headers mean nothing here, but they must be read before the socket closes.
        let mut header = String::new();
        while reader.read_line(&mut header)? > 2 {
            header.clear();
        }
        let mut parts = request.split_whitespace();
        let (Some(method), Some(target)) = (parts.next(), parts.next()) else {
            return Ok(());
        };
        self.answer(method, target, &mut stream)
    }
}

/// Serves until the process is stopped. Names already in `manifest` stay, so runs add up.
pub fn run(data: &Path, page: &Path, manifest: &Path, port: u16) -> Result<()> {
    let existing = fs::read_to_string(manifest).unwrap_or_default();
    let recording = Arc::new(Recording {
        chain: Chain::open(data).with_context(|| format!("opening {}", data.display()))?,
        page: page.to_owned(),
        manifest: manifest.to_owned(),
        names: Mutex::new(parse_manifest(&existing)?),
    });
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .with_context(|| format!("binding 127.0.0.1:{port}"))?;
    println!(
        "asset-manifest: recording on http://localhost:{port}/ into {}",
        manifest.display()
    );
    for stream in listener.incoming() {
        let stream = stream?;
        let recording = Arc::clone(&recording);
        thread::spawn(move || {
            if let Err(error) = recording.serve(stream) {
                eprintln!("asset-manifest: {error:#}");
            }
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // [ARCH-070] The same paths a static server sees, so what is recorded is what gets exported.
    #[test]
    fn a_data_request_routes_to_its_one_spelling() {
        assert_eq!(
            route("/data/World/WMO/a%20b.wmo"),
            Route::Client("world/wmo/a b.wmo".into())
        );
        assert_eq!(
            route("/data/World%5CWMO%5Ca.wmo"),
            Route::Client("world/wmo/a.wmo".into())
        );
    }

    // Withheld, or the engine would answer `contains` from memory and nothing would be recorded.
    #[test]
    fn the_index_is_withheld() {
        assert_eq!(route("/data/__index"), Route::Index);
    }

    #[test]
    fn a_page_request_loses_its_query_string() {
        assert_eq!(route("/"), Route::Page("index.html".into()));
        assert_eq!(
            route("/index.html?dungeon=rfc&walk-secs=20"),
            Route::Page("index.html".into())
        );
        assert_eq!(route("/spike.js"), Route::Page("spike.js".into()));
    }

    #[test]
    fn a_request_cannot_leave_either_folder() {
        for bad in ["/../secret", "/data/../../secret", "/%2e%2e/secret", "nope"] {
            assert_eq!(route(bad), Route::Refused, "{bad}");
        }
    }

    #[test]
    fn a_broken_escape_stays_as_written() {
        assert_eq!(route("/a%zz"), Route::Page("a%zz".into()));
        assert_eq!(route("/a%2"), Route::Page("a%2".into()));
    }
}
