//! Recordings of ROS 2 as its recorder wrote them until 2023, and still does when told to: an SQLite file (`.db3`) with
//! a table of topics and one of messages. From Iron on it says itself how each message is built. Before that it names
//! only the kind, and the usual kinds are known here (see [`crate::known`]).

use std::borrow::Cow;
use std::io::Read;
use std::path::Path;

use rusqlite::{Connection, OpenFlags, limits::Limit, types::ValueRef};

use crate::{Ask, Bag, DESCRIBED, Helpers, Reader, Topic, Way, Work, known, ros};

pub const HEAD: &[u8] = b"SQLite format 3\0";
const ZSTD: &[u8] = &[0x28, 0xb5, 0x2f, 0xfd];

/// The most bytes of a database that are copied into the memory. SQLite takes them in one piece, and no more than this.
const COPIED: u64 = 2_000_000_000;

/// Reads a database that is in the memory.
pub(crate) fn read<'a>(b: &[u8], ask: impl Into<Ask<'a>>, most: usize) -> Result<Bag, String> {
    let (whole, cut) = pages(b, b.len() as u64);
    with(&copied(&b[..whole as usize])?, cut, ask.into(), most)
}

/// Reads a database of any size from the disk. Nothing is written, not even beside it. A second file beside it (`-wal` or
/// `-journal`) is not read, and SQLite does not say so: whoever calls this has to look for one before.
pub(crate) fn read_path(path: &Path, ask: Ask, most: usize) -> Result<Bag, String> {
    read_large(path, ask, most, COPIED)
}

/// `copied`: the most bytes that are copied into the memory. A test gives a small number, so that it needs no large file.
pub(crate) fn read_large<'a>(path: &Path, ask: impl Into<Ask<'a>>, most: usize, copied: u64) -> Result<Bag, String> {
    let why = |e: std::io::Error| format!("it could not be read: {e}");
    let mut f = std::fs::File::open(path).map_err(why)?;
    let size = f.metadata().map_err(why)?.len();
    let mut head = vec![];
    (&mut f).take(100).read_to_end(&mut head).map_err(why)?;
    let (_, cut) = pages(&head, size);
    // SQLite opens no file that has fewer pages than it says. In a copy in the memory that can be put right.
    match cut {
        Some(cut) if size > copied => Err(format!("{cut}. A database of more than 2 GB is only read when all of it is there. Copy the recording again")),
        None if size >= 512 => with(&on_disk(path)?, None, ask.into(), most),
        _ => read(&std::fs::read(path).map_err(why)?, ask, most),
    }
}

/// How many bytes of the file can be given to SQLite, and what says that a part of the file is missing. `head` has its first 100
/// bytes, or more. SQLite fills what is missing at the end of a copy with zeros and reads them as numbers. So only whole pages are
/// given to it, and a copy that ends inside a page, or holds fewer pages than its head says, is cut whatever the queries say.
fn pages(head: &[u8], size: u64) -> (u64, Option<String>) {
    let page = if head.len() >= 100 { match u16::from_be_bytes([head[16], head[17]]) { 1 => 65536, n => u64::from(n) } } else { 0 };
    if page == 0 {
        return (size, None);
    }
    let usable = size / page * page;
    let pages = u64::from(u32::from_be_bytes([head[28], head[29], head[30], head[31]]));
    let said = head[24..28] == head[92..96] && pages > 0;
    let cut = if usable != size {
        Some(format!("the file ends inside a page ({size} bytes, pages of {page}), so that page was not read"))
    } else if said && size / page < pages {
        Some(format!("the file holds {} of the {pages} pages that it says it has", size / page))
    } else {
        None
    };
    (usable.max(size.min(511)), cut)
}

/// The database as a copy in the memory.
fn copied(b: &[u8]) -> Result<Connection, String> {
    if b.len() < 512 {
        return Err("the database is cut off at its beginning".into());
    }
    if b.len() as u64 > COPIED {
        return Err("it is larger than 2 GB, and here all of it would have to go into the memory".into());
    }
    // A recorder that was killed leaves the file saying that a second one belongs to it, and a copy that was cut off says
    // that it is longer. What is there can be read all the same, so the copy in memory says neither.
    let whole = (&b[..18]).chain(&[1u8, 1][..]).chain(&b[20..28]).chain(&[0u8; 4][..]).chain(&b[32..]);
    let mut db = Connection::open_in_memory().map_err(say)?;
    db.deserialize_read_exact("main", whole, b.len(), true).map_err(say)?;
    Ok(db)
}

/// The database where it lies, to read only, and as a file that nobody changes meanwhile. So SQLite makes no file beside it, takes no
/// lock, and also opens one whose recorder was killed (bytes 18 and 19 are 2) without the second file that belonged to it.
fn on_disk(path: &Path) -> Result<Connection, String> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    Connection::open_with_flags(address(path)?, flags).map_err(say)
}

/// The address of a file for SQLite. Only an address can say that nobody changes the file.
fn address(path: &Path) -> Result<String, String> {
    #[cfg(unix)]
    let name = std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec();
    #[cfg(not(unix))]
    let name = of_windows(path.to_str().ok_or("its name has letters that cannot be read. Give it another name")?).into_bytes();
    Ok(uri(&name))
}

/// A name of Windows as it is written in an address: C:\a.db3 is /C:/a.db3.
#[cfg(any(test, not(unix)))]
fn of_windows(name: &str) -> String {
    let name = name.replace('\\', "/");
    // The long form of a name, which Windows gives for a file that it looked up.
    let short = name.strip_prefix("//?/").map(|n| n.strip_prefix("UNC/").map_or(n.to_string(), |n| format!("//{n}")));
    let name = short.unwrap_or(name);
    if name.as_bytes().get(1) == Some(&b':') { format!("/{name}") } else { name }
}

fn uri(name: &[u8]) -> String {
    // Two slashes before a name that begins with one: without them the first folder of //a/b would be taken for a computer.
    let mut out = String::from(if name.starts_with(b"/") { "file://" } else { "file:" });
    for b in name {
        if b.is_ascii_alphanumeric() || b"/-_.~:".contains(b) { out.push(char::from(*b)) } else { out += &format!("%{b:02X}") }
    }
    out + "?immutable=1"
}

/// The recording in an open database. `cut`: what is already known to be missing.
fn with(db: &Connection, cut: Option<String>, ask: Ask, most: usize) -> Result<Bag, String> {
    let mut bag = whole_or_cut(db, ask, most)?;
    if bag.doubt.is_none() {
        bag.doubt = cut;
    }
    Ok(bag)
}

fn whole_or_cut(db: &Connection, ask: Ask, most: usize) -> Result<Bag, String> {
    // The file is somebody's: nothing in its description may do more than hold tables.
    db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA cell_size_check=ON; PRAGMA query_only=ON; PRAGMA mmap_size=0;").map_err(say)?;
    let tables: Vec<String> = all(db, "SELECT name FROM sqlite_master WHERE type='table'", |r| r.get(0))?;
    let has = |n: &str| tables.iter().any(|t| t == n);
    if !has("topics") || !has("messages") {
        return Err("it is an SQLite database, and no recording of ROS 2: it has no tables named topics and messages".into());
    }

    let (w, wrong) = take(db, &tables, ask, most, "timestamp")?;
    let Some(e) = wrong else { return w.end() };
    // The list of times is damaged, or the messages are. In the order in which they were written more of them can be there.
    let count = |w: &Work| w.ways.values().map(|w| w.topic.count).sum::<u64>();
    // Read to the end without a fault, that order has every message, even when the first one counted as many by naming one twice.
    let mut w = match take(db, &tables, ask, most, "rowid") {
        Ok((other, again)) if again.is_none() || count(&other) > count(&w) => other,
        _ => w,
    };
    w.out.doubt = Some(format!("a part of it is damaged or missing, and {} messages could be read: {e}", count(&w)));
    w.out.holes = true;
    w.end()
}

/// The topics and all messages in that order, and what was wrong when it could not go on.
fn take(db: &Connection, tables: &[String], ask: Ask, most: usize, order: &str) -> Result<(Work, Option<String>), String> {
    let has = |n: &str| tables.iter().any(|t| t == n);
    // A column that is worked out can be 900 MB in one row, made and copied before it is counted. So while the
    // descriptions are read, SQLite makes nothing longer than the budget.
    let before = db.set_limit(Limit::SQLITE_LIMIT_LENGTH, DESCRIBED as i32).map_err(say)?;
    let mut w = Work::new(ask, most);
    w.out.facts.insert("profile".into(), "ros2".into());
    w.out.facts.insert("written with".into(), "rosbag2, sqlite3".into());
    if has("schema") {
        if let Ok(v) = all(db, "SELECT ros_distro FROM schema LIMIT 1", |r| r.get::<_, String>(0)) {
            w.out.facts.extend(v.into_iter().next().filter(|d| d.len() < 200).map(|d| ("ROS".to_string(), d)));
        }
    }
    let (told, much): (Vec<(String, String, String)>, bool) = if has("message_definitions") {
        some(db, "SELECT topic_type, encoding, encoded_message_definition FROM message_definitions", |r| {
            let d: (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let n = d.0.len() + d.1.len() + d.2.len();
            Ok((d, n))
        }).unwrap_or_default()
    } else {
        Default::default()
    };
    let (topics, more) = some(db, "SELECT id, name, type, serialization_format FROM topics", |r| {
        let t: (i64, String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?);
        let n = t.1.len() + t.2.len() + t.3.len();
        Ok((t, n))
    })?;
    if much || more {
        w.wrong(true, "its list of topics or of descriptions is more than is read");
    }
    for (id, name, kind, how) in topics {
        let Ok(id) = u32::try_from(id) else { continue };
        let own = told.iter().find(|d| d.0 == kind && d.1 == "ros2msg" && !d.2.is_empty()).map(|d| Cow::Borrowed(d.2.as_str()));
        let reader = match own.or_else(|| known::text(&kind).map(Cow::Owned)) {
            _ if how != "cdr" => Reader::Closed(format!("messages of the kind {how} are not read yet")),
            // Many topics can be of one kind, and each reads its description, so all of them count, as in an MCAP file.
            Some(text) => {
                w.described = w.described.saturating_add(text.len());
                if w.described > DESCRIBED {
                    Reader::Closed("the descriptions of the messages are more than are read".into())
                } else {
                    ros::Layout::new(&kind, &text, true).map_or_else(Reader::Closed, Reader::Ros)
                }
            }
            None => Reader::Closed(format!("the file does not say how {kind} is built, and it is none of the kinds that Quarter knows. A recording of ROS 2 Iron or newer says it")),
        };
        let log = kind.ends_with("/Log");
        w.ways.insert(id, Way { topic: Topic { name: crate::topic_name(name), kind, count: 0, closed: None }, reader, log, kept: 0, part: false });
    }
    db.set_limit(Limit::SQLITE_LIMIT_LENGTH, before).map_err(say)?;
    let wrong = messages(db, &mut w, ask.help, order).err();
    Ok((w, wrong))
}

/// The messages in that order. The bytes of one are only read when somebody asked for its topic: a camera has most of the bytes
/// of a recording. So the first query gives the row, and the second one its bytes.
fn messages(db: &Connection, w: &mut Work, help: Helpers, order: &str) -> Result<(), String> {
    let mut s = db.prepare(&format!("SELECT rowid, topic_id, timestamp, typeof(data) FROM messages ORDER BY {order}")).map_err(say)?;
    let mut one = db.prepare("SELECT data FROM messages WHERE rowid = ?1").map_err(say)?;
    let mut rows = s.query([]).map_err(say)?;
    // How many rows were met, and the sum of their numbers.
    let (mut seen, mut sum) = (0u64, 0i64);
    const ODD: &str = "it has messages without a topic, a time or data that can be read";
    while let Some(r) = rows.next().map_err(say)? {
        seen += 1;
        if let Ok(ValueRef::Integer(row)) = r.get_ref(0) {
            sum = sum.wrapping_add(row);
        }
        let (Ok(ValueRef::Integer(row)), Ok(ValueRef::Integer(id)), Ok(ValueRef::Integer(t)), Ok(ValueRef::Text(b"blob"))) = (r.get_ref(0), r.get_ref(1), r.get_ref(2), r.get_ref(3)) else {
            w.wrong(true, ODD);
            continue;
        };
        let (Ok(id), Ok(t)) = (u32::try_from(id), u64::try_from(t)) else {
            w.wrong(true, ODD);
            continue;
        };
        if !w.wants(id) {
            w.message(id, t, &[]);
            continue;
        }
        let mut found = one.query([row]).map_err(say)?;
        let Some(d) = found.next().map_err(say)? else { return Err("the data of a message is not where its table says".into()) };
        let Ok(ValueRef::Blob(data)) = d.get_ref(0) else {
            w.wrong(true, ODD);
            continue;
        };
        // The recorder can pack each message by itself. One of ROS 2 begins with 0, so the two are never mixed up.
        if data.starts_with(ZSTD) {
            match (help.unpack)("zstd", data, 64 << 20) {
                Ok(v) => w.message(id, t, &v),
                Err(e) => w.wrong(true, format!("a message could not be unpacked: {e}")),
            }
        } else {
            w.message(id, t, data);
        }
        if w.sink.over {
            return Ok(());
        }
    }
    // The order can come from the index of the times. A message that is missing in there, or one that is in it twice in the
    // place of a different one, was passed over without a word. So the rows of the table itself are counted and added up.
    let (there, added): (i64, i64) = db.query_row("SELECT count(*), ifnull(sum(rowid), 0) FROM messages NOT INDEXED", [], |r| Ok((r.get(0)?, r.get(1)?))).map_err(say)?;
    if u64::try_from(there).is_ok_and(|n| n > seen) {
        return Err(format!("the index of its times names {seen} of its {there} messages"));
    }
    if u64::try_from(there) != Ok(seen) || added != sum {
        return Err("the index of its times does not name each of its messages once".into());
    }
    Ok(())
}

fn say(e: rusqlite::Error) -> String {
    e.to_string()
}

/// The rows until they hold `DESCRIBED` bytes, and whether there were more. A column can be worked out as it is read,
/// so a small file can give any number of bytes.
fn some<T>(db: &Connection, sql: &str, mut f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<(T, usize)>) -> Result<(Vec<T>, bool), String> {
    let mut s = db.prepare(sql).map_err(say)?;
    let mut rows = s.query([]).map_err(say)?;
    let (mut out, mut read) = (vec![], 0usize);
    while let Some(r) = rows.next().map_err(say)? {
        let (row, n) = f(r).map_err(say)?;
        read = read.saturating_add(n);
        if read > DESCRIBED {
            return Ok((out, true));
        }
        out.push(row);
    }
    Ok((out, false))
}

fn all<T>(db: &Connection, sql: &str, f: impl FnMut(&rusqlite::Row) -> rusqlite::Result<T>) -> Result<Vec<T>, String> {
    let mut s = db.prepare(sql).map_err(say)?;
    let rows = s.query_map([], f).map_err(say)?;
    rows.collect::<Result<_, _>>().map_err(say)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every name that a disk allows gets to SQLite as it is: a `?` or a `#` would end it, and `%41` would be an A.
    #[test]
    fn the_address_of_a_file_has_its_whole_name() {
        assert_eq!(uri("/data/run 1/a?b#c%41.db3".as_bytes()), "file:///data/run%201/a%3Fb%23c%2541.db3?immutable=1");
        assert_eq!(uri("ä.db3".as_bytes()), "file:%C3%A4.db3?immutable=1");
        assert_eq!(uri(b"//a/b.db3"), "file:////a/b.db3?immutable=1");
        for (name, there) in [(r"C:\runs\a.db3", "/C:/runs/a.db3"), (r"\\?\C:\runs\a.db3", "/C:/runs/a.db3"), (r"\\?\UNC\pc\runs\a.db3", "//pc/runs/a.db3"), (r"\\pc\runs\a.db3", "//pc/runs/a.db3"), (r"runs\a.db3", "runs/a.db3")] {
            assert_eq!(of_windows(name), there);
        }
    }

    /// 66 topics of one kind with a description of 1 MB: 64 of them are read, and the other two are said.
    #[test]
    fn topics_that_share_a_long_description_stop_at_the_budget() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT, type TEXT, serialization_format TEXT); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); CREATE TABLE message_definitions(topic_type TEXT, encoding TEXT, encoded_message_definition TEXT);").unwrap();
        let long = format!("float64 x\n#{}", "n".repeat((1 << 20) - 11));
        db.execute("INSERT INTO message_definitions VALUES('demo_msgs/msg/Long', 'ros2msg', ?1)", [&long]).unwrap();
        for i in 0..66 {
            db.execute("INSERT INTO topics VALUES(?1, ?2, 'demo_msgs/msg/Long', 'cdr')", rusqlite::params![i, format!("/t{i}")]).unwrap();
        }
        let bytes = db.serialize("main").unwrap();
        let bag = crate::read(&bytes, Helpers { unpack: |_, _, _| Err(String::new()), json: |_| vec![] }).unwrap();
        let closed: Vec<&str> = bag.topics.iter().filter_map(|t| t.closed.as_deref()).collect();
        assert_eq!(closed, ["the descriptions of the messages are more than are read"; 2]);
    }

    /// Columns that are worked out as they are read: 100 rows of 1 MB from a small file.
    #[test]
    fn rows_that_are_worked_out_stop_at_the_budget() {
        for table in ["topics", "message_definitions"] {
            let mut db = Connection::open_in_memory().unwrap();
            let long = "TEXT GENERATED ALWAYS AS (printf('%.*c', 1048576, 'n')) VIRTUAL";
            let (kind, text) = if table == "topics" { (long, "TEXT") } else { ("TEXT DEFAULT 'a'", long) };
            db.execute_batch(&format!("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT DEFAULT '/t', type {kind}, serialization_format TEXT DEFAULT 'cdr'); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); CREATE TABLE message_definitions(id INTEGER, topic_type TEXT DEFAULT 'a', encoding TEXT DEFAULT 'ros2msg', encoded_message_definition {text});")).unwrap();
            for i in 0..if table == "topics" { 100 } else { 1 } {
                db.execute("INSERT INTO topics(id) VALUES(?1)", [i]).unwrap();
            }
            for i in 0..if table == "topics" { 0 } else { 100 } {
                db.execute("INSERT INTO message_definitions(id) VALUES(?1)", [i]).unwrap();
            }
            let bytes = db.serialize("main").unwrap();
            let bag = crate::read(&bytes, Helpers { unpack: |_, _, _| Err(String::new()), json: |_| vec![] }).unwrap();
            assert!(bag.topics.len() < 64, "{table}: {}", bag.topics.len());
            assert_eq!(bag.doubt.as_deref(), Some("its list of topics or of descriptions is more than is read"), "{table}");
        }
    }

    /// One row of 100 MB, worked out as it is read.
    #[test]
    fn one_row_longer_than_the_budget_is_not_made() {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch("CREATE TABLE topics(id INTEGER PRIMARY KEY, name TEXT DEFAULT '/t', type TEXT GENERATED ALWAYS AS (printf('%.*c', 100000000, 'n')) VIRTUAL, serialization_format TEXT DEFAULT 'cdr'); CREATE TABLE messages(id INTEGER PRIMARY KEY, topic_id INTEGER, timestamp INTEGER, data BLOB); INSERT INTO topics(id) VALUES(1);").unwrap();
        let bytes = db.serialize("main").unwrap();
        let e = crate::read(&bytes, Helpers { unpack: |_, _, _| Err(String::new()), json: |_| vec![] }).unwrap_err();
        // SQLite gives no value, or says so, for one that would be too long, so the row is not read.
        assert!(e.contains("Null") || e.contains("too big"), "{e}");
    }
}
