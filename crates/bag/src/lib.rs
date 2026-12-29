//! Recordings of robots. An MCAP file, a ROS 1 bag or a ROS 2 recording in SQLite holds messages of many kinds, and says itself how each is built. So
//! every number in it can be taken out as a channel over time, also of messages that nobody here has heard of.

mod crc;
mod db3;
mod known;
mod proto;
mod ros;
mod tape;

use std::collections::{BTreeMap, BTreeSet, HashMap, hash_map::DefaultHasher};
use std::hash::Hasher;
use std::io::{Read, Seek};
use std::path::Path;

use tape::{PIECE, Stop, Tape};

/// What this crate leaves to others: the packing of chunks, and JSON.
#[derive(Clone, Copy)]
pub struct Helpers {
    /// The kind ("lz4", "zstd", "bz2"), the bytes, and how many there will be.
    pub unpack: fn(&str, &[u8], usize) -> Result<Vec<u8>, String>,
    /// The numbers of a message in JSON, with their paths. One NaN with no path says that the message is no JSON.
    pub json: fn(&[u8]) -> Vec<(String, f64)>,
}

/// What a pass over a file is asked for: the numbers of the topics that can be read, or, with `raw`, only a [`Print`] of
/// each topic that cannot, and of the topics with the names in `raw`.
#[derive(Clone, Copy)]
pub(crate) struct Ask<'a> {
    pub help: Helpers,
    pub raw: Option<&'a BTreeSet<String>>,
}

impl From<Helpers> for Ask<'_> {
    fn from(help: Helpers) -> Self {
        Ask { help, raw: None }
    }
}

/// The messages of one topic, as a number made from their bytes and their times since the recording
/// began. Two that are equal are of the same messages in the same order.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Print {
    pub topic: String,
    pub kind: String,
    pub count: u64,
    hash: u64,
}

/// A number over time.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Channel {
    /// "/odom.pose.pose.position.x"
    pub name: String,
    /// Seconds since the recording began.
    pub t: Vec<f64>,
    pub v: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Topic {
    pub name: String,
    /// "nav_msgs/msg/Odometry"
    pub kind: String,
    pub count: u64,
    /// Why its messages could not be read.
    pub closed: Option<String>,
}

/// A line that the robot wrote.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub t: f64,
    /// 10 for details, 20 a note, 30 a warning, 40 an error, 50 the end.
    pub level: u8,
    pub who: String,
    pub text: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bag {
    /// Nanoseconds since 1970 at the first message.
    pub start: u64,
    pub seconds: f64,
    pub topics: Vec<Topic>,
    pub channels: Vec<Channel>,
    pub lines: Vec<Line>,
    pub facts: BTreeMap<String, String>,
    /// What is wrong with the file, the first of it that was met.
    pub doubt: Option<String>,
    /// Messages can be missing anywhere in the time that was read, and not only behind the last one.
    pub holes: bool,
    /// The topics of which some messages are not built as the file says: numbers of them can be missing.
    pub broken: Vec<String>,
    /// What was left out on purpose, so that nobody looks for it.
    pub left: Vec<String>,
    /// The topics that were read and have more than their numbers show, sorted: text, a list of more than 32 values, or numbers
    /// that had no room.
    pub partly: Vec<String>,
    /// The topics that [`passed_over`] was asked for, sorted. Only filled for [`passed_over`].
    pub prints: Vec<Print>,
}

/// Bytes that are read from the front, and that say when they are at their end.
#[derive(Clone, Copy)]
pub(crate) struct Cut<'a>(pub &'a [u8]);

impl<'a> Cut<'a> {
    pub fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).and_then(|b| b.try_into().ok()).map(u16::from_le_bytes)
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).and_then(|b| b.try_into().ok()).map(u32::from_le_bytes)
    }

    pub fn u64(&mut self) -> Option<u64> {
        self.take(8).and_then(|b| b.try_into().ok()).map(u64::from_le_bytes)
    }

    pub fn text(&mut self) -> Option<String> {
        let n = self.u32()? as usize;
        self.take(n).map(|b| String::from_utf8_lossy(b).into_owned())
    }
}

/// Where numbers are put while messages are read.
#[derive(Default)]
pub(crate) struct Sink {
    pub channels: Vec<Channel>,
    by: HashMap<String, usize>,
    pub t: f64,
    /// A number had no room any more.
    full: bool,
    /// A number had a name too long to keep.
    long: bool,
    /// The message that is read now has something that is in no channel. See [`Bag::partly`].
    pub passed: bool,
    /// The bytes of the numbers, the lines of text, the descriptions and the facts so far, and the most that are kept. Without a
    /// most, all are.
    kept: usize,
    most: Option<usize>,
    /// There were more. The recording is refused then, so that nothing is left out in silence.
    over: bool,
    /// The joints of each topic of JointState, in the order in which they were first named. Two nodes can write one topic,
    /// each with its own connection, or one can change its order: `position[0]` is always the joint that was named first.
    pub joints: BTreeMap<String, Vec<String>>,
}

/// More channels than this are no table that a person can use.
const MOST: usize = 20_000;
/// The bytes of a topic's name that are kept. It stands in front of every number of the topic, and each name is kept
/// twice: a topic of 1 MB over 20,000 numbers was 40 GB (hunt of 23 December).
const TOPIC: usize = 256;
/// A longer name of a number, with its topic and its path, is not kept.
const NAME: usize = 1_024;
/// The bytes of message descriptions that are read for all channels together. Channels can share one, and each reads it.
const DESCRIBED: usize = 64 << 20;

/// The bytes that are kept of one recording: its numbers, its lines of text, how its messages are built, and its metadata.
const KEPT: usize = 2_000_000_000;
/// One number and its time.
const NUMBER: usize = 16;
/// What each metadata entry takes beside its letters: two texts of three words each.
const ENTRY: usize = 2 * size_of::<String>();
/// What stands before the data of a message in an MCAP file: its channel, its place and its two times.
const MESSAGE: u64 = 22;
const LONG: &str = "a record of it is larger than 2 GB, and it was not read";

/// The first bytes of a topic's name, cut between two letters.
pub(crate) fn topic_name(mut s: String) -> String {
    if s.len() > TOPIC {
        let mut n = TOPIC;
        while !s.is_char_boundary(n) {
            n -= 1;
        }
        s.truncate(n);
    }
    s
}

impl Sink {
    /// The place of a channel, made when it is new.
    pub fn slot(&mut self, name: &str) -> usize {
        if let Some(i) = self.by.get(name) {
            return *i;
        }
        if name.len() > NAME {
            self.long = true;
            return usize::MAX;
        }
        if self.channels.len() >= MOST {
            self.full = true;
            return usize::MAX;
        }
        self.channels.push(Channel { name: name.into(), ..Channel::default() });
        self.by.insert(name.into(), self.channels.len() - 1);
        self.channels.len() - 1
    }

    /// Which joint each place in the lists of this topic is, in words. None when no message named them.
    pub fn joints_of(&self, topic: &str) -> Option<String> {
        let known = self.joints.get(topic).filter(|k| !k.is_empty())?;
        Some(known.iter().enumerate().map(|(i, n)| format!("[{i}] {n}")).collect::<Vec<_>>().join(", "))
    }

    pub fn put(&mut self, slot: usize, v: f64) {
        if slot >= self.channels.len() {
            self.passed = true;
        } else if self.room(NUMBER) {
            let c = &mut self.channels[slot];
            c.t.push(self.t);
            c.v.push(v);
        }
    }

    /// Whether `n` more bytes are kept, and counts them.
    fn room(&mut self, n: usize) -> bool {
        self.over |= self.most.is_some_and(|most| self.kept.saturating_add(n) > most);
        if !self.over {
            self.kept += n;
        }
        !self.over
    }

    /// Something that was counted is not kept any more.
    fn free(&mut self, n: usize) {
        self.kept = self.kept.saturating_sub(n);
    }
}

enum Reader {
    Ros(ros::Layout),
    Proto(proto::Layout),
    Json,
    Closed(String),
}

impl Reader {
    /// The bytes that it takes to know how the messages are built.
    fn size(&self) -> usize {
        match self {
            Reader::Ros(l) => l.size(),
            Reader::Proto(l) => l.size(),
            Reader::Json | Reader::Closed(_) => 0,
        }
    }
}

struct Way {
    topic: Topic,
    reader: Reader,
    /// Its messages are lines that the robot wrote.
    log: bool,
    /// The bytes that are kept of it.
    kept: usize,
    /// Some of its messages have something that is in no channel.
    part: bool,
}

struct Work {
    out: Bag,
    sink: Sink,
    ways: HashMap<u32, Way>,
    last: u64,
    help: Helpers,
    /// Chunks that were met, to be held against the number that a ROS 1 bag says in its head, or an MCAP file at its end.
    chunks: u32,
    /// Chunks that the end of an MCAP file counts, and places of chunks that it lists.
    told_chunks: u32,
    indexed: u32,
    /// Bytes of message descriptions read so far.
    described: usize,
    /// The bytes that are kept of how messages are built, and of the metadata. Both are a part of [`Sink::kept`].
    built: usize,
    meta: usize,
    /// Messages that were met, and how many an MCAP file or the index of a ROS 1 bag says that there are.
    met: u64,
    told: Option<u64>,
    /// Where the index of a ROS 1 bag is and how many chunks it has, as its head says it.
    head: Option<(u64, u32)>,
    /// Set when only the topics that cannot be read, and those in `also`, are asked for: the sum over the messages of each.
    raw: Option<HashMap<u32, DefaultHasher>>,
    also: BTreeSet<String>,
}

impl Work {
    fn new(ask: Ask, most: usize) -> Work {
        Work { raw: ask.raw.map(|_| HashMap::new()), also: ask.raw.cloned().unwrap_or_default(), out: Bag::default(), sink: Sink { most: Some(most), ..Sink::default() }, ways: HashMap::new(), last: 0, help: ask.help, chunks: 0, told_chunks: 0, indexed: 0, described: 0, built: 0, meta: 0, met: 0, told: None, head: None }
    }

    /// Writes down what is wrong with the file, when nothing was before. `holes`: messages can be missing anywhere in the
    /// time that was read, and not only behind the last one.
    fn wrong(&mut self, holes: bool, why: impl Into<String>) {
        self.out.holes |= holes;
        if self.out.doubt.is_none() {
            self.out.doubt = Some(why.into());
        }
    }

    /// Whether `n` more bytes on how messages are built are kept, and counts them.
    fn build(&mut self, n: usize) -> bool {
        self.built = self.built.saturating_add(n);
        self.sink.room(n)
    }

    /// Keeps a metadata entry when there is room for it.
    fn fact(&mut self, name: &str, k: &str, v: String) {
        let n = name.len() + 2 + k.len() + v.len() + ENTRY;
        self.meta = self.meta.saturating_add(n);
        // Counted before the name is put in front of it: one long name can stand before many entries.
        if !self.sink.room(n) {
            return;
        }
        // The same entry once more takes the place of the first.
        if let Some(old) = self.out.facts.insert(format!("{name}: {k}"), v) {
            let n = n - self.out.facts[&format!("{name}: {k}")].len() + old.len();
            self.meta -= n;
            self.sink.free(n);
        }
    }

    /// Whether the data of this topic is read. That of the others can be passed over.
    fn wants(&self, id: u32) -> bool {
        self.ways.get(&id).is_some_and(|w| {
            let closed = matches!(w.reader, Reader::Closed(_));
            if self.raw.is_some() { closed || self.also.contains(&w.topic.name) } else { !closed }
        })
    }

    /// One message. `data` can be empty for a topic that is not wanted.
    fn message(&mut self, id: u32, at: u64, data: &[u8]) {
        if self.sink.over {
            return;
        }
        self.met += 1;
        let printed = self.raw.is_some() && self.wants(id);
        let Some(w) = self.ways.get_mut(&id) else {
            self.wrong(true, "it has messages of a topic that it does not describe, and they were not read");
            return;
        };
        if self.out.start == 0 {
            self.out.start = at;
        }
        self.last = self.last.max(at);
        // A message can be a little older than the first one that was written.
        self.sink.t = (at as i128 - self.out.start as i128) as f64 * 1e-9;
        w.topic.count += 1;
        if let Some(raw) = &mut self.raw {
            if printed {
                let h = raw.entry(id).or_default();
                h.write(&(at as i128 - self.out.start as i128).to_le_bytes());
                h.write(&(data.len() as u64).to_le_bytes());
                h.write(data);
            }
            return;
        }
        let before = self.sink.kept;
        self.sink.passed = false;
        let good = match &mut w.reader {
            Reader::Ros(l) => {
                let places = l.size();
                let ok = l.read(data, &w.topic.name, &mut self.sink);
                self.sink.room(l.size() - places);
                if w.log
                    && let Some((level, who, text)) = l.line(data)
                    && self.sink.room(who.len() + text.len() + size_of::<Line>())
                {
                    self.out.lines.push(Line { t: self.sink.t, level, who, text });
                }
                ok
            }
            Reader::Proto(l) => l.read(data, &w.topic.name, &mut self.sink),
            Reader::Json => {
                let all = (self.help.json)(data);
                let ok = !all.iter().any(|(path, v)| path.is_empty() && v.is_nan());
                self.sink.passed = !w.part && values(data) > all.len();
                for (path, v) in all.into_iter().filter(|_| ok) {
                    let s = self.sink.slot(&format!("{}.{path}", w.topic.name));
                    self.sink.put(s, v);
                }
                ok
            }
            Reader::Closed(_) => true,
        };
        if !good && w.topic.closed.is_none() {
            w.topic.closed = Some("some of its messages are not built as the file says".into());
        }
        w.kept += self.sink.kept - before;
        w.part |= self.sink.passed;
    }

    /// Why a recording with more than is kept is refused: what there is the most of, and of numbers the topic that has the most.
    fn too_many(&self) -> String {
        let much = KEPT / 1_000_000_000;
        let numbers = self.ways.values().map(|w| w.kept).sum::<usize>();
        if self.built.max(self.meta) > numbers {
            let what = if self.built >= self.meta { "the descriptions of its messages need" } else { "its metadata needs" };
            return format!("{what} more than {much} GB of memory, so it was not read. No ordinary recording has that much, so the file may be damaged. Copy the recording again, or make a copy of it with fewer topics");
        }
        let mut of: BTreeMap<&str, usize> = BTreeMap::new();
        for w in self.ways.values() {
            *of.entry(w.topic.name.as_str()).or_default() += w.kept;
        }
        let (name, _) = of.into_iter().max_by_key(|o| o.1).unwrap_or_default();
        format!("its numbers need more than {} GB of memory, so it was not read. The largest topic is {name}. Make a copy of the recording without that topic, or record shorter files", much)
    }

    fn end(mut self) -> Result<Bag, String> {
        if self.sink.over {
            return Err(self.too_many());
        }
        if self.ways.is_empty() {
            return Err(self.out.doubt.unwrap_or("there is nothing in it".into()));
        }
        if self.sink.long {
            self.out.left.push(format!("Some numbers have names longer than {NAME} letters. They are not shown"));
        }
        if self.sink.full {
            self.out.left.push(format!("It has more than {MOST} different numbers. The ones that came after those are not shown"));
        }
        for topic in self.sink.joints.keys() {
            if let Some(j) = self.sink.joints_of(topic) {
                self.out.facts.insert(format!("joints of {}", topic.trim_start_matches('/')), j);
            }
        }
        self.out.broken = self.ways.values().filter(|w| w.topic.closed.is_some() && !matches!(w.reader, Reader::Closed(_))).map(|w| w.topic.name.clone()).collect();
        self.out.broken.sort();
        let partly: BTreeSet<String> = self.ways.values().filter(|w| w.part).map(|w| w.topic.name.clone()).collect();
        self.out.partly = partly.into_iter().collect();
        // A topic without a message is none that was passed over.
        for (id, h) in self.raw.iter().flatten() {
            if let Some(w) = self.ways.get(id) {
                self.out.prints.push(Print { topic: w.topic.name.clone(), kind: w.topic.kind.clone(), count: w.topic.count, hash: h.finish() });
            }
        }
        self.out.prints.sort();
        let mut topics: Vec<Topic> = self.ways.into_values().map(|w| match w.reader { Reader::Closed(why) => Topic { closed: Some(why), ..w.topic }, _ => w.topic }).collect();
        topics.sort_by(|a, b| a.name.cmp(&b.name));
        self.out.topics = topics;
        self.out.seconds = (self.last.saturating_sub(self.out.start)) as f64 * 1e-9;
        self.out.channels = self.sink.channels.into_iter().filter(|c| !c.t.is_empty()).collect();
        self.out.channels.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(self.out)
    }
}

/// How many values a message in JSON has: text, numbers, true, false and null, and no list or group. The helper gives a number for
/// each that it reads, so when it gives fewer, something was left out.
fn values(b: &[u8]) -> usize {
    let (mut n, mut i) = (0usize, 0usize);
    while let Some(c) = b.get(i) {
        i += 1;
        match c {
            b'"' => {
                while let Some(c) = b.get(i).filter(|c| **c != b'"') {
                    i += if *c == b'\\' { 2 } else { 1 };
                }
                i += 1;
                // Before a colon it is the name of a value.
                let next = b.get(i..).and_then(|rest| rest.iter().find(|c| !c.is_ascii_whitespace()));
                n += usize::from(next != Some(&b':'));
            }
            b'{' | b'}' | b'[' | b']' | b':' | b',' | b' ' | b'\t' | b'\r' | b'\n' => {}
            _ => {
                while b.get(i).is_some_and(|c| !b",]} \t\r\n".contains(c)) {
                    i += 1;
                }
                n += 1;
            }
        }
    }
    n
}

const MCAP: &[u8] = b"\x89MCAP0\r\n";
const ROS1: &[u8] = b"#ROSBAG V2.0\n";

/// Whether it begins like a recording.
pub fn is(b: &[u8]) -> bool {
    b.starts_with(MCAP) || b.starts_with(ROS1) || b.starts_with(db3::HEAD)
}

/// Reads a recording that is in the memory.
pub fn read(b: &[u8], help: Helpers) -> Result<Bag, String> {
    if b.starts_with(db3::HEAD) {
        return db3::read(b, help, KEPT);
    }
    pieces(std::io::Cursor::new(b), help, KEPT)
}

/// Reads a recording of any size from the disk: one part of it is in the memory at a time, and data that nobody asked for,
/// such as attachments, is passed over. Of an SQLite file only the file itself is read. A `-wal` file beside it has more
/// messages: whoever calls this has to look for one before.
pub fn read_path(path: &Path, help: Helpers) -> Result<Bag, String> {
    from_disk(path, help.into())
}

/// The topics of a recording that cannot be read, and those in `also`, each with a number made from its messages. So two
/// recordings can be held against each other also where no number is known. It is an error when a part of the file is missing or damaged: then
/// nothing is known about all of the messages. The messages are read one part at a time, and none is kept.
pub fn passed_over(path: &Path, help: Helpers, also: &BTreeSet<String>) -> Result<Vec<Print>, String> {
    let b = from_disk(path, Ask { help, raw: Some(also) })?;
    b.doubt.map_or(Ok(b.prints), Err)
}

fn from_disk(path: &Path, ask: Ask) -> Result<Bag, String> {
    let why = |e: std::io::Error| format!("it could not be read: {e}");
    let mut f = std::fs::File::open(path).map_err(why)?;
    let mut head = vec![];
    (&mut f).take(db3::HEAD.len() as u64).read_to_end(&mut head).map_err(why)?;
    if head.starts_with(db3::HEAD) {
        return db3::read_path(path, ask, KEPT);
    }
    pieces(f, ask, KEPT)
}

/// Reads an MCAP file or a ROS 1 bag piece by piece. `most`: the bytes of numbers that are kept.
fn pieces<'a, R: Read + Seek>(from: R, ask: impl Into<Ask<'a>>, most: usize) -> Result<Bag, String> {
    let why = |s: Stop| match s { Stop::Cut => "it is cut off at its beginning".to_string(), Stop::Failed(why) => why };
    let mut f = Tape::new(from).map_err(why)?;
    let mut room = vec![];
    let front = f.left().min(ROS1.len() as u64);
    let head = f.take(front, &mut room).map_err(why)?;
    if head.starts_with(MCAP) {
        f.go(MCAP.len() as u64).map_err(why)?;
        return mcap(&mut f, ask.into(), most);
    }
    if head.starts_with(ROS1) {
        return ros1(&mut f, ask.into(), most);
    }
    Err("it is no MCAP file and no ROS bag".into())
}

// ---------- MCAP

/// The descriptions of messages by their number: the name of the kind, how it is written, and the text.
type Schemas = HashMap<u16, (String, String, Vec<u8>)>;

fn mcap<R: Read + Seek>(f: &mut Tape<R>, ask: Ask, most: usize) -> Result<Bag, String> {
    let mut w = Work::new(ask, most);
    let mut schemas = Schemas::new();
    let mut room = vec![];
    while !w.sink.over {
        match mcap_record(&mut w, &mut schemas, f, &mut room) {
            Ok(true) => {}
            Ok(false) => break,
            Err(Stop::Cut) => {
                w.wrong(false, "the recording was cut off, so its end is missing");
                break;
            }
            Err(Stop::Failed(why)) => return Err(why),
        }
    }
    // A record whose kind was damaged is passed over like one that a later version may add. The file counts its messages.
    if let Some(n) = w.told.filter(|n| *n > w.met) {
        let met = w.met;
        w.wrong(true, format!("it says that it has {n} messages, and only {met} could be read"));
    }
    // A part that was lost as a whole leaves no record that is damaged. The end of the file knows how many there were.
    let (parts, there) = (w.told_chunks.max(w.indexed), w.chunks);
    if parts > there {
        w.wrong(true, format!("it says that it has {parts} parts, and only {there} could be read"));
    }
    w.end()
}

/// The next record of the file, of which only what is needed is read. False at the mark that ends the file.
fn mcap_record<R: Read + Seek>(w: &mut Work, schemas: &mut Schemas, f: &mut Tape<R>, room: &mut Vec<u8>) -> Result<bool, Stop> {
    let at = f.at();
    if f.left() == MCAP.len() as u64 {
        return if f.take(MCAP.len() as u64, room)? == MCAP { Ok(false) } else { Err(Stop::Cut) };
    }
    let mut head = Cut(f.take(9, room)?);
    let (Some(op), Some(n)) = (head.u8(), head.u64()) else { return Err(Stop::Cut) };
    // Also of a record that is passed over: an attachment that goes on behind the end of the file is a file that was cut.
    let end = f.end_of(n)?;
    match op {
        0x05 if n >= MESSAGE => {
            let Some((id, t)) = message_head(&mut Cut(f.take(MESSAGE, room)?)) else { return Err(Stop::Cut) };
            let (wanted, n) = (w.wants(id), n - MESSAGE);
            if wanted && n > PIECE {
                w.wrong(true, LONG);
            } else {
                let data: &[u8] = if wanted { f.take(n, room)? } else { &[] };
                w.message(id, t, data);
            }
        }
        0x01 | 0x03..=0x06 | 0x0b | 0x0c | 0x0f if n > PIECE => w.wrong(true, LONG),
        0x06 => {
            w.chunks += 1;
            chunk(w, schemas, f.take(n, room)?);
        }
        // The end of the messages, with a checksum of all before it. 0 says that none was written.
        0x0f => {
            let said = Cut(f.take(n, room)?).u32().filter(|s| *s != 0);
            if let Some(said) = said
                && w.out.doubt.is_none()
                && !sound(f, at, said)?
            {
                w.wrong(true, "its checksum does not fit what is in it, so a part of it is damaged");
            }
        }
        0x01 | 0x03..=0x05 | 0x0b | 0x0c => take_in(w, schemas, op, f.take(n, room)?),
        // Attachments, lists of places and what a later version may add: only that they are there is looked at.
        _ => take_in(w, schemas, op, &[]),
    }
    f.go(end)?;
    Ok(true)
}

/// The channel and the time of a message, from what stands before its data.
fn message_head(c: &mut Cut) -> Option<(u32, u64)> {
    let id = u32::from(c.u16()?);
    c.u32()?;
    let at = c.u64()?;
    c.u64()?;
    Some((id, at))
}

/// Whether the checksum of the data section fits what is before the record at `at`. All of it is read for this, a piece at a
/// time, also what was passed over. The writers do not agree on where that section begins: at the mark, behind it, or behind
/// the header.
fn sound<R: Read + Seek>(f: &mut Tape<R>, at: u64, said: u32) -> Result<bool, Stop> {
    let (back, first) = (f.at(), MCAP.len() as u64);
    let mut room = vec![];
    f.go(first)?;
    let mut head = Cut(f.take(9, &mut room)?);
    let header = match (head.u8(), head.u64()) { (Some(0x01), Some(n)) => n.saturating_add(9).min(at - first), _ => 0 };
    f.go(first)?;
    let (a, b) = (f.sum(header)?, f.sum(at - first - header)?);
    f.go(back)?;
    let records = crc::behind(a, b, at - first - header);
    Ok([crc::behind(crc::crc32(0, MCAP), records, at - first), records, b].contains(&said))
}

/// A part of the file with records inside, packed or not.
fn chunk(w: &mut Work, schemas: &mut Schemas, data: &[u8]) {
    let mut k = Cut(data);
    let mut open = || { k.take(16)?; let n = k.u64()?; let crc = k.u32()?; let kind = k.text()?; let len = k.u64()?; Some((kind, n, crc, k.take(usize::try_from(len).ok()?)?)) };
    let Some((kind, size, crc, packed)) = open() else { return w.wrong(true, "a part of it is damaged") };
    // A length that is too long takes in the records behind the part, and they were passed over without a word.
    if !k.0.is_empty() {
        w.wrong(true, "a part of it is longer than what is in it, so what stands behind it may not have been read");
    }
    // A broken length must not ask for all the memory there is.
    let n = usize::try_from(size).unwrap_or(usize::MAX).min(1 << 31);
    let opened;
    let inside = if kind.is_empty() {
        packed
    } else {
        match (w.help.unpack)(&kind, packed, n) {
            Ok(v) => { opened = v; &opened }
            Err(e) => return w.wrong(true, format!("a part of it could not be unpacked: {e}")),
        }
    };
    // 0 says that no checksum was written. Numbers that do not fit theirs are not to be trusted, not even for a FAIL. The
    // descriptions are still taken, since later parts may need them.
    let good = crc == 0 || crc::crc32(0, inside) == crc;
    if !good {
        w.wrong(true, "the checksum of a part of it does not fit what is in it, so the messages of that part were not read");
    } else if inside.len() as u64 != size {
        w.wrong(true, format!("a part of it does not have the {size} bytes that the file says"));
    }
    let mut k = Cut(inside);
    while let Some(op) = k.u8().filter(|_| !w.sink.over) {
        let Some(d) = k.u64().and_then(|n| k.take(usize::try_from(n).ok()?)) else {
            return w.wrong(true, "a record in a part of it is damaged, so the messages behind it in that part were not read");
        };
        if good || matches!(op, 0x03 | 0x04) {
            take_in(w, schemas, op, d);
        }
    }
}

/// Reads one record, and says so when it is damaged and messages can be missing for it.
fn take_in(w: &mut Work, schemas: &mut Schemas, op: u8, data: &[u8]) {
    // No record is of the kind 0: that is a hole in the file. And no recorder writes a part into a part.
    if matches!(op, 0x00 | 0x06) || record(w, schemas, op, data).is_none() && matches!(op, 0x03..=0x05) {
        w.wrong(true, "a record of it is damaged, so messages may be missing");
    }
}

fn record(w: &mut Work, schemas: &mut Schemas, op: u8, data: &[u8]) -> Option<()> {
    let mut c = Cut(data);
    match op {
        0x01 => {
            for (k, v) in [("profile", c.text()?), ("written with", c.text()?)] {
                if !v.is_empty() {
                    // There are two of these, so cut to the length of a name they need no counting.
                    w.out.facts.insert(k.into(), topic_name(v));
                }
            }
        }
        0x03 => {
            let (id, name, how) = (c.u16()?, c.text()?, c.text()?);
            let n = c.u32()? as usize;
            let text = c.take(n)?;
            let size = |s: &(String, String, Vec<u8>)| s.0.len() + s.1.len() + s.2.len();
            // The name and the kind of a description are copied for each channel that uses it.
            let (name, how) = (topic_name(name), topic_name(how));
            // The end of the file, and with some recorders each part, has every description once more. It is kept once.
            if let Some(old) = schemas.get(&id) {
                if old.0 == name && old.1 == how && old.2 == text {
                    return Some(());
                }
                w.built = w.built.saturating_sub(size(old));
                w.sink.free(size(old));
                schemas.remove(&id);
            }
            if w.build(name.len() + how.len() + text.len()) {
                schemas.insert(id, (name, how, text.to_vec()));
            }
        }
        0x04 => {
            let (id, schema, topic, how) = (u32::from(c.u16()?), c.u16()?, c.text()?, c.text()?);
            // The end of the file says all of this once more.
            if w.ways.contains_key(&id) {
                return Some(());
            }
            let s = schemas.get(&schema);
            let kind = s.map_or(String::new(), |s| s.0.clone());
            let text = |s: &(String, String, Vec<u8>)| String::from_utf8_lossy(&s.2).into_owned();
            if matches!(how.as_str(), "cdr" | "ros1" | "protobuf") {
                w.described = w.described.saturating_add(s.map_or(0, |s| s.2.len()));
            }
            let reader = match (how.as_str(), s) {
                ("cdr" | "ros1" | "protobuf", _) if w.described > DESCRIBED => Reader::Closed("the descriptions of the messages are more than are read".into()),
                ("cdr", Some(s)) if s.1 == "ros2msg" => ros::Layout::new(&kind, &text(s), true).map_or_else(Reader::Closed, Reader::Ros),
                ("ros1", Some(s)) if s.1 == "ros1msg" => ros::Layout::new(&kind, &text(s), false).map_or_else(Reader::Closed, Reader::Ros),
                ("protobuf", Some(s)) if s.1 == "protobuf" => proto::Layout::new(&kind, &s.2).map_or_else(Reader::Closed, Reader::Proto),
                ("json", _) => Reader::Json,
                (h, s) => Reader::Closed(format!("messages of the kind {h}{} are not read yet", s.map_or(String::new(), |s| format!(" with {}", s.1)))),
            };
            // The number of channels is limited by their numbers, and that of what stands in their descriptions is not.
            if !w.build(reader.size()) {
                return Some(());
            }
            let log = kind.ends_with("/Log");
            w.ways.insert(id, Way { topic: Topic { name: topic_name(topic), kind, count: 0, closed: None }, reader, log, kept: 0, part: false });
        }
        0x05 => {
            let (id, at) = message_head(&mut c)?;
            w.message(id, at, c.0);
        }
        // One for each chunk, at the end of the file.
        0x08 => w.indexed = w.indexed.saturating_add(1),
        0x0b => {
            w.told = Some(c.u64()?);
            // Behind the messages: the schemas (2 bytes), the channels, attachments and metadata (4 each), then the chunks.
            c.take(14)?;
            w.told_chunks = w.told_chunks.max(c.u32()?);
        }
        0x0c => {
            let name = c.text()?;
            let n = c.u32()? as usize;
            let mut m = Cut(c.take(n)?);
            while let (false, Some(k), Some(v)) = (w.sink.over, m.text(), m.text()) {
                if v.len() < 200 {
                    w.fact(&name, &k, v);
                }
            }
        }
        _ => {}
    }
    Some(())
}

// ---------- ROS 1

fn ros1<R: Read + Seek>(f: &mut Tape<R>, ask: Ask, most: usize) -> Result<Bag, String> {
    let mut w = Work::new(ask, most);
    let (mut first, mut second) = (vec![], vec![]);
    while f.left() > 0 && !w.sink.over {
        match ros1_next(&mut w, f, &mut first, &mut second) {
            Ok(()) => {}
            Err(Stop::Cut) => {
                w.wrong(false, "the recording was cut off, so its end is missing");
                break;
            }
            Err(Stop::Failed(why)) => return Err(why),
        }
    }
    // A bag has no end mark, but its head says how many parts it has and where its index is. A copy cut between two parts
    // reads as whole unless that is held against what was read.
    if w.out.doubt.is_none() {
        match w.head {
            Some((_, n)) if n > w.chunks => w.wrong(false, format!("the recording was cut off: its head says {n} parts, and {} were there", w.chunks)),
            Some((0, _)) => w.wrong(false, "the recording was never closed (its head has no place for the index), so its last messages may be missing"),
            _ => {}
        }
    }
    // The index counts the messages of each part. Fewer were read when some were lost without a word.
    if let Some(n) = w.told.filter(|n| *n > w.met) {
        let met = w.met;
        w.wrong(true, format!("its index names {n} messages, and only {met} could be read"));
    }
    w.end()
}

/// The fields of a head: "name=value", each with its length before it.
fn fields(b: &[u8]) -> Option<HashMap<String, &[u8]>> {
    let mut h = Cut(b);
    let mut out = HashMap::new();
    while !h.0.is_empty() {
        let n = h.u32()? as usize;
        let f = h.take(n)?;
        let at = f.iter().position(|b| *b == b'=')?;
        out.insert(String::from_utf8_lossy(&f[..at]).into_owned(), &f[at + 1..]);
    }
    Some(out)
}

fn number(head: &HashMap<String, &[u8]>, k: &str) -> Option<u32> {
    head.get(k).and_then(|v| Cut(v).u32())
}

/// The next record of the file, of which only what is needed is read. `first` and `second` hold its head and its data.
fn ros1_next<R: Read + Seek>(w: &mut Work, f: &mut Tape<R>, first: &mut Vec<u8>, second: &mut Vec<u8>) -> Result<(), Stop> {
    let n = f.u32(first)?;
    // The head of a record has a few short fields. A damaged length must not take gigabytes of a large file into the memory.
    if n > 16 << 20 {
        return Err(Stop::Cut);
    }
    let head = fields(f.take(u64::from(n), first)?).ok_or(Stop::Cut)?;
    let n = u64::from(f.u32(second)?);
    let end = f.end_of(n)?;
    let wanted = match head.get("op").and_then(|o| o.first()) {
        Some(0x02) => number(&head, "conn").is_some_and(|id| w.wants(id)),
        Some(0x05..=0x07) => true,
        _ => false,
    };
    if wanted && n > PIECE {
        w.wrong(true, LONG);
    } else {
        let data: &[u8] = if wanted { f.take(n, second)? } else { &[] };
        ros1_record(w, &head, data, false).ok_or(Stop::Cut)?;
    }
    f.go(end)
}

/// The next record of a chunk.
fn ros1_inside(w: &mut Work, c: &mut Cut) -> Option<()> {
    let n = c.u32()? as usize;
    let head = fields(c.take(n)?)?;
    let n = c.u32()? as usize;
    ros1_record(w, &head, c.take(n)?, true)
}

/// `inside` is set for the records of a chunk. No recorder writes a chunk into a chunk, and one that does so thousands
/// of times deep would use up the stack and end the app with no word (audit: nested ROS 1 chunks).
fn ros1_record(w: &mut Work, head: &HashMap<String, &[u8]>, data: &[u8], inside: bool) -> Option<()> {
    let word = |k: &str| head.get(k).map(|v| String::from_utf8_lossy(v).into_owned());
    match head.get("op").and_then(|o| o.first()) {
        Some(0x05) if inside => {
            w.wrong(true, "a part of it holds another part inside it, which no recorder writes, so that part was not read");
        }
        Some(0x05) => {
            w.chunks += 1;
            let kind = word("compression").unwrap_or_default();
            let opened;
            let inside = if kind == "none" || kind.is_empty() {
                data
            } else {
                let size = number(head, "size")? as usize;
                match (w.help.unpack)(&kind, data, size) {
                    Ok(v) => {
                        if v.len() != size {
                            w.wrong(true, format!("a part of it does not have the {size} bytes that the file says"));
                        }
                        opened = v;
                        &opened
                    }
                    Err(e) => { w.wrong(true, format!("a part of it could not be unpacked: {e}")); return Some(()) }
                }
            };
            let mut k = Cut(inside);
            while !k.0.is_empty() && !w.sink.over {
                if ros1_inside(w, &mut k).is_none() {
                    w.wrong(true, "a record in a part of it is damaged, so the messages behind it in that part were not read");
                    break;
                }
            }
        }
        Some(0x07) => {
            let id = number(head, "conn")?;
            if !w.ways.contains_key(&id) {
                // Read, it can take many times its own length. No recorder writes one that is near this.
                if data.len() > DESCRIBED {
                    w.wrong(true, "the description of one of its topics is longer than is read, so messages may be missing");
                    return Some(());
                }
                // Its data is a head too.
                let more = fields(data)?;
                let say = |k: &str| more.get(k).map(|v| String::from_utf8_lossy(v).into_owned()).unwrap_or_default();
                let (kind, topic) = (topic_name(say("type")), topic_name(word("topic")?));
                let reader = ros::Layout::new(&kind, &say("message_definition"), false).map_or_else(Reader::Closed, Reader::Ros);
                // A bag can have 4 billion of these, each with a description of its own.
                if !w.build(size_of::<Way>() + topic.len() + kind.len() + reader.size()) {
                    return Some(());
                }
                let log = kind.ends_with("/Log");
                w.ways.insert(id, Way { topic: Topic { name: topic, kind, count: 0, closed: None }, reader, log, kept: 0, part: false });
            }
        }
        Some(0x02) => {
            let mut t = Cut(head.get("time")?);
            let at = u64::from(t.u32()?) * 1_000_000_000 + u64::from(t.u32()?);
            w.message(number(head, "conn")?, at, data);
        }
        // How many messages of each connection a part has: the number of the connection, then the count.
        Some(0x06) => {
            let mut k = Cut(data);
            while let (Some(_), Some(n)) = (k.u32(), k.u32()) {
                w.told = Some(w.told.unwrap_or(0).saturating_add(u64::from(n)));
            }
        }
        // The head of the file.
        Some(0x03) if !inside && w.head.is_none() => w.head = head.get("index_pos").and_then(|v| Cut(v).u64()).zip(number(head, "chunk_count")),
        // Another one, and the lists of where the messages are.
        Some(0x03 | 0x04) => {}
        _ => w.wrong(true, "a record of it is damaged, so messages may be missing"),
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const NONE: Helpers = Helpers { unpack: |k, b, n| if k == "half" { Ok(b.iter().flat_map(|x| [*x ^ 0x55]).take(n).collect()) } else { Err(format!("{k} is not known")) }, json: |b| vec![("v".into(), b.len() as f64)] };

    fn text(s: &str) -> Vec<u8> {
        let mut v = (s.len() as u32).to_le_bytes().to_vec();
        v.extend(s.as_bytes());
        v
    }

    fn rec(op: u8, parts: &[&[u8]]) -> Vec<u8> {
        let body: Vec<u8> = parts.concat();
        let mut v = vec![op];
        v.extend((body.len() as u64).to_le_bytes());
        v.extend(body);
        v
    }

    fn message(id: u16, t: u64, data: &[u8]) -> Vec<u8> {
        rec(5, &[&id.to_le_bytes(), &0u32.to_le_bytes(), &t.to_le_bytes(), &t.to_le_bytes(), data])
    }

    const ODOM: &str = "# a comment\nstd_msgs/Header header\nVector3 speed\nfloat32[3] cov\nbool ok\nint16 N=5\nstring<=10 note\nfloat64[] more\n================================================================================\nMSG: std_msgs/Header\nbuiltin_interfaces/Time stamp\nstring frame_id\n================================================================================\nMSG: builtin_interfaces/Time\nint32 sec\nuint32 nanosec\n================================================================================\nMSG: demo_msgs/Vector3\nfloat64 x\nfloat64 y\n";

    /// The same message as ROS 2 writes it, with its gaps.
    fn cdr(x: f64, frame: &str) -> Vec<u8> {
        let mut v: Vec<u8> = vec![];
        let pad = |v: &mut Vec<u8>, n: usize| while v.len() % n != 0 { v.push(0) };
        v.extend(7i32.to_le_bytes());
        v.extend(500_000_000u32.to_le_bytes());
        v.extend((frame.len() as u32 + 1).to_le_bytes());
        v.extend(frame.as_bytes());
        v.push(0);
        pad(&mut v, 8);
        v.extend(x.to_le_bytes());
        v.extend((-x).to_le_bytes());
        (0..3).for_each(|i| v.extend((i as f32).to_le_bytes()));
        v.push(1);
        pad(&mut v, 4);
        v.extend(3u32.to_le_bytes());
        v.extend(b"hi\0");
        pad(&mut v, 4);
        v.extend(2u32.to_le_bytes());
        pad(&mut v, 8);
        v.extend(1.5f64.to_le_bytes());
        v.extend(2.5f64.to_le_bytes());
        [vec![0, 1, 0, 0], v].concat()
    }

    fn file(packed: bool) -> Vec<u8> {
        let inside = [
            rec(3, &[&1u16.to_le_bytes(), &text("demo_msgs/msg/Odom"), &text("ros2msg"), &text(ODOM)]),
            rec(4, &[&1u16.to_le_bytes(), &1u16.to_le_bytes(), &text("/odom"), &text("cdr"), &0u32.to_le_bytes()]),
            rec(4, &[&2u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/js"), &text("json"), &0u32.to_le_bytes()]),
            rec(4, &[&3u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/odd"), &text("flatbuffer"), &0u32.to_le_bytes()]),
            message(1, 1_000_000_000, &cdr(1., "map")),
            message(1, 1_500_000_000, &cdr(2., "a longer name")),
            message(2, 2_000_000_000, b"{}"),
            message(3, 2_000_000_000, b"??"),
        ].concat();
        let body = if packed { inside.iter().map(|b| b ^ 0x55).collect() } else { inside.clone() };
        let chunk = rec(6, &[&[0; 16], &(inside.len() as u64).to_le_bytes(), &0u32.to_le_bytes(), &text(if packed { "half" } else { "" }), &(body.len() as u64).to_le_bytes(), &body]);
        [MCAP.to_vec(), rec(1, &[&text("ros2"), &text("test 1")]), chunk, rec(15, &[&0u32.to_le_bytes()]), rec(2, &[&[0; 20]]), MCAP.to_vec()].concat()
    }

    #[test]
    fn an_mcap_file_gives_every_number() {
        for packed in [false, true] {
            let b = read(&file(packed), NONE).unwrap();
            assert_eq!((b.start, b.seconds, b.doubt.clone()), (1_000_000_000, 1., None));
            let get = |n: &str| b.channels.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("{n}: {:?}", b.channels.iter().map(|c| &c.name).collect::<Vec<_>>()));
            assert_eq!((get("/odom.speed.x").v.clone(), get("/odom.speed.y").v.clone(), get("/odom.speed.x").t.clone()), (vec![1., 2.], vec![-1., -2.], vec![0., 0.5]));
            assert_eq!((get("/odom.cov[2]").v[1], get("/odom.ok").v[1], get("/odom.header.stamp").v[0], get("/odom.more[1]").v[1]), (2., 1., 7.5, 2.5));
            assert_eq!(get("/js.v").v, [2.]);
            assert_eq!(b.topics.iter().map(|t| (t.name.as_str(), t.count, t.closed.is_some())).collect::<Vec<_>>(), [("/js", 1, false), ("/odd", 1, true), ("/odom", 2, false)]);
            assert_eq!(b.facts["profile"], "ros2");
        }
    }

    /// A JSON channel whose topic has this name, and one message.
    fn json_topic(name: &str) -> Vec<u8> {
        let channel = rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text(name), &text("json"), &0u32.to_le_bytes()]);
        [MCAP.to_vec(), channel, message(1, 1_000_000_000, b"{}"), MCAP.to_vec()].concat()
    }

    /// Hunt of 23 December: the name of a topic had no limit, and it stood in front of every number of it, twice over.
    #[test]
    fn a_very_long_topic_name_is_cut() {
        const KEYS: Helpers = Helpers { unpack: NONE.unpack, json: |_| (0..300).map(|i| (format!("a{i}"), 1.)).collect() };
        let b = read(&json_topic(&format!("/{}", "t".repeat(2_000))), KEYS).unwrap();
        assert_eq!(b.channels.len(), 300);
        assert!(b.channels.iter().all(|c| c.name.len() <= 512), "{}", b.channels[0].name.len());
        assert!(b.topics[0].name.len() <= 256, "{}", b.topics[0].name.len());
        // A usual name stays as it is.
        assert_eq!(read(&json_topic("/odom"), KEYS).unwrap().channels[0].name, "/odom.a0");
        // The file of the hunt: a topic of 1 MB and a message of 20,000 numbers. It asked for about 40 GB.
        const MANY: Helpers = Helpers { unpack: NONE.unpack, json: |_| (0..20_000).map(|i| (format!("a{i}"), 1.)).collect() };
        let b = read(&json_topic(&format!("/{}", "t".repeat(1 << 20))), MANY).unwrap();
        assert_eq!(b.channels.len(), 20_000);
        assert!(b.channels.iter().all(|c| c.name.len() <= 512));
        // A number whose own path is too long is left out, and that is said.
        const LONG: Helpers = Helpers { unpack: NONE.unpack, json: |_| vec![("p".repeat(2_000), 1.), ("x".into(), 2.)] };
        let b = read(&json_topic("/odom"), LONG).unwrap();
        assert_eq!(b.channels.iter().map(|c| c.name.as_str()).collect::<Vec<_>>(), ["/odom.x"]);
        assert!(b.left.iter().any(|l| l.contains("longer than")), "{:?}", b.left);
    }

    #[test]
    fn half_a_file_and_rubbish_do_no_harm() {
        let f = file(false);
        for n in (0..f.len()).step_by(3) {
            let _ = read(&f[..n], NONE);
        }
        let cut = read(&f[..f.len() - 40], NONE).unwrap();
        assert!(cut.doubt.is_some() && cut.topics.len() == 3);
        for i in 8..f.len() {
            let mut g = f.clone();
            g[i] ^= 0xff;
            let _ = read(&g, NONE);
        }
        assert!(read(b"hello", NONE).is_err() && !is(b"hello"));
    }

    /// A recording as ROS 2's recorder lays it out, with the same messages as the MCAP file.
    fn database(described: bool, kind: &str, packed: bool) -> Vec<u8> {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE schema(schema_version INTEGER PRIMARY KEY,ros_distro TEXT NOT NULL); INSERT INTO schema VALUES (4,'jazzy');
            CREATE TABLE topics(id INTEGER PRIMARY KEY,name TEXT NOT NULL,type TEXT NOT NULL,serialization_format TEXT NOT NULL,offered_qos_profiles TEXT NOT NULL);
            CREATE TABLE messages(id INTEGER PRIMARY KEY,topic_id INTEGER NOT NULL,timestamp INTEGER NOT NULL, data BLOB NOT NULL);
            CREATE INDEX timestamp_idx ON messages (timestamp ASC);").unwrap();
        if described {
            db.execute_batch("CREATE TABLE message_definitions(id INTEGER PRIMARY KEY,topic_type TEXT NOT NULL,encoding TEXT NOT NULL,encoded_message_definition TEXT NOT NULL,type_description_hash TEXT NOT NULL)").unwrap();
            db.execute("INSERT INTO message_definitions VALUES (1,?1,'ros2msg',?2,'')", (kind, ODOM)).unwrap();
        }
        db.execute("INSERT INTO topics VALUES (1,'/odom',?1,'cdr','')", [kind]).unwrap();
        db.execute("INSERT INTO topics VALUES (2,'/wind','std_msgs/msg/Float32','cdr',''), (3,'/rosout','rcl_interfaces/msg/Log','cdr',''), (4,'/odd','demo_msgs/msg/Odd','cdr','')", []).unwrap();
        let put = |id: i64, t: i64, d: &[u8]| { let d = if packed { [&[0x28, 0xb5, 0x2f, 0xfd][..], d].concat() } else { d.to_vec() }; db.execute("INSERT INTO messages(topic_id,timestamp,data) VALUES (?1,?2,?3)", (id, t, d)).unwrap() };
        put(1, 1_500_000_000, &cdr(2., "a longer name"));
        put(1, 1_000_000_000, &cdr(1., "map"));
        put(2, 2_000_000_000, &[&[0, 1, 0, 0][..], &3.5f32.to_le_bytes()].concat());
        let mut line = vec![0u8, 1, 0, 0];
        line.extend([0; 8]);
        line.push(40);
        line.extend([0; 3]);
        for s in ["nav", "lost"] {
            line.extend((s.len() as u32 + 1).to_le_bytes());
            line.extend(s.as_bytes());
            line.push(0);
            while (line.len() - 4) % 4 != 0 { line.push(0) }
        }
        for _ in 0..2 {
            line.extend([1, 0, 0, 0, 0, 0, 0, 0]);
        }
        line.extend([7, 0, 0, 0]);
        put(3, 1_800_000_000, &line);
        put(4, 1_900_000_000, &[0, 1, 0, 0, 9]);
        for i in 0..400 {
            put(2, 2_000_000_000 + i * 1_000_000, &[&[0, 1, 0, 0][..], &(i as f32).to_le_bytes()].concat());
        }
        db.serialize("main").unwrap().to_vec()
    }

    const ZSTD: Helpers = Helpers { unpack: |k, b, _| if k == "zstd" { Ok(b[4..].to_vec()) } else { Err("no".into()) }, json: |_| vec![] };

    #[test]
    fn a_ros_2_database_gives_every_number() {
        for packed in [false, true] {
            let file = database(true, "demo_msgs/msg/Odom", packed);
            assert!(is(&file));
            let b = read(&file, ZSTD).unwrap();
            let get = |n: &str| b.channels.iter().find(|c| c.name == n).unwrap_or_else(|| panic!("{n}: {:?}", b.topics));
            assert_eq!((b.start, b.doubt.clone(), b.facts["ROS"].as_str()), (1_000_000_000, None, "jazzy"));
            assert_eq!((get("/odom.speed.x").v.clone(), get("/odom.speed.x").t.clone(), get("/odom.more[1]").v[1]), (vec![1., 2.], vec![0., 0.5], 2.5));
            assert_eq!((get("/wind.data").v[0], get("/wind.data").v.len()), (3.5, 401));
            assert_eq!(b.lines, [Line { t: 0.8, level: 40, who: "nav".into(), text: "lost".into() }]);
            let odd = b.topics.iter().find(|t| t.name == "/odd").unwrap();
            assert!(odd.count == 1 && odd.closed.as_ref().unwrap().contains("demo_msgs/msg/Odd"));
        }
    }

    #[test]
    fn an_older_ros_2_database_without_descriptions_reads_the_usual_kinds() {
        let b = read(&database(false, "demo_msgs/msg/Odom", false), NONE).unwrap();
        assert!(b.topics.iter().find(|t| t.name == "/odom").unwrap().closed.is_some() && b.channels.iter().any(|c| c.name == "/wind.data"));
    }

    #[test]
    fn a_damaged_database_does_no_harm() {
        let f = database(true, "demo_msgs/msg/Odom", false);
        // A recorder that was stopped leaves a file that names a second one.
        let mut open = f.clone();
        (open[18], open[19]) = (2, 2);
        assert_eq!(read(&open, NONE).unwrap().channels, read(&f, NONE).unwrap().channels);
        for n in (0..f.len()).step_by(211) {
            let _ = read(&f[..n], NONE);
        }
        for i in (16..f.len()).step_by(37) {
            let mut g = f.clone();
            g[i] ^= 0xff;
            let _ = read(&g, NONE);
        }
        // Cut off before its end: what is there is read, and it says so.
        let cut = read(&f[..f.len() * 3 / 4], NONE).unwrap();
        let n = cut.topics.iter().map(|t| t.count).sum::<u64>();
        assert!(n > 100 && n < 405 && cut.doubt.as_ref().unwrap().contains("damaged or missing"), "{n} {:?}", cut.doubt);
        let mut other = rusqlite::Connection::open_in_memory().unwrap();
        other.execute_batch("CREATE TABLE people(name TEXT)").unwrap();
        assert!(read(&other.serialize("main").unwrap(), NONE).unwrap_err().contains("no recording of ROS 2"));
    }

    #[test]
    fn a_ros_1_bag_is_read() {
        let head = |f: &[(&str, &[u8])]| { let b: Vec<u8> = f.iter().flat_map(|(k, v)| { let mut one = ((k.len() + 1 + v.len()) as u32).to_le_bytes().to_vec(); one.extend(k.as_bytes()); one.push(b'='); one.extend(*v); one }).collect(); let mut o = (b.len() as u32).to_le_bytes().to_vec(); o.extend(b); o };
        let rec = |f: &[(&str, &[u8])], d: &[u8]| { let mut v = head(f); v.extend((d.len() as u32).to_le_bytes()); v.extend(d); v };
        let def = "Header header\nfloat32 level\nstring name\n================================================================================\nMSG: std_msgs/Header\nuint32 seq\ntime stamp\nstring frame_id\n";
        let conn = head(&[("topic", b"/bat"), ("type", b"demo/Bat"), ("message_definition", def.as_bytes())]);
        let mut m: Vec<u8> = vec![];
        m.extend(9u32.to_le_bytes());
        m.extend(3u32.to_le_bytes());
        m.extend(0u32.to_le_bytes());
        m.extend(text("base"));
        m.extend(0.75f32.to_le_bytes());
        m.extend(text("main"));
        let time = [5u32.to_le_bytes(), 0u32.to_le_bytes()].concat();
        let zero = 0u32.to_le_bytes();
        let inside = [rec(&[("op", &[7]), ("conn", &zero), ("topic", b"/bat")], &conn[4..]), rec(&[("op", &[2]), ("conn", &zero), ("time", &time)], &m)].concat();
        let size = (inside.len() as u32).to_le_bytes();
        let all = [ROS1.to_vec(), rec(&[("op", &[3])], &[b' '; 50]), rec(&[("op", &[5]), ("compression", b"none"), ("size", &size)], &inside)].concat();
        let b = read(&all, NONE).unwrap();
        let get = |n: &str| b.channels.iter().find(|c| c.name == n).map(|c| c.v.clone());
        assert_eq!((get("/bat.level"), get("/bat.header.seq"), get("/bat.header.stamp")), (Some(vec![0.75]), Some(vec![9.]), Some(vec![3.])));
        assert_eq!(b.topics[0].kind, "demo/Bat");
        // A chunk inside a chunk, some 100,000 deep, used up the stack. Now the first one inside is not read, and that is said.
        let mut deep = inside.clone();
        for _ in 0..3 {
            deep = rec(&[("op", &[5]), ("compression", b"none"), ("size", &zero)], &deep);
        }
        let all = [ROS1.to_vec(), rec(&[("op", &[3])], &[b' '; 50]), rec(&[("op", &[5]), ("compression", b"none"), ("size", &size)], &inside), deep].concat();
        let b = read(&all, NONE).unwrap();
        assert!(b.doubt.as_deref().is_some_and(|d| d.contains("inside it")), "{:?}", b.doubt);
        assert_eq!(b.channels.iter().find(|c| c.name == "/bat.level").map(|c| c.v.clone()), Some(vec![0.75]));
    }

    /// A chunk with the CRC that is told, or the right one of its records, and with the size that is told, or the right one.
    fn part(inside: &[u8], packed: bool, crc: Option<u32>, size: Option<u64>) -> Vec<u8> {
        let body: Vec<u8> = if packed { inside.iter().map(|b| b ^ 0x55).collect() } else { inside.to_vec() };
        let (crc, size) = (crc.unwrap_or(crc::crc32(0, inside)), size.unwrap_or(inside.len() as u64));
        rec(6, &[&[0; 16], &size.to_le_bytes(), &crc.to_le_bytes(), &text(if packed { "half" } else { "" }), &(body.len() as u64).to_le_bytes(), &body])
    }

    /// The channel /nav, whose messages are JSON.
    fn nav() -> Vec<u8> {
        rec(4, &[&1u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/nav"), &text("json"), &0u32.to_le_bytes()])
    }

    /// Messages of /nav at these seconds.
    fn at(seconds: std::ops::Range<u64>) -> Vec<u8> {
        seconds.flat_map(|s| message(1, s * 1_000_000_000, b"{}")).collect()
    }

    /// An MCAP file of these records, with the count of its messages and an end.
    fn whole(records: &[Vec<u8>], count: u64) -> Vec<u8> {
        [MCAP.to_vec(), rec(1, &[&text("ros2"), &text("test 1")]), records.concat(), rec(15, &[&0u32.to_le_bytes()]), rec(11, &[&count.to_le_bytes(), &[0; 34]]), rec(2, &[&[0; 20]]), MCAP.to_vec()].concat()
    }

    /// How many messages of /nav were read, the doubt, and whether messages can be missing in the middle.
    fn got(b: &[u8]) -> (usize, Option<String>, bool) {
        let b = read(b, NONE).unwrap();
        (b.channels.first().map_or(0, |c| c.v.len()), b.doubt, b.holes)
    }

    /// Three messages. The length of the second says more than the chunk has: the reader stopped there and said nothing.
    #[test]
    fn a_damaged_record_inside_a_chunk_is_a_doubt() {
        let mut inside = [nav(), at(1..4)].concat();
        assert_eq!(got(&whole(&[part(&inside, false, None, None)], 3)), (3, None, false));
        let second = nav().len() + at(1..2).len();
        inside[second + 3] = 1;
        for packed in [false, true] {
            // A later chunk is read all the same.
            let (n, doubt, holes) = got(&whole(&[part(&inside, packed, Some(0), None), part(&at(4..6), packed, None, None)], 0));
            assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("a record in a part of it is damaged")), "{n} {doubt:?}");
        }
    }

    #[test]
    fn a_chunk_with_a_wrong_crc_is_a_doubt() {
        let inside = [nav(), at(1..4)].concat();
        for packed in [false, true] {
            // The right one, and 0, which says that none was written.
            for crc in [None, Some(0)] {
                assert_eq!(got(&whole(&[part(&inside, packed, crc, None)], 3)), (3, None, false));
            }
            // The numbers of the damaged chunk are not read. The channel that it describes is, for the next one.
            let (n, doubt, holes) = got(&whole(&[part(&inside, packed, Some(1), None), part(&at(4..6), packed, None, None)], 5));
            assert!(n == 2 && holes && doubt.as_deref().is_some_and(|d| d.contains("checksum")), "{n} {doubt:?}");
            // It does not have the bytes that it says.
            let (n, doubt, _) = got(&whole(&[part(&inside, packed, None, Some(9_999))], 3));
            assert!(n == 3 && doubt.as_deref().is_some_and(|d| d.contains("9999 bytes")), "{n} {doubt:?}");
        }
    }

    #[test]
    fn the_checksum_of_all_messages_is_held_wherever_the_writer_began_it() {
        let header = rec(1, &[&text("ros2"), &text("test 1")]);
        let records = [nav(), at(1..4)].concat();
        let file = |crc: u32| [MCAP, &header, &records, &rec(15, &[&crc.to_le_bytes()]), &rec(2, &[&[0; 20]]), MCAP].concat();
        for right in [0, crc::crc32(0, &[MCAP, &header, &records].concat()), crc::crc32(0, &[&header[..], &records].concat()), crc::crc32(0, &records)] {
            assert_eq!(got(&file(right)), (3, None, false), "{right:08x}");
        }
        let (n, doubt, holes) = got(&file(1));
        assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("checksum")), "{doubt:?}");
    }

    /// Damage that turns a record into one of a kind that no reader knows, or into nothing, was passed over.
    #[test]
    fn records_that_are_lost_without_a_word_are_a_doubt() {
        let messages = at(1..4);
        let one = messages.len() / 3;
        let with = |f: fn(&mut [u8])| { let mut m = messages.clone(); f(&mut m[one..2 * one]); [nav(), m].concat() };
        // The kind of the second message is damaged: the file counts three messages.
        let (n, doubt, _) = got(&whole(&[with(|m| m[0] = 0x25)], 3));
        assert!(n == 2 && doubt.as_deref().is_some_and(|d| d.contains("3 messages, and only 2")), "{n} {doubt:?}");
        // A block of the disk that was never written.
        let (n, doubt, _) = got(&whole(&[nav(), at(1..3), vec![0; 900], at(3..4)], 0));
        assert!(n == 3 && doubt.as_deref().is_some_and(|d| d.contains("damaged")), "{n} {doubt:?}");
        // A message of a channel that is not there.
        let (n, doubt, _) = got(&whole(&[with(|m| m[9] = 7)], 0));
        assert!(n == 2 && doubt.as_deref().is_some_and(|d| d.contains("does not describe")), "{n} {doubt:?}");
        // A kind that a later version may add is none.
        assert_eq!(got(&whole(&[nav(), rec(0x7f, &[b"new"]), at(1..4)], 3)), (3, None, false));
    }

    #[test]
    fn a_file_cut_in_its_last_chunk_is_a_doubt() {
        let f = whole(&[part(&[nav(), at(1..4)].concat(), false, None, None), part(&at(4..7), false, None, None)], 6);
        assert_eq!(got(&f), (6, None, false));
        let end = MCAP.len() + rec(1, &[&text("ros2"), &text("test 1")]).len() + part(&[nav(), at(1..4)].concat(), false, None, None).len();
        let (n, doubt, holes) = got(&f[..end + 60]);
        assert!(n == 3 && !holes && doubt.as_deref().is_some_and(|d| d.contains("cut off")), "{n} {doubt:?}");
    }

    /// A part is not there any more, and the end of the file says how many it has: in its counts, or in its list of parts.
    #[test]
    fn a_chunk_that_the_end_of_the_file_names_and_that_is_not_there_is_a_doubt() {
        let first = part(&[nav(), at(1..4)].concat(), false, None, None);
        // Statistics: messages, schemas, channels, attachments and metadata, chunks, times and a list.
        let counts = |chunks: u32| rec(11, &[&0u64.to_le_bytes(), &[0; 14], &chunks.to_le_bytes(), &[0; 20]]);
        let index = rec(8, &[&[0; 40]]);
        assert_eq!(got(&whole(&[first.clone(), index.clone(), counts(1)], 3)), (3, None, false));
        for end in [counts(2), [index.clone(), index.clone()].concat()] {
            let (n, doubt, holes) = got(&whole(&[first.clone(), end], 0));
            assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("2 parts")), "{n} {doubt:?}");
        }
    }

    /// The length of the first chunk says that the second one belongs to it: its messages were passed over.
    #[test]
    fn a_chunk_that_takes_in_what_stands_behind_it_is_a_doubt() {
        let first = part(&[nav(), at(1..4)].concat(), false, None, None);
        let second = part(&at(4..7), false, None, None);
        assert_eq!(got(&whole(&[first.clone(), second.clone()], 0)), (6, None, false));
        let mut both = [first.clone(), second.clone()].concat();
        both[1..9].copy_from_slice(&((first.len() - 9 + second.len()) as u64).to_le_bytes());
        let (n, doubt, holes) = got(&whole(&[both], 0));
        assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("longer than what is in it")), "{n} {doubt:?}");
    }

    /// A message that is no JSON, and one that ends before its fields do: the topic says so, and no different topic does.
    #[test]
    fn a_topic_with_messages_that_cannot_be_read_is_named() {
        const BAD: Helpers = Helpers { unpack: NONE.unpack, json: |b| vec![if b == b"{}" { ("v".into(), 1.) } else { (String::new(), f64::NAN) }] };
        let f = whole(&[nav(), at(1..3), message(1, 3_000_000_000, b"{\"v\":")], 3);
        let b = read(&f, BAD).unwrap();
        assert_eq!((b.broken, b.doubt, b.channels[0].v.clone()), (vec!["/nav".to_string()], None, vec![1., 1.]));
        assert!(read(&whole(&[nav(), at(1..4)], 3), BAD).unwrap().broken.is_empty());
        // /odd in this file is of a kind that is not read at all: it has no numbers, and it is not in the list.
        assert!(read(&file(false), NONE).unwrap().broken.is_empty());
        let parts = [
            rec(3, &[&1u16.to_le_bytes(), &text("demo_msgs/msg/Odom"), &text("ros2msg"), &text(ODOM)]),
            rec(4, &[&1u16.to_le_bytes(), &1u16.to_le_bytes(), &text("/odom"), &text("cdr"), &0u32.to_le_bytes()]),
            message(1, 1_000_000_000, &cdr(1., "map")),
            message(1, 2_000_000_000, &cdr(1., "map")[..30]),
        ];
        assert_eq!(read(&whole(&parts, 2), NONE).unwrap().broken, ["/odom"]);
    }

    #[test]
    fn a_row_of_a_database_that_cannot_be_read_is_a_doubt() {
        let of = |more: &str| {
            let mut db = rusqlite::Connection::open_in_memory().unwrap();
            db.execute_batch(&format!("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT, type TEXT, serialization_format TEXT); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); INSERT INTO topics VALUES (1, '/wind', 'std_msgs/msg/Float32', 'cdr'); INSERT INTO messages(topic_id, timestamp, data) VALUES (1, 1000000000, X'0001000000006040'), (1, 2000000000, X'0001000000006040'); {more}")).unwrap();
            got(&db.serialize("main").unwrap())
        };
        assert_eq!(of(""), (2, None, false));
        for row in ["(1, 3000000000, NULL)", "(1, NULL, X'0001000000006040')", "(1, -5, X'0001000000006040')", "(9, 3000000000, X'0001000000006040')"] {
            let (n, doubt, holes) = of(&format!("INSERT INTO messages(topic_id, timestamp, data) VALUES {row};"));
            assert!(n == 2 && holes && doubt.is_some(), "{row}: {n} {doubt:?}");
        }
    }

    /// The index of the times has two of the three messages, and the recorder wrote all three into the table. In the order of the
    /// times the third was passed over without a word.
    #[test]
    fn an_index_that_lost_a_message_is_a_doubt() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT, type TEXT, serialization_format TEXT); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); INSERT INTO topics VALUES (1, '/wind', 'std_msgs/msg/Float32', 'cdr');
            CREATE INDEX timestamp_idx ON messages (timestamp ASC) WHERE timestamp <> 2000000000;
            INSERT INTO messages(topic_id, timestamp, data) VALUES (1, 1000000000, X'0001000000006040'), (1, 2000000000, X'0001000000006040'), (1, 3000000000, X'0001000000006040');
            PRAGMA writable_schema=ON; UPDATE sqlite_master SET sql = 'CREATE INDEX timestamp_idx ON messages (timestamp ASC)' WHERE name = 'timestamp_idx';").unwrap();
        let (n, doubt, holes) = got(&db.serialize("main").unwrap());
        assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("names 2 of its 3 messages")), "{n} {doubt:?}");
    }

    /// The index of the times names the second message twice and the third not at all, so its count is right. The third has 4.5
    /// and the others 3.5. A b-tree of pairs of time and row is made as a table, and the index is pointed at it.
    #[test]
    fn an_index_that_names_a_message_twice_is_a_doubt() {
        let mut db = rusqlite::Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT, type TEXT, serialization_format TEXT); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); INSERT INTO topics VALUES (1, '/wind', 'std_msgs/msg/Float32', 'cdr');
            CREATE INDEX timestamp_idx ON messages (timestamp ASC);
            CREATE TABLE twice(t INTEGER, r INTEGER, PRIMARY KEY(t, r)) WITHOUT ROWID;
            INSERT INTO messages(topic_id, timestamp, data) VALUES (1, 1000000000, X'0001000000006040'), (1, 2000000000, X'0001000000006040'), (1, 3000000000, X'0001000000009040');
            INSERT INTO twice VALUES (1000000000, 1), (2000000000, 2), (3000000000, 2);
            PRAGMA writable_schema=ON; UPDATE sqlite_master SET rootpage = (SELECT rootpage FROM sqlite_master WHERE name = 'twice') WHERE name = 'timestamp_idx'; DELETE FROM sqlite_master WHERE tbl_name = 'twice';").unwrap();
        let bag = read(&db.serialize("main").unwrap(), NONE).unwrap();
        assert_eq!(bag.channels[0].v, [3.5, 3.5, 4.5]);
        assert!(bag.holes && bag.doubt.as_deref().is_some_and(|d| d.contains("each of its messages once")), "{:?}", bag.doubt);
    }

    // ---------- from the disk, a piece at a time

    /// All ways of packing that the files here have.
    const BOTH: Helpers = Helpers { unpack: |k, b, n| if k == "zstd" { Ok(b[4..].to_vec()) } else { (NONE.unpack)(k, b, n) }, json: NONE.json };

    /// One message of /nav and two of /odd, which nobody here can read. Packed and not packed the file has the same messages. A
    /// different byte and a different time are each a different answer, and a cut file gives none.
    #[test]
    fn topics_that_cannot_be_read_are_held_against_each_other() {
        let odd = rec(4, &[&2u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/odd"), &text("flatbuffer"), &0u32.to_le_bytes()]);
        let first = [nav(), odd, message(1, 1_000_000_000, b"{}"), message(2, 1_100_000_000, b"ab")].concat();
        let of = |last: &[u8], packed: bool| whole(&[part(&[&first[..], last].concat(), packed, None, None)], 3);
        let d = folder();
        let f = d.join("a.mcap");
        let ask = |b: &[u8]| {
            std::fs::write(&f, b).unwrap();
            passed_over(&f, NONE, &BTreeSet::new())
        };
        let last = message(2, 1_200_000_000, b"cd");
        let plain = ask(&of(&last, false)).unwrap();
        assert_eq!(plain.iter().map(|p| (p.topic.as_str(), p.count)).collect::<Vec<_>>(), [("/odd", 2)]);
        assert_eq!(ask(&of(&last, true)).unwrap(), plain);
        assert_ne!(ask(&of(&message(2, 1_200_000_000, b"ce"), false)).unwrap(), plain);
        assert_ne!(ask(&of(&message(2, 1_200_000_001, b"cd"), false)).unwrap(), plain);
        let b = of(&last, false);
        assert!(ask(&b[..b.len() - 60]).is_err());
        // The numbers of /nav are as they were: the ordinary way of reading has no part in this.
        let bag = read(&b, NONE).unwrap();
        assert!(bag.prints.is_empty() && bag.channels.len() == 1);
        // A database is read the same way: it has one message of /odd.
        let lite = ask(&database(true, "demo_msgs/msg/Odom", false)).unwrap();
        assert_eq!(lite.iter().map(|p| (p.topic.as_str(), p.count)).collect::<Vec<_>>(), [("/odd", 1)]);
        std::fs::remove_dir_all(&d).ok();
    }

    /// Messages of ROS 2 of this description: the topic, its number and what stands behind the head of each message.
    fn ros2(topics: &[(&str, &str, &[Vec<u8>])]) -> Vec<u8> {
        let mut all = vec![];
        let mut count = 0;
        for (i, (name, about, bodies)) in topics.iter().enumerate() {
            let id = (i as u16 + 1).to_le_bytes();
            all.push(rec(3, &[&id, &text(&format!("demo_msgs/msg/K{i}")), &text("ros2msg"), &text(about)]));
            all.push(rec(4, &[&id, &id, &text(name), &text("cdr"), &0u32.to_le_bytes()]));
            for (k, b) in bodies.iter().enumerate() {
                all.push(message(i as u16 + 1, (1 + k as u64) * 1_000_000_000, &[&[0u8, 1, 0, 0][..], b].concat()));
                count += 1;
            }
        }
        whole(&all, count)
    }

    /// A list of 32 values is 32 channels, and one of 33 is none. A text that is not empty is none either. The topic is then named,
    /// and its bytes show the one range that is different where the channels are the same.
    #[test]
    fn a_topic_with_more_than_its_channels_is_named() {
        const SCAN: &str = "float32 top\nfloat32[] ranges\n";
        let scan = |n: u32, at_20: f32| [&9f32.to_le_bytes()[..], &n.to_le_bytes(), &(0..n).flat_map(|i| if i == 20 { at_20 } else { 1. }.to_le_bytes()).collect::<Vec<u8>>()].concat();
        let of = |n: u32, at_20: f32| read(&ros2(&[("/scan", SCAN, &[scan(n, at_20)])]), NONE).unwrap();
        // The top and the ranges.
        assert_eq!((of(32, 1.).channels.len(), of(32, 1.).partly), (33, vec![]));
        assert_eq!((of(33, 1.).channels.len(), of(33, 1.).partly), (1, vec!["/scan".to_string()]));
        assert_eq!(of(33, 1.).channels, of(33, 5.).channels);
        // A text of ROS 2 ends with a zero, also an empty one: one byte, and two for "a".
        let word = |b: &[u8]| read(&ros2(&[("/w", "string s\n", &[[&(b.len() as u32).to_le_bytes()[..], b].concat()])]), NONE).unwrap().partly;
        assert_eq!((word(b"\0"), word(b"a\0")), (vec![], vec!["/w".to_string()]));
        // /odom has the words map and hi. /odd is not read at all, and is no topic that was read in part.
        assert_eq!(read(&file(false), NONE).unwrap().partly, ["/odom"]);

        let d = folder();
        let f = d.join("a.mcap");
        let ask = |at_20: f32, also: &[&str]| {
            std::fs::write(&f, ros2(&[("/scan", SCAN, &[scan(33, at_20)])])).unwrap();
            passed_over(&f, NONE, &also.iter().map(|s| s.to_string()).collect()).unwrap()
        };
        assert!(ask(1., &[]).is_empty() && ask(1., &["/other"]).is_empty());
        assert_eq!(ask(1., &["/scan"]).iter().map(|p| (p.topic.as_str(), p.count)).collect::<Vec<_>>(), [("/scan", 1)]);
        assert_eq!(ask(1., &["/scan"]), ask(1., &["/scan"]));
        assert_ne!(ask(1., &["/scan"]), ask(5., &["/scan"]));
        std::fs::remove_dir_all(&d).ok();
    }

    /// 625 lists of 32 numbers are 20,000, which is the most. One more number is left out, and the topic that has it is named: the
    /// large one, or a small one that comes after it.
    #[test]
    fn a_topic_whose_numbers_have_no_room_is_named() {
        let lists: String = (0..625).map(|i| format!("float64[32] a{i}\n")).collect();
        let zeros = |n: usize| vec![vec![0u8; 8 * n]];
        let b = read(&ros2(&[("/wide", &lists, &zeros(20_000))]), NONE).unwrap();
        assert_eq!((b.channels.len(), b.left.len(), b.partly), (20_000, 0, vec![]));
        let b = read(&ros2(&[("/wide", &format!("{lists}float64 last\n"), &zeros(20_001))]), NONE).unwrap();
        assert_eq!((b.channels.len(), b.left.len(), b.partly), (20_000, 1, vec!["/wide".to_string()]));
        let b = read(&ros2(&[("/wide", &lists, &zeros(20_000)), ("/late", "float64 x\n", &zeros(1))]), NONE).unwrap();
        assert_eq!((b.channels.len(), b.left.len(), b.partly), (20_000, 1, vec!["/late".to_string()]));
    }

    #[test]
    fn the_values_of_a_message_in_json_are_counted() {
        for (b, n) in [("{}", 0), (r#"{"x": 1}"#, 1), (r#"{"x":1,"x":2}"#, 2), (r#"["a", "b:", {"c" : "d"}]"#, 3), ("7", 1), ("\"open", 1)] {
            assert_eq!(values(b.as_bytes()), n, "{b}");
        }
        // The text with its comma and bracket, 1, -2.5e3, true, null, and the text that is one quote.
        assert_eq!(values(br#"{"a": "no, [1]", "b": [1, -2.5e3], "c": {"d": true, "e": null}, "f": "\""}"#), 6);
        // One value is a number and one is a text, and the helper gives the number.
        let one = Helpers { unpack: NONE.unpack, json: |_| vec![("v".into(), 1.)] };
        let of = |b: &[u8]| read(&whole(&[nav(), message(1, 1_000_000_000, b)], 1), one).unwrap().partly;
        assert_eq!((of(br#"{"v": 1}"#), of(br#"{"v": 1, "mode": "auto"}"#)), (vec![], vec!["/nav".to_string()]));
    }

    /// A folder of its own for each call.
    fn folder() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let d = std::env::temp_dir().join(format!("quarter-bag-{}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
        std::fs::remove_dir_all(&d).ok();
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// The same bytes read from a file, whose name has letters that mean something in an address. Nothing is made beside the
    /// file, and nothing is changed in it.
    fn from_disk(b: &[u8]) -> Result<Bag, String> {
        let d = folder();
        let f = d.join("run #1 100%41.rec");
        std::fs::write(&f, b).unwrap();
        let bag = read_path(&f, BOTH);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1);
        assert!(std::fs::read(&f).unwrap() == b);
        std::fs::remove_dir_all(&d).ok();
        bag
    }

    /// A disk that gives seven bytes at a time.
    struct Slow<'a>(std::io::Cursor<&'a [u8]>);

    impl Read for Slow<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            let n = to.len().min(7);
            self.0.read(&mut to[..n])
        }
    }

    impl Seek for Slow<'_> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            self.0.seek(to)
        }
    }

    /// A ROS 1 bag of two chunks with a head that counts them. Its topic /x has 1.5 at 1, 2 and 3 s.
    fn bag() -> Vec<u8> {
        let head = |f: &[(&str, &[u8])]| {
            let b: Vec<u8> = f.iter().flat_map(|(k, v)| [&((k.len() + 1 + v.len()) as u32).to_le_bytes()[..], k.as_bytes(), b"=", v].concat()).collect();
            [&(b.len() as u32).to_le_bytes()[..], &b].concat()
        };
        let rec = |f: &[(&str, &[u8])], d: &[u8]| [&head(f)[..], &(d.len() as u32).to_le_bytes(), d].concat();
        let conn = head(&[("topic", b"/x"), ("type", b"demo/X"), ("message_definition", b"float32 v\n")]);
        let link = rec(&[("op", &[7]), ("conn", &[0; 4]), ("topic", b"/x")], &conn[4..]);
        let message = |second: u32| rec(&[("op", &[2]), ("conn", &[0; 4]), ("time", &[second.to_le_bytes(), [0; 4]].concat())], &1.5f32.to_le_bytes());
        let part = |inside: &[u8]| rec(&[("op", &[5]), ("compression", b"none"), ("size", &(inside.len() as u32).to_le_bytes())], inside);
        let first = rec(&[("op", &[3]), ("index_pos", &9u64.to_le_bytes()), ("chunk_count", &2u32.to_le_bytes())], &[b' '; 50]);
        let index = rec(&[("op", &[6])], &[0u32.to_le_bytes(), 3u32.to_le_bytes()].concat());
        [ROS1.to_vec(), first, part(&[link, message(1), message(2)].concat()), rec(&[("op", &[4])], &[0; 40]), part(&message(3)), index].concat()
    }

    /// Every kind of file, whole, cut at many places and with one byte damaged at many places: out of the memory, from the disk,
    /// and from a slow disk it is the same recording with the same doubt, or refused with the same words.
    #[test]
    fn pieces_give_what_memory_gave() {
        let odom = "demo_msgs/msg/Odom";
        let parts = whole(&[part(&[nav(), at(1..4)].concat(), true, None, None), rec(9, &[&[7; 300]]), part(&at(4..7), false, None, None), rec(8, &[&[0; 40]]), rec(8, &[&[0; 40]])], 6);
        assert_eq!(got(&parts), (6, None, false));
        assert_eq!(got(&bag()), (3, None, false));
        for f in [file(false), file(true), parts, bag(), database(true, odom, false), database(true, odom, true), database(false, odom, false)] {
            let lite = f.starts_with(db3::HEAD);
            assert!(read(&f, BOTH).unwrap().doubt.is_none());
            let step = (f.len() / 40).max(1);
            let mut all = vec![f.clone()];
            all.extend((0..f.len()).step_by(step).map(|n| f[..n].to_vec()));
            // In the first 100 bytes of a database only the copy in the memory is put right.
            all.extend((if lite { 100 } else { 0 }..f.len()).step_by(step).map(|i| { let mut g = f.clone(); g[i] ^= 0xff; g }));
            for (i, b) in all.iter().enumerate() {
                let memory = format!("{:?}", read(b, BOTH));
                assert_eq!(format!("{:?}", from_disk(b)), memory, "{i}, {} bytes", b.len());
                if !b.starts_with(db3::HEAD) {
                    assert_eq!(format!("{:?}", pieces(Slow(std::io::Cursor::new(&b[..])), BOTH, KEPT)), memory, "{i}, slow, {} bytes", b.len());
                }
            }
        }
    }

    /// The head of the file says that a second file belongs to it, and there is none. It opens, and nothing is made.
    #[test]
    fn a_database_of_a_killed_recorder_opens_from_the_disk() {
        let f = database(true, "demo_msgs/msg/Odom", false);
        let mut open = f.clone();
        (open[18], open[19]) = (2, 2);
        let bag = from_disk(&open).unwrap();
        assert_eq!((bag.doubt.clone(), bag), (None, read(&f, BOTH).unwrap()));
    }

    /// The same as the next test with a small file, on every system: 100 empty pages of 4096 bytes are 409,600 bytes, and
    /// 200,000 bytes stand for the 2 GB that are copied.
    #[test]
    fn a_database_over_the_size_that_is_copied_is_read_and_a_cut_one_is_refused() {
        let b = database(true, "demo_msgs/msg/Odom", false);
        assert_eq!((&b[16..18], b.len() % 4096), (&4096u16.to_be_bytes()[..], 0));
        let d = folder();
        let f = d.join("large.db3");
        let of = |more: usize| {
            std::fs::write(&f, [&b[..], &vec![0; more]].concat()).unwrap();
            db3::read_large(&f, BOTH, KEPT, 200_000)
        };
        let (whole, cut) = (of(409_600), of(409_601));
        std::fs::remove_dir_all(&d).ok();
        assert_eq!(whole.unwrap(), read(&b, BOTH).unwrap());
        let why = cut.unwrap_err();
        assert!(why.contains("ends inside a page") && why.contains("more than 2 GB"), "{why}");
    }

    /// Empty pages behind the last one that the file counts make it larger than 2 GB: 512,696 pages of 4096 bytes are
    /// 2,100,002,816 bytes. They are on no disk. One byte more is a page that is cut.
    ///
    /// Not on Windows: NTFS makes no hole for `set_len`, so the file would take 2.1 GB of the disk. The test before this one
    /// goes the same way with a small file there.
    #[cfg(unix)]
    #[test]
    fn a_database_over_2_gb_is_read_and_a_cut_one_is_refused() {
        let b = database(true, "demo_msgs/msg/Odom", false);
        assert_eq!(b[16..18], 4096u16.to_be_bytes());
        let d = folder();
        let f = d.join("large.db3");
        let long = |size: u64| {
            std::fs::write(&f, &b).unwrap();
            std::fs::OpenOptions::new().write(true).open(&f).unwrap().set_len(size).unwrap();
            read_path(&f, BOTH)
        };
        let (whole, cut) = (long(512_696 * 4096), long(512_696 * 4096 + 1));
        std::fs::remove_dir_all(&d).ok();
        assert_eq!(whole.unwrap(), read(&b, BOTH).unwrap());
        let why = cut.unwrap_err();
        assert!(why.contains("ends inside a page") && why.contains("more than 2 GB"), "{why}");
    }

    /// A file with zeros in its middle that are on no disk. It counts the bytes that are read.
    struct Hole<'a> {
        front: &'a [u8],
        hole: u64,
        back: &'a [u8],
        at: u64,
        read: &'a std::cell::Cell<u64>,
    }

    impl Read for Hole<'_> {
        fn read(&mut self, to: &mut [u8]) -> std::io::Result<usize> {
            let from = self.front.len() as u64;
            let end = from + self.hole;
            let n = if self.at >= from && self.at < end {
                let n = to.len().min(usize::try_from(end - self.at).unwrap_or(usize::MAX));
                to[..n].fill(0);
                n
            } else {
                let rest = if self.at < from { &self.front[self.at as usize..] } else { &self.back[((self.at - end) as usize).min(self.back.len())..] };
                let n = to.len().min(rest.len());
                to[..n].copy_from_slice(&rest[..n]);
                n
            };
            self.at += n as u64;
            self.read.set(self.read.get() + n as u64);
            Ok(n)
        }
    }

    impl Seek for Hole<'_> {
        fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
            let size = self.front.len() as u64 + self.hole + self.back.len() as u64;
            self.at = match to {
                std::io::SeekFrom::Start(n) => n,
                std::io::SeekFrom::End(n) => size.saturating_add_signed(n),
                std::io::SeekFrom::Current(n) => self.at.saturating_add_signed(n),
            };
            Ok(self.at)
        }
    }

    /// The numbers of /nav, the doubt, and how many bytes were read of a file with this hole.
    fn over(front: &[u8], hole: u64, back: &[u8]) -> (Vec<Topic>, usize, Option<String>, u64) {
        let read = std::cell::Cell::new(0);
        let b = pieces(Hole { front, hole, back, at: 0, read: &read }, NONE, KEPT).unwrap();
        let n = b.channels.iter().find(|c| c.name == "/nav.v").map_or(0, |c| c.v.len());
        (b.topics, n, b.doubt, read.get())
    }

    /// The end of an MCAP file with three messages and this checksum of all before it.
    fn ending(crc: u32) -> Vec<u8> {
        [rec(15, &[&crc.to_le_bytes()]), rec(11, &[&3u64.to_le_bytes(), &[0; 34]]), rec(2, &[&[0; 20]]), MCAP.to_vec()].concat()
    }

    #[test]
    fn an_attachment_of_100_gib_is_passed_over() {
        let long = 100u64 << 30;
        let front = [MCAP, &rec(1, &[&text("ros2"), &text("test 1")]), &nav(), &at(1..4), &[9u8], &long.to_le_bytes()].concat();
        let (_, n, doubt, read) = over(&front, long, &ending(0));
        assert_eq!((n, doubt), (3, None));
        assert!(read < 4 << 20, "{read} bytes were read");
        // The file ends inside of it. A seek behind its end would not fail.
        let (_, n, doubt, _) = over(&front, long - 1, &[]);
        assert!(n == 3 && doubt.as_deref().is_some_and(|d| d.contains("cut off")), "{n} {doubt:?}");
    }

    /// The checksum of all that is before the end is held although the attachment was passed over: it is read for it then.
    #[test]
    fn a_checksum_over_an_attachment_is_held() {
        let long = (3u64 << 20) + 5;
        let header = rec(1, &[&text("ros2"), &text("test 1")]);
        let front = [MCAP, &header, &nav(), &at(1..4), &[9u8], &long.to_le_bytes()].concat();
        let all = [&front[..], &vec![0; long as usize]].concat();
        for right in [crc::crc32(0, &all), crc::crc32(0, &all[8..]), crc::crc32(0, &all[8 + header.len()..])] {
            let (_, n, doubt, _) = over(&front, long, &ending(right));
            assert_eq!((n, doubt), (3, None), "{right:08x}");
            let (_, n, doubt, _) = over(&front, long, &ending(right ^ 1));
            assert!(n == 3 && doubt.as_deref().is_some_and(|d| d.contains("checksum")), "{doubt:?}");
        }
    }

    /// Nobody can read the pictures of /camera, so their bytes stay on the disk. They are counted.
    #[test]
    fn a_message_of_3_gib_that_nobody_reads_is_passed_over() {
        let long = 3u64 << 30;
        let camera = rec(4, &[&2u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/camera"), &text("flatbuffer"), &0u32.to_le_bytes()]);
        let mut picture = message(2, 4_000_000_000, b"");
        picture[1..9].copy_from_slice(&(22 + long).to_le_bytes());
        let front = [MCAP, &nav(), &camera, &at(1..3), &picture].concat();
        let (topics, n, doubt, read) = over(&front, long, &ending(0));
        assert_eq!((n, doubt), (2, None));
        assert!(topics.iter().any(|t| t.name == "/camera" && t.count == 1 && t.closed.is_some()), "{topics:?}");
        assert!(read < 4 << 20, "{read} bytes were read");
    }

    /// Three numbers of /nav and six of /wide are 9 * 16 = 144 bytes. With room for fewer the recording is refused, and the
    /// topic to leave out is named. Nothing is left out in silence.
    #[test]
    fn more_numbers_than_are_kept_are_refused_with_the_largest_topic() {
        let wide = rec(4, &[&2u16.to_le_bytes(), &0u16.to_le_bytes(), &text("/wide"), &text("json"), &0u32.to_le_bytes()]);
        let six: Vec<u8> = (1..7u64).flat_map(|s| message(2, s * 1_000_000_000, b"{}")).collect();
        let inside = [nav(), wide, at(1..4), six].concat();
        for f in [whole(&[inside.clone()], 9), whole(&[part(&inside, true, None, None)], 9)] {
            let of = |most: usize| pieces(std::io::Cursor::new(&f[..]), NONE, most);
            assert_eq!(of(144).unwrap().channels.iter().map(|c| c.v.len()).collect::<Vec<_>>(), [3, 6]);
            let why = of(143).unwrap_err();
            assert!(why.contains("/wide") && why.contains("2 GB") && !why.contains("/nav"), "{why}");
        }
        // A database with 401 numbers of /wind and fewer of the others, with room for 100.
        let why = db3::read(&database(true, "demo_msgs/msg/Odom", false), NONE, 1_600).unwrap_err();
        assert!(why.contains("/wind"), "{why}");
    }

    /// Three descriptions of 1 + 7 + 1000 = 1008 bytes and three numbers of 16 are 3072 bytes. Each description stands in the
    /// file twice, as at the end of an ordinary one, and is kept once. A new text for one of them takes the place of the old.
    #[test]
    fn descriptions_count_once_against_what_is_kept() {
        let one = |id: u16, letter: &str| rec(3, &[&id.to_le_bytes(), &text("k"), &text("ros2msg"), &text(&letter.repeat(1000))]);
        let three = || (1..4).map(|id| one(id, "a")).collect::<Vec<_>>().concat();
        let f = whole(&[three(), nav(), at(1..4), three(), one(2, "b")], 3);
        let of = |most: usize| pieces(std::io::Cursor::new(&f[..]), NONE, most);
        let b = of(3072).unwrap();
        assert_eq!((b.channels[0].v.len(), b.doubt), (3, None));
        let why = of(3071).unwrap_err();
        assert!(why.contains("the descriptions of its messages need more than 2 GB"), "{why}");
    }

    /// Two metadata entries: 1 letter of the name, 2 between, 2 of the key, 100 of the value and 48 for the two texts are 153
    /// bytes each. With three numbers of 16 that is 354. The same entries again take the place of the first ones, and need room
    /// for one more of them for a moment: 507.
    #[test]
    fn metadata_counts_against_what_is_kept() {
        let map = [text("k1"), text(&"v".repeat(100)), text("k2"), text(&"v".repeat(100))].concat();
        let meta = rec(12, &[&text("m"), &(map.len() as u32).to_le_bytes(), &map]);
        let of = |times: usize, most: usize| pieces(std::io::Cursor::new(whole(&[nav(), at(1..4), meta.repeat(times)], 3)), NONE, most);
        assert_eq!(of(1, 354).unwrap().facts["m: k2"].len(), 100);
        let why = of(1, 353).unwrap_err();
        assert!(why.contains("its metadata needs more than 2 GB"), "{why}");
        assert!(of(9, 507).is_ok());
    }

    #[test]
    fn descriptions_that_many_channels_share_have_a_limit() {
        let schema = format!("float64 x\n{}", "# a comment\n".repeat(90_000)).into_bytes();
        let mut f = [MCAP.to_vec(), rec(3, &[&1u16.to_le_bytes(), &text(&"k".repeat(100_000)), &text("ros2msg"), &(schema.len() as u32).to_le_bytes(), &schema])].concat();
        for id in 0u16..100 {
            f.extend(rec(4, &[&id.to_le_bytes(), &1u16.to_le_bytes(), &text(&format!("/t{id}")), &text("cdr"), &0u32.to_le_bytes()]));
            f.extend(message(id, 1_000_000_000, &[0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]));
        }
        f.extend(MCAP);
        let b = read(&f, NONE).unwrap();
        assert_eq!(b.topics.len(), 100);
        assert!(b.topics.iter().all(|t| t.kind.len() <= 256));
        assert!(b.topics.iter().any(|t| t.closed.as_ref().is_some_and(|c| c.contains("more than are read"))));
        assert!(b.topics.iter().any(|t| t.closed.is_none()));
    }
}

#[cfg(test)]
mod publishers {
    use super::*;

    /// A field of a record head of a ROS 1 bag, and the head with its length.
    fn head(fields: &[(&str, &[u8])]) -> Vec<u8> {
        let body: Vec<u8> = fields.iter().flat_map(|(k, v)| [&((k.len() + 1 + v.len()) as u32).to_le_bytes()[..], k.as_bytes(), b"=", v].concat()).collect();
        [&(body.len() as u32).to_le_bytes()[..], &body].concat()
    }

    fn record(fields: &[(&str, &[u8])], data: &[u8]) -> Vec<u8> {
        [&head(fields)[..], &(data.len() as u32).to_le_bytes(), data].concat()
    }

    /// A JointState as ROS 1 writes it: a header, the names, the positions, and no velocities or efforts.
    fn joint_state(names: [&str; 2], at: [f64; 2]) -> Vec<u8> {
        let mut m = [0u8; 16].to_vec();
        m.extend(2u32.to_le_bytes());
        for n in names {
            m.extend((n.len() as u32).to_le_bytes());
            m.extend(n.as_bytes());
        }
        m.extend(2u32.to_le_bytes());
        at.iter().for_each(|v| m.extend(v.to_le_bytes()));
        m.extend([0; 8]);
        m
    }

    /// Three positions in two chunks. The second message has a length that its chunk does not have, or a chunk is packed and
    /// has fewer bytes than its head says.
    #[test]
    fn a_damaged_record_inside_a_chunk_of_a_ros_1_bag_is_a_doubt() {
        let conn = head(&[("topic", b"/x"), ("type", b"demo/X"), ("message_definition", b"float32 v\n")]);
        let link = record(&[("op", &[7]), ("conn", &[0; 4]), ("topic", b"/x")], &conn[4..]);
        let message = |second: u32| record(&[("op", &[2]), ("conn", &[0; 4]), ("time", &[second.to_le_bytes(), [0; 4]].concat())], &1.5f32.to_le_bytes());
        let part = |inside: &[u8], kind: &[u8], size: usize| record(&[("op", &[5]), ("compression", kind), ("size", &(size as u32).to_le_bytes())], inside);
        let first = [link.clone(), message(1), message(2)].concat();
        let of = |first: Vec<u8>, kind: &[u8], size: usize| {
            let plain = Helpers { unpack: |_, b, _| Ok(b.to_vec()), json: |_| vec![] };
            let b = read(&[ROS1.to_vec(), record(&[("op", &[3])], &[b' '; 50]), part(&first, kind, size), part(&message(3), b"none", message(3).len())].concat(), plain).unwrap();
            (b.channels[0].v.len(), b.doubt, b.holes)
        };
        assert_eq!(of(first.clone(), b"none", first.len()), (3, None, false));
        assert_eq!(of(first.clone(), b"lz4", first.len()), (3, None, false));
        let (n, doubt, holes) = of(first.clone(), b"lz4", first.len() + 9);
        assert!(n == 3 && holes && doubt.as_deref().is_some_and(|d| d.contains("bytes that the file says")), "{n} {doubt:?}");
        // The length of the data of the second message: four bytes from its end, before the four of the number.
        let mut bad = first.clone();
        let at = bad.len() - 8;
        bad[at] = 200;
        let (n, doubt, holes) = of(bad, b"none", first.len());
        assert!(n == 2 && holes && doubt.as_deref().is_some_and(|d| d.contains("a record in a part of it is damaged")), "{n} {doubt:?}");
    }

    /// The index at the end counts the messages of each part. A bag that has fewer has lost some without a word.
    #[test]
    fn a_ros_1_bag_with_fewer_messages_than_its_index_names_is_a_doubt() {
        let conn = head(&[("topic", b"/x"), ("type", b"demo/X"), ("message_definition", b"float32 v\n")]);
        let link = record(&[("op", &[7]), ("conn", &[0; 4]), ("topic", b"/x")], &conn[4..]);
        let message = |second: u32| record(&[("op", &[2]), ("conn", &[0; 4]), ("time", &[second.to_le_bytes(), [0; 4]].concat())], &1.5f32.to_le_bytes());
        let inside = [link, message(1), message(2)].concat();
        let chunk = record(&[("op", &[5]), ("compression", b"none"), ("size", &(inside.len() as u32).to_le_bytes())], &inside);
        let of = |named: u32| {
            let index = record(&[("op", &[6])], &[0u32.to_le_bytes(), named.to_le_bytes()].concat());
            let plain = Helpers { unpack: |_, b, _| Ok(b.to_vec()), json: |_| vec![] };
            let b = read(&[ROS1.to_vec(), record(&[("op", &[3])], &[b' '; 50]), chunk.clone(), index].concat(), plain).unwrap();
            (b.channels[0].v.len(), b.doubt, b.holes)
        };
        assert_eq!(of(2), (2, None, false));
        let (n, doubt, holes) = of(3);
        assert!(n == 2 && holes && doubt.as_deref().is_some_and(|d| d.contains("index names 3 messages")), "{n} {doubt:?}");
    }

    /// Two nodes publish one topic, each with its own connection and its own joints: four places, not two that are shared.
    #[test]
    fn two_publishers_of_joint_states_have_their_own_places() {
        let def = "Header header\nstring[] name\nfloat64[] position\nfloat64[] velocity\nfloat64[] effort\n================================================================================\nMSG: std_msgs/Header\nuint32 seq\ntime stamp\nstring frame_id\n";
        let conn = head(&[("topic", b"/joint_states"), ("type", b"sensor_msgs/JointState"), ("message_definition", def.as_bytes())]);
        let link = |id: u32| record(&[("op", &[7]), ("conn", &id.to_le_bytes()), ("topic", b"/joint_states")], &conn[4..]);
        let message = |id: u32, second: u32, names: [&str; 2], at: [f64; 2]| record(&[("op", &[2]), ("conn", &id.to_le_bytes()), ("time", &[second.to_le_bytes(), 0u32.to_le_bytes()].concat())], &joint_state(names, at));
        let wheels = ["wheel_left", "wheel_right"];
        let arm = ["shoulder", "elbow"];
        let inside = [link(0), link(1), message(0, 1, wheels, [10., 11.]), message(1, 2, arm, [20., 21.]), message(0, 3, wheels, [12., 13.]), message(1, 4, arm, [22., 23.])].concat();
        let size = (inside.len() as u32).to_le_bytes();
        let all = [ROS1.to_vec(), record(&[("op", &[3])], &[b' '; 50]), record(&[("op", &[5]), ("compression", b"none"), ("size", &size)], &inside)].concat();
        let none = Helpers { unpack: |_, _, _| Err("not packed".into()), json: |_| vec![] };
        let b = read(&all, none).unwrap();
        let of = |i: usize| b.channels.iter().find(|c| c.name == format!("/joint_states.position[{i}]")).map(|c| c.v.clone());
        assert_eq!((of(0), of(1), of(2), of(3)), (Some(vec![10., 12.]), Some(vec![11., 13.]), Some(vec![20., 22.]), Some(vec![21., 23.])));
        assert_eq!(b.facts.get("joints of joint_states").map(String::as_str), Some("[0] wheel_left, [1] wheel_right, [2] shoulder, [3] elbow"));
    }

    const PLAIN: Helpers = Helpers { unpack: |_, b, _| Ok(b.to_vec()), json: |_| vec![] };

    /// Ten connections without a message. The name of the kind is 200 letters long, so they are more than 2,000 bytes, and with all
    /// that belongs to them far less than 100,000.
    #[test]
    fn connections_of_a_ros_1_bag_count_against_what_is_kept() {
        let kind = format!("demo/{}", "K".repeat(195));
        let conn = head(&[("topic", b"/x"), ("type", kind.as_bytes()), ("message_definition", b"float32 v\n")]);
        let links: Vec<u8> = (0..10u32).flat_map(|id| record(&[("op", &[7]), ("conn", &id.to_le_bytes()), ("topic", b"/x")], &conn[4..])).collect();
        let f = [ROS1.to_vec(), record(&[("op", &[3])], &[b' '; 50]), links].concat();
        let of = |most: usize| pieces(std::io::Cursor::new(&f[..]), PLAIN, most);
        assert_eq!(of(100_000).unwrap().topics.len(), 10);
        let why = of(2_000).unwrap_err();
        assert!(why.contains("the descriptions of its messages need more than 2 GB"), "{why}");
    }

    /// One byte more than the 64 MB of descriptions that are read.
    #[test]
    fn a_connection_that_is_too_long_is_not_read() {
        let link = record(&[("op", &[7]), ("conn", &[0; 4]), ("topic", b"/x")], &vec![0; DESCRIBED + 1]);
        let why = pieces(std::io::Cursor::new([&ROS1[..], &link].concat()), PLAIN, KEPT).unwrap_err();
        assert!(why.contains("longer than is read"), "{why}");
    }

    /// A hundred messages, each with two new joints of 100 letters: 20,000 bytes of names, and 200 numbers of 16 bytes are 3,200.
    #[test]
    fn names_of_joints_count_against_what_is_kept() {
        let def = "Header header\nstring[] name\nfloat64[] position\nfloat64[] velocity\nfloat64[] effort\n================================================================================\nMSG: std_msgs/Header\nuint32 seq\ntime stamp\nstring frame_id\n";
        let conn = head(&[("topic", b"/joint_states"), ("type", b"sensor_msgs/JointState"), ("message_definition", def.as_bytes())]);
        let mut f = [ROS1.to_vec(), record(&[("op", &[3])], &[b' '; 50]), record(&[("op", &[7]), ("conn", &[0; 4]), ("topic", b"/joint_states")], &conn[4..])].concat();
        for i in 0..100u32 {
            let (a, b) = (format!("a{i:099}"), format!("b{i:099}"));
            f.extend(record(&[("op", &[2]), ("conn", &[0; 4]), ("time", &[(1 + i).to_le_bytes(), [0; 4]].concat())], &joint_state([&a, &b], [1., 2.])));
        }
        let of = |most: usize| pieces(std::io::Cursor::new(&f[..]), PLAIN, most);
        assert!(of(1_000_000).is_ok());
        let why = of(20_000).unwrap_err();
        assert!(why.contains("The largest topic is /joint_states"), "{why}");
    }
}
