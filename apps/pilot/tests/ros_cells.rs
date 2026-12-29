//! The cells of a battery in a ROS recording: sensor_msgs/BatteryState, whose list `cell_voltage` has NaN for a cell that nobody knows.
//!
//! NO REAL RECORDING IS USED. The bags are MADE BY THIS TEST, byte by byte, in the layout of the ROS 1 bag format 2.0 and of the
//! message. No ROS tool opened them.

use pilot::day::{Answer, Day, day, limits};
use pilot::flight::Flight;
use pilot::{day_out, log};

const MAGIC: &[u8] = b"#ROSBAG V2.0\n";
const N: f32 = f32::NAN;

const DEFINITION: &str = "std_msgs/Header header\nfloat32 voltage\nfloat32 temperature\nfloat32 current\nfloat32 charge\nfloat32 capacity\nfloat32 design_capacity\nfloat32 percentage\nuint8 power_supply_status\nuint8 power_supply_health\nuint8 power_supply_technology\nbool present\nfloat32[] cell_voltage\nfloat32[] cell_temperature\nstring location\nstring serial_number\n\n================================================================================\nMSG: std_msgs/Header\nuint32 seq\ntime stamp\nstring frame_id\n";

fn head(f: &[(&str, &[u8])]) -> Vec<u8> {
    let b: Vec<u8> = f.iter().flat_map(|(k, v)| [&((k.len() + 1 + v.len()) as u32).to_le_bytes()[..], k.as_bytes(), b"=", *v].concat()).collect();
    [&(b.len() as u32).to_le_bytes()[..], &b].concat()
}

fn rec(f: &[(&str, &[u8])], d: &[u8]) -> Vec<u8> {
    [head(f), (d.len() as u32).to_le_bytes().to_vec(), d.to_vec()].concat()
}

type Volts = fn(f64) -> [f32; 4];

/// The cells of a pack at a time. The voltage of the pack is the sum of `all`.
struct Pack {
    topic: &'static str,
    all: Volts,
    cells: Volts,
}

/// What a battery says at a time: the voltage of the pack and the list of its cells. The second number is the last digits of a real
/// sensor, to be added to each cell.
type Says = Box<dyn Fn(f64, f32) -> (f32, Vec<f32>)>;

fn bag(packs: &[Pack]) -> Vec<u8> {
    let says = |p: &Pack| -> Says {
        let (all, cells) = (p.all, p.cells);
        Box::new(move |t: f64, dust: f32| (all(t).iter().map(|v| v + dust).sum::<f32>(), cells(t).iter().map(|v| v + dust).collect::<Vec<f32>>()))
    };
    written(&packs.iter().map(|p| (p.topic, says(p))).collect::<Vec<_>>())
}

/// 30 s with ten messages a second for each pack.
fn written(packs: &[(&str, Says)]) -> Vec<u8> {
    let conn = |id: u32, topic: &str| {
        let c = head(&[("topic", topic.as_bytes()), ("type", b"sensor_msgs/BatteryState"), ("md5sum", b"0123456789abcdef0123456789abcdef"), ("message_definition", DEFINITION.as_bytes())]);
        rec(&[("op", &[7]), ("conn", &id.to_le_bytes()), ("topic", topic.as_bytes())], &c[4..])
    };
    let conns: Vec<u8> = packs.iter().enumerate().flat_map(|(k, p)| conn(k as u32, p.0)).collect();
    let mut inside = conns.clone();
    for i in 0..=300u32 {
        let t = f64::from(i) / 10.;
        let time = [(1 + i / 10).to_le_bytes(), ((i % 10) * 100_000_000).to_le_bytes()].concat();
        for (k, p) in packs.iter().enumerate() {
            // The last digits of a real sensor.
            let dust = (i % 7) as f32 / 1000.;
            let (volts, cells) = (p.1)(t, dust);
            let mut m = [&i.to_le_bytes()[..], &time, &0u32.to_le_bytes()].concat();
            for x in [volts, N, -5., N, N, N, 0.5] {
                m.extend(x.to_le_bytes());
            }
            m.extend([2, 1, 3, 1]);
            m.extend((cells.len() as u32).to_le_bytes());
            for x in cells {
                m.extend(x.to_le_bytes());
            }
            // No cell temperatures, no location and no serial number.
            m.extend([0; 12]);
            inside.extend(rec(&[("op", &[2]), ("conn", &(k as u32).to_le_bytes()), ("time", &time)], &m));
        }
    }
    let chunk = rec(&[("op", &[5]), ("compression", b"none"), ("size", &(inside.len() as u32).to_le_bytes())], &inside);
    let many = packs.len() as u32;
    let header = |index: u64| rec(&[("op", &[3]), ("index_pos", &index.to_le_bytes()), ("conn_count", &many.to_le_bytes()), ("chunk_count", &1u32.to_le_bytes())], &[b' '; 64]);
    let at = (MAGIC.len() + header(0).len()) as u64;
    let counts: Vec<u8> = (0..many).flat_map(|k| [k.to_le_bytes(), 301u32.to_le_bytes()].concat()).collect();
    let info = rec(&[("op", &[6]), ("ver", &1u32.to_le_bytes()), ("chunk_pos", &at.to_le_bytes()), ("start_time", &[0; 8]), ("end_time", &[0; 8]), ("count", &many.to_le_bytes())], &counts);
    [MAGIC.to_vec(), header(at + chunk.len() as u64), chunk, conns, info].concat()
}

fn held(packs: &[Pack], text: &str) -> Day {
    judged(&bag(packs), text)
}

fn judged(bytes: &[u8], text: &str) -> Day {
    static K: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!("pilot-ros-cells-{}-{}", std::process::id(), K.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.bag"), bytes).unwrap();
    let d = day(&dir, limits(&format!("over the whole log\n{text}")).unwrap()).unwrap();
    std::fs::remove_dir_all(&dir).ok();
    d
}

fn good(_: f64) -> [f32; 4] {
    [3.7; 4]
}

/// Cell 4 falls to 3.4 V from 10 to 12 s. The mean of the pack is then (3 * 3.7 + 3.4) / 4 = 3.625 V.
fn weak(t: f64) -> [f32; 4] {
    [3.7, 3.7, 3.7, if (10. ..12.).contains(&t) { 3.4 } else { 3.7 }]
}

const LIMIT: &str = "Cell voltage min >= 3.5 V";

#[track_caller]
fn open_because(d: &Day, word: &str) {
    assert!(matches!(&d.verdicts[0].answer, Answer::NotChecked(w) if w.contains(word)), "{word}: {:?}", d.verdicts);
}

#[test]
fn the_weakest_cell_of_a_ros_battery_is_judged_and_named() {
    let one = |all: Volts, cells: Volts| [Pack { topic: "/battery", all, cells }];
    let d = held(&one(weak, weak), LIMIT);
    let v = &d.verdicts[0];
    // 3.4 V, and no more than the 6 mV of the last digits over it.
    assert!(v.answer == Answer::Crossed && v.value.is_some_and(|v| (3.399..3.407).contains(&v)), "{v:?}");
    assert_eq!(day_out::json(&d)["limits"][0]["cell"], "the lowest cell is cell 4 (battery.cell_voltage[3])");
    assert_eq!(held(&one(good, good), LIMIT).verdicts[0].answer, Answer::Held);
    // In a limit that joins two signals too.
    assert_eq!(held(&one(weak, weak), "Never: Cell voltage < 3.5 V while Battery voltage > 10 V").verdicts[0].answer, Answer::Crossed);
}

#[test]
fn a_cell_that_nobody_knows_is_no_pass() {
    let one = |all: Volts, cells: Volts| [Pack { topic: "/battery", all, cells }];
    // Cell 3 is NaN all the time. The three others are fine.
    open_because(&held(&one(good, |_| [3.7, 3.7, N, 3.7]), LIMIT), "only 3 of the 4 cells");
    // The number of cells is known, and no voltage of one: the pack alone hides a weak cell.
    open_because(&held(&one(good, |_| [N; 4]), LIMIT), "The log has only the pack");
    // Cell 2 is not known for two seconds.
    let d = held(&one(good, |t| [3.7, if (10. ..12.).contains(&t) { N } else { 3.7 }, 3.7, 3.7]), LIMIT);
    assert!(matches!(d.verdicts[0].answer, Answer::NotChecked(_)), "{:?}", d.verdicts);
    // What is known and too low is still a FAIL.
    assert_eq!(held(&one(weak, |t| [weak(t)[0], N, N, weak(t)[3]]), LIMIT).verdicts[0].answer, Answer::Crossed);
}

/// The second battery of a recording was not looked at, and nobody said so.
#[test]
fn a_second_ros_battery_is_a_channel_of_its_own() {
    let d = held(&[Pack { topic: "/battery", all: good, cells: good }, Pack { topic: "/battery_2", all: weak, cells: weak }], "Cell voltage 1 min >= 3.5 V\nCell voltage 2 min >= 3.5 V");
    assert_eq!(d.verdicts.iter().map(|v| v.answer.clone()).collect::<Vec<_>>(), [Answer::Held, Answer::Crossed], "{:?}", d.verdicts);
}

/// One battery whose pack and list are written as they are given, with the last digits on what is a cell or a pack.
fn lone(volts: f32, cells: fn(f64) -> Vec<f32>) -> Vec<u8> {
    let real = |v: f32, dust: f32| if v > 0. && v < 65. { v + dust } else { v };
    written(&[("/battery", Box::new(move |t: f64, dust: f32| (volts + dust, cells(t).into_iter().map(|v| real(v, dust)).collect::<Vec<f32>>())) as Says)])
}

/// What the page of the flight says of the battery, and what it warns of.
fn page(bytes: &[u8]) -> (String, String) {
    let f = Flight::new(log::read_bytes(bytes, None).unwrap());
    let fact = f.facts.iter().find(|x| x.name == "Battery").map_or(String::new(), |x| x.value.clone());
    (fact, f.looks.iter().map(|l| l.title.clone()).chain(f.not_checked.iter().cloned()).filter(|t| t.starts_with("Battery")).collect::<Vec<_>>().join("; "))
}

#[test]
fn a_list_that_is_shorter_than_the_pack_is_no_pass() {
    // Four cells, and the fourth, at 3.0 V, is not in the list: 3 * 3.7 = 11.1 V, with half a cell more 12.95 V, under 14.1 V.
    let three = lone(14.1, |_| vec![3.7; 3]);
    open_because(&judged(&three, LIMIT), "the log does not have every cell");
    // A cell in the list that is too low is still a FAIL.
    assert_eq!(judged(&three, "Cell voltage min >= 3.8 V").verdicts[0].answer, Answer::Crossed);
    // Ten of twelve cells: 37 V of 44.4 V.
    open_because(&judged(&lone(44.4, |_| vec![3.7; 10]), LIMIT), "the log does not have every cell");
    // Three of four full cells. 16.8 V / 3 = 5.6 V is no fault of the sensor: the voltage of the pack is judged.
    let full = lone(16.8, |_| vec![4.2; 3]);
    assert_eq!(judged(&full, "Battery voltage min >= 14 V").verdicts[0].answer, Answer::Held);
    open_because(&judged(&full, LIMIT), "the log does not have every cell");
    // The whole list passes.
    assert_eq!(judged(&lone(14.8, |_| vec![3.7; 4]), LIMIT).verdicts[0].answer, Answer::Held);
}

#[test]
fn a_list_that_is_longer_than_the_pack_makes_no_more_cells() {
    // Four cells of 3.7 V are all of the 14.8 V, and eight places have nothing.
    let zeros = lone(14.8, |_| [vec![3.7f32; 4], vec![0.; 8]].concat());
    assert_eq!(judged(&zeros, LIMIT).verdicts[0].answer, Answer::Held);
    let (fact, says) = page(&zeros);
    assert!(fact.contains(", 4 cells, lowest cell 3.70 V") && says.is_empty(), "{fact} / {says}");
    // MAVLink writes 65.535 V for a cell that is not there.
    assert_eq!(judged(&lone(14.8, |_| [vec![3.7f32; 4], vec![65.535; 6]].concat()), LIMIT).verdicts[0].answer, Answer::Held);
    // NaN is a cell that nobody knows: no pass, and still no battery at 14.8 / 12 = 1.2 V per cell.
    let unknown = lone(14.8, |_| [vec![3.7f32; 4], vec![N; 8]].concat());
    open_because(&judged(&unknown, LIMIT), "only 4 of the 12 cells");
    let (fact, says) = page(&unknown);
    assert!(fact.contains(", 4 cells, lowest cell 3.70 V") && says.is_empty(), "{fact} / {says}");
    // Ten places and no voltage of a cell: 1.48 V per cell would be a FAIL that nobody measured.
    assert!(matches!(judged(&lone(14.8, |_| vec![N; 10]), LIMIT).verdicts[0].answer, Answer::NotChecked(_)));
    // A last cell of 0 V that the pack has the volts of is one that is missing: 14.8 V against 11.1 V.
    open_because(&judged(&lone(14.8, |_| vec![3.7, 3.7, 3.7, 0.]), LIMIT), "only 3 of the 4 cells");
}

/// MAVLink's BATTERY_STATUS has the voltage of the whole pack in the first place when no cell is measured, and MAVROS copies it.
#[test]
fn the_voltage_of_the_pack_in_the_first_place_is_no_cell() {
    let lists: [(f32, fn(f64) -> Vec<f32>); 5] = [
        (14.8, |_| vec![14.8]),
        (14.8, |_| [vec![14.8f32], vec![0.; 9]].concat()),
        (14.8, |_| [vec![14.8f32], vec![N; 9]].concat()),
        (14.8, |_| vec![N]),
        // 67 V is 65.534 V and the 1.466 V that are left.
        (67., |_| vec![65.534, 1.466]),
    ];
    for (k, (volts, cells)) in lists.into_iter().enumerate() {
        let b = lone(volts, cells);
        let d = judged(&b, "Battery voltage min >= 14 V\nCell voltage min >= 3.5 V");
        assert_eq!(d.verdicts[0].answer, Answer::Held, "{k}: {:?}", d.verdicts);
        assert!(matches!(&d.verdicts[1].answer, Answer::NotChecked(w) if w.contains("does not give the number of battery cells")), "{k}: {:?}", d.verdicts);
        assert!(!page(&b).1.contains("is not possible"), "{k}: {:?}", page(&b));
    }
    // One cell of 3.7 V is one.
    assert_eq!(judged(&lone(3.7, |_| vec![3.7]), LIMIT).verdicts[0].answer, Answer::Held);
}

/// Over the whole log a signal may begin 5 s late. A cell that the message calls not known does not begin late.
#[test]
fn a_cell_that_nobody_knows_at_the_start_is_no_pass() {
    let late = lone(14.8, |t| vec![3.7, 3.7, if t < 4. { N } else { 3.7 }, 3.7]);
    // 40 messages of 0.1 s.
    open_because(&judged(&late, LIMIT), "Cell 3 (battery.cell_voltage[2]) has no voltage for 4.0 s");
    open_because(&judged(&lone(14.8, |t| if t < 4. { vec![N; 4] } else { vec![3.7; 4] }), LIMIT), "have no voltage for 4.0 s");
}
