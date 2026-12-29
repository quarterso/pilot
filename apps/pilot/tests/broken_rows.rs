//! A row of a table that cannot be used is never passed over in silence. With a height column a table went to the reader of
//! rocket altimeters, which leaves out what it cannot read: a file with 500 m, 85 degrees and 9 V in it passed all three
//! limits. Each file here is made up: 200 rows of 0.1 s at 5 degrees and 15 V, up to 99 m, and one row that is not right.

mod round9_common;
use round9_common::*;
use serde_json::Value;

const LIMITS: &str = "over the whole log\nheight max <= 120 m\nroll_deg -30..30 deg\nvoltage_v min >= 14 V\n";

/// The good table under this head, with `more` put in after the hundredth row.
fn table(head: &str, more: &str) -> String {
    let mut rows: Vec<String> = (0..200).map(|i| format!("{:.1},{},5,15.0", f64::from(i) * 0.1, i.min(199 - i))).collect();
    if !more.is_empty() {
        rows.insert(100, more.into());
    }
    format!("{head}\n{}\n", rows.join("\n"))
}

fn flights(text: &str) -> (Option<i32>, String, Value) {
    run(&["flights"], &[("d/a.csv", text), ("d/limits.txt", LIMITS)], &["d"])
}

/// The names that a table of signals has, and names with units in brackets, as altimeters write them.
const HEADS: [&str; 2] = ["time_s,alt_m,roll_deg,voltage_v", "Time (s),Altitude (m),roll_deg,voltage_v"];

#[test]
fn the_good_table_passes_so_the_broken_rows_decide() {
    for head in HEADS {
        let (code, words, _) = flights(&table(head, ""));
        assert_eq!(code, Some(0), "{head}: {words}");
    }
}

#[test]
fn a_row_that_cannot_be_used_leaves_no_pass() {
    let again: String = (0..150).map(|i| format!("{:.1},{},85,8.0", f64::from(i) * 0.1, i * 4)).collect::<Vec<_>>().join("\n");
    let rows = [
        ("the time goes back", "5.0,500,85,9.0"),
        ("no time", ",500,85,9.0"),
        ("a word for the time", "x,500,85,9.0"),
        ("a cell is lost, so the others stand one to the left", "9.95,85,9.0"),
        ("cut after two cells", "9.95,50"),
        ("one cell too many", "9.95,50,5,15.0,9.0"),
        ("a second recording with a clock that began again", again.as_str()),
        ("the time of the row before, with other values", "9.9,500,85,9.0"),
    ];
    for head in HEADS {
        for (what, row) in rows {
            let (code, words, _) = flights(&table(head, row));
            assert!(!words.contains("[PASS]") && code != Some(0), "{what}, under {head}: exit {code:?}\n{words}");
        }
    }
}

/// The table is a drone's. One bad row does not make a rocket of it: it is refused, and the line is named.
#[test]
fn a_broken_row_is_named_by_its_line() {
    for (row, says) in [("5.0,500,85,9.0", "line 102: the time goes back"), ("9.95,85,9.0", "line 102: 3 cells, header has 4"), ("x,500,85,9.0", "line 102: the time \"x\" is not a number")] {
        let (code, words, _) = flights(&table(HEADS[0], row));
        assert_eq!(code, Some(5), "{words}");
        assert!(words.contains(says), "{says}: {words}");
    }
}

#[test]
fn a_cell_that_is_no_number_holds_back_its_own_column_only() {
    for (row, open) in [("9.95,99,x,15.0", "roll_deg"), ("9.95,99,,15.0", "roll_deg"), ("9.95,99,5,1O.5", "voltage_v")] {
        let (code, words, _) = flights(&table(HEADS[1], row));
        assert_eq!(code, Some(5), "{row}: {words}");
        let line = |of: &str| words.lines().find(|l| l.starts_with('[') && l.contains(of)).unwrap_or_default().to_string();
        assert!(line(open).to_lowercase().starts_with("[not checked]"), "{row}: {words}");
        assert_eq!(words.matches("[PASS]").count(), 2, "{row}: {words}");
    }
}

/// What failed with the rows that could be read stays a FAIL.
#[test]
fn a_fail_stands_beside_a_broken_row() {
    let (code, words, _) = flights(&table(HEADS[1], "9.95,300,5,15.0\n5.0,1,1,15.0"));
    assert_eq!(code, Some(3), "{words}");
    assert!(words.contains("[FAIL]") && !words.contains("[PASS]"), "{words}");
}

/// An export that holds the flight twice says nothing new the second time, and a repeated line neither.
#[test]
fn a_row_that_stands_there_twice_word_for_word_is_no_broken_row() {
    let good = table(HEADS[1], "");
    let twice = format!("{good}{}", good.split_once('\n').unwrap().1);
    for text in [twice, table(HEADS[1], "9.9,99,5,15.0"), table(HEADS[0], "9.9,99,5,15.0")] {
        let (code, words, _) = flights(&text);
        assert_eq!(code, Some(0), "{words}");
    }
}

/// Two rows at one time with different values: the second is not read. It says so for a column of any name.
#[test]
fn a_time_that_comes_twice_with_other_values_is_not_checked_in_a_table_without_a_height() {
    let text = table(HEADS[0], "9.9,99,85,9.0").replace("alt_m", "load_n");
    let limits = "over the whole log\nroll_deg -30..30 deg\nvoltage_v min >= 14 V\nload_n max <= 200 no unit\n";
    let (code, words, _) = run(&["flights"], &[("d/a.csv", &text), ("d/limits.txt", limits)], &["d"]);
    assert_eq!(code, Some(5), "{words}");
    assert_eq!(words.matches("[PASS]").count(), 1, "the load is the same in both rows: {words}");
    assert!(words.contains("same timestamp"), "{words}");
}

/// 200 rows of 0.1 s as `row` writes them from their number and their height: 0, 1, 2 to 99 m, twice 99 m, and down to 0. With
/// `more` put in after the hundredth, which is line 101 of the file, so `more` is line 102.
fn made(head: &str, row: impl Fn(usize, usize) -> String, more: &str) -> String {
    let mut rows: Vec<String> = (0..200).map(|i| row(i, i.min(199 - i))).collect();
    if !more.is_empty() {
        rows.insert(100, more.into());
    }
    format!("{head}\n{}\n", rows.join("\n"))
}

/// The time of a row, as it is written: row 57 is at 5.7 s.
fn at(i: usize) -> String {
    format!("{}.{}", i / 10, i % 10)
}

fn held(text: &str, limits: &str) -> (Option<i32>, String) {
    let (code, words, _) = run(&["flights"], &[("d/a.csv", text), ("d/limits.txt", &format!("over the whole log\n{limits}"))], &["d"]);
    (code, words)
}

/// The line of the answer on one signal, in small letters.
fn answer(words: &str, of: &str) -> String {
    words.lines().find(|l| l.starts_with('[') && l.contains(of)).unwrap_or_default().to_lowercase()
}

const ALTIMETER: &str = "Time (s),Altitude (m),roll_deg,voltage_v";

/// Five cells in each row, the last one empty, under four names. The row at 9.95 s has four: its height of 500 m is lost, and 85
/// degrees stand where the height should be. Read like that, 85 m, 9 degrees and no voltage would pass 120 m and 30 degrees.
#[test]
fn a_lost_cell_is_found_where_every_row_ends_in_a_separator() {
    let row = |i: usize, h: usize| format!("{},{h},5,15.0,", at(i));
    let (code, words, _) = flights(&made(ALTIMETER, row, ""));
    assert_eq!(code, Some(0), "{words}");
    let (code, words, _) = flights(&made(ALTIMETER, row, "9.95,85,9.0,"));
    assert_eq!(code, Some(5), "{words}");
    assert!(!words.contains("[PASS]") && words.contains("line 102"), "{words}");
}

/// The last row says 8 degrees and has no line end: it can have been 85, over the limit of 30. That the voltage is blank at
/// 5.0 s does not change this. 1 line of names and 200 rows: the last one is line 201.
#[test]
fn a_last_number_that_may_be_cut_is_in_doubt_beside_a_blank_too() {
    let row = |i: usize, h: usize| format!("{},{h},{},{}", at(i), if i == 50 { "" } else { "15.0" }, if i == 199 { 8 } else { 5 });
    let text = made("Time (s),Altitude (m),voltage_v,roll_deg", row, "");
    let open = text.trim_end();
    let (code, words) = held(open, "roll_deg -30..30 deg\n");
    assert!(code == Some(5) && !words.contains("[PASS]"), "{code:?}: {words}");
    let log = pilot::log::read_bytes(open.as_bytes(), None).unwrap();
    let cut = log.cut.unwrap();
    assert!(cut.touches("roll_deg") && cut.touches("voltage_v") && !cut.touches("height, m"), "{cut:?}");
    assert_eq!(log.perhaps_cut, Some(201));
    // With its line end only the blank is left, and the roll of 5 and 8 degrees passes.
    let (code, words) = held(&text, "roll_deg -30..30 deg\n");
    assert_eq!(code, Some(0), "{words}");
}

/// The last row of data has its line end, so its last number is whole, whatever stands behind it.
#[test]
fn a_note_or_spaces_behind_a_whole_last_row_change_nothing() {
    for end in ["End of data", "   ", "Landed at 19.9 s", "# end"] {
        let (code, words, _) = flights(&(table(HEADS[1], "") + end));
        assert_eq!(code, Some(0), "{end:?}: {words}");
    }
    // A separator behind the last number: nothing of the number is missing.
    let text = made(ALTIMETER, |i, h| format!("{},{h},5,15.0,", at(i)), "");
    let (code, words, _) = flights(text.trim_end());
    assert_eq!(code, Some(0), "{words}");
}

/// Each of these lines says 9.95 s, 500 m, 85 degrees and 9 V, and no cell of it is a number: it breaks all three limits.
#[test]
fn a_row_without_one_number_that_can_be_read_is_a_lost_row() {
    let semicolons = |i: usize, h: usize| format!("{};{h};5;15.0", at(i));
    let mut texts = vec![made(&ALTIMETER.replace(',', ";"), semicolons, "9,95;500,5;85,5;9,0")];
    texts.extend(["9.95;500;85;9.0", "9.95 500 85 9.0", "9.95 s,500 m,85 deg,9 V", "\"9.95,500,85,9.0"].map(|row| table(HEADS[1], row)));
    for text in texts {
        let (code, words, _) = flights(&text);
        assert_eq!(code, Some(5), "{words}");
        assert!(!words.contains("[PASS]") && words.contains("line 102"), "{words}");
    }
}

/// A line of units, a note and the names once more are no rows that were lost.
#[test]
fn a_line_that_is_no_row_is_no_lost_row() {
    let (names, rows) = table(HEADS[1], "").split_once('\n').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    for units in ["s,m,1,V", "sec,m,deg,V", "(s),(m),(deg),(V)"] {
        let (code, words, _) = flights(&format!("{names}\n{units}\n{rows}"));
        assert_eq!(code, Some(0), "{units}: {words}");
    }
    for note in ["Landed", "Landed at 9.9 s", "Landed, and well", HEADS[1]] {
        let (code, words, _) = flights(&table(HEADS[1], note));
        assert_eq!(code, Some(0), "{note}: {words}");
    }
    // Names with a digit in them, in a file that holds the flight twice.
    let twice = made("Time (s),Altitude (m),Temp1", |i, h| format!("{},{h},20.5", at(i)), "").repeat(2);
    let (code, words) = held(&twice, "height max <= 120 m\n");
    assert_eq!(code, Some(0), "{words}");
}

/// 200 ft are 200 x 0.3048 = 60.96 m. The unit stands in the line under the names only. A line that says a different one than the
/// name leaves open which is right.
#[test]
fn the_units_under_the_names_count() {
    let rows = "0,0\n1,100\n2,200\n3,100\n";
    let log = pilot::log::read_bytes(format!("Time (s),Altitude\ns,ft\n{rows}").as_bytes(), None).unwrap();
    let h = &log.signals[pilot::altimeter::HEIGHT];
    assert!(h.v.len() == 4 && (h.v[2] - 60.96).abs() < 1e-9 && log.cut.is_none(), "{h:?} {:?}", log.cut);
    let e = pilot::log::read_bytes(format!("Time (s),Altitude (m)\ns,ft\n{rows}").as_bytes(), None).unwrap_err();
    assert!(e.kind == "no_unit" && e.message.contains("Altitude (m)"), "{e}");
}

/// 80 A in every tenth row, 20 cells in all, and one of them is a word: 19 numbers over the limit of 50 A.
#[test]
fn a_column_with_holes_and_a_word_keeps_its_numbers() {
    let row = |i: usize, h: usize| format!("{},{h},{}", at(i), if i % 10 > 0 { "" } else if i == 100 { "ERR" } else { "80" });
    let text = made("Time (s),Altitude (m),current_a", row, "");
    let (code, words) = held(&text, "height max <= 120 m\ncurrent_a max <= 50 A\n");
    assert_eq!(code, Some(3), "{words}");
    assert!(answer(&words, "current_a").starts_with("[fail]"), "{words}");
    // 80 A is under 100 A, but nobody knows what the word stands for.
    let (code, words) = held(&text, "height max <= 120 m\ncurrent_a max <= 100 A\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(answer(&words, "current_a").starts_with("[not checked]") && words.matches("[PASS]").count() == 1, "{words}");
}

/// Before the GPS has a fix its column says so for 40 of 200 rows, 0.0 to 3.9 s. These are holes and not words: 160 numbers are left,
/// from 4.0 s on, and none of them is in doubt.
#[test]
fn a_mark_for_no_value_is_a_hole_and_not_a_word() {
    let read = |mark: &str, hole: fn(usize) -> bool| {
        let text = made("Time (s),Altitude (m),hdop", |i, h| format!("{},{h},{}", at(i), if hole(i) { mark } else { "1.1" }), "");
        pilot::log::read_bytes(text.as_bytes(), None).unwrap()
    };
    for mark in ["", "NA", "N/A", "---", "nan", "null"] {
        let log = read(mark, |i| i < 40);
        let s = &log.signals["hdop"];
        assert!(s.len() == 160 && (s.t[0] - 4.).abs() < 1e-9 && log.cut.is_none(), "{mark:?}: {} {:?}", s.len(), log.cut);
        // One between two numbers is a number that is missing.
        let log = read(mark, |i| i == 100);
        assert!(log.signals["hdop"].len() == 199 && log.cut.is_some_and(|c| c.touches("hdop") && !c.touches("height, m")), "{mark:?}");
    }
    // A column with more words than numbers, 150 to 50, is no signal.
    let log = read("8c9", |i| i % 4 > 0);
    assert!(!log.signals.contains_key("hdop") && log.cut.is_none(), "{:?}", log.cut);
}

/// Good files with a plain name for the time, which the reader of tables refuses for one line: a separator at the end of each
/// row, a last line of words, and a note that does not begin at the start of its line. The top is 99 m, and the limit 120 m.
#[test]
fn a_good_table_is_read_with_its_commas_footer_and_notes() {
    let head = "time,alt_m";
    let two = |i: usize, h: usize| format!("{},{h}", at(i));
    let cases = [
        ("a comma at the end of each row", made(head, |i, h| two(i, h) + ",", "")),
        ("a footer", made(head, two, "") + "Landed\n"),
        ("a note", made(head, two, "  # note 1")),
    ];
    for (what, text) in cases {
        let (code, words) = held(&text, "height max <= 120 m\n");
        assert_eq!(code, Some(0), "{what}: {words}");
        let (code, words) = held(&text, "height max <= 50 m\n");
        assert_eq!(code, Some(3), "{what}: {words}");
    }
    // The last cell only where something happened.
    let event = made("Time (s),Altitude (m),Event", |i, h| two(i, h) + if i == 99 { ",Apogee" } else { "" }, "");
    let (code, words) = held(&event, "height max <= 120 m\n");
    assert_eq!(code, Some(0), "{words}");
}

/// What the reader of altimeters would only guess or lose is not taken from it: the error with its line stands.
#[test]
fn a_table_that_would_lose_something_is_still_refused() {
    // A lost cell between rows that all end in a comma.
    let e = |text: &str| pilot::log::read_bytes(text.as_bytes(), None).unwrap_err();
    let comma = |i: usize, h: usize| format!("{},{h},", at(i));
    assert!(e(&made("time,alt_m", comma, "9.95,")).message.starts_with("line 2: 3 cells"));
    // A third number in each row and no name for it: nobody knows which of them is the height.
    assert!(e(&made("time,alt_m", |i, h| format!("{},{h},5", at(i)), "")).message.starts_with("line 2: 3 cells"));
    // Steps of 20 of a timestamp without a unit can be 20 ms or 20 us.
    assert!(e(&made("timestamp,alt_m", |i, h| format!("{},{h},", 1000 + 20 * i), "")).message.starts_with("line 2: 3 cells"));
}

/// The comma in the quotes divides nothing: three cells, as in the other rows.
#[test]
fn a_cell_in_quotes_may_hold_the_separator() {
    let text = made("Time (s),Altitude (m),Status", |i, h| format!("{},{h},ok", at(i)), "9.95,99,\"ok, 2 armed\"");
    let (code, words) = held(&text, "height max <= 120 m\n");
    assert_eq!(code, Some(0), "{words}");
    // A quote for inches opens nothing.
    let text = made("Time (s),Altitude (m),Status", |i, h| format!("{},{h},ok", at(i)), "9.95,99,fin 5\"");
    let (code, words) = held(&text, "height max <= 120 m\n");
    assert_eq!(code, Some(0), "{words}");
}

/// A second altitude of 500 m at 9.9 s, and in another table a second number in a column that is called "start". The first holds
/// back the height, whose source is told as a phrase, "alt_m, above the start of the log". The second does not: that is no name there.
#[test]
fn a_second_height_at_one_time_holds_back_the_height_only() {
    let head = "time_s,alt_m,start,voltage_v";
    let row = |i: usize, h: usize| format!("{},{h},{h},15.0", at(i));
    let limits = "height max <= 120 m\nvoltage_v min >= 14 V\n";
    let (code, words) = held(&made(head, row, "9.9,500,99,15.0"), limits);
    assert!(code == Some(5) && words.matches("[PASS]").count() == 1 && answer(&words, "voltage_v").starts_with("[pass]"), "{code:?}: {words}");
    let (code, words) = held(&made(head, row, "9.9,99,500,15.0"), limits);
    assert_eq!(code, Some(0), "{words}");
}

/// Thrown up from the pad at 2 s so that it reaches 300 m, then 20 m/s down to 100 m, 5 m/s to the ground, and rest: 1200 rows of
/// 0.05 s, as in r4_descent. Its height begins on row 41, and it lands after 2 + 7.82 + 10 + 20 = 39.8 s.
fn rocket(head: &str, row: impl Fn(usize, &str) -> String) -> String {
    let g = 9.80665;
    let v0 = (2. * g * 300f64).sqrt();
    let top = 2. + v0 / g;
    (0..1200).fold(format!("{head}\n"), |s, i| {
        let t = i as f64 * 0.05;
        let h = if t < 2. {
            0.
        } else if t < top {
            v0 * (t - 2.) - g * (t - 2.) * (t - 2.) / 2.
        } else if t < top + 10. {
            300. - 20. * (t - top)
        } else {
            (100. - 5. * (t - top - 10.)).max(0.)
        };
        s + &row(i, &format!("{t:.2},{h:.3}")) + "\n"
    })
}

/// The curve of a rocket gets a new name, "height, m". A second altitude of 400 m at 5 s belongs to it all the same.
#[test]
fn a_second_height_of_a_rocket_at_one_time_holds_back_its_height() {
    let limit = "height max <= 350 m\n";
    let (code, words) = held(&rocket("time,altitude_m", |_, r| r.into()), limit);
    assert_eq!(code, Some(0), "{words}");
    let again = rocket("time,altitude_m", |i, r| if i == 100 { format!("{r}\n5.00,400.000") } else { r.into() });
    let (code, words) = held(&again, limit);
    assert!(code == Some(5) && !words.contains("[PASS]"), "{code:?}: {words}");
}

fn read(text: &str) -> pilot::log::FlightLog {
    pilot::log::read_bytes(text.as_bytes(), None).unwrap_or_else(|e| panic!("{e}: {text}"))
}

/// 100 of each unit: 100 m/s and 100 x 0.3048 = 30.48 m/s, and the same for m/s2.
#[test]
fn a_speed_and_an_acceleration_by_the_second_are_known() {
    use pilot::altimeter::{PUSH, UP};
    let speeds = [("m/s", 100.), ("m/sec", 100.), ("mps", 100.), ("ft/s", 30.48), ("ft/sec", 30.48), ("fps", 30.48)].map(|(u, v)| ("velocity", UP, u, v));
    let pushes = [("m/sec^2", 100.), ("m/sec2", 100.), ("m/sec\u{b2}", 100.), ("ft/sec^2", 30.48), ("ft/sec2", 30.48), ("ft/sec\u{b2}", 30.48)].map(|(u, v)| ("accel", PUSH, u, v));
    for (name, curve, unit, value) in speeds.into_iter().chain(pushes) {
        let log = read(&format!("Time (s),Altitude,{name}\nsec,m,{unit}\n0,0,0\n1,100,100\n2,200,0\n3,100,-100\n"));
        let v = &log.signals[curve].v;
        assert!(v.len() == 4 && (v[1] - value).abs() < 1e-9 && log.cut.is_none(), "{unit}: {v:?} {:?}", log.cut);
    }
    // Feet in the name and metres under it: nobody knows which is right.
    let e = pilot::log::read_bytes(b"Time (s),Altitude,velocity (ft/s)\nsec,m,m/sec\n0,0,0\n1,100,100\n2,200,0\n", None).unwrap_err();
    assert!(e.kind == "no_unit" && e.message.contains("velocity (ft/s)"), "{e}");
}

/// The units under the names, with no unit of time in the time cell or with a digit in a unit. All four rows are read.
#[test]
fn a_line_of_units_without_a_time_or_with_a_digit_is_no_lost_row() {
    let rows = "0,0,1\n1,100,1\n2,200,1\n3,100,1\n";
    for units in [",m,m/s2", ",m,m/s^2", "sec.,m,m/s2", "s,m,m/s2", ",(m),(m/s2)", ",m,1", "T+,m,m s-2", ",m,"] {
        let log = read(&format!("Time (s),Altitude,Density\n{units}\n{rows}"));
        assert!(log.signals[pilot::altimeter::HEIGHT].v == [0., 100., 200., 100.] && log.cut.is_none(), "{units}: {:?}", log.cut);
    }
    let (code, words) = held(&made("Time (s),Altitude (m),Density\n,m,kg/m3", |i, h| format!("{},{h},1.2", at(i)), ""), "height max <= 120 m\n");
    assert_eq!(code, Some(0), "{words}");
    // 200 ft are 60.96 m, also when nothing stands under the time.
    let log = read(&format!("Time (s),Altitude,Density\n,ft,kg/m3\n{rows}"));
    assert!((log.signals[pilot::altimeter::HEIGHT].v[2] - 60.96).abs() < 1e-9);
    // The names once more are no units.
    assert_eq!(read(&format!("T,Alt,V\nT,Alt,V\n{rows}")).signals[pilot::altimeter::HEIGHT].v.len(), 4);
}

/// 100 msec are 0.1 s. A name in seconds over it leaves open which is right. An unknown word is told.
#[test]
fn a_time_in_msec_is_in_milliseconds() {
    let rows = "0,0\n100,1\n200,2\n300,3\n";
    let log = read(&format!("Elapsed time,Altitude\nmsec,m\n{rows}"));
    let t = &log.signals[pilot::altimeter::HEIGHT].t;
    assert!(t.len() == 4 && (t[1] - 0.1).abs() < 1e-12 && log.cut.is_none(), "{t:?}");
    assert_eq!(read(&format!("time,alt_m\nmsec,m\n{rows}")).signals["alt_m"].t, [0., 0.1, 0.2, 0.3]);
    assert_eq!(pilot::log::read_bytes(format!("Time (s),Altitude\nmsec,m\n{rows}").as_bytes(), None).unwrap_err().kind, "no_unit");
    let log = read(&format!("Elapsed time,Altitude\nT+,m\n{rows}"));
    assert!(log.messages.iter().any(|m| m.text.contains("\"T+\"")), "{:?}", log.messages);
    // Minutes that are read as seconds would make every speed 60 times too high, and hours 3600 times.
    for (name, unit) in [("Elapsed time", "min"), ("Time (s)", "Minutes"), ("Elapsed time", "h")] {
        let e = pilot::log::read_bytes(format!("{name},Altitude\n{unit},m\n{rows}").as_bytes(), None).unwrap_err();
        assert!(e.kind == "no_unit" && e.message.contains(unit), "{e}");
    }
}

/// The first row of the data is no line of units when it has numbers in it.
#[test]
fn a_first_row_that_is_lost_is_no_line_of_units() {
    let (names, rows) = table(HEADS[1], "").split_once('\n').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    for row in [",500 m,85 deg,9 V", "x,500,85,9.0", ",500,m,V"] {
        let (code, words, _) = flights(&format!("{names}\n{row}\n{rows}"));
        assert!(code == Some(5) && !words.contains("[PASS]") && words.contains("line 2"), "{row}: {code:?} {words}");
    }
}

/// 15.0 V in all 200 rows, and the file ends inside the last one: 1. A row in the middle lost a cell too. The 1 V is under 14 V,
/// but nobody read it: Not checked, and no FAIL. 199 numbers of 15 V are left. 1 + 200 + 1 lines: the last is line 202.
#[test]
fn a_last_number_that_may_be_cut_is_not_judged_beside_a_lost_row() {
    let whole = table(HEADS[1], "9.95,99,5");
    let text = whole.trim_end().strip_suffix("5.0").unwrap();
    assert!(text.ends_with(",5,1"));
    let (code, words, _) = flights(text);
    assert!(code == Some(5) && !words.contains("[PASS]") && !words.contains("[FAIL]"), "{code:?}: {words}");
    let log = read(text);
    let v = &log.signals["voltage_v"].v;
    assert!(v.len() == 199 && v.iter().all(|v| *v == 15.) && log.signals["roll_deg"].len() == 200, "{}", v.len());
    assert!(log.perhaps_cut == Some(202) && log.cut.is_some_and(|c| c.dropped && c.signals.is_none()));
    // With its line end the last number is whole, and 1 V fails.
    assert_eq!(flights(&format!("{text}\n")).0, Some(3));
    // The time is last, 100.5 cut to 100: nothing of that row is known to stand at its time.
    let log = read("Altitude (m),Time (s)\n1,97.5\n2,98.5\n9 9\n3,99.0\n4,99.5\n5,100");
    assert_eq!(log.signals[pilot::altimeter::HEIGHT].v, [1., 2., 3., 4.]);
}

/// A blank voltage says nothing about a way down that is read from the height, at 5 m/s to the ground. A blank in the height does, and
/// one in the acceleration, by which the launch is found.
#[test]
fn a_blank_voltage_does_not_hold_back_the_way_down() {
    let ask = |head: &str, row: &dyn Fn(usize, &str) -> String| {
        let (code, words, _) = run(&["descent"], &[("f.csv", &rocket(head, row))], &["f.csv", "--mass", "3 kg", "--max-landing", "6 m/s"]);
        (code, words)
    };
    let head = "Time (s),Altitude (m),voltage_v";
    let (code, words) = ask(head, &|i, r| format!("{r},{}", if i == 300 { "" } else { "15.0" }));
    assert_eq!(code, Some(0), "{words}");
    let (code, words) = ask(head, &|i, r| if i == 300 { "15.00,,15.0".into() } else { format!("{r},15.0") });
    assert_eq!(code, Some(5), "{words}");
    let (code, words) = ask("Time (s),Altitude (m),Acceleration (m/s2)", &|i, r| format!("{r},{}", if i == 300 { "" } else { "0" }));
    assert_eq!(code, Some(5), "{words}");
}

/// The same for the commands that are told which signals they read, or read the place only.
#[test]
fn a_blank_in_a_column_that_is_not_read_changes_nothing() {
    // A glide of 15 m/s that sinks 1 m each second for 20 s.
    let glide = |tas: usize, volt: usize| (0..20).fold("Time (s),alt (m),tas (m/s),voltage_v\n".to_string(), |s, i| s + &format!("{i},{},{},{}\n", 1000 - i, if i == tas { "" } else { "15" }, if i == volt { "" } else { "15.0" }));
    let args = ["g.csv", "--mass", "2 kg", "--area", "0.5 m2", "--density", "1.2 kg/m3", "--alt", "height, m", "--alt-unit", "m", "--tas", "tas", "--speed-band", "0.5 m/s", "--glide", "0:10", "--no-motor"];
    for (tas, volt, want) in [(99, 99, 0), (99, 5, 0), (5, 99, 5)] {
        let (code, words, _) = run(&["drag"], &[("g.csv", &glide(tas, volt))], &args);
        assert_eq!(code, Some(want), "{tas} {volt}: {words}");
    }
    // 5 degrees are under 30 degrees and 15 V over 14 V. The voltage of one row is blank.
    let text = table("Time (s),Altitude (m),roll (deg),pack (V)", "9.95,99,5,");
    for (signal, flag, limit, want) in [("roll", "--max", "30 deg", 0), ("pack", "--min", "14 V", 5)] {
        let (code, words, _) = run(&["datacheck"], &[("a.csv", &text)], &["a.csv", "--signal", signal, flag, limit]);
        assert_eq!(code, Some(want), "{signal}: {words}");
    }
    // 20 s on the way north at 20 m of height.
    let place = |lat: usize, volt: usize| made("Time (s),Altitude (m),lat,lon,voltage_v", |i, _| format!("{},20,{},-1.0,{}", at(i), if i == lat { String::new() } else { format!("51.{i:06}") }, if i == volt { "" } else { "15.0" }), "");
    for (lat, volt, want) in [(999, 100, 0), (100, 999, 5)] {
        let (code, words, _) = run(&["replay"], &[("f.csv", &place(lat, volt))], &["f.csv", "--at", "5 s"]);
        assert_eq!(code, Some(want), "{lat} {volt}: {words}");
    }
}

/// The same flight under a plain name for the time, and under the names that altimeters write. The answer is the same.
const ROCKETS: [&str; 2] = ["time,altitude_m,voltage_v", "Time (s),Altitude (m),voltage_v"];

/// How `descent` and `launch --against` end on this flight. It lands at 5 m/s. The prediction is the same flight with nothing wrong
/// in it, so an apogee of 300 m is 0 % off, and one of 295 m is 1.7 % off.
fn both(head: &str, limit: &str, row: &dyn Fn(usize, &str) -> String) -> [(Option<i32>, String); 2] {
    let (flown, good) = (rocket(head, row), rocket(head, |_, r| format!("{r},15.0")));
    let (down, said, _) = run(&["descent"], &[("f.csv", &flown)], &["f.csv", "--mass", "3 kg", "--max-landing", limit]);
    let (up, told, _) = run(&["launch"], &[("f.csv", &flown), ("p.csv", &good)], &["f.csv", "--against", "p.csv", "--within", "Apogee: 5 %"]);
    [(down, said), (up, told)]
}

/// The row without its height.
fn blank(r: &str, cell: &str) -> String {
    format!("{},{cell},15.0", r.split(',').next().unwrap())
}

/// Row i is at i x 0.05 s: 400 is 20.00 s, where the rocket is at 100 - 5 x 0.178 = 99.1 m, and 176 to 216 are 8.80 to 10.80 s, with
/// the apogee at 9.82 s. 5 m/s are under 6 m/s, so each of these would pass on what is left.
#[test]
fn a_height_that_is_doubled_or_missing_holds_back_descent_and_launch() {
    let cases: [(&str, &dyn Fn(usize, &str) -> String, i32); 8] = [
        ("nothing", &|_: usize, r: &str| -> String { format!("{r},15.0") }, 0),
        ("two heights at one time", &|i: usize, r: &str| -> String { if i == 400 { format!("{r},15.0\n20.00,250.000,15.0") } else { format!("{r},15.0") } }, 5),
        ("one blank", &|i: usize, r: &str| -> String { if i == 300 { blank(r, "") } else { format!("{r},15.0") } }, 5),
        ("no number", &|i: usize, r: &str| -> String { if i == 300 { blank(r, "nan") } else { format!("{r},15.0") } }, 5),
        ("no apogee", &|i: usize, r: &str| -> String { if (176..=216).contains(&i) { blank(r, "") } else { format!("{r},15.0") } }, 5),
        // Before the first number and after the last one none is missing.
        ("blank ends", &|i: usize, r: &str| -> String { if i == 0 || i == 1199 { blank(r, "") } else { format!("{r},15.0") } }, 0),
        // 99.105 and 99.1050 are one number.
        ("the same height twice", &|i: usize, r: &str| -> String { if i == 400 { format!("{r},15.0\n{r}0,15.0") } else { format!("{r},15.0") } }, 0),
        // The voltage is not read.
        ("two voltages at one time", &|i: usize, r: &str| -> String { if i == 400 { format!("{r},15.0\n{r},9.0") } else { format!("{r},15.0") } }, 0),
    ];
    for head in ROCKETS {
        for (what, row, want) in &cases {
            for (code, words) in both(head, "6 m/s", *row) {
                assert_eq!(code, Some(*want), "{what}, under {head}: {words}");
                assert!(*want == 0 || !words.contains("PASS"), "{what}, under {head}: {words}");
            }
        }
        // 5 m/s are over 4 m/s, also with six blanks from 37.00 to 37.25 s, in the last 3 s before the landing at 39.8 s.
        let (code, words) = &both(head, "4 m/s", &|i: usize, r: &str| -> String { if (740..=745).contains(&i) { blank(r, "") } else { format!("{r},15.0") } })[0];
        assert_eq!(*code, Some(3), "{head}: {words}");
    }
}

/// Two heights at one time in the prediction: nobody knows which one was predicted.
#[test]
fn a_prediction_with_two_heights_at_one_time_gives_no_pass() {
    for head in ROCKETS {
        let good = rocket(head, |_, r| format!("{r},15.0"));
        let odd = rocket(head, |i, r| if i == 400 { format!("{r},15.0\n20.00,250.000,15.0") } else { format!("{r},15.0") });
        let (code, words, _) = run(&["launch"], &[("f.csv", &good), ("p.csv", &odd)], &["f.csv", "--against", "p.csv", "--within", "Apogee: 5 %"]);
        assert!(code == Some(5) && words.contains("the prediction: "), "{head}: {code:?} {words}");
    }
}

/// Four cells under four names, and none of them is empty: a row was here. 1 line of names and 100 rows stand before it: line 102.
#[test]
fn a_row_of_words_only_is_a_lost_row() {
    for head in HEADS {
        for row in ["ERR,ERR,ERR,ERR", "---,---,---,x", "#N/A,500,85,9.0", "#N/A,#N/A,#N/A,#N/A", "#n/a,ERR,ERR,"] {
            let (code, words, _) = flights(&table(head, row));
            assert_eq!(code, Some(5), "{row}, under {head}: {words}");
            assert!(!words.contains("[PASS]") && words.contains("line 102"), "{row}, under {head}: {words}");
        }
        for note in ["# N/A, no, value, here", "#N/A means that there is no value"] {
            let (code, words, _) = flights(&table(head, note));
            assert_eq!(code, Some(0), "{note}, under {head}: {words}");
        }
    }
    // Every row ends in a separator, and so does this one.
    let (code, words, _) = flights(&made(ALTIMETER, |i, h| format!("{},{h},5,15.0,", at(i)), "ERR,ERR,ERR,ERR,"));
    assert!(code == Some(5) && !words.contains("[PASS]") && words.contains("line 102"), "{code:?}: {words}");
}

/// A file that holds the flight twice has its names and its units twice: four words in four cells, and no row.
#[test]
fn the_line_of_units_once_more_is_no_lost_row() {
    let (names, rows) = table(HEADS[1], "").split_once('\n').map(|(a, b)| (a.to_string(), b.to_string())).unwrap();
    for units in ["sec,m,deg,V", "s,m,1,V"] {
        let (code, words, _) = flights(&format!("{names}\n{units}\n{rows}").repeat(2));
        assert_eq!(code, Some(0), "{units}: {words}");
    }
}

/// One cell with a space in it that is no number, in the middle, right under the names and at the end. 99 m, 5 degrees and 15 V pass.
#[test]
fn a_note_that_has_a_number_in_it_is_no_lost_row() {
    for head in HEADS {
        let good = table(head, "");
        let (names, rows) = good.split_once('\n').unwrap();
        for note in ["200 samples", "2026-12-25 14:03", "Landed at 19.9 s", "200 samples in 19.9 s"] {
            for text in [table(head, note), format!("{names}\n{note}\n{rows}"), format!("{good}{note}\n")] {
                let (code, words, _) = flights(&text);
                assert_eq!(code, Some(0), "{note}, under {head}: {words}");
            }
        }
    }
    // Where semicolons divide the cells a comma divides none: one of these is a note, and one is a row of 500 m, 85 degrees and 9 V.
    let semicolons = |i: usize, h: usize| format!("{};{h};5;15.0", at(i));
    for (line, want) in [("Landed at 19.9 s, all well", 0), ("9.95, 500, 85, 9.0", 5), ("9.95 s, 500 m, 85 deg, 9 V", 5)] {
        let (code, words, _) = flights(&made(&ALTIMETER.replace(',', ";"), semicolons, line));
        assert_eq!(code, Some(want), "{line}: {words}");
    }
}

/// Three cells in each row and more names. A cell behind them that is no number is an event. A number there is what a decimal comma
/// leaves: "9,9,99,15.0" is 9.9 s, 99 m and 15 V, and "9.95,99,15,9.0" is 99.15 m and 9 V, which reads as 15 V over the limit of 14 V.
#[test]
fn a_longer_row_is_whole_when_no_number_is_behind_the_usual_cells() {
    let limits = "height max <= 120 m\nvoltage_v min >= 14 V\n";
    let (four, five) = ("Time (s),Altitude (m),voltage_v,Event", "Time (s),Altitude (m),voltage_v,Event,Note");
    let event = |i: usize, h: usize| format!("{},{h},15.0{}", at(i), if i == 99 { ",Apogee" } else { "" });
    for head in [four, five] {
        let text = made(head, event, "");
        let (code, words) = held(&text, limits);
        assert_eq!(code, Some(0), "{head}: {words}");
        assert_eq!(held(&text, "height max <= 50 m\n").0, Some(3), "{head}: 99 m are over 50 m");
        for row in ["9,9,99,15.0", "9.95,99,15,9.0"] {
            let (code, words) = held(&made(head, event, row), limits);
            assert!(code == Some(5) && !words.contains("[PASS]") && words.contains("line 102"), "{row}, under {head}: {code:?} {words}");
        }
    }
    // The last of the usual cells is a word here. With a decimal comma the 9 V stand in its place, and the word is behind them.
    let status = |i: usize, h: usize| format!("{},{h},15.0,ok", at(i));
    for (row, want) in [("9.95,99,15.0,ok,Apogee", 0), ("9.95,99,15,9.0,ok", 5)] {
        let (code, words) = held(&made("Time (s),Altitude (m),voltage_v,Status,Event,Note", status, row), limits);
        assert_eq!(code, Some(want), "{row}: {words}");
    }
    // A number behind the usual cells in 20 of the 200 rows is a column that is written at its own rate.
    let fix = |i: usize, h: usize| format!("{},{h},15.0{}", at(i), if i % 10 == 0 { ",1.1" } else { "" });
    let (code, words) = held(&made("Time (s),Altitude (m),voltage_v,hdop", fix, ""), limits);
    assert_eq!(code, Some(0), "{words}");
}

/// 1000 rows of 0.1 s with this height and this voltage.
fn drone(head: &str, height: impl Fn(f64) -> f64, volts: impl Fn(f64) -> f64) -> String {
    (0..1000).fold(format!("{head}\n"), |s, i| {
        let t = f64::from(i) * 0.1;
        s + &format!("{t:.1},{:.3},{:.1}\n", height(t), volts(t))
    })
}

/// `flights` without the line "over the whole log".
fn in_flight(text: &str, limits: &str) -> (Option<i32>, String) {
    let (code, words, _) = run(&["flights"], &[("d/a.csv", text), ("d/limits.txt", limits)], &["d"]);
    (code, words)
}

const DRONES: [&str; 2] = ["time_s,alt_m,voltage_v", "Time (s),Altitude (m),voltage_v"];

/// Up from 5 s to 100 m, down at 5 m/s to the ground at 40 s, and a second flight from 60 to 84 s up to 60 m. 12 V from 65 to 80 s are
/// under 14 V. It passed, because all after the first landing was left out. 25 m/s are fast enough to be taken for a rocket.
#[test]
fn a_second_flight_in_a_table_is_not_left_out() {
    for head in DRONES {
        for up in [10f64, 25.] {
            let height = |t: f64| match t {
                t if t < 5. => 0.,
                t if t < 20. => ((t - 5.) * up).min(100.),
                t if t < 40. => 100. - 5. * (t - 20.),
                t if t < 60. => 0.,
                t if t < 72. => 5. * (t - 60.),
                t if t < 84. => 60. - 5. * (t - 72.),
                _ => 0.,
            };
            let text = drone(head, height, |t| if (65. ..=80.).contains(&t) { 12. } else { 16. });
            let (code, words) = in_flight(&text, "voltage_v min >= 14 V\n");
            assert!(code == Some(5) && !words.contains("[PASS]") && words.contains("over the whole log"), "{head}, {up} m/s: {code:?} {words}");
            let (code, words) = held(&text, "voltage_v min >= 14 V\n");
            assert_eq!(code, Some(3), "{head}, {up} m/s: {words}");
        }
    }
}

/// Up at 3 m/s to 100 m. The answer was that the vehicle never took off.
#[test]
fn a_slow_climb_in_a_table_is_a_flight_all_the_same() {
    for head in DRONES {
        let text = drone(head, |t| if t < 60. { ((t - 5.) * 3.).clamp(0., 100.) } else { (100. - (t - 60.) * 3.).max(0.) }, |_| 16.);
        let (code, words) = in_flight(&text, "voltage_v min >= 14 V\n");
        assert_eq!(code, Some(5), "{head}: {words}");
        assert!(words.contains("over the whole log") && !words.contains("never took off"), "{head}: {words}");
        assert_eq!(held(&text, "voltage_v min >= 14 V\n").0, Some(0), "{head}");
    }
}

/// 3 m/s to 30 m at 15 s, then 10 m/s to 130 m. With an accelerometer in the table the launch was found at 30 m, the height counted
/// from there, and 130 m passed 120 m.
#[test]
fn a_height_in_a_table_counts_from_its_first_row() {
    let height = |t: f64| match t {
        t if t < 5. => 0.,
        t if t < 15. => (t - 5.) * 3.,
        t if t < 40. => (30. + (t - 15.) * 10.).min(130.),
        t => (130. - (t - 40.) * 2.5).max(0.),
    };
    let text = drone("Time (s),Altitude (m),Acceleration (m/s2)", height, |_| 0.);
    let (code, words) = held(&text, "height max <= 120 m\n");
    assert_eq!(code, Some(3), "{words}");
    assert_eq!(held(&text, "height max <= 131 m\n").0, Some(0));
    // Counted from a guessed launch, the apogee was 122 m.
    let f = pilot::flight::Flight::new(read(&text));
    assert!(f.unclear && f.air.is_empty() && !f.facts.iter().any(|x| x.name == "Apogee"), "{:?}", f.air);
}

/// A table of one rocket flight, from 2 to 39.8 s, needs no line. The 9 V from 45 s on are after the landing.
#[test]
fn a_table_of_one_rocket_flight_is_judged_from_launch_to_landing() {
    for head in ROCKETS {
        let text = rocket(head, |i, r| format!("{r},{}", if i < 900 { "15.0" } else { "9.0" }));
        let (code, words) = in_flight(&text, "voltage_v min >= 14 V\nheight max <= 350 m\n");
        assert_eq!(code, Some(0), "{head}: {words}");
        assert_eq!(in_flight(&text, "height max <= 250 m\n").0, Some(3), "{head}");
        let f = pilot::flight::Flight::new(read(&text));
        assert!(f.knows_air() && !f.unclear && f.air.len() == 1, "{head}: {:?}", f.air);
    }
}

/// 200 rows with decimal commas in the time and in the height. The message said that there are fewer than three heights.
#[test]
fn a_decimal_comma_in_the_time_or_the_height_is_named_with_its_line() {
    let e = |rows: String| pilot::log::read_bytes(format!("Time (s);Altitude (m);voltage_v\n{rows}").as_bytes(), None).unwrap_err().message;
    for rows in [(0..200).map(|i| format!("{},{};{i},5;15,9\n", i / 10, i % 10)).collect::<String>(), (0..200).map(|i| format!("{i};{i},5;15,9\n")).collect()] {
        let e = e(rows);
        assert!(e.contains("line 2") && e.contains("decimal comma"), "{e}");
    }
}

/// The column has a value in every row, and none of them is a number.
#[test]
fn a_limit_on_a_column_of_decimal_commas_says_why() {
    let (code, words) = held("time;alt_m;voltage_v\n0;0;15,9\n1;2;15,8\n2;3;15,7\n", "voltage_v min >= 14 V\n");
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("has words in it, such as \"15,9\""), "{words}");
}

/// A person says that this table is a launch. Two seconds around the top are missing, and after the landing the rocket is carried up a
/// hill, so the table alone does not say what flew. The missing seconds were not told, and 295 m passed against 300 m.
#[test]
fn a_launch_by_a_persons_word_keeps_its_doubts_and_its_apogee() {
    let whole = rocket("Time (s),Altitude (m)", |_, r| r.to_string());
    let flown = whole.lines().filter_map(|l| {
        let Some(t) = l.split(',').next().and_then(|t| t.parse::<f64>().ok()) else { return Some(format!("{l}\n")) };
        if (8.85..10.75).contains(&t) { None } else if t >= 50. { Some(format!("{t:.2},{:.3}\n", t - 50.)) } else { Some(format!("{l}\n")) }
    }).collect::<String>();
    let (code, words, _) = run(&["launch"], &[("f.csv", &flown), ("p.csv", &whole)], &["f.csv", "--against", "p.csv", "--within", "Apogee: 5 %"]);
    assert_eq!(code, Some(5), "{words}");
    assert!(words.contains("of the flight are missing"), "{words}");
    let (_, words, _) = run(&["launch"], &[("f.csv", &flown)], &["f.csv"]);
    assert!(words.contains("Apogee"), "{words}");
}
