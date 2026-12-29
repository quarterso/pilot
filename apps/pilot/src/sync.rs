//! `pilot sync LOG` (row 28): the clock of a video or of a recorder tied to the clock of the log by moments seen in both,
//! and a subtitle file that shows the log's values while the video plays.

use crate::calc::{self, num};
use crate::field::{self, Args, Dim};
use crate::usable;
use serde_json::json;

pub const HELP: &str = "pilot sync LOG --mark \"0:12.5 = 34.2 s\" [--mark ...] [--at 1:30 ...] [--signal NAME ... --video-length 2:00 --out VIDEO.srt [--every 1 s]] [--time COLUMN] [--json]
  --mark: one moment as the video (or recorder file) shows it, = the time of the same moment in the log, in seconds from its start as in the window; write m:ss, h:mm:ss or seconds with s. One mark gives the offset; two or more give the offset and how fast one clock runs against the other, with what each mark is off. --at: the log time of a moment of the video. --out: a subtitle file (SubRip, which video players show) with the log time and the values of each --signal; it is not written over a file that is there. A clock that differs by more than 1 %, a mark that is off by more than 0.5 s (both the choice of Pilot), a moment outside the log or a missing value: Not checked.
  exit 0 done, 5 something in doubt or missing, 2 bad input";

/// "1:02.5", "1:00:02" or "62.5 s", in seconds.
fn clock(text: &str, flag: &str) -> Result<f64, String> {
    let t = text.trim();
    if !t.contains(':') {
        return Ok(field::qty(t, &[Dim::Time], flag)?.si);
    }
    let bad = || format!("{flag}: \"{t}\" is not a time written m:ss or h:mm:ss");
    let parts: Vec<&str> = t.split(':').collect();
    if parts.len() > 3 {
        return Err(bad());
    }
    let mut all = 0.;
    for (i, p) in parts.iter().enumerate() {
        let v = calc::number(p).filter(|v| *v >= 0. && (i == 0 || *v < 60.) && (i + 1 == parts.len() || v.fract() == 0.)).ok_or_else(bad)?;
        all = all * 60. + v;
    }
    Ok(all)
}

fn stamp(s: f64) -> String {
    let ms = (s * 1000.).round().max(0.) as u64;
    format!("{:02}:{:02}:{:02},{:03}", ms / 3_600_000, ms / 60_000 % 60, ms / 1000 % 60, ms % 1000)
}

pub fn run(args: &[String]) -> Result<i32, String> {
    let a = Args::parse(args, &["--mark", "--at", "--signal", "--video-length", "--out", "--every", "--time"], &["--json"])?;
    let file = a.file("sync needs a log")?.to_string();
    let mut marks = vec![];
    for m in a.all("--mark") {
        let (v, l) = m.split_once('=').ok_or_else(|| format!("--mark is written as VIDEO TIME = LOG TIME, such as \"0:12.5 = 34.2 s\", not \"{m}\""))?;
        marks.push((clock(v, "--mark")?, field::qty(l.trim(), &[Dim::Time], "--mark")?.si));
    }
    if marks.is_empty() {
        return Err("--mark is needed: a moment seen in the video and in the log".into());
    }
    let n = marks.len() as f64;
    let (mv, ml) = (marks.iter().map(|m| m.0).sum::<f64>() / n, marks.iter().map(|m| m.1).sum::<f64>() / n);
    let rate = if marks.len() == 1 {
        1.
    } else {
        let vv: f64 = marks.iter().map(|m| (m.0 - mv) * (m.0 - mv)).sum();
        if vv < 1. {
            return Err("the marks are at the same moment of the video: take them far apart".into());
        }
        marks.iter().map(|m| (m.0 - mv) * (m.1 - ml)).sum::<f64>() / vv
    };
    if !(rate > 0.) {
        return Err("by these marks one clock runs backwards: one of them is wrong".into());
    }
    let offset = ml - rate * mv;
    let worst = marks.iter().map(|m| (rate * m.0 + offset - m.1).abs()).fold(0., f64::max);
    let log = field::open(&file, a.one("--time")?)?;
    let mut doubts = usable::doubts(&log);
    if (rate - 1.).abs() > 0.01 {
        doubts.push(format!("by the marks the clocks differ by {} %: check the marks", num(100. * (rate - 1.).abs())));
    }
    if worst > 0.5 {
        doubts.push(format!("a mark is off by {} s: check the marks", num(worst)));
    }
    let (first, last) = usable::extent(&log).ok_or("the log has no samples")?;
    let mut signals = vec![];
    for name in a.all("--signal") {
        let (key, s) = field::find(&log, name)?;
        let unit = field::signal_unit(&log, key, None).ok();
        let angle = unit.as_ref().filter(|u| u.dim == Some(Dim::Angle)).map(|u| u.per);
        let shown = unit.map_or(String::new(), |u| format!(" {}", u.text));
        signals.push((field::strip_unit(key).0, s, shown, usable::step_allowed(s), usable::half_turn(key, s, angle)));
    }
    let mut at = vec![];
    for text in a.all("--at") {
        let v = clock(text, "--at")?;
        let t = rate * v + offset;
        let inside = t >= first - 1e-9 && t <= last + 1e-9;
        if !inside {
            doubts.push(format!("{text} of the video is outside the log, which runs from {} to {} s", num(first), num(last)));
        }
        at.push(json!({"video_s": v, "log_s": t, "in_log": inside}));
    }
    let mut cues = 0;
    let (mut outside, mut missing) = (0, 0);
    let srt = match (a.one("--out")?, a.one("--video-length")?) {
        (None, None) if signals.is_empty() && a.one("--every")?.is_none() => None,
        (None, None) => return Err("--signal and --every belong to a subtitle file: add --out and --video-length".into()),
        (Some(out), Some(length)) => {
            let length = clock(length, "--video-length")?;
            let every = a.q("--every", &[Dim::Time])?.map_or(1., |q| q.si);
            if !(every >= 0.01 && length > 0. && length / every <= 100_000.) {
                return Err("--every is 0.01 s or more, --video-length is above 0, and there are 100000 subtitles at most".into());
            }
            let mut text = String::new();
            let count = (length / every - 1e-9).ceil() as usize;
            for k in 0..count {
                let v = k as f64 * every;
                let t = rate * v + offset;
                let mut lines = vec![format!("log {} s", num((t * 100.).round() / 100.))];
                if t < first - 1e-9 || t > last + 1e-9 {
                    outside += 1;
                    lines = vec!["outside the log".to_string()];
                } else {
                    for (name, s, unit, gap, half) in &signals {
                        match usable::at(s, t, *gap, *half) {
                            Some(value) => lines.push(format!("{name} {}{unit}", num((value * 100.).round() / 100.))),
                            None => {
                                missing += 1;
                                lines.push(format!("{name}: no data"));
                            }
                        }
                    }
                }
                text += &format!("{}\n{} --> {}\n{}\n\n", k + 1, stamp(v), stamp((v + every).min(length)), lines.join("\n"));
                cues += 1;
            }
            Some((out, text))
        }
        _ => return Err("--out and --video-length go together".into()),
    };
    if outside > 0 {
        doubts.push(format!("{outside} subtitle(s) are at moments outside the log"));
    }
    if missing > 0 {
        doubts.push(format!("{missing} value(s) have no data at their moment"));
    }
    if let Some((out, text)) = &srt {
        std::fs::File::create_new(out).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{out} was not written: {e}"))?;
    }
    let code = if doubts.is_empty() { 0 } else { 5 };
    if a.has("--json") {
        println!("{:#}", json!({"offset_s": offset, "rate": rate, "worst_mark_s": worst, "marks": marks.len(), "at": at, "subtitles": cues, "doubts": doubts, "exit": code}));
    } else {
        println!("Log time = {} x video time {} {} s", num(rate), if offset < 0. { "-" } else { "+" }, num(offset.abs()));
        if marks.len() == 1 {
            println!("One mark: both clocks are taken to run equally fast. A second mark near the other end checks that.");
        } else {
            println!("{} marks, the one that fits least is off by {} s", marks.len(), num(worst));
        }
        for p in &at {
            println!("Video {} s is log {} s{}", p["video_s"].as_f64().map_or("-".to_string(), num), p["log_s"].as_f64().map_or("-".to_string(), num), if p["in_log"] == true { "" } else { ", outside the log" });
        }
        if let Some((out, _)) = &srt {
            println!("{cues} subtitle(s) written to {out}");
        }
        for d in &doubts {
            println!("In doubt: {d}");
        }
    }
    Ok(code)
}
