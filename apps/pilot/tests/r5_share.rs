//! Row 144, reports for others to see. The report is the page that `pilot flights` writes. The SHA-256 of "abc" is the first
//! example of FIPS 180-2.

mod round9_common;
use round9_common::*;
use std::io::{Cursor, Read, Write};
use std::path::PathBuf;

const ABC: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

fn site() -> PathBuf {
    let d = folder();
    let log = (0..=10).fold("time,alt_m\n".to_string(), |a, t| a + &format!("{t},{}\n", 2 * t));
    put(&d, &[("day/a.csv", &log), ("day/limits.txt", "over the whole log\nalt_m stays <= 100 m\n"), ("a note.txt", "abc")]);
    assert_eq!(once(&d, &["flights"], &["day", "--to", "day.html"]).0, Some(0));
    d
}

fn unpack(b: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    (0..z.len()).map(|i| { let mut f = z.by_index(i).unwrap(); let mut v = vec![]; f.read_to_end(&mut v).unwrap(); (f.name().to_string(), v) }).collect()
}

fn pack(files: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
    for (n, b) in files {
        z.start_file(n.as_str(), zip::write::SimpleFileOptions::default()).unwrap();
        z.write_all(b).unwrap();
    }
    z.finish().unwrap().into_inner()
}

#[test]
fn reports_go_into_one_file_that_others_can_open_and_check() {
    let d = site();
    let (code, words, _) = once(&d, &["share"], &["day.html", "a note.txt", "--out", "p.zip", "--title", "Test day <3>", "--hide", "SN 0042"]);
    assert_eq!(code, Some(0), "{words}");
    assert!(words.contains("Nothing was sent"), "{words}");
    let files = unpack(&std::fs::read(d.join("p.zip")).unwrap());
    assert_eq!(files.iter().map(|f| f.0.as_str()).collect::<Vec<_>>(), ["index.html", "manifest.json", "day.html", "a note.txt"]);
    // What comes out is what went in, and the first page leads to it.
    assert_eq!(files[2].1, std::fs::read(d.join("day.html")).unwrap());
    let index = String::from_utf8(files[0].1.clone()).unwrap();
    for x in ["<h1>Test day &lt;3&gt;</h1>", "<a href=\"day.html\">day.html</a>", "<a href=\"a%20note.txt\">a note.txt</a>", ABC] {
        assert!(index.contains(x), "{x}: {index}");
    }
    assert!(!index.contains("http"), "the page asks nothing of the internet: {index}");
    let (code, words, j) = once(&d, &["share", "check"], &["p.zip"]);
    assert_eq!((code, j["checks"].as_array().unwrap().len()), (Some(0), 3), "{words}");

    // A file that was changed, taken out or added is found.
    let mut other = files.clone();
    other[3].1 = b"abd".to_vec();
    let less: Vec<_> = files.iter().filter(|f| f.0 != "a note.txt").cloned().collect();
    let mut more = files.clone();
    more.push(("extra.html".into(), b"x".to_vec()));
    let mut first = files.clone();
    first[0].1 = index.replace(ABC, &"0".repeat(64)).into_bytes();
    for (list, name) in [(first, "index.html"), (other, "a note.txt"), (less, "a note.txt"), (more, "extra.html")] {
        std::fs::write(d.join("q.zip"), pack(&list)).unwrap();
        let (code, words, j) = once(&d, &["share", "check"], &["q.zip"]);
        assert_eq!(code, Some(3), "{words}");
        assert_eq!(check(&j, name)["result"], "FAIL", "{words}");
    }
    assert_eq!(once(&d, &["share"], &["day.html", "--out", "p.zip", "--title", "again"]).0, Some(2), "never over a file");
}

/// A program that is ended when the test ends, also when it fails.
struct Running(std::process::Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn row_144_others_open_a_shared_report_in_their_browser() {
    use std::io::BufRead;
    let d = site();
    assert_eq!(once(&d, &["share"], &["day.html", "a note.txt", "--out", "p.zip", "--title", "Test day"]).0, Some(0));
    let mut run = Running(std::process::Command::new(env!("CARGO_BIN_EXE_pilot")).args(["share", "serve", "p.zip"]).current_dir(&d).stdout(std::process::Stdio::piped()).spawn().unwrap());
    let mut first = String::new();
    // It is held to the end: a program whose output nobody reads any more would end.
    let mut said = std::io::BufReader::new(run.0.stdout.take().unwrap());
    said.read_line(&mut first).unwrap();
    let address = first.trim().strip_prefix("Open http://").unwrap_or_else(|| panic!("{first}")).to_string();
    let (host, path) = address.split_once('/').unwrap();
    assert!(host.starts_with("127.0.0.1:") && path.len() == 33 && path.ends_with('/'), "{address}");
    let ask = |how: &str, path: &str| -> (String, Vec<u8>) {
        let mut s = std::net::TcpStream::connect(host).unwrap();
        write!(s, "{how} /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
        let mut b: Vec<u8> = vec![];
        s.read_to_end(&mut b).unwrap();
        let cut = b.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (String::from_utf8(b[..cut].to_vec()).unwrap(), b[cut + 4..].to_vec())
    };
    // The first page, and each report behind the link that stands on it, byte for byte.
    let (head, page) = ask("GET", path);
    let page = String::from_utf8(page).unwrap();
    assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains("text/html") && page.contains("<a href=\"a%20note.txt\">"), "{head} {page}");
    for (link, file, sort) in [("day.html", "day.html", "text/html"), ("a%20note.txt", "a note.txt", "text/plain")] {
        let (head, body) = ask("GET", &format!("{path}{link}"));
        assert!(head.starts_with("HTTP/1.1 200 OK") && head.contains(sort), "{head}");
        assert_eq!(body, std::fs::read(d.join(file)).unwrap(), "{file}");
    }
    // Nothing without the key, nothing beside the pack, and nobody writes.
    for lost in ["", "day.html", &path[..32], &format!("{path}p.zip"), &format!("{path}../p.zip"), &format!("{path}limits.txt")] {
        assert!(ask("GET", lost).0.starts_with("HTTP/1.1 404"), "{lost}");
    }
    assert!(ask("POST", path).0.starts_with("HTTP/1.1 405"));
    // A pack that was changed is not shown to anyone.
    let mut files = unpack(&std::fs::read(d.join("p.zip")).unwrap());
    files[3].1 = b"abd".to_vec();
    std::fs::write(d.join("q.zip"), pack(&files)).unwrap();
    let (code, words) = run_words(&d, &["share", "serve", "q.zip"]);
    assert!(code == Some(2) && words.contains("not shown to others"), "{words}");
    for bad in [&["share", "serve", "p.zip", "--port", "70000"][..], &["share", "serve"], &["share", "day.html", "--lan", "--out", "z.zip", "--title", "T"]] {
        assert_eq!(run_words(&d, bad).0, Some(2), "{bad:?}");
    }
}

/// `pilot share serve` with these arguments: the program, what it goes on to say, and the host and the path that it printed first.
fn serving(d: &std::path::Path, more: &[&str]) -> (Running, std::io::BufReader<std::process::ChildStdout>, String, String) {
    use std::io::BufRead;
    let mut run = Running(std::process::Command::new(env!("CARGO_BIN_EXE_pilot")).args(["share", "serve", "p.zip"]).args(more).current_dir(d).stdout(std::process::Stdio::piped()).spawn().unwrap());
    let mut said = std::io::BufReader::new(run.0.stdout.take().unwrap());
    let mut first = String::new();
    said.read_line(&mut first).unwrap();
    let address = first.trim().strip_prefix("Open http://").unwrap_or_else(|| panic!("{first}")).to_string();
    let (host, path) = address.split_once('/').unwrap();
    (run, said, host.to_string(), path.to_string())
}

/// One question to a host: the head of the answer and what follows it.
fn question(host: &str, how: &str, path: &str) -> (String, Vec<u8>) {
    let mut s = std::net::TcpStream::connect(host).unwrap_or_else(|e| panic!("{host}: {e}"));
    s.set_read_timeout(Some(std::time::Duration::from_secs(20))).unwrap();
    write!(s, "{how} /{path} HTTP/1.1\r\nHost: {host}\r\n\r\n").unwrap();
    let mut b: Vec<u8> = vec![];
    s.read_to_end(&mut b).unwrap();
    let cut = b.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    (String::from_utf8(b[..cut].to_vec()).unwrap(), b[cut + 4..].to_vec())
}

/// The address of this computer in its network, or None when it has only its own loopback. Nothing is sent: a UDP socket that is
/// joined to an address only learns which way it would go. 198.51.100.1 is an address for examples (RFC 5737).
fn in_a_network() -> Option<std::net::IpAddr> {
    let s = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("198.51.100.1:9").ok()?;
    s.local_addr().ok().map(|a| a.ip()).filter(|a| !a.is_loopback() && !a.is_unspecified())
}

/// With --lan the report is asked for over the address of this computer in its network, the one that a colleague types. The question
/// comes from this same computer: a firewall between two computers is not part of the test.
#[test]
fn row_144_others_in_the_network_open_a_shared_report_and_a_stranger_does_not() {
    let d = site();
    assert_eq!(once(&d, &["share"], &["day.html", "a note.txt", "--out", "p.zip", "--title", "Test day"]).0, Some(0));
    let Some(own) = in_a_network() else {
        // Written past the test runner, which keeps the words of a test that passes to itself.
        std::io::stderr().write_all(b"\n\nROW 144 IS NOT PROVEN ON THIS COMPUTER: it has only its loopback address, so --lan could not be opened over a network address.\nRun this test on a computer in a network: cargo test -p pilot --test r5_share\n\n").unwrap();
        let (code, words) = run_words(&d, &["share", "serve", "p.zip", "--lan"]);
        assert!(code == Some(2) && words.contains("no address in a network"), "{words}");
        return;
    };
    let (_run, mut said, host, path) = serving(&d, &["--lan"]);
    assert_eq!(host.rsplit_once(':').unwrap().0, own.to_string(), "the address that is printed is the one in the network");
    let mut second = String::new();
    std::io::BufRead::read_line(&mut said, &mut second).unwrap();
    assert!(second.contains("in the same network can read these reports") && second.contains("not encrypted"), "{second}");
    // Who has the whole address sees the first page and every report, byte for byte.
    let (head, page) = question(&host, "GET", &path);
    assert!(head.starts_with("HTTP/1.1 200 OK") && String::from_utf8(page).unwrap().contains("<a href=\"day.html\">"), "{head}");
    for (link, file) in [("day.html", "day.html"), ("a%20note.txt", "a note.txt")] {
        let (head, body) = question(&host, "GET", &format!("{path}{link}"));
        assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
        assert_eq!(body, std::fs::read(d.join(file)).unwrap(), "{file}");
    }
    // Who knows only the computer and its port gets nothing: no key, a key with one letter changed, and half a key.
    let wrong = format!("{}{}", if path.starts_with('0') { '1' } else { '0' }, &path[1..]);
    for lost in ["", "day.html", &wrong, &format!("{wrong}day.html"), &path[..16], &format!("{path}p.zip")] {
        let (head, body) = question(&host, "GET", lost);
        assert!(head.starts_with("HTTP/1.1 404"), "{lost}: {head}");
        assert!(!String::from_utf8_lossy(&body).contains("day.html") && !String::from_utf8_lossy(&body).contains(&path[..32]), "{lost}");
    }
    assert!(question(&host, "POST", &path).0.starts_with("HTTP/1.1 405"));
    // Without --lan nobody in the network can even connect.
    let (_alone, _words, host, _) = serving(&d, &[]);
    let port: u16 = host.strip_prefix("127.0.0.1:").unwrap_or_else(|| panic!("{host}")).parse().unwrap();
    assert!(std::net::TcpStream::connect_timeout(&(own, port).into(), std::time::Duration::from_secs(5)).is_err(), "{own}:{port} is open without --lan");
}

fn run_words(d: &std::path::Path, args: &[&str]) -> (Option<i32>, String) {
    let o = ask(d, args, &[]);
    (o.status.code(), String::from_utf8_lossy(&o.stderr).into_owned())
}

#[test]
fn what_must_not_leave_stays_and_a_log_is_no_report() {
    let d = site();
    put(&d, &[("serial.md", "Aircraft sn 0042 & more"), ("page.html", "<p>A &amp; B Survey</p>"), ("track.csv", "time,lat,lon\n0,51.0,-1.0\n1,51.1,-1.0\n2,51.2,-1.0\n"), ("f.ulg", "ULog"), ("p.pdf", "%PDF"), ("empty.txt", ""), ("INDEX.html", "x")]);
    for (args, why) in [
        (vec!["serial.md", "--title", "T", "--hide", "SN 0042"], "serial.md has"),
        (vec!["page.html", "--title", "T", "--hide", "a & b"], "page.html has"),
        (vec!["day.html", "--title", "For SN 0042", "--hide", "sn 0042"], "the title"),
        (vec!["p.pdf", "--title", "T", "--hide", "SN 0042"], "cannot be searched"),
        (vec!["track.csv", "--title", "T"], "a log with positions"),
        (vec!["f.ulg", "--title", "T"], "only reports"),
        (vec!["empty.txt", "--title", "T"], "it is empty"),
        (vec!["day.html", "day.html", "--title", "T"], "in the pack already"),
        (vec!["INDEX.html", "--title", "T"], "in the pack already"),
        (vec!["day.html"], "--title is needed"),
        (vec!["gone.html", "--title", "T"], "gone.html"),
    ] {
        let (code, words, _) = once(&d, &["share"], &[&args[..], &["--out", "no.zip"]].concat());
        assert!(code == Some(2) && words.contains(why), "{why}: {code:?} {words}");
        assert!(!d.join("no.zip").exists(), "{why}");
    }
    std::fs::write(d.join("x.zip"), "no zip").unwrap();
    assert_eq!(once(&d, &["share", "check"], &["x.zip"]).0, Some(2));
}
