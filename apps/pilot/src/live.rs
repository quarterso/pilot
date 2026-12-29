//! `pilot live --rules RULES.txt` (rows 110 and 111): the telemetry of a flight while it is flown, held against your rules, with a
//! call when one is broken, and recorded as a telemetry log that every other command of Pilot reads afterwards.
//!
//! It listens on this computer only (127.0.0.1), where a ground station forwards its MAVLink stream to, and it never sends
//! anything: nothing that Pilot does here can reach the vehicle.

use std::collections::BTreeMap;
use std::io::Write;
use std::net::UdpSocket;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::calc::{self, num, Check, Res};
use crate::field::{self, Args, Dim};
use crate::{dialect, records, tlog};
use serde_json::json;

pub const HELP: &str = "pilot live --rules RULES.txt [--port 14445] [--record FLIGHT.tlog] [--for 20 min] [--json]
  Let your ground station forward its MAVLink stream to 127.0.0.1 and the port (QGroundControl: Application Settings, MAVLink forwarding; Mission Planner: MAVLink mirror, UDP client). Pilot only listens, on this computer, and sends nothing, neither to the ground station nor to the vehicle.
  RULES.txt: `Rule: low battery | BAT.Volt < 14.2 | 2 s | land now` (a name, a signal with its limit, for how long, what is called out), `Silence: 3 s | link lost, watch the aircraft`, and last `End: N`. The signals have the names of `pilot flight` on a telemetry log: BAT.Volt, BAT.Curr, ATT.Roll, ATT.Pitch, GPS.NSats, GPS.HDop, GPS.Spd, CTUN.Alt (above the home), VIBE.VibeX, MODE.ModeNum. The rule says what is wrong.
  A call is printed once when a rule is broken and once when it holds again; so are the errors that the vehicle itself reports. --record writes every packet with the time at which it came, never over a file: open it afterwards with `pilot flight`, `pilot flights` or in the window. Without --for it runs until ctrl-c, and what was recorded stays.
  A packet that Pilot reads and whose checksum is wrong is thrown away and not recorded. Only the first vehicle that is heard is watched; a second one on the link is said, and then the answer is Not checked at best. A call can come late or not at all, since telemetry is lost and delayed. The pilot watches the aircraft and decides. Do not use this for safety decisions.
  exit 0 no call, 3 a rule was broken, the telemetry was silent or the vehicle reported an error, 5 something never came or cannot be told, 2 bad input";

#[derive(Debug, Clone)]
struct Rule {
    name: String,
    signal: String,
    op: String,
    limit: f64,
    long: f64,
    say: String,
    /// Since when it is broken, and whether that was called.
    since: Option<f64>,
    called: bool,
    calls: usize,
    /// When its signal came last, and the longest wait for it.
    last: Option<f64>,
    wait: f64,
}

/// What is known while the flight goes on. It has no clock and no socket of its own, so it can be tested.
pub struct Watch {
    rules: Vec<Rule>,
    silence: Option<(f64, String)>,
    /// The last heartbeat of the vehicle, as a packet of a log: with it the reader knows whose packets the others are.
    beat: Option<Vec<u8>>,
    /// When telemetry of the vehicle came first, and when it came last.
    first: Option<f64>,
    last: Option<f64>,
    silent: bool,
    silences: usize,
    pub packets: usize,
    errors: usize,
    /// A heartbeat of a different vehicle came too.
    others: bool,
    latest: BTreeMap<String, f64>,
}

/// The CRC_EXTRA of the messages that `tlog` reads. Worked out from their fields in MAVLink's common.xml and minimal.xml
/// (opened 2026-12-24) in the way of its guide, and held to a real recording in tests/r5_live.rs.
pub(crate) fn extra(id: u32) -> Option<u8> {
    Some(match id {
        0 => 50,
        1 => 124,
        22 => 220,
        24 => 24,
        30 => 39,
        33 => 104,
        36 => 222,
        241 => 90,
        253 => 83,
        _ => return None,
    })
}

/// Whether the checksum of a whole packet is right (CRC-16/MCRF4XX over all behind the first byte, and CRC_EXTRA). None for a
/// message that Pilot does not read. `f` begins with the packet and can go on behind it.
pub(crate) fn sound(f: &[u8]) -> Option<bool> {
    let (id, head) = if f[0] == 0xFE { (u32::from(f[5]), 6) } else { (u32::from(f[7]) | u32::from(f[8]) << 8 | u32::from(f[9]) << 16, 10) };
    let end = head + usize::from(f[1]);
    let last = [extra(id)?];
    let crc = dialect::crc(dialect::crc(0xFFFF, &f[1..end]), &last);
    Some(crc.to_le_bytes() == [f[end], f[end + 1]])
}

/// The number of the vehicle that sent a packet.
fn sender(f: &[u8]) -> u8 {
    if f[0] == 0xFE { f[3] } else { f[5] }
}

/// The number of the part of the vehicle that sent a packet.
fn component(f: &[u8]) -> u8 {
    if f[0] == 0xFE { f[4] } else { f[6] }
}

/// Signals that a heartbeat carries.
fn of_beat(name: &str) -> bool {
    ["MODE.", "ARM.", "vehicle_status."].iter().any(|p| name.starts_with(p))
}

/// The MAVLink packets of one datagram, without what is no whole packet or has a wrong checksum.
pub fn frames(d: &[u8]) -> Vec<&[u8]> {
    let (mut out, mut at) = (vec![], 0);
    while at + 8 <= d.len() {
        let (head, len) = match d[at] {
            0xFE => (6, usize::from(d[at + 1])),
            0xFD => (10, usize::from(d[at + 1]) + if d[at + 2] & 1 != 0 { 13 } else { 0 }),
            _ => {
                at += 1;
                continue;
            }
        };
        let end = at + head + len + 2;
        if end > d.len() {
            break;
        }
        if sound(&d[at..end]) != Some(false) {
            out.push(&d[at..end]);
        }
        at = end;
    }
    out
}

/// A packet behind its time, as ground stations write a telemetry log.
fn timed(us: u64, frame: &[u8]) -> Vec<u8> {
    [&us.to_be_bytes()[..], frame].concat()
}

/// Whether a packet is a heartbeat of an autopilot.
fn is_beat(f: &[u8]) -> bool {
    let (id, body) = if f[0] == 0xFE { (u32::from(f[5]), &f[6..f.len() - 2]) } else { (u32::from(f[7]) | u32::from(f[8]) << 8 | u32::from(f[9]) << 16, &f[10..f.len() - 2]) };
    id == 0 && body.len() > 5 && body[5] != 8
}

impl Watch {
    pub fn new(file: &str) -> Result<Watch, String> {
        let mut w = Watch { rules: vec![], silence: None, beat: None, first: None, last: None, silent: false, silences: 0, packets: 0, errors: 0, others: false, latest: BTreeMap::new() };
        for l in records::load(file, &["rule", "silence"])? {
            let at = |e: String| format!("{file}: line {}: {e}", l.n);
            let time = |t: &str| field::qty(t, &[Dim::Time], "the time").map(|q| q.si);
            if l.key == "silence" {
                l.want(2, "Silence: 3 s | what is called out").map_err(|e| format!("{file}: {e}"))?;
                if w.silence.is_some() {
                    return Err(at("Silence is written twice".into()));
                }
                let long = time(&l.f[0]).map_err(at)?;
                if !(long > 0.) {
                    return Err(at("the time of Silence is above 0. Without the line nothing is called when the link is lost".into()));
                }
                w.silence = Some((long, l.f[1].clone()));
                continue;
            }
            l.want(4, "Rule: low battery | BAT.Volt < 14.2 | 2 s | land now").map_err(|e| format!("{file}: {e}"))?;
            let c: Vec<&str> = l.f[1].split_whitespace().collect();
            let [signal, op, limit] = c.as_slice() else { return Err(at(format!("\"{}\": write a signal, one of < <= > >=, and a number", l.f[1]))) };
            if !["<", "<=", ">", ">="].contains(op) {
                return Err(at(format!("\"{op}\" is not one of < <= > >=")));
            }
            let limit = calc::number(limit).ok_or_else(|| at(format!("\"{limit}\" is not a number")))?;
            let long = time(&l.f[2]).map_err(at)?;
            if long < 0. || w.rules.iter().any(|r| r.name == l.f[0]) {
                return Err(at("a time is not below 0, and each rule has its own name".into()));
            }
            w.rules.push(Rule { name: l.f[0].clone(), signal: signal.to_string(), op: op.to_string(), limit, long, say: l.f[3].clone(), since: None, called: false, calls: 0, last: None, wait: 0. });
        }
        if w.rules.is_empty() {
            return Err(format!("{file}: it has no Rule line"));
        }
        Ok(w)
    }

    /// The packets that came at `t` seconds: what is called out.
    pub fn feed(&mut self, t: f64, packets: &[&[u8]]) -> Vec<String> {
        const T0: u64 = 1_700_000_000_000_000;
        let mut out = vec![];
        for f in packets.iter().filter(|f| is_beat(f)) {
            match self.beat.as_deref().map(|b| (sender(b), component(b))) {
                Some((ours, _)) if ours != sender(f) => self.others = true,
                // Component 1 is the autopilot. A camera or a companion computer beside it has a heartbeat too.
                Some((_, 1)) if component(f) != 1 => {}
                _ => self.beat = Some(f.to_vec()),
            }
        }
        // Without a heartbeat it is not known whose packets these are.
        let Some(beat) = &self.beat else { return out };
        let (ours, part) = (sender(beat), component(beat));
        let mut text = timed(T0, beat);
        for (i, f) in packets.iter().enumerate() {
            text.extend(timed(T0 + 1 + i as u64, f));
        }
        let Ok(log) = tlog::read(&text) else { return out };
        // The heartbeat that was put in front says nothing new.
        let beats = packets.iter().any(|f| is_beat(f) && sender(f) == ours && component(f) == part);
        let new = beats || log.signals.keys().any(|k| !of_beat(k)) || !log.messages.is_empty();
        if !new {
            return out;
        }
        self.packets += packets.len();
        if self.silent {
            self.silent = false;
            out.push(format!("{} s  BACK    telemetry again after {} s", num(t), num(t - self.last.unwrap_or(0.))));
        }
        self.last = Some(t);
        let first = *self.first.get_or_insert(t);
        for m in log.messages.iter().filter(|m| m.level <= 3) {
            self.errors += 1;
            out.push(format!("{} s  VEHICLE {}", num(t), m.text));
        }
        for (k, s) in &log.signals {
            // A blank is a value that the vehicle does not know.
            if let Some(v) = s.v.iter().rev().find(|v| v.is_finite()) {
                self.latest.insert(k.clone(), *v);
            }
        }
        for r in &mut self.rules {
            // The mode of the old heartbeat in front is no new sample of it.
            if !beats && of_beat(&r.signal) {
                continue;
            }
            let Some(s) = log.signals.get(&r.signal) else { continue };
            let Some(v) = s.v.iter().rev().copied().find(|v| v.is_finite()) else { continue };
            // A signal that begins long after the others was not watched until then.
            r.wait = r.wait.max(t - r.last.unwrap_or(first));
            r.last = Some(t);
            let broken = match r.op.as_str() { "<" => v < r.limit, "<=" => v <= r.limit, ">" => v > r.limit, _ => v >= r.limit };
            if !broken {
                if r.called {
                    out.push(format!("{} s  OK      {}: {} is {}", num(t), r.name, r.signal, num(v)));
                }
                (r.since, r.called) = (None, false);
                continue;
            }
            let since = *r.since.get_or_insert(t);
            if !r.called && t - since >= r.long - 1e-9 {
                (r.called, r.calls) = (true, r.calls + 1);
                out.push(format!("{} s  CALL    {}: {} is {} ({} {}): {}", num(t), r.name, r.signal, num(v), r.op, num(r.limit), r.say));
            }
        }
        out
    }

    /// Nothing may have come for too long, also when nothing came at all: a wrong port looks like a quiet flight.
    pub fn tick(&mut self, t: f64) -> Option<String> {
        let (limit, say) = self.silence.as_ref()?;
        let last = self.last.unwrap_or(0.);
        if self.silent || t - last <= *limit {
            return None;
        }
        self.silent = true;
        self.silences += 1;
        Some(format!("{} s  CALL    no telemetry for {} s: {say}", num(t), num(t - last)))
    }

    /// The answer at the end, `t` seconds after the start.
    pub fn checks(&self, t: f64) -> Vec<Check> {
        let most = self.silence.as_ref().map_or(5., |s| s.0);
        let mut out: Vec<Check> = self.rules.iter().map(|r| match r.last {
            _ if r.calls > 0 => Check::new(&r.name, Res::Fail, format!("called {} time(s): {} {} {}", r.calls, r.signal, r.op, num(r.limit))),
            None => Check::new(&r.name, Res::Not, format!("{} never came", r.signal)),
            Some(_) if r.since.is_some() => Check::new(&r.name, Res::Not, format!("{} was beyond its limit when the watch ended, and not yet for {} s", r.signal, num(r.long))),
            Some(l) if r.wait.max(t - l) > most => Check::new(&r.name, Res::Not, format!("{} was silent for {} s", r.signal, num(r.wait.max(t - l)))),
            Some(_) => Check::new(&r.name, Res::Pass, format!("{} came at least every {} s and was never beyond its limit for {} s", r.signal, num(r.wait.max(t - r.last.unwrap_or(t))), num(r.long))),
        }).collect();
        if self.silences > 0 {
            out.push(Check::new("Telemetry", Res::Fail, format!("silent {} time(s) for more than {} s", self.silences, num(most))));
        }
        if self.others {
            out.push(Check::new("Other vehicles", Res::Not, "a second vehicle sends on this link, and only the first one was watched"));
        }
        if self.errors > 0 {
            out.push(Check::new("Vehicle", Res::Fail, format!("it reported {} error(s)", self.errors)));
        }
        out
    }
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--rules", "--port", "--record", "--for"], &["--json"])?;
    if !a.pos.is_empty() {
        return Err(format!("\"{}\" is not a flag of live", a.pos[0]));
    }
    let mut w = Watch::new(a.one("--rules")?.ok_or("--rules is needed: what is called out")?)?;
    let port = match a.whole("--port", 0.)? {
        None => 14445,
        Some(p) => u16::try_from(p).map_err(|_| "--port is from 0 to 65535, and 0 takes a free one".to_string())?,
    };
    let long = a.q("--for", &[Dim::Time])?.map(|q| field::positive(q, "--for").map(|q| q.si)).transpose()?;
    // This computer only: nothing from a network comes in here.
    let socket = UdpSocket::bind(("127.0.0.1", port)).map_err(|e| format!("port {port} of this computer cannot be listened to: {e}"))?;
    socket.set_read_timeout(Some(Duration::from_millis(100))).map_err(|e| e.to_string())?;
    let mut record = match a.one("--record")? {
        None => None,
        Some(f) => {
            if !std::path::Path::new(f).extension().is_some_and(|e| e.eq_ignore_ascii_case("tlog")) {
                return Err("--record ends with .tlog".into());
            }
            Some((f, std::fs::File::create_new(f).map_err(|e| format!("{f} was not written: {e}"))?))
        }
    };
    let quiet = a.has("--json");
    // The calls go to stderr with --json, so that what is printed stays one answer.
    let say = |s: &str| if quiet { eprintln!("{s}") } else { println!("{s}"); let _ = std::io::stdout().flush(); };
    say(&format!("Listening on 127.0.0.1:{}. Pilot sends nothing. The pilot watches the aircraft and decides", socket.local_addr().map_err(|e| e.to_string())?.port()));
    let start = Instant::now();
    let mut buffer = vec![0u8; 65_536];
    let mut lost = None;
    while long.is_none_or(|l| start.elapsed().as_secs_f64() < l) {
        let got = match socket.recv_from(&mut buffer) {
            Ok((n, _)) => n,
            Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted | std::io::ErrorKind::ConnectionReset) => 0,
            Err(e) => return Err(format!("the port cannot be read any more: {e}")),
        };
        let t = start.elapsed().as_secs_f64();
        let packets = frames(&buffer[..got]);
        if let (Some((name, f)), false) = (&mut record, packets.is_empty()) {
            let us = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_micros() as u64);
            let all: Vec<u8> = packets.iter().enumerate().flat_map(|(i, p)| timed(us + i as u64, p)).collect();
            // A full disk must not stop the watch: it is said, and the calls go on.
            if let Err(e) = f.write_all(&all) {
                let words = format!("{name} is not written any more: {e}");
                say(&words);
                lost = Some(words);
                record = None;
            }
        }
        if !packets.is_empty() {
            w.feed(t, &packets).iter().for_each(|s| say(s));
        }
        if let Some(s) = w.tick(t) {
            say(&s);
        }
    }
    let mut checks = w.checks(start.elapsed().as_secs_f64());
    checks.extend(lost.map(|l| Check::new("Record", Res::Not, l)));
    let mut notes = vec![format!("{} packets in {} s", w.packets, num(start.elapsed().as_secs_f64()))];
    notes.extend(record.map(|r| format!("Recorded: {}. Open it with pilot flight {}", r.0, r.0)));
    Ok(calc::show("Live telemetry", &notes, &checks, json!({"packets": w.packets, "latest": w.latest}), quiet))
}
