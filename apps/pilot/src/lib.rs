//! Pilot by Quarter: the aerospace app.
//!
//! First slice: compare two flight logs signal by signal (`pilot compare A B`).
//! Reads flight test CSV and PX4 ULog, aligns on time, and prints one JSON report
//! in the engine's shape with the engine's exit codes.

/// The most that is read of a file, a log or a table: more would fill the memory. A larger one is refused with both sizes.
/// It does not count for a recording of a robot that is read from the disk a piece at a time (log::recording).
pub const LARGEST_FILE: u64 = 2 << 30;

pub mod linear;
pub mod replay;
pub mod notes;
pub mod live;
pub mod share;
pub mod diagnose;
pub mod bulletin;
pub mod logbook;
pub mod estimator;
pub mod rasaero;
pub mod stages;
pub mod loadcases;
pub mod feasibility;
pub mod rocketcode;
pub mod hazardplan;
pub mod rules;
pub mod geotag;
pub mod campaign;
pub mod methods;
pub mod card;
pub mod failplan;
pub mod testplan;
pub mod airfoil;
pub mod descent;
pub mod monthly;
pub mod case;
pub mod radiolink;
pub mod readiness;
pub mod predicted;
pub mod dualdeploy;
pub mod standard;
pub mod runway;
pub mod loops;
pub mod cpcg;
pub mod optimise;
pub mod review;
pub mod explain;
pub mod paramhelp;
pub mod sync;
pub mod identify;
pub mod statefit;
pub mod model;
pub mod require;
pub mod notch;
pub mod datacheck;
pub mod obj;
pub mod archive;
pub mod drag;
pub mod flightconfig;
pub mod repairs;
pub mod formulas;
pub mod expr;
pub mod joined;
pub mod gonogo;
pub mod inertia;
pub mod inputs;
pub mod mavlink;
mod dialect;
mod frames;
pub mod simcheck;
pub mod survey;
pub mod usable;
pub mod accident;
pub mod briefing;
pub mod gains;
pub mod hazards;
pub mod help;
pub mod landing;
pub mod motorclass;
pub mod packs;
pub mod permits;
pub mod records;
pub mod squawks;
pub mod urdf;
pub mod arm;
pub mod battery;
pub mod field;
pub mod joints;
pub mod looptime;
pub mod noise;
pub mod flutter;
pub mod testpoints;
pub mod sources;
pub mod calibrations;
pub mod buildup;
pub mod mission;
pub mod hover;
pub mod bandwidth;
pub mod motorload;
pub mod path;
pub mod stopping;
pub mod thrust;
pub mod airspeed;
pub mod altimeter;
pub mod bag;
pub mod bbl;
pub mod calc;
pub mod cells;
pub mod check;
pub mod compare;
pub mod config;
pub mod csv_log;
pub mod curves;
pub mod dataflash;
pub mod day;
pub mod day_out;
pub mod day_rows;
pub mod earlier;
pub mod ending;
pub mod examples;
pub mod failsafe;
pub mod flight;
pub mod gps;
#[cfg(test)]
mod hangs;
pub mod kept;
pub mod kml;
pub mod launch;
pub mod log;
pub mod margins;
pub mod marks;
pub mod parachute;
pub mod params;
pub mod plane;
pub mod plots;
pub mod report;
pub mod rate;
pub mod rateloop;
pub mod robot;
pub mod rocket;
pub mod sample;
pub mod sensors;
pub mod signoff;
pub mod since;
pub mod spectrogram;
pub mod spectrum;
pub mod step;
pub mod track;
pub mod trends;
pub mod vibe;
pub mod weather;
pub mod wind;
pub mod tlog;
pub mod ulog;
pub mod vehicle;
pub mod vehicle_limits;

use quarter_shell::{AppInfo, Capability, Palette, accent, base_palette};

pub fn app() -> AppInfo {
    AppInfo { name: "Pilot", discipline: "aerospace", accent: accent::PILOT }
}

/// The base commands plus this discipline's first ones.
pub fn palette() -> Palette {
    let mut p = base_palette();
    p.register("pilot.compare-flight-logs", "Compare two flight logs", Capability::Compare).expect("unique");
    p.register("pilot.runs-diff", "Which inputs changed between two sim runs", Capability::Runs).expect("unique");
    p.register("pilot.checkpoint-config", "Checkpoint the vehicle config", Capability::Checkpoints).expect("unique");
    p
}

/// Readers that no real file has proven, with what is not known: it stands at the top of every page (quarter_report).
pub fn unproven() -> Vec<(String, String)> {
    vec![
        ("Flights of other drones".into(), "11 real flights were tried, 10 of them by one drone".into()),
    ]
}
