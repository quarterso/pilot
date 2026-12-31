//! Pilot by Quarter, on the command line. With no arguments it prints its name and palette.

use std::path::Path;

use pilot::compare::{CompareOptions, Limit, compare_paths};
use pilot::flight::{Flight, Grade, clock};
use pilot::log::read_path;

const USAGE: &str = "usage: pilot plane FILE.plane [--json]
  calculates an aircraft: CG, stall speed, range, climb rate and stability; exit 0 no stop, 1 a check says stop, 2 could not start
usage: pilot plane --new FILE.plane
  writes an example aircraft
usage: pilot step LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  step response of control loops in a log (CSV, ULog, ArduPilot, ROS): rise time, overshoot, settling time and final error against the limits of step.txt beside it (or LOG.step.txt)
usage: pilot vibe LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  vibration (RMS and peak per axis) of the accelerometers in vibe.txt beside a log (or LOG.vibe.txt), against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot gps LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  GPS quality (satellites, fix type, HDOP, accuracy, longest gap) of the receivers in gps.txt beside a log (or LOG.gps.txt), against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot sensors LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  sensor health (compass change at full throttle, clipping events, innovation ratios) against the limits of sensors.txt beside a log (or LOG.sensors.txt); exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot track LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  attitude tracking (worst error, RMS error, time beyond a band) of the axes in track.txt beside a log (or LOG.track.txt), angle against setpoint, held against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot config LOG [--baseline FILE.params] [--keep VEHICLE.toml] [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME]
  settings of a log held against a baseline parameter file: those new, gone and changed, and PASS or FAIL for each setting named in config.txt beside the log (or LOG.config.txt) that must not change; --keep adds a line with the firmware and the changed values to a vehicle book; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot rate LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  rate tracking (worst error, RMS error, time beyond a band, in deg/s) of the axes in rate.txt beside a log (or LOG.rate.txt), gyro rate against its setpoint, held against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot ending LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  how the flight ended and whether the file is whole (height above takeoff at the end, longest gap, damaged bytes, dropped messages) against the limits in ending.txt beside a log (or LOG.ending.txt); exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
usage: pilot failsafe LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  failsafe response: for each rule in failsafe.txt beside a log (or LOG.failsafe.txt), the mode the vehicle must be in within N s of a trigger (radio lost, battery warning); prints the mode timeline; exit 0 all PASS, 3 a rule FAILS, 5 something not checked, 2 could not start
usage: pilot balance FILE.plane [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME]
  weight and balance of every load case in balance.txt beside the aircraft (or FILE.balance.txt): mass, CG, and margins to the limits. A wing, body or item with no mass is not checked; when a wing is weighed as part of an item, write the line In the items: Wing
  exit 0 all PASS, 2 could not start, 3 a case FAILS, 5 something not checked
usage: pilot rocket FILE.ork [--config ID] [--json | --csv] [--rod METRES] [--wind M/S] [--angle DEGREES [--direction into|with]]
usage: pilot rocket FILE.ork --motors FOLDER --height METRES [--max-class LETTER] [--rod METRES] [--wind M/S] [--angle DEGREES] [--json]
  flies every motor of every .eng file in FOLDER in the rocket and lists the ones that reach the height, with rod exit speed and best delay; every other motor is named with why it was left out (diameter or length that does not fit, a class above --max-class, too low, a check that says stop, a curve that may be cut); exit 0 some reach it and all were judged, 1 none does, 2 could not start, 5 a motor could not be judged
  simulates a rocket with the motor of its default configuration, and names it and the others; --config takes another one by its id or name (rod 1 m, wind 2 m/s and straight up unless --rod, --wind and --angle say otherwise; --angle is the lean of the rod from straight up, 0 to 45, into the wind unless --direction with); says the rod exit speed and the thrust-to-weight ratio against the usual 13 m/s and 5; --csv writes the flight as a table; exit 0 no stop, 1 a check says stop, 2 could not start, 5 the flight is not worked out, as there is no thrust data for a motor
usage: pilot rocket A.ork --against B.ork
  what changed between two versions of a rocket (parts, motor) and what it does to the flight; exit 0 no difference found, 1 different, 2 could not start
usage: pilot motor FILE.eng|FILE.rse
  reads the thrust curves of a RASP .eng or RockSim .rse file: burn time, total impulse and class, average and peak thrust; exit 0, 5 a curve that may be cut is not vouched for, 2 could not start
usage: pilot params LOG [--json]
  the settings that were changed while the log ran, with both values and the time; exit 0, 5 not checked (no settings in the log, a telemetry log, dropouts or damaged bytes, or the end of the file was not read), 2 could not start
usage: pilot params A B [--json]
  two files of settings (.param, .params) or logs side by side; exit 0 the same, 1 different, 5 not compared, 2 could not start
usage: pilot params SRC --write OUT.param|OUT.params [--values start|end]
  writes the settings of a log or file for ArduPilot and Mission Planner (.param) or QGroundControl (.params); never over a file that is there, and no digit is lost. QGroundControl ignores a setting of a different type, so a .params file needs a source that says the types: a PX4 log or a .params file. A telemetry log (.tlog) is refused: it has only the settings that were sent over the link. --values chooses between the start and the end of a log; without it a log in which a setting changed is refused
usage: pilot flight LOG [--json]
  LOG: PX4 (.ulg), ArduPilot (.bin) or ROS (.mcap, .bag, .db3) log, or a table
  lists flight data, problems and warnings; exit 0 read, 1 a problem in the flight, 2 could not start
usage: pilot launch LOG [--against ROCKET.ork [--config ID] | OTHER LOG [--within \"Apogee: 10 %\"]...] [--json]
  LOG: altimeter table (AltOS, Blue Raven, Eggtimer, StratoLogger), or a table of time and altitude
  launch, burnout, apogee, parachutes and landing, compared with a simulation or a different flight; exit 0 read, 1 a problem, 2 could not start
  --within: how far the flight may be from the prediction, in percent of it, for one number or (\"10 %\") for all; then also exit 3 one is outside, 5 one is Not checked
  do not use this for safety decisions
usage: pilot report LOG OUT.html|OUT.md [BEFORE]
  writes a flight report, compared with the flight before
usage: pilot flights FOLDER [--limits FILE] [--to PAGE.html|TABLE.xlsx|TABLE.csv]... [--company NAME] [--json] [--since FLIGHT] [--keep FILE] [--kept FILE]
  check every log in a folder against limits, one per line: Altitude max <= 120 m, Roll -30..30 deg. Default: FOLDER/limits.txt
  a line can join conditions with and, or, while and brackets, and have a formula in place of a signal: Never: Battery current > 40 A while Cell voltage < 3.5 V for 2 s
  a line about a trend takes one number of each flight, in their order of time: Trend: Vibration mean in Mission rises <= 0.5 m/s² per flight, or Trend: Vibration max <= 30 m/s² for 5 more flights with 10 % to spare
  --since FLIGHT: instead of the list, the last good flight before FLIGHT and what is different (same exit codes)
  --keep FILE: keep the result, with the hash of every log. --kept FILE: which checks of a kept result no longer count, because a
  log, a limit or the version of Pilot is another one now (3 a limit fails now, 5 the kept result is not the whole answer any more)
  exit 0 all passed, 2 could not start, 3 a limit failed, 5 something not checked or no limit to check
usage: pilot limits LOG_OR_FOLDER [--list] [--take 1,3] [--to limits.txt] [--json]
  a first limits.txt from the vehicle's own settings in the log, each limit under the setting that it came from; a person has to read it; --list shows them with numbers and writes nothing, --take keeps only those with these numbers; exit 0 written or printed, 5 Not checked: no limit could be filled or a log was not read, 2 bad input or the file is there already
usage: pilot book FOLDER
  lists every flight in a folder, the flight hours, and the hours of the parts in its vehicle.toml, each against its limit; hours that may be too low (a log that is cut, a flight that could not be read or has no time, a flight whose day is only that of its folder or of the file date, a book that begins after the part) are said, as at least so many hours; exit 0 no part is at its limit, 3 a part is at its limit, 5 a part with a limit may be at it and the hours do not say, a part has its interval only in its name, or a part of the folder was not searched, 2 a folder or a vehicle.toml that cannot be read
usage: pilot margins SWEEP.csv [--open-loop] [--gm-min DB] [--pm-min DEG] [--max-step DECADES] [--json]
  gain and phase margin of a measured OPEN loop (CSV: frequency, gain dB, phase deg); the file or --open-loop must say it is the open loop; crossings are interpolated in log frequency, the worst counts and all are named; no crossing, a coarse step, a hole or a cut file is Not checked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot parachute --mass M --cd CD (--altitude H | --density RHO) [--rate V] [--energy E] [--diameter D] [--json]
  sizes a round canopy for a descent rate and/or a landing energy (diameter that holds both), or with --diameter checks that canopy against each limit; steady descent in the standard atmosphere or the density you state, Cd stated and never assumed; exit 0 sized or PASS, 3 FAIL, 2 bad input
usage: pilot wind --wind-from 090T --wind-speed 20 kt --tas 100 kt --course 360T [--variation 10E] [--json]
usage: pilot wind --tas 100 kt --heading 011.5T --track 360T --gs 97.98 kt [--variation 10E] [--json]
  the wind triangle. Forward: heading to fly and ground speed for a course. Back: the wind from a heading, a track and the ground speed. The wind direction is where it blows FROM; every direction says T (true) or M (magnetic); a wind that cannot be held is said; exit 0 answered, 3 cannot be held, 2 bad input
usage: pilot airspeed LEGS.csv --unit kt --tracks true|magnetic --indicated 100 kt [--altitude 3000 ft --temperature 12 C | --density 1.1 kg/m3] [--json]
  true airspeed and wind from three or more GPS legs (ground speed, track) flown at one constant indicated speed: a circle through the ground vectors, with the residual when there are more than three legs; legs within 90 degrees of each other are refused; exit 0 answered, 5 Not checked, 2 bad input
usage: pilot kml LOG OUT.kml [--name NAME] [--altitude absolute|relative|none] [--overwrite] [--json]
  writes the track of a flight log (PX4 .ulg, .tlog, ArduPilot .bin, or a table with lat and lon) as KML: longitude first, altitude mode stated, points with no fix or no position not used and counted, a cut log marked in the file; never over a file that is there without --overwrite; exit 0 written, 5 written with something not checked, 2 nothing written
usage: pilot weather LIMITS.txt [--values FILE] [--wind 12 kt] [--gust 18 kt] [--ceiling 1500 ft] [--visibility 5 sm] [--wind-direction 270] [--runway 31] [--time 2026-12-22T09:00Z] [--now TIME] [--json]
  weather values (typed, or a file of Name: value lines, each with its unit) against the limits of LIMITS.txt (Wind, Gust, Ceiling, Visibility, Crosswind, Age); crosswind only with the runway and the wind direction; a value not given is Not checked, never 0; the observation time is shown; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot robot POINTS.csv --unit mm [--ap-max 0.5 mm] [--rp-max 0.1 mm] [--min-repeats 30] [--json]
  position accuracy AP and repeatability RP of a robot from measured points, as I recall ISO 9283 (the standard was not opened): AP the distance from the command to the mean, RP the mean distance from the mean + 3 standard deviations (n - 1); a pose is judged from at least 30 repeats (my choice), with fewer nothing passes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot joints LOG --joint NAME [--pos SIGNAL [--pos-unit rad] [--pos-min 1 rad] [--pos-max 2 rad]] [--speed SIGNAL [--speed-unit rad/s] [--speed-max 3 rad/s]] [--torque SIGNAL [--torque-unit Nm] [--torque-max 40 Nm]] [--joint NAME2 ...] [--allow 20 ms] [--time COLUMN] [--json]
  how close each joint came to its limits in the log, how often it went beyond and for how long. Each limit is typed with its unit; a signal's unit is in its heading, in the log or on the command line, never guessed. Speed and torque are judged by size. Exactly at a limit passes; with --allow, a run beyond a limit that is not longer passes. A gap, fewer than 3 samples or a log that may be cut makes a PASS Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot arm LOG --joint NAME --command SIGNAL --answer SIGNAL [--unit rad] [--joint NAME2 ...] [--worst-max 0.05 rad] [--rms-max 0.02 rad] [--settled-from 2 s --settled-max 0.001 rad] [--delay-max 40 ms] [--delay-search 0.5 s] [--from 1 s] [--to 20 s] [--time COLUMN] [--json]
  tracking error of the joints of an arm: answer minus command at each answer sample, worst and RMS, the settled part from a time you type, and the delay between command and answer worked out and told apart from the error (the limits are held against the error as it is; the report says what is left of it once the delay is taken out). Units from the headings, the log or --unit, never guessed. At least one limit.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot path LOG --x SIGNAL --y SIGNAL [--unit m] --path PLAN.csv [--path-unit m] --end-max 0.2 m [--cross-max 0.1 m] [--rms-max 0.05 m] [--time COLUMN] [--json]
  cross-track error (worst and RMS, distance to the nearest point of the planned polyline) and end-point error (last logged point to the last corner) of a mobile robot, in the flat frame of the plan. PLAN.csv: a heading with x and y (units in the heading or --path-unit) and one row per corner. A log that does not reach the end of the plan, or does not begin at its start, is told, and then nothing PASSES.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot loop LOG --period 10 ms --deadline 12 ms [--jitter-max 1 ms] [--missed-max 0] [--jump 1 s] [--stamps COLUMN [--stamps-unit ms]] [--signal NAME] [--time COLUMN] [--json]
  control loop timing from the time stamps of a log: jitter (how far the intervals are from the period) and missed deadlines (intervals longer than the deadline). THIS IS THE LOGGED RATE, not a measurement of when the loop ran. A table (CSV) is read strictly; --stamps names its time column and the unit is in the heading or --stamps-unit. A ULog, bag or other binary log needs --signal NAME. A log that was thinned out, or whose clock jumps (back, repeated or by --jump), is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot stop LOG --speed SIGNAL [--speed-unit m/s] (--stop-signal SIGNAL --stop-above 0.5 | --stop-at 12.4 s) --standstill 0.01 m/s --at-speed 1.5 m/s [--hold 0.2 s] [--max-distance 0.8 m] [--max-time 1.2 s] [--time COLUMN] [--json]
  stopping distance and time from the stop command until standstill, held against the requirement you type. THIS IS A CHECK OF ONE LOG, NOT A SAFETY CERTIFICATE. The requirement holds from a speed (--at-speed): a log that started slower cannot PASS. A log that ends before standstill, a stop command that never comes or is on at the start, a gap or a cut log is Not checked. At least one of --max-distance and --max-time.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot thrust STAND.csv --x COLUMN --y COLUMN --tolerance 0.5 N [--model parabola|line|power] [--x-unit %] [--y-unit N] [--at 60 %]... [--json]
  fits a curve y(x) to a stand test (thrust against throttle, speed or current): the numbers with their 95 % intervals, the residual of every point, and the range where the curve holds (the points within --tolerance); --at X gives y only inside that range. Units in the headings or on the command line, never guessed. --tolerance is a y of the same unit or a percent of the largest y. Fewer than 6 points is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot battery MISSION.txt --capacity 5000 mAh --reserve 20 % [--voltage 22.2 V] [--json]
  MISSION.txt: lines `Phase: NAME | 30 s | 40 A` (a typed current or power) or `Phase: NAME | 12 min | log FILE | COLUMN [| 60 s to 400 s]` (the mean of a column of your own log over a span). The mission fits when the charge or energy of the phases is at most the capacity less the reserve you type (a percent or an amount). --voltage is needed to change between current and power, one nominal voltage. No correction for discharge rate, cold or age is made.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot noise LOG --signal NAME [--unit deg/s] --motion-max 0.5 deg/s [--reference 0 deg/s] [--noise-max 0.1 deg/s] [--bias-max 0.2 deg/s] [--min-clusters 10] [--from 5 s] [--to 60 s] [--time COLUMN] [--json]
  noise (standard deviation) and bias (mean less the reference value) of a sensor from a log where it stood still, and its Allan deviation where the log is long enough. A log is still when no sample is farther from the median than --motion-max; a log that is not still is Not checked. The unit is in the heading, the log or --unit, and limits must be in it. Allan needs even samples and at least 4 points: otherwise Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot motor-current LOG --current NAME --continuous 20 A --i2t 400 A2s [--speed NAME --command NAME --stall-current 15 A --command-min 20 % --speed-low 500 rpm --stall-time 0.5 s] [--current-unit A] [--speed-unit rpm] [--command-unit %] [--time COLUMN] [--json]
  thermal: the part of the current above --continuous is added up as I squared t (A2s) and judged against --i2t; no cooling is counted, the sign of the current is ignored. stall (needs --speed and --command): current high while the speed is low against the command, for longer than --stall-time. A log without speed judges the thermal part only. Every limit is typed by you; units are in the headings or on the command line.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot bandwidth SWEEP.csv --command NAME --answer NAME --band 0.5 .. 20 Hz --reference 0 dB|lowest [--bandwidth-min 5 Hz] [--peak-max 3 dB] [--rejection \"-20 dB at 1 Hz\"]... [--segment 1024] [--min-coherence 0.8] [--time COLUMN] [--json]
usage: pilot bandwidth TABLE.csv --table --reference 0 dB|lowest [limits as above]
  closed-loop bandwidth (-3 dB), peak and disturbance rejection |1 - T| of a loop that is closed against its command. From a logged sweep (command and answer in one kind of unit; averaged spectra; bins of low coherence are never used for a PASS) or from a typed table with frequency, gain (dB or ratio) and phase (deg or rad) in its heading. The reference is typed. Nothing is extrapolated; a bandwidth, peak or frequency that the data cannot show is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot hover TABLE.csv --mass 1.2 kg --rotors 4 --capacity 5000 mAh --reserve 20 % --other-load 5 W [--voltage 22.2 V] [--min-thrust-ratio 2] [--min-time 8 min] [--max-throttle 70 %] [--json]
  motor and propeller of a multirotor in hover: TABLE.csv is the stand test of one motor with its propeller (a heading with units: thrust, power or current, and throttle if you want --max-throttle). The hover point is found by interpolation inside the table only; the thrust margin is the largest thrust of all rotors over the weight; the hover time is the battery less the reserve you type over the draw at the hover point and --other-load. Still air, the voltage of the stand test, no ground effect. At least one limit is needed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot mission check FILE [--alt-frame relative|amsl|terrain --alt-min 10 m --alt-max 120 m] [--leg-min 1 m] [--leg-max 500 m] [--fence \"LAT,LON LAT,LON LAT,LON ...\"] [--json]
  check: takeoff and landing, jumps that lead nowhere or never end, altitude frames, and the limits and fence that you type. The items inside a survey or a corridor are read too. An altitude above sea level is held to a limit above the home, and the other way round, when the mission states the height of its home.
usage: pilot mission convert IN OUT [--json]
  OUT ends in .plan, .waypoints, .wpl or .txt; nothing is written over a file that is there. The mission is written again in the other format, or the same, and read back to see that no item was lost.
usage: pilot mission compare A B [--json]
  compare: item by item, for a QGroundControl .plan (JSON) or a QGC WPL 110 waypoint file. Unknown commands are kept and said. Coordinates of the examples are made up.
usage: pilot mission fly FILE --speed 10 m/s --climb 3 m/s --sink 1.5 m/s [--wind \"5 m/s from 270\"] [--return-height 40 m] [--max-time 15 min] [--max-distance 500 m] [--max-height 120 m] [--battery 90 Wh --power 250 W --reserve 20 %] [--out SIM.csv] [--json]
  fly: the mission in a simulation before the flight, against the wind: time, distance, height, geofence and battery. Not the software of the autopilot.
usage: pilot mission fence IN OUT.plan --polygon \"LAT,LON LAT,LON LAT,LON\" [--keep-out \"...\"] [--rally \"LAT,LON 30 m\"] [--json]
  fence: checks the mission against your geofence and rally points and writes them into a new .plan.
  exit 0 PASS (or the same), 1 different, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot buildup STEPS.txt [--json]
  STEPS.txt: `Quantity: NAME | limit <= 30 m/s2`, then `Step: 1 | at 20 m/s | measured 8 m/s2` (no `measured`: not flown yet; a step may carry its own `limit <= X u`), and the last line `End: N` (the number of steps; a file that lacks it may be cut and is refused). Says whether each step flown holds, with its margin and trend, and whether it is clear to go to the next step: only when all before were flown, in order, and hold. The estimate to the next step is an estimate only: a trend that would pass the limit at the next step stops it, and no trend ever makes a step clear.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot testpoints PLAN.txt --record RECORD.txt [--json]
  PLAN.txt: `Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m`, then `Point: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m` for each planned point, and `End: N`. RECORD.txt: `Flown: f1 | speed 20.5 m/s | altitude 510 m | weight 1195 kg | cg 0.25 m` (typed) or `Flight: f2 | log flight2.csv | speed IAS | altitude alt | weight 1190 kg | cg 0.248 m | hold 10 s` (the speed and altitude from the log, held for the time you type), and `End: N`. A point is flown when every axis is within its tolerance. A point that no record flew is FAIL and the nearest one is named; a log with a gap or a cut makes a missing point Not checked.
  exit 0 every point flown, 3 a point is missing, 5 not checked, 2 bad input
usage: pilot calibrations CAL.txt (--date 2026-12-22 | --log FLIGHT.ulg | --today) [--need NAME]... [--json]
  CAL.txt: `Instrument: NAME | serial S | last 2026-03-01 | next 2027-03-01` for each calibration, and the last line `End: N` (the number of records; a file that lacks it may be cut and is refused). Each instrument is compared with the day: PASS up to and on the day it is due, FAIL after it, Not checked with no record for that day. The day is typed (--date), the day a flight log began by its GPS (--log), or the clock of this computer when you write --today (and the output says so). --need NAME: an instrument that must be listed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot sources keep SRC KEEP [--skip NAME]... [--json]
  reads every file under the folder SRC, writes KEEP/manifest.txt with the SHA-256 and size of each, and a copy of each under KEEP/copy/ (read back and hashed again). KEEP must not be there yet. Links are refused; --skip NAME skips files and folders of that name.
usage: pilot sources check KEEP SRC [--json]
  holds the files of SRC against KEEP/manifest.txt: which file changed (both hashes), is missing or is new, and whether the kept copy still matches. The manifest ends with a line `End: N` that counts the files; one that lacks it may be cut and is refused.
  exit 0 nothing differs, 1 something differs, 5 a file could not be read, 2 bad input
usage: pilot flutter --shear-modulus 2.6 GPa --root-chord 150 mm --tip-chord 75 mm --span 100 mm --thickness 3 mm --factor 1.5 (--max-speed 250 m/s [--at-altitude 1500 m] | --sim FLIGHT.csv --speed COLUMN --altitude COLUMN [--launch-altitude 300 m]) [--load 5 kPa --allowable 20 MPa] [--json]
  flutter speed of a trapezoidal rocket fin by the formula that rocketry takes from NACA TN 4197, as I recall it (the report was not opened), in the standard atmosphere, against the highest speed times your factor; and, with --allowable, the root bending stress under a uniform pressure. Outside the limits of the formula (printed) the flutter check is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot drag LOG --mass KG --area M2 --density KGM3 --alt NAME --tas NAME --speed-band BAND --glide FROM:TO... (--throttle NAME --off-below N | --no-motor) [--fit-cl-range N] [--json]
  CL and CD from steady power-off glides, and CD = CD0 + k CL^2 from three or more
usage: pilot repairs LIST.txt --today DAY [--vehicle NAME] [--json]
  crashes, broken parts, repairs and the check after them; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot flightconfig record LOG --out RECORD.json ... | pilot flightconfig compare A.json B.json
  firmware, settings, payload and propeller of each flight
usage: pilot archive add REPORT --folder FOLDER ... | pilot archive list FOLDER
  reports kept for later, each with its SHA-256
usage: pilot squawks LIST.txt --today DAY [--vehicle NAME] [--json]
  the squawk and discrepancy list: what is open, and which vehicle is grounded
usage: pilot packs PACKS.txt [--json]
  battery pack records: cycles, temperatures, capacity and retirement against your limits
usage: pilot hazards HAZARDS.txt [--json]
  hazard analysis: score before and after each control, and who accepted the risk that is left
usage: pilot permits RECORD.txt --date DAY --place LAT,LON --height 100 m --need airspace|range|site|other [--json]
usage: pilot briefing BRIEFING.txt [--sheet OUT.txt] [--json]
usage: pilot accident FACTS.txt --today DAY [--sent DAY] [--out REPORT.txt] [--json]
  whether 14 CFR 107.9 asks for a report, by which day, and the report
usage: pilot gains keep LOG RECORD.txt --why TEXT --date DAY --vehicle NAME --name NAME... [--json] | pilot gains check RECORD.txt LOG [--json]
usage: pilot restore LOG --to OUT.param|OUT.params [--json] | pilot restore BEFORE AFTER --to OUT [--json]
usage: pilot derive LOG --let \"NAME = FORMULA\"... [--script FILE] [--out FILE.csv] [--json]
  signals of your own, worked out from those of a log
usage: pilot find FOLDER --where \"FORMULA > FORMULA\" [--for 2 s] [--json]
  every flight of a folder in which something happened
usage: pilot mavlink FILE.tlog [--definition FILE.xml] [--id N] [--json]
  the raw MAVLink messages of a telemetry log, with names, fields and units for every message of your definition file
usage: pilot inputs doublet|sweep ... --out FILE.csv
  the input signal of a system identification test
usage: pilot inertia bifilar|pendulum|ballast ... [--json]
  moments of inertia from a swing test, and ballast cases
usage: pilot survey grid|corridor|structure ... --out FILE.waypoints
  scan patterns as a waypoint file
usage: pilot simcheck SIM REAL --signal \"NAME:0.5 m\"... (--align start | --offset \"1 s\") [--json]
  a simulated run against the real one
usage: pilot gonogo POLL.txt --weather LIMITS.txt --values VALUES.txt --now TIME --max-poll-age \"30 min\" [--out PAGE.txt] [--json]
  the poll of the stations and the weather, and the page to sign
usage: pilot site ASSESSMENT.txt --date DAY --place LAT,LON --max-age-days 30 [--json]
  the assessment of airspace, people and ground hazards
usage: pilot motorclass FILE.eng --liftoff-mass 900 g [--motor NAME]... [--max-propellant 125 g] [--max-mass 1500 g] [--max-impulse 160 Ns] [--json]
usage: pilot landing --touchdown LAT,LON --heading 270 --height 40 m --slope 6 deg --radius 75 m --turn left|right --min-radius 60 m --max-slope 8 deg --out FILE.waypoints [--json]
usage: pilot urdf MODEL.urdf PARTS.txt [--tolerance 5 %] [--json]
usage: pilot obj FILE.ork --out FOLDER [--json]
  each solid part of a rocket design as an OBJ file in millimeters, for 3D printing; FOLDER must not be there yet
usage: pilot datacheck LOG --signal NAME [--min X] [--max X] [--max-gap 1 s] [--max-flat 5 s] [--signal NAME2 ...] [--json]
  whether the data of a sensor can be used: inside your range, no silence, not stuck; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot notch LOG --signal NAME --low 40 Hz --high 200 Hz [--loop 15 Hz] [--from 10 s] [--to 60 s] [--json]
  center, width and Q of a notch filter for the strongest vibration in the band, and the phase that it takes from your loop; exit 0 found, 5 no clear answer, 2 bad input
usage: pilot require REQS.txt FILE.plane [FILE2.plane ...] [--json]
  aircraft designs compared with your requirements, side by side; exit 0 all met, 3 one is not, 5 Not checked, 2 bad input
usage: pilot model --num \"1\" --den \"1 3 2 0\" [--gain K] [--pm-min 45 deg] [--gm-min 6 dB] [--locus \"1 2 6\"] [--page PAGE.html] [--json]
  stability, Bode margins and root locus of a loop from its transfer function; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot identify LOG --input NAME --output NAME --fit-min 80 % [--order 1|2] [--delay-max 0.5 s] [--from 2 s] [--to 20 s] [--json] | pilot identify LOG --states \"p, r\" --inputs \"aileron, rudder\" --fit-min 80 % [--check-from 30 s] [--json]
  a model (gain, time constant or natural frequency and damping, dead time) from a logged input and output, or the A and B of an aircraft with several states and inputs; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot sync LOG --mark \"0:12.5 = 34.2 s\" [--mark ...] [--at 1:30] [--signal NAME ... --video-length 2:00 --out VIDEO.srt] [--json]
  ties a video or recorder to the log clock and writes subtitles with log values; exit 0 done, 5 in doubt, 2 bad input
usage: pilot paramhelp --meta FILE [SRC] [--name NAME ...] [--json]
  what a setting is and its documented range, from apm.pdef.xml or parameters.json that you bring; exit 0 PASS, 3 outside, 5 Not checked, 2 bad input
usage: pilot dualdeploy --mass 3 kg --apogee 1000 m --main-at 150 m --ground 0 m --drogue \"0.5 m | 1.5\" --main \"2 m | 2\" --max-at-main 25 m/s --max-landing 6 m/s --bay \"NAME | 98 mm | 300 mm | 3 x 150 N | 40 N\" --factor 1.5 [--json]
  the way down under drogue and main, and the black powder of each ejection charge; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot standard POINTS.txt --mass 2.2 kg --altitude 0 m [--json]
  level, climb, take-off and landing test points at one mass and one standard altitude, each with its uncertainty; exit 0 reduced, 5 Not checked, 2 bad input
usage: pilot loops DESIGN.txt --pm-min 45 deg [--json]
  the gains of roll, course, pitch, altitude and speed loops by successive loop closure, each whole loop checked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot cpcg FILE.ork [--config ID] [--set \"PART | FIELD | VALUE\"]... [--min-stability 1] [--max-stability 2.5] [--json]
  center of gravity and center of pressure of a rocket, what each part does to them, and both before and after a change; exit 0 shown, 3 outside your limits, 5 Not checked, 2 bad input
usage: pilot optimise FILE.ork --for altitude|speed --vary \"PART | FIELD | FROM | TO\" [--vary ...] --min-stability 1 --min-rod-speed 13 m/s --max-landing 6 m/s [--config ID] [--out NEW.ork] [--json]
  one or two numbers of a rocket chosen for the most altitude or speed inside your limits; exit 0 found, 3 none keeps the limits, 5 Not checked, 2 bad input
usage: pilot failsafes SRC --meta FILE [--want LIST.txt] [--json]
  every failsafe setting in words, compared with what you want; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot modes SRC --meta FILE [--want LIST.txt] [--json]
  the flight mode of each position of the mode switch, and what every other switch does, in words, compared with what you want; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot logset SRC --meta FILE --want LIST.txt [--out CHANGES.param] [--json]
  whether the logging settings record what you need, and the file that sets them; exit 0 as wanted, 3 not yet, 5 Not checked, 2 bad input
usage: pilot linear FILE.plane [--speed 18 m/s] [--out MODEL.json|MODEL.m] [--json]
  trim in level flight and the linear model of small motions about it (A and B matrices); exit 0 trimmed, 3 no trim, 5 Not checked, 2 bad input
usage: pilot overpeople AIRCRAFT.txt [--json]
  whether an aircraft and its flight meet a category of 14 CFR part 107 for flight over people; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot part107 MISSION.txt --date 2026-12-24 [--json]
  what 14 CFR part 107 asks of a mission: each rule met, or the waiver or permission it needs; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot geotag LOG PHOTOS --mark \"IMG_0001.jpg = 34.2 s\" --out FOLDER [--json]
  copies of the photos of a folder with the position of the aircraft in them; exit 0 every photo has one, 5 some have none, 2 bad input
usage: pilot campaign PLAN.txt --today 2026-12-24 [--out REPORT.html] [--json]
  a test campaign: criteria, tests in their order, flights, results with uncertainty, and the report; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot methods PLAN.txt --today 2026-12-24 [--out METHODS.html] [--json]
  the design criteria held to the needs they come from, and the test method of each: setup, instruments that are good enough, steps, when to stop; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot debrief CARD.txt DEBRIEF.txt [--out NEXT.txt] [--json]
  what was seen in a flight against its test card, and the next card with the changes in it; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot card CARD.txt [--out PAGE.txt] [--json]
  a test card: purpose, limits, abort calls, roles, steps, data and what to do after the flight; exit 0 PASS, 3 a part is missing, 2 bad input
usage: pilot failsafeplan PLAN.txt SRC --meta FILE [--out failsafe.txt] [--json]
  the plan of the failsafe tests compared with the settings of the vehicle, and the rules for the check of the log; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot testplan performance|stability FILE.plane ... --highest-speed 25 m/s --stall-margin 1.3 ... [--out PAGE.txt] [--json]
  the test points for climb, level speed, endurance, range and take-off, or the maneuvers for static, dynamic and lateral stability, each with what the design is calculated to do; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot airfoil NAME NAME2 ... --re 200000 --cl 0.6 [--clmax-min 1.2] [--ld-min 50] [--thickness-min 10 %] [--cm-min -0.08] [--polars OUT.csv] [--json]
  airfoils side by side at the lift of a design, the ones that meet your needs ranked, and their polars; exit 0 one fits, 3 none does, 5 Not checked, 2 bad input
usage: pilot descent LOG --mass 3 kg --max-landing 6 m/s [--main-above 120 m] [--max-at-main 25 m/s] [--canopy \"2 m | 1.5\" --within 20 %] [--json]
  the way down of a flown rocket: when the main opened, how fast it fell, the drag of the parachute and the size that is needed; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot monthly FOLDER NOTES.txt --month 2026-12 --today 2027-01-04 [--out REPORT.txt] [--json]
  the monthly report of the holder of an authorization, from the logs and your notes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot case CASE.txt --today 2026-12-24 [--out REPORT.txt [--interim]] [--json]
  a problem that was reported: evidence, events, causes and actions, and the anomaly report; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot link LOG --channel NAME ... --travel 600 --max-gap \"0.5 s\" --last-minutes 2 [--strength NAME --least 40] [--json]
  the control link confirmed from the log of a ground test: every stick, no silence, signal strength, no lost link; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot readiness REVIEW.txt --today 2026-12-24 [--out PACK.txt] [--json]
  the pack for a test, design, flight or launch readiness review: subjects, documents, results of Pilot, actions; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot hazardplan PLAN.txt [--out PAGE.txt] [--json]
  the plan of stall, dive, spin and flutter tests: steps, heights, calls to stop, recovery and a way out; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot rocketcode LAUNCH.txt [--json]
  a high power rocket launch compared with the safety code of the NAR (August 2012) or of Tripoli (1.04): thrust, angle, wind, distances, site; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot feasibility PLAN.txt [--json]
  whether a design meets its requirements, for the money and in the time that there is; exit 0 feasible, 3 not, 5 Not checked, 2 bad input
usage: pilot loads FILE.plane LOADS.txt [--out TABLE.csv] [--json]
  the load cases of the flight envelope with gusts, the largest load on each part and its margin; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot stages FILE.ork --min-thrust 5 --min-stability 1 [--config ID] [--motors FILE.eng] [--rod 2 m] [--json]
  a rocket with stages or clusters: mass, stability and ignition of each combination, and how high it goes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot rasaero FILE.ork --out FILE.CDX1 [--json]
  a rocket design written for RASAero II, in inches, and read back; exit 0 written, 5 written but not all of it exactly, 2 nothing written
usage: pilot estimator LOG --compare \"ESTIMATE | REFERENCE | rms 1 deg | max 3 deg\" ... --ratio \"NAME | 1\" ... --jump \"NAME | 0.5 m\" ... [--from 10 s] [--to 200 s] [--json]
  the attitude and position filter against a reference, its innovation ratios and its jumps; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot logbook FOLDER --notes NOTES.txt --squawks LIST.txt --today 2026-12-24 [--out BOOK.txt] [--json]
  one book for one vehicle: flights with time, firmware and payload, hours, parts, work done and squawks; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot bulletin FILE.txt --out PAGE.html|PAGE.md [--json]
  a technical report or a service bulletin from a text file: headings, numbered tables and figures, revisions, approval, and numbers taken from your result files; exit 0 PASS, 3 FAIL, 5 written as a draft, 2 bad input
usage: pilot diagnose PROBLEM.txt [--json]
  a performance problem from field logs: whether it is there, what else is different, which cause fits, and whether the repair worked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot share REPORT [REPORT2 ...] --out PACK.zip --title TEXT [--hide TEXT]... [--json] | pilot share check PACK.zip [--json] | pilot share serve PACK.zip [--lan] [--port 8080]
  reports in one zip with a first page for any browser and the SHA-256 of each; serve shows a pack to the browsers of others in your network; nothing goes to a service; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
usage: pilot live --rules RULES.txt [--port 14445] [--record FLIGHT.tlog] [--for 20 min] [--json]
  the telemetry that a ground station forwards to this computer, held against your rules while the flight goes on, and recorded; it only listens; exit 0 no call, 3 a rule was broken, 5 something never came, 2 bad input
usage: pilot review FOLDER [--limits FILE] [--check 1,2 --accept REASON|--action REASON --by NAME | --check 1,2 --clear] [--json]
  a person's review of the checks of a folder that failed or were not checked: accepted with a reason, or needs action, with name and date, kept in review.txt beside the logs; --check 3.2 is only breach 2 of check 3; a check is not accepted as a whole while a breach of it is marked as needing action; a mark changes no result, and it does not count any more when the log, the limit or the result changes; exit codes as flights
usage: pilot note LOG [--at 34.2 s --text TEXT] [--json]
  a note at a second of a log, kept in a text file beside it, and the list of them; the window shows them on the curves; exit 0 written or listed, 2 bad input
usage: pilot replay LOG --out PAGE.html [--ground MAP.geojson] [--json] | pilot replay LOG --at 34.2 s [--json]
  a flight played again on a map to scale and in 3D, with its height and a slider for the time, in a page that needs no internet; exit 0 done, 5 a part has no valid position, height or speed, 2 bad input
usage: pilot compare A B [--time COLUMN] [--tol X] [--limit signal:min:max]... [--json]
  A, B: flight test CSV (time column plus signals) or PX4 ULog (.ulg)
  compares the new flight B with the old flight A; exit 0 same, 1 different, 2 could not start, 3 a limit failed in B, 5 something not checked";

/// The two helps of `pilot mission`, one behind the other.
static MISSION_HELP: std::sync::OnceLock<String> = std::sync::OnceLock::new();

/// The long help of a command that has one of its own.
fn long_help(command: &str) -> Option<&'static str> {
    Some(match command {
        "limits" => pilot::vehicle_limits::HELP,
        "parachute" => pilot::parachute::HELP,
        "wind" => pilot::wind::HELP,
        "airspeed" => pilot::airspeed::HELP,
        "kml" => pilot::kml::HELP,
        "weather" => pilot::weather::HELP,
        "robot" => pilot::robot::HELP,
        "margins" => pilot::margins::HELP,
        "joints" => pilot::joints::HELP,
        "arm" => pilot::arm::HELP,
        "path" => pilot::path::HELP,
        "loop" => pilot::looptime::HELP,
        "stop" => pilot::stopping::HELP,
        "thrust" => pilot::thrust::HELP,
        "battery" => pilot::battery::HELP,
        "noise" => pilot::noise::HELP,
        "flutter" => pilot::flutter::HELP,
        "testpoints" => pilot::testpoints::HELP,
        "sources" => pilot::sources::HELP,
        "calibrations" => pilot::calibrations::HELP,
        "buildup" => pilot::buildup::HELP,
        "hover" => pilot::hover::HELP,
        "bandwidth" => pilot::bandwidth::HELP,
        "squawks" => pilot::squawks::HELP,
        "packs" => pilot::packs::HELP,
        "hazards" => pilot::hazards::HELP,
        "permits" => pilot::permits::HELP,
        "briefing" => pilot::briefing::HELP,
        "accident" => pilot::accident::HELP,
        "gains" => pilot::gains::HELP,
        "motorclass" => pilot::motorclass::HELP,
        "landing" => pilot::landing::HELP,
        "urdf" => pilot::urdf::HELP,
        "motor-current" => pilot::motorload::HELP,
        "restore" => pilot::gains::RESTORE_HELP,
        "derive" => pilot::formulas::HELP,
        "find" => pilot::formulas::FIND_HELP,
        "mavlink" => pilot::mavlink::HELP,
        "inputs" => pilot::inputs::HELP,
        "inertia" => pilot::inertia::HELP,
        "survey" => pilot::survey::HELP,
        "simcheck" => pilot::simcheck::HELP,
        "gonogo" => pilot::gonogo::HELP,
        "site" => pilot::gonogo::SITE_HELP,
        "drag" => pilot::drag::HELP,
        "repairs" => pilot::repairs::HELP,
        "flightconfig" => pilot::flightconfig::HELP,
        "archive" => pilot::archive::HELP,
        "obj" => pilot::obj::HELP,
        "datacheck" => pilot::datacheck::HELP,
        "notch" => pilot::notch::HELP,
        "require" => pilot::require::HELP,
        "model" => pilot::model::HELP,
        "identify" => pilot::identify::HELP,
        "sync" => pilot::sync::HELP,
        "paramhelp" => pilot::paramhelp::HELP,
        "dualdeploy" => pilot::dualdeploy::HELP,
        "standard" => pilot::standard::HELP,
        "loops" => pilot::loops::HELP,
        "cpcg" => pilot::cpcg::HELP,
        "optimise" => pilot::optimise::HELP,
        "failsafes" => pilot::review::FAILSAFES_HELP,
        "modes" => pilot::review::MODES_HELP,
        "logset" => pilot::review::LOGSET_HELP,
        "linear" => pilot::linear::HELP,
        "overpeople" => pilot::rules::OVER_HELP,
        "part107" => pilot::rules::HELP,
        "geotag" => pilot::geotag::HELP,
        "campaign" => pilot::campaign::HELP,
        "methods" => pilot::methods::HELP,
        "debrief" => pilot::card::DEBRIEF_HELP,
        "card" => pilot::card::HELP,
        "failsafeplan" => pilot::failplan::HELP,
        "testplan" => pilot::testplan::HELP,
        "airfoil" => pilot::airfoil::HELP,
        "descent" => pilot::descent::HELP,
        "monthly" => pilot::monthly::HELP,
        "case" => pilot::case::HELP,
        "link" => pilot::radiolink::HELP,
        "readiness" => pilot::readiness::HELP,
        "mission" => MISSION_HELP.get_or_init(|| format!("{}\nusage: {}", pilot::mission::HELP, pilot::mission::FLY_HELP)).as_str(),
        "hazardplan" => pilot::hazardplan::HELP,
        "rocketcode" => pilot::rocketcode::HELP,
        "feasibility" => pilot::feasibility::HELP,
        "loads" => pilot::loadcases::HELP,
        "stages" => pilot::stages::HELP,
        "rasaero" => pilot::rasaero::HELP,
        "estimator" => pilot::estimator::HELP,
        "logbook" => pilot::logbook::HELP,
        "bulletin" => pilot::bulletin::HELP,
        "diagnose" => pilot::diagnose::HELP,
        "share" => pilot::share::HELP,
        "live" => pilot::live::HELP,
        "review" => pilot::marks::HELP,
        "note" => pilot::notes::HELP,
        "replay" => pilot::replay::HELP,
        _ => return None,
    })
}

/// What `--help` says for one command: its long help, or its lines of the usage, and one example. None for a word that is no
/// command.
fn help_of(command: &str) -> Option<String> {
    let example = pilot::help::example(command)?;
    let mut text = long_help(command).unwrap_or_default().to_string();
    if text.is_empty() {
        let mut on = false;
        for line in USAGE.lines() {
            if let Some(rest) = line.strip_prefix("usage: pilot ") {
                on = rest.split(' ').next() == Some(command);
            }
            if on {
                text += line;
                text.push('\n');
            }
        }
    }
    Some(format!("{}\nExample:\n  {example}", text.trim_end()))
}

/// Why a file of limits could not be read: when it is not there, which file to write and one line to write in it.
fn no_sheet(sheet: &Path, e: &std::io::Error, command: &str, example: &str) -> String {
    if e.kind() == std::io::ErrorKind::NotFound {
        let dir = sheet.parent().map_or(String::new(), |d| d.display().to_string());
        return format!("there is no file of limits for this log, so nothing was checked. Write {} (or LOG.{}, beside the log: {dir}), for example:\n  {example}\n`pilot {command} --help` shows the rest", sheet.display(), sheet.file_name().unwrap_or_default().to_string_lossy());
    }
    format!("{}: {e}", sheet.display())
}

/// Parse `compare` arguments. Returns (a, b, time column, options).
fn parse_args(args: &[String]) -> Result<(String, String, Option<String>, CompareOptions), String> {
    let mut paths = Vec::new();
    let mut time = None;
    let mut opts = CompareOptions::default();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = |flag: &str| it.next().cloned().ok_or_else(|| format!("{flag} needs a value"));
        match a.as_str() {
            "--time" => time = Some(val("--time")?),
            "--tol" => {
                // nan or inf would make every difference "the same".
                opts.tolerance = val("--tol")?.parse::<f64>().ok().filter(|t| t.is_finite() && *t >= 0.).ok_or("--tol needs a number, 0 or more")?;
            }
            "--limit" => opts.limits.push(Limit::parse(&val("--limit")?)?),
            "--json" => {}
            s if s.starts_with("--") => return Err(format!("unknown flag {s}")),
            _ => paths.push(a.clone()),
        }
    }
    if paths.len() != 2 {
        return Err("want two logs, A and B".into());
    }
    let b = paths.pop().unwrap();
    let a = paths.pop().unwrap();
    Ok((a, b, time, opts))
}

fn grade(g: Grade) -> &'static str {
    match g {
        Grade::Bad => "went wrong",
        Grade::Watch => "look",
        Grade::Note => "note",
    }
}

fn words(f: &Flight) -> String {
    let mut s = String::new();
    for x in &f.facts {
        s += &format!("{:<17} {}\n", x.name, x.value);
    }
    s += &format!("{:<17} {}\n", "Modes", f.modes.iter().map(|m| format!("{} {}", m.name, clock(m.to - m.from))).collect::<Vec<_>>().join(", "));
    for l in &f.looks {
        s += &format!("\n[{}] {}\n  {}\n", grade(l.grade), l.title, l.detail);
    }
    if !f.not_checked.is_empty() {
        s += &format!("\nNot checked:\n{}\n", f.not_checked.iter().map(|n| format!("  {n}")).collect::<Vec<_>>().join("\n"));
    }
    s
}

fn told(f: &Flight) -> serde_json::Value {
    serde_json::json!({
        "facts": f.facts.iter().map(|x| (x.name.to_string(), x.value.clone().into())).collect::<serde_json::Map<_, _>>(),
        "modes": f.modes.iter().map(|m| serde_json::json!({"name": m.name, "from_s": m.from, "to_s": m.to})).collect::<Vec<_>>(),
        "looks": f.looks.iter().map(|l| serde_json::json!({"grade": grade(l.grade), "title": l.title, "detail": l.detail, "at_s": l.at, "signals": l.signals})).collect::<Vec<_>>(),
        "events": f.events.iter().map(|e| serde_json::json!({"at_s": e.t, "level": e.level, "text": e.text})).collect::<Vec<_>>(),
        "not_checked": f.not_checked,
    })
}

/// The flight of a rocket, and the same numbers of a simulation or another flight beside it.
fn launch(args: &[String]) -> Result<i32, String> {
    use pilot::launch::{ascent, beside, is_simulation, read_with, CAUTION};
    let mut it = args.iter();
    let (mut file, mut other, mut json, mut within, mut config) = (None, None, false, vec![], None);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--json" => json = true,
            "--within" => within.push(it.next().ok_or("--within needs a band, such as \"Apogee: 10 %\"")?.clone()),
            "--against" => other = Some(it.next().ok_or("--against needs a file")?),
            "--config" if config.is_some() => return Err("--config is written twice".into()),
            "--config" => config = Some(it.next().filter(|v| !v.starts_with("--")).ok_or("--config needs the id or the name of a configuration")?.as_str()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ => file = Some(a),
        }
    }
    let file = file.ok_or("launch needs a log")?;
    let bands = pilot::predicted::bands(&within)?;
    if !bands.is_empty() && other.is_none() {
        return Err("--within belongs to --against: the prediction that the flight is compared with".into());
    }
    if config.is_some() && other.is_none() {
        return Err("--config belongs to --against ROCKET.ork: the configuration of the rocket that the flight is compared with".into());
    }
    let open = |p: &String, config: Option<&str>| -> Result<_, String> {
        let mut log = read_with(Path::new(p), config).map_err(|e| format!("{p}: {}", e.message))?;
        pilot::launch::adopt(&mut log, true);
        let f = Flight::new(log);
        // The height can be in a topic that was not read.
        let a = ascent(&f.log).ok_or_else(|| format!("{p}: no rocket launch found{}", f.log.topics_not_read(3).map_or(String::new(), |t| format!(". {t}"))))?;
        Ok((f, a))
    };
    let (f, a) = open(file, None)?;
    let held = other.map(|p| open(p, config)).transpose()?;
    let rows = held.as_ref().map(|(_, b)| beside(&a, b)).unwrap_or_default();
    let verdicts = match (&held, other) {
        (Some((p, _)), Some(name)) if !bands.is_empty() => pilot::predicted::judge(&rows, &bands, &pilot::predicted::doubts(&f, p, Path::new(name), config)?),
        _ => vec![],
    };
    let head = held.as_ref().map_or("", |(f, _)| if is_simulation(&f.log) { "simulated" } else { "other" });
    if json {
        let mut v = told(&f);
        v["caution"] = CAUTION.into();
        v["launch"] = serde_json::json!({"launch_at_s": a.launch, "launch_in_log": a.launch_seen, "burnout_at_s": a.burnout, "height_m": a.top, "top_at_s": a.top_at, "fastest_m_s": a.fastest.map(|f| f.0), "speed_from": if a.own_speed { "the computer" } else { "the height" }, "acceleration_m_s2": a.hardest.map(|f| f.0), "drogue_fired_at_s": a.drogue, "main_fired_at_s": a.main, "landing_at_s": a.landing, "landing_m_s": a.landing_speed, "down": a.downs.iter().map(|d| serde_json::json!({"name": d.name, "from_s": d.from, "to_s": d.to, "m_s": d.rate})).collect::<Vec<_>>()});
        v["beside"] = rows.iter().map(|r| serde_json::json!({"name": r.name, "unit": r.unit, "flown": r.flown, (head): r.other, "off_percent": r.off()})).collect::<Vec<_>>().into();
        if let Some((o, _)) = held.as_ref().filter(|(o, _)| is_simulation(&o.log)) {
            v["prediction"] = o.log.info.get("firmware").into_iter().chain(o.log.messages.iter().filter(|m| m.level == 5).map(|m| &m.text)).cloned().collect::<Vec<_>>().into();
        }
        if let Some(t) = held.as_ref().and_then(|(o, _)| o.log.topics_not_read(usize::MAX)) {
            v["other_not_read"] = t.into();
        }
        v["checks"] = verdicts.iter().map(|c| serde_json::json!({"name": c.name, "result": c.res.word(), "off_percent": c.value, "limit_percent": c.limit, "detail": c.text})).collect::<Vec<_>>().into();
        println!("{v:#}");
    } else {
        print!("{}", words(&f));
        if let Some((o, _)) = &held {
            println!("\nCompared with {}", o.log.info.get("firmware").map_or("", String::as_str));
            println!("{:<26} {:>9} {:>10} {:>8}", "", "flown", head, "off");
            let n = |v: Option<f64>| v.map_or("not known".into(), |v| format!("{v:.1}"));
            for r in &rows {
                println!("{:<26} {:>9} {:>10} {:>8}", format!("{}, {}", r.name, r.unit), n(r.flown), n(r.other), r.off().map_or(String::new(), |o| format!("{o:+.0} %")));
            }
            for m in o.log.messages.iter().filter(|m| m.level == 5) {
                println!("{}", m.text);
            }
        }
        for c in &verdicts {
            println!("{:<12} {}: {}", c.res.word(), c.name, c.text);
        }
    }
    Ok(match pilot::calc::exit_code(&verdicts) {
        0 => i32::from(f.looks.iter().any(|l| l.grade == Grade::Bad)),
        code => code,
    })
}

/// Every flight of a folder against the same limits.
fn flights(args: &[String]) -> Result<i32, String> {
    use pilot::{day, day_out};
    use quarter_report::{book, page};
    let mut it = args.iter();
    let (mut folder, mut limits, mut to, mut company, mut json, mut since) = (None, None, vec![], "", false, None);
    let (mut keep, mut kept): (Option<&Path>, Option<&Path>) = (None, None);
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--limits" => limits = Some(Path::new(val()?).to_path_buf()),
            "--to" => to.push(Path::new(val()?)),
            "--company" => company = val()?,
            "--json" => json = true,
            "--keep" if keep.is_some() => return Err("--keep was given twice".into()),
            "--keep" => keep = Some(Path::new(val()?)),
            "--kept" if kept.is_some() => return Err("--kept was given twice".into()),
            "--kept" => kept = Some(Path::new(val()?)),
            "--since" if since.is_some() => return Err("--since was given twice".into()),
            "--since" => since = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if folder.is_some() => return Err("want one folder".into()),
            _ => folder = Some(std::path::absolute(a).map_err(|e| format!("{a}: {e}"))?),
        }
    }
    if kept.is_some() && (since.is_some() || keep.is_some()) {
        return Err("--kept stands alone: without --keep and --since".into());
    }
    let folder = folder.ok_or("flights needs a folder")?;
    let kept = kept.map(|f| quarter_report::read_text(f, pilot::LARGEST_FILE).map_err(|e| e.to_string()).and_then(|t| pilot::kept::read(&t)).map_err(|e| format!("{}: {e}", f.display()))).transpose()?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx", "csv"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with none of .html, .xlsx and .csv", f.display()));
    }
    let file = limits.or_else(|| Some(folder.join(day::LIMITS)).filter(|f| f.exists()));
    let held = match &file {
        Some(f) => quarter_report::read_text(f, pilot::LARGEST_FILE).map_err(|e| e.to_string()).and_then(|t| day::limits(&t)).map_err(|e| format!("{} cannot be used, so nothing was checked:\n{e}", f.display()))?,
        None => Default::default(),
    };
    let d = day::day(&folder, held)?;
    // A flight that is named but not found is bad input, whatever the day says.
    let picked = since.as_deref().map(|n| pilot::since::resolve(&d, n)).transpose()?;
    let names = quarter_report::read_text(folder.join(pilot::signoff::FILE), pilot::LARGEST_FILE).map(|t| pilot::signoff::read(&t)).unwrap_or_default();
    let report = day_out::signed(&d, company, &names);
    for f in to {
        let bytes = match kind(f).as_str() {
            "xlsx" => book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))?,
            "csv" => book::csv(&day_out::numbers(&d)).into_bytes(),
            _ => page::page(&report).into_bytes(),
        };
        // A report that is there already may have been handed in.
        std::fs::File::create_new(f).and_then(|mut o| std::io::Write::write_all(&mut o, &bytes)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if let Some(f) = keep {
        let text = pilot::kept::write(&pilot::kept::keep(&d)?);
        std::fs::File::create_new(f).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if let Some(k) = kept {
        let s = pilot::kept::still(&k, &d);
        if json {
            println!("{:#}", serde_json::json!({"kept": pilot::kept::json(&s), "exit_code": s.exit(&d)}));
        } else {
            print!("{}", pilot::kept::words(&s));
        }
        return Ok(s.exit(&d));
    }
    // No limit was held against anything (no limits.txt, or nothing but a title in it): that is not "all passed".
    let code = match d.exit() { 0 if d.verdicts.is_empty() => 5, e => e };
    let next = file.is_none().then(|| format!("There is no {} in this folder. To begin with the vehicle's own settings: pilot limits \"{}\" --to \"{}\"", day::LIMITS, folder.display(), folder.join(day::LIMITS).display()));
    if let Some(i) = picked {
        let s = pilot::since::since(&d, i);
        if json {
            let mut j = serde_json::json!({"since": pilot::since::json(&s), "exit_code": code});
            if let Some(n) = &next {
                j["next"] = n.as_str().into();
            }
            println!("{j:#}");
        } else {
            print!("{}", pilot::since::words(&s));
            if let Some(n) = &next {
                println!("{n}");
            }
        }
    } else if json {
        let mut j = day_out::json(&d);
        j["exit_code"] = code.into();
        if let Some(n) = &next {
            j["next"] = n.as_str().into();
        }
        println!("{j:#}");
    } else {
        print!("{}", day_out::words(&d));
        if let Some(n) = &next {
            println!("{n}");
        }
    }
    Ok(code)
}

/// An aircraft worked out, in words and as data.
fn plane(path: &Path, json: bool) -> Result<i32, String> {
    use pilot::plane::{Foils, Grade as G, Plane, Study};
    let text = quarter_report::read_text(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let p = Plane::whole(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let s = Study::new(&p, &mut Foils::beside(path.parent())).map_err(|e| format!("{}: {e}", path.display()))?;
    let word = |g: G| match g { G::Fine => "fine", G::Look => "look", G::Stop => "stop" };
    // A range and a climb that cannot be are not given.
    let far = |v: f64| (!s.energy_beyond(&p)).then_some(v);
    let point = |x: &pilot::plane::study::Point| serde_json::json!({"speed_m_s": x.speed, "angle_deg": x.angle, "elevator_deg": x.elevator, "cl": x.lift, "cd": x.drag, "cd_induced": x.induced, "drag_n": x.force, "power_w": x.power, "range_m": far(x.range), "time_s": far(x.time), "climb_m_s": (!x.too_steep()).then_some(x.climb)});
    if json {
        let d = &s.slopes;
        println!("{:#}", serde_json::json!({
            "name": p.name, "mass_kg": s.weight.mass, "balance_m": s.weight.at, "inertia_kg_m2": {"xx": s.weight.inertia[0], "yy": s.weight.inertia[1], "zz": s.weight.inertia[2], "xz": s.weight.inertia[3]},
            "wing_area_m2": s.area, "span_m": s.span, "mean_chord_m": s.chord, "aspect": s.aspect, "neutral_point_m": s.neutral, "static_margin": s.margin(),
            "cl_max": s.most_lift, "stall_m_s": s.stall, "stalls_at": s.stalls_at, "cruise": point(&s.cruise), "furthest": point(&s.furthest), "longest": point(&s.longest), "top_speed_m_s": s.top_speed, "climb_m_s": (!s.climb_beyond()).then_some(s.climb),
            "speeds": s.speeds.iter().map(point).collect::<Vec<_>>(),
            "derivatives_per_radian": {"CL_alpha": d.lift, "CD_alpha": d.drag, "Cm_alpha": d.pitch, "CY_beta": d.side_wind[0], "Cl_beta": d.side_wind[1], "Cn_beta": d.side_wind[2], "CL_q": d.nosing[0], "Cm_q": d.nosing[1], "CY_p": d.rolling[0], "Cl_p": d.rolling[1], "Cn_p": d.rolling[2], "CY_r": d.yawing[0], "Cl_r": d.yawing[1], "Cn_r": d.yawing[2], "CL_elevator": d.elevator[0], "Cm_elevator": d.elevator[1], "Cl_aileron": d.aileron[0], "Cn_aileron": d.aileron[1], "Cl_rudder": d.rudder[0], "Cn_rudder": d.rudder[1]},
            "modes": s.modes.iter().map(|m| serde_json::json!({"name": m.name, "real_1_s": m.real, "imaginary_rad_s": m.turns, "period_s": m.period(), "damping": m.damping(), "half_or_double_s": m.half()})).collect::<Vec<_>>(),
            "checks": s.checks.iter().map(|c| serde_json::json!({"grade": word(c.grade), "title": c.title, "detail": c.detail})).collect::<Vec<_>>(),
            "not_checked": s.not_checked,
        }));
    } else {
        println!("{}", p.name);
        println!("Mass        {:.0} g, CG {:.0} mm from the nose", s.weight.mass * 1e3, s.weight.at[0] * 1e3);
        println!("Wing        {:.1} dm², span {:.2} m, {:.0} g/dm²", s.area * 100., s.span, s.loading / 9.80665 * 10.);
        println!("Margin      {:.1} % of the mean chord ({:.0} mm)", s.margin() * 100., s.chord * 1e3);
        println!("Stall       {:.1} m/s, CL max {:.2}", s.stall, s.most_lift);
        for (n, x) in [("Best range", &s.furthest), ("Max time", &s.longest), ("Cruise", &s.cruise)] {
            let way = if s.energy_beyond(&p) { "range and time not known".to_string() } else { format!("{:.1} km, {:.0} min", x.range / 1e3, x.time / 60.) };
            println!("{n:<11} {:.1} m/s: glide ratio {:.1}, {:.0} W, {way}", x.speed, x.glide(), x.power);
        }
        if p.power.most > 0. {
            println!("Climb       {}{}", if s.climb_beyond() { "not known".to_string() } else { format!("{:.1} m/s", s.climb) }, s.top_speed.map_or(String::new(), |t| format!(", max speed {t:.0} m/s")));
        }
        for m in &s.modes {
            let way = if m.real > 0. { "doubles" } else { "halves" };
            println!("{:<11} {}{way} in {:.2} s", m.name, m.period().map_or(String::new(), |t| format!("period {t:.2} s, damping {:.2}, ", m.damping())), m.half());
        }
        for c in &s.checks {
            println!("\n[{}] {}\n  {}", word(c.grade), c.title, c.detail);
        }
        println!("\nNot checked:\n{}", s.not_checked.iter().map(|n| format!("  {n}")).collect::<Vec<_>>().join("\n"));
    }
    Ok(i32::from(s.checks.iter().any(|c| c.grade == G::Stop)))
}

/// The weight and balance of every load case of an aircraft, against the limits that are written beside it.
fn balance(args: &[String]) -> Result<i32, String> {
    use pilot::plane::{Plane, balance as b};
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company) = (None, false, vec![], "");
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one aircraft file".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("balance needs an aircraft file")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let p = Plane::whole(&String::from_utf8_lossy(&bytes)).map_err(|e| format!("{}: {e}", path.display()))?;
    let sheet = b::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}. Write the limits and the load cases there; `pilot balance --help` shows how", sheet.display()))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (s, rows, report) = b::make(&p, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        // A report that is there already may have been handed in.
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", b::json(&p, &s, &rows, &report));
    } else {
        print!("{}", b::words(&report, &b::table(&rows)));
    }
    Ok(report.exit_code())
}

/// The step response of the loops written in step.txt beside a log, against the limits written there.
fn step(args: &[String]) -> Result<i32, String> {
    use pilot::step as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("step needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "step", "Loop: Roll | vehicle_attitude_setpoint.roll, ° | vehicle_attitude.roll, °\n  Rise time <= 0.3 s"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, report) = s::make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&spec, &done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The vibration of the accelerometers written in vibe.txt beside a log, against the limits written there.
fn vibe(args: &[String]) -> Result<i32, String> {
    use pilot::vibe as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("vibe needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "vibe", "Sensor: Accel | sensor_combined.accelerometer_m_s2[0] | sensor_combined.accelerometer_m_s2[1] | sensor_combined.accelerometer_m_s2[2]\n  RMS <= 3 m/s2"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, report) = s::make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&spec, &done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The GPS quality of the receivers written in gps.txt beside a log, against the limits written there.
fn gps(args: &[String]) -> Result<i32, String> {
    use pilot::gps as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("gps needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "gps", "Receiver: GPS | satellites = vehicle_gps_position.satellites_used | fix = vehicle_gps_position.fix_type\n  Satellites >= 10"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, report) = s::make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&spec, &done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// How the flight ended and whether the file is whole, against the limits written in ending.txt beside a log.
fn ending(args: &[String]) -> Result<i32, String> {
    use pilot::ending as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("ending needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "ending", "Ends within <= 2 m of the ground"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (_spec, seen, report) = s::make(&flight, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&seen, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The response to a failsafe: the rules written in failsafe.txt beside a log, held against the modes of the flight.
fn failsafe(args: &[String]) -> Result<i32, String> {
    use pilot::failsafe as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("failsafe needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "failsafe", "Rule: Link loss | trigger = radio lost | mode = Return | within = 3 s"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (_spec, seen, report) = s::make(&flight, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&seen, &report));
    } else {
        print!("{}", s::words(&report, &seen));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The attitude tracking of the axes written in track.txt beside a log, against the limits written there.
fn track(args: &[String]) -> Result<i32, String> {
    use pilot::track as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("track needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "track", "Axis: Roll | measured = vehicle_attitude.roll, ° | setpoint = vehicle_attitude_setpoint.roll, °\n  Worst error <= 10 deg"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, report) = s::make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&spec, &done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The rate tracking of the axes written in rate.txt beside a log, against the limits written there.
fn rate(args: &[String]) -> Result<i32, String> {
    use pilot::rate as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut time) = (None, false, vec![], "", None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--time" => time = Some(val()?.clone()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("rate needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut log = pilot::log::read_opened(path, &bytes, time.as_deref()).map_err(|e| format!("{}: {e}", path.display()))?;
    let zero = pilot::field::begin(&mut log);
    let flight = Flight::new(log);
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "rate", "Axis: Roll | measured = vehicle_angular_velocity.xyz[0], rad/s | setpoint = vehicle_rates_setpoint.roll, rad/s\n  Worst error <= 30 deg/s"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let (spec, done, report) = s::make(&flight.log, &bytes, &name(path), &text, &name(&sheet), company)?;
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&spec, &done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
        println!("{zero}");
    }
    Ok(report.exit_code())
}

/// The settings of a log against a baseline file, and against the settings written in config.txt that must not change.
fn config(args: &[String]) -> Result<i32, String> {
    use pilot::config as s;
    use quarter_report::{book, page};
    let (mut file, mut json, mut to, mut company, mut base, mut keep) = (None, false, vec![], "", None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        let mut val = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--json" => json = true,
            "--to" => to.push(Path::new(val()?).to_path_buf()),
            "--company" => company = val()?,
            "--baseline" => base = Some(Path::new(val()?).to_path_buf()),
            "--keep" => keep = Some(Path::new(val()?).to_path_buf()),
            a if a.starts_with("--") => return Err(format!("unknown flag {a}")),
            _ if file.is_some() => return Err("want one log".into()),
            _ => file = Some(Path::new(a)),
        }
    }
    let path = file.ok_or("config needs a log")?;
    let kind = |f: &Path| f.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    if let Some(f) = to.iter().find(|f| !["html", "htm", "xlsx"].contains(&kind(f).as_str())) {
        return Err(format!("{} ends with neither .html nor .xlsx", f.display()));
    }
    let bytes = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let log = pilot::log::read_opened(path, &bytes, None).map_err(|e| format!("{}: {e}", path.display()))?;
    let sheet = s::file_for(path);
    let text = quarter_report::read_text(&sheet, pilot::LARGEST_FILE).map_err(|e| no_sheet(&sheet, &e, "config", "Must not change: COM_RC_LOSS_T, NAV_RCL_ACT, BAT_CRIT_THR"))?;
    let name = |f: &Path| f.file_name().unwrap_or_default().to_string_lossy().to_string();
    let base_bytes = base.as_ref().map(|b| quarter_report::read_file(b, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", b.display()))).transpose()?;
    let base_name = base.as_deref().map(name);
    let baseline = base_name.as_deref().zip(base_bytes.as_deref());
    let (_, done, report) = s::make(&log, &bytes, &name(path), &text, &name(&sheet), baseline, company)?;
    if let Some(k) = &keep {
        let old = match quarter_report::read_text(k, pilot::LARGEST_FILE) {
            Ok(t) => Some(t),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(format!("{}: {e}", k.display())),
        };
        let out = s::keep(old.as_deref(), "", s::record(&done, &name(path))).map_err(|e| format!("{}: {e}", k.display()))?;
        quarter_link::whole(k, out).map_err(|e| format!("{} was not written: {e}", k.display()))?;
    }
    for f in to {
        let out = if kind(&f) == "xlsx" { book::book(&report).map_err(|e| format!("{} was not written: {e}", f.display()))? } else { page::page(&report).into_bytes() };
        std::fs::File::create_new(&f).and_then(|mut o| std::io::Write::write_all(&mut o, &out)).map_err(|e| format!("{} was not written: {e}", f.display()))?;
    }
    if json {
        println!("{:#}", s::json(&done, &report));
    } else {
        print!("{}", pilot::plane::balance::words(&report, &s::table(&report.verdicts)));
    }
    Ok(report.exit_code())
}

/// What changed between two versions of a rocket file, and what it does to the flight.
fn rocket_against(a: &Path, b: &Path) -> Result<i32, String> {
    let read = |p: &Path| -> Result<(Vec<u8>, bool), String> {
        let bytes = quarter_report::read_file(p, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", p.display()))?;
        if bytes.is_empty() {
            return Err(format!("{}: it is empty", p.display()));
        }
        let (_, m, _, _, _) = pilot::rocket::flown(&bytes).map_err(|e| format!("{}: {e}", p.display()))?;
        Ok((bytes, m.pushes()))
    };
    let ((x, pushes_x), (y, pushes_y)) = (read(a)?, read(b)?);
    let worked = pushes_x && pushes_y;
    let rows = pilot::rocket::changes(&x, &y).map_err(|e| format!("{} and {}: {e}", a.display(), b.display()))?;
    let name = |p: &Path| p.file_name().unwrap_or_default().to_string_lossy().into_owned();
    // Both fly the default configuration of their file. What another one has in it was not compared.
    let several: Vec<String> = [(a, &x), (b, &y)].into_iter().filter_map(|(p, bytes)| {
        let f = pilot::rocket::ork::open(bytes).ok()?;
        Some(format!("{}: {} Only {} was compared.", name(p), f.told()?, f.flown().label()))
    }).collect();
    let said = || {
        if !worked {
            println!("{}: there is no thrust data for a motor. No flight was compared.", pilot::rocket::fly::NOT_WORKED_OUT);
        }
        several.iter().for_each(|l| println!("{l}"));
    };
    if rows.is_empty() {
        println!("No difference found in the parts (mass, length, place) or in the {}{}.", if worked { "flight" } else { "stability" }, if several.is_empty() { "" } else { " of the configuration that was compared" });
        said();
        return Ok(0);
    }
    println!("Changes from {} to {}:", name(a), name(b));
    rows.iter().for_each(|r| println!("  {}", pilot::rocket::change_line(r)));
    said();
    Ok(1)
}

/// The motors of a .eng file, with what a person asks of a thrust curve. Nothing is printed for a file that is refused.
fn motor(path: &Path) -> Result<i32, String> {
    let text = quarter_report::read_text(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let told = pilot::rocket::motor::told_all(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    print!("{}", told.iter().map(|t| t.0.as_str()).collect::<Vec<_>>().join("\n"));
    Ok(if told.iter().all(|t| t.1) { 0 } else { 5 })
}

/// A rocket flown, in words, as data, or as a table of the flight.
fn rocket(path: &Path, flags: &[String]) -> Result<i32, String> {
    use pilot::rocket::{fly, fly::Grade as G, ready, table};
    let (mut way, mut rod, mut wind, mut angle, mut with) = ("", None, None, None, false);
    let (mut motors_in, mut height, mut max_class): (Option<std::path::PathBuf>, Option<f64>, Option<char>) = (None, None, None);
    let mut config: Option<&str> = None;
    let mut it = flags.iter();
    while let Some(f) = it.next() {
        match f.as_str() {
            "--csv" | "--json" => way = if f == "--csv" { "--csv" } else { "--json" },
            "--rod" => rod = Some(it.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0.).ok_or("--rod needs a length above 0 in m, such as --rod 1.8")?),
            "--wind" => wind = Some(it.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0. && *v <= 100.).ok_or("--wind needs a speed from 0 to 100 m/s, such as --wind 5. The wind has a direction only through --angle and --direction")?),
            "--angle" => angle = Some(it.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v >= 0. && *v <= 45.).ok_or("--angle needs the degrees from straight up, from 0 to 45, such as --angle 5")?),
            "--config" if config.is_some() => return Err("--config is written twice".into()),
            "--config" => config = Some(it.next().filter(|v| !v.starts_with("--")).ok_or("--config needs the id or the name of a configuration")?.as_str()),
            "--motors" => motors_in = Some(std::path::PathBuf::from(it.next().ok_or("--motors needs a folder of .eng files")?)),
            "--height" => height = Some(it.next().and_then(|v| v.parse::<f64>().ok()).filter(|v| v.is_finite() && *v > 0. && *v <= 100_000.).ok_or("--height needs the height in m above the pad, above 0, such as --height 300")?),
            "--max-class" => max_class = Some(it.next().and_then(|v| { let mut c = v.chars(); c.next().filter(|c| c.is_ascii_uppercase() && c.is_ascii_alphabetic() && c.to_string() == *v) }).ok_or("--max-class needs one capital letter, the largest class that may be used, such as --max-class G")?),
            "--direction" => with = match it.next().map(String::as_str) {
                Some("into") => false,
                Some("with") => true,
                _ => return Err("--direction needs into or with: the way the rod leans, into the wind or with it".into()),
            },
            f => return Err(format!("unknown flag {f}")),
        }
    }
    let b = quarter_report::read_file(path, pilot::LARGEST_FILE).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut file = pilot::rocket::ork::open(&b).map_err(|e| format!("{}: {e}", path.display()))?;
    if let Some(c) = config {
        file.pick(c).map_err(|e| format!("{}: {e}", path.display()))?;
    }
    let (r, mut motors, i, mut l) = ready(&file);
    if let Some(rod) = rod {
        l.rod = rod;
    }
    if let Some(w) = wind {
        l.wind = w;
    }
    // The rod leans into the wind (a positive lean) or with it (a negative one).
    l.lean = angle.map_or(0., |a| if with { -a } else { a });
    if motors_in.is_some() != height.is_some() {
        return Err("--motors FOLDER and --height HEIGHT go together: the motors that reach the height are looked for in the folder".into());
    }
    if max_class.is_some() && motors_in.is_none() {
        return Err("--max-class belongs to --motors FOLDER --height HEIGHT".into());
    }
    let which = file.told().map(|t| format!("{t} Choose one with --config ID."));
    let named = |c: &pilot::rocket::ork::Config| serde_json::json!({"id": c.id, "name": c.title(), "default": c.default});
    if let (Some(dir), Some(h)) = (&motors_in, height) {
        let mut names: Vec<std::path::PathBuf> = std::fs::read_dir(dir).map_err(|e| format!("{}: {e}", dir.display()))?.filter_map(Result::ok).map(|e| e.path()).filter(|p| p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("eng"))).collect();
        names.sort();
        if names.is_empty() {
            return Err(format!("{}: no .eng files in it", dir.display()));
        }
        let files: Vec<(String, Result<String, String>)> = names.iter().map(|p| (p.file_name().unwrap_or_default().to_string_lossy().into_owned(), quarter_report::read_text(p, pilot::LARGEST_FILE).map_err(|e| e.to_string()))).collect();
        let p = pilot::rocket::pick::pick(&r, &l, &files, h, max_class);
        // The mount that the motors have to fit is the one of this configuration.
        if way == "--json" {
            let mut j = pilot::rocket::pick::json(&r, h, &p);
            j["configuration"] = named(&file.flown());
            j["other_configurations"] = file.others().iter().map(named).collect();
            println!("{j:#}");
        } else {
            which.iter().for_each(|w| println!("{w}"));
            print!("{}", pilot::rocket::pick::words(&r, &l, h, &p));
        }
        return Ok(p.exit());
    }
    let m = motors.swap_remove(i);
    let t = fly::fly(&r, &m, &l);
    let checks = fly::check(&r, &m, &l, &t);
    let word = |g: G| match g { G::Fine => "fine", G::Look => "look", G::Stop => "stop" };
    if !m.pushes() {
        match way {
            "--csv" => return Err(format!("{}: there is no thrust data for a motor, so there is no table of it", fly::NOT_WORKED_OUT)),
            "--json" => println!("{:#}", serde_json::json!({"name": r.name, "motor": null, "configuration": named(&file.flown()), "other_configurations": file.others().iter().map(named).collect::<Vec<_>>(), "mass_without_motor_kg": t.liftoff, "stable_calibres": t.stable.map(|s| s.0), "checks": checks.iter().map(|c| serde_json::json!({"grade": word(c.grade), "title": c.title, "detail": c.detail})).collect::<Vec<_>>(), "not_worked_out": r.left_out})),
            _ => {
                println!("{}", r.name);
                which.iter().for_each(|w| println!("{w}"));
                r.not_this_with_any_motor().iter().for_each(|l| println!("THESE RESULTS ARE NOT FOR THIS ROCKET. {l}"));
                println!("Mass        {:.0} g without a motor", t.liftoff * 1e3);
                checks.iter().for_each(|c| println!("\n[{}] {}\n  {}", word(c.grade), c.title, c.detail));
            }
        }
        // 5 is "not checked", as for a motor curve that cannot be judged.
        return Ok(if checks.iter().any(|c| c.grade == G::Stop) { 1 } else { 5 });
    }
    match way {
        "--csv" => {
            // The table stays a table.
            which.iter().for_each(|w| eprintln!("{w}"));
            print!("{}", table(&l, &t));
        }
        "--json" => println!("{:#}", serde_json::json!({"name": r.name, "motor": m.name, "configuration": named(&file.flown()), "other_configurations": file.others().iter().map(named).collect::<Vec<_>>(), "on_the_pad_kg": t.liftoff, "height_m": t.top, "top_at_s": t.top_at, "fastest_m_s": t.fastest, "off_the_rod_m_s": t.rod_speed, "thrust_to_weight": t.lift, "rod_m": l.rod, "wind_m_s": l.wind, "launch_angle_deg": l.lean.abs(), "launch_direction": if l.lean == 0. { "straight up" } else if l.lean > 0. { "into the wind" } else { "with the wind" }, "drift_m": t.drift, "stable_calibres": t.stable.map(|s| s.0), "best_delay_s": t.best_delay, "landing_m_s": t.landing, "time_s": t.time, "checks": checks.iter().map(|c| serde_json::json!({"grade": word(c.grade), "title": c.title, "detail": c.detail})).collect::<Vec<_>>(), "not_worked_out": r.left_out})),
        _ => {
            println!("{}, {} {}", r.name, m.maker, m.name);
            which.iter().for_each(|w| println!("{w}"));
            // Above the numbers, where nobody misses it.
            r.not_this().iter().for_each(|l| println!("THESE RESULTS ARE NOT FOR THIS ROCKET. {l}"));
            println!("Liftoff     {:.0} g", t.liftoff * 1e3);
            println!("Apogee      {:.0} m after {:.1} s", t.top, t.top_at);
            println!("Launch      {:.1} m rod, wind {} m/s{}", l.rod, l.wind, match (rod.is_some(), wind.is_some()) { (true, _) => "", (false, false) => " (assumed; --rod LENGTH sets the rod, --wind SPEED the wind)", (false, true) => " (the rod is assumed; --rod LENGTH sets it)" });
            if l.lean != 0. {
                println!("Angle       {} degrees from straight up, leaning {} the wind", l.lean.abs(), if l.lean > 0. { "into" } else { "with" });
            }
            println!("Drift       {:.0} m {} of the rod at landing", t.drift.abs(), if t.drift >= 0. { "downwind" } else { "upwind" });
            println!("Max speed   {:.0} m/s, rod exit speed {:.1} m/s, thrust-to-weight {:.1}", t.fastest, t.rod_speed, t.lift);
            println!("Landing     {:.1} m/s after {:.0} s", t.landing, t.time);
            checks.iter().for_each(|c| println!("\n[{}] {}\n  {}", word(c.grade), c.title, c.detail));
        }
    }
    Ok(i32::from(checks.iter().any(|c| c.grade == G::Stop)))
}

/// Ends the program with what a small calculator answered: its exit code, or 2 and why it could not start.
fn quit(r: Result<i32, String>) -> ! {
    match r {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("{e}");
            std::process::exit(2)
        }
    }
}

fn main() {
    let args = pilot::field::with_units(std::env::args().skip(1).collect());
    match args.first().map(String::as_str) {
        // Asked with --help, no command does anything: it reads no file and writes none.
        Some(c) if (args[1..].iter().any(|a| a == "--help") || args.len() == 2 && args[1] == "-h") && help_of(c).is_some() => println!("{}", help_of(c).unwrap_or_default()),
        Some("help") if args.len() == 1 => println!("{USAGE}"),
        Some("help") if help_of(&args[1]).is_some() => println!("{}", help_of(&args[1]).unwrap_or_default()),
        Some("--version") => {
            // The build: the room holds every program it hands on to the commit it was built from.
            println!("pilot {} ({})", env!("CARGO_PKG_VERSION"), option_env!("QUARTER_COMMIT").unwrap_or("unknown"));
        }
        Some("compare") => match parse_args(&args[1..]) {
            Ok((a, b, time, opts)) => {
                let r = compare_paths(Path::new(&a), Path::new(&b), time.as_deref(), &opts);
                if args.iter().any(|a| a == "--json") {
                    println!("{}", serde_json::to_string_pretty(&r.to_json()).unwrap_or_default());
                } else {
                    println!("{}", r.words());
                }
                eprintln!("{}", r.verdict());
                std::process::exit(r.exit.code());
            }
            Err(e) => {
                // What is wrong comes first, and then this command alone: the whole help pushed that line out of the terminal.
                eprintln!("{e}\n\n{}", help_of("compare").unwrap_or_default());
                std::process::exit(2);
            }
        },
        Some("plane") if args.len() > 2 && args[1] == "--new" => {
            let to = Path::new(&args[2]);
            if to.exists() {
                eprintln!("{} already exists", to.display());
                std::process::exit(2);
            }
            if let Err(e) = std::fs::write(to, pilot::plane::doc::FIRST) {
                eprintln!("{}: {e}", to.display());
                std::process::exit(2);
            }
        }
        Some("plane") if args.len() > 1 => match plane(Path::new(&args[1]), args.iter().any(|a| a == "--json")) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        },
        Some("step") if args.len() > 1 => match step(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("vibe") if args.len() > 1 => match vibe(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("gps") if args.len() > 1 => match gps(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("sensors") if args.len() > 1 => std::process::exit(pilot::sensors::cli(&args[1..]).unwrap_or_else(|e| {
            eprintln!("{e}");
            2
        })),
        Some("config") if args.len() > 1 => match config(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("ending") if args.len() > 1 => match ending(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("rate") if args.len() > 1 => match rate(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("failsafe") if args.len() > 1 => match failsafe(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("track") if args.len() > 1 => match track(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("balance") if args.len() > 1 => match balance(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("params") if args.len() > 1 => match pilot::params::cli(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("motor") if args.len() > 1 => match motor(Path::new(&args[1])) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("rocket") if args.len() == 4 && args[2] == "--against" => match rocket_against(Path::new(&args[1]), Path::new(&args[3])) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2)
            }
        },
        Some("rocket") if args.len() == 3 && args[2] == "--against" => {
            eprintln!("--against needs a rocket file");
            std::process::exit(2)
        }
        Some("rocket") if args.len() > 1 => match rocket(Path::new(&args[1]), &args[2..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        },
        Some("launch") if args.len() > 1 => match launch(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        },
        Some("flights") if args.len() > 1 => match flights(&args[1..]) {
            Ok(code) => std::process::exit(code),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(2);
            }
        },
        Some("flight") if args.len() > 1 => match read_path(Path::new(&args[1]), None).map(Flight::new) {
            Ok(f) => {
                if args.iter().any(|a| a == "--json") {
                    println!("{:#}", told(&f));
                } else {
                    print!("{}", words(&f));
                }
                std::process::exit(i32::from(f.looks.iter().any(|l| l.grade == Grade::Bad)));
            }
            Err(e) => {
                eprintln!("{}", e.message);
                std::process::exit(2);
            }
        },
        // A report of one flight, held against the one before when it is named.
        Some("report") if args.len() > 2 => {
            // Two logs and no page would write the page over the second log.
            if ![".html", ".htm", ".md"].iter().any(|e| args[2].to_lowercase().ends_with(e)) {
                eprintln!("{} is not supported: OUT must end with .html or .md\n\n{}", args[2], help_of("report").unwrap_or_default());
                std::process::exit(2);
            }
            let read = |p: &str| read_path(Path::new(p), None).map(Flight::new).map_err(|e| format!("{p}: {}", e.message));
            let out = read(&args[1]).and_then(|f| {
                let before = args.get(3).map(|p| read(p).map(|f| (p.clone(), f))).transpose()?;
                let title = Path::new(&args[1]).file_stem().unwrap_or_default().to_string_lossy().into_owned();
                let b = before.as_ref().map(|(n, f)| (n.as_str(), f));
                let text = if args[2].to_lowercase().ends_with(".md") { pilot::report::markdown(&title, &f, b) } else { pilot::report::html(&title, &f, b) };
                // A report that is there already may have been handed in.
                std::fs::File::create_new(&args[2]).and_then(|mut o| std::io::Write::write_all(&mut o, text.as_bytes())).map_err(|e| format!("{} was not written: {e}", args[2]))
            });
            if let Err(e) = out {
                eprintln!("{e}");
                std::process::exit(2);
            }
        }
        // All flights of a folder, and how old the parts of the vehicle are.
        Some("book") if args.len() > 1 => {
            use pilot::vehicle::{date, flights_told, Book};
            let dir = Path::new(&args[1]);
            // A folder that is not there, or is a file, is not a folder with no flights.
            if let Err(e) = std::fs::read_dir(dir) {
                eprintln!("{}: {e}", dir.display());
                std::process::exit(2);
            }
            let (all, skipped) = flights_told(dir, |_, _| {});
            for f in &all {
                println!("{}  {}  {}  {}", date(f.day), f.air.map_or("  time ?  ".into(), |a| format!("{:>6.1} min", a / 60.)), quarter_report::place::within(&f.file, dir), f.wrong.clone().unwrap_or(match (f.bad, f.watch) { (0, 0) => String::new(), (b, w) => format!("{b} problems, {w} warnings") }));
                if !f.sure && f.wrong.is_none() {
                    println!("    its day is not in its own name, and the log does not confirm it");
                }
            }
            let out = all.iter().filter(|f| f.wrong.is_some()).count();
            println!("\n{} flights{}, {:.1} flight hours", all.len() - out, if out > 0 { format!(", {out} not counted") } else { String::new() }, all.iter().filter_map(|f| f.air).sum::<f64>() / 3600.);
            if let Some(s) = pilot::vehicle::unknown(&all) {
                println!("{s}");
            }
            skipped.iter().for_each(|s| println!("Not searched: {s}"));
            match quarter_report::read_text(dir.join("vehicle.toml"), pilot::LARGEST_FILE).map(|t| Book::read(&t)) {
                Ok(Ok(b)) => {
                    let ages = b.ages_told(&all, &skipped);
                    for a in &ages {
                        // With a doubt the hours are "at least": more may have been flown than the folder shows.
                        println!("{:<20} {}{:>6.1} h{}", a.part.name, a.least(), a.hours, a.used.map_or(String::new(), |_| format!(" of {}{}", a.part.hours, if a.due { ", due" } else if a.doubts.is_empty() { "" } else { ", not checked" })));
                        a.doubts.iter().for_each(|d| println!("    {d}"));
                        if let Some(why) = a.part.unread() {
                            println!("    Not checked: {why}");
                        }
                    }
                    // 3 a part is at its limit, 5 a part with a limit may be at it and the hours do not say, a part has its limit
                    // only in its name or not all of the folder was searched, 0 otherwise.
                    let code = if ages.iter().any(|a| a.due) { 3 } else if !skipped.is_empty() || ages.iter().any(|a| a.part.unread().is_some() || a.used.is_some() && !a.doubts.is_empty()) { 5 } else { 0 };
                    std::process::exit(code);
                }
                Ok(Err(e)) => { eprintln!("vehicle.toml: {e}"); std::process::exit(2) }
                // No vehicle.toml is no parts. One that is there and cannot be read must not look like no part at its limit.
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                    if !skipped.is_empty() {
                        std::process::exit(5);
                    }
                }
                Err(e) => { eprintln!("vehicle.toml: {e}"); std::process::exit(2) }
            }
        }
        Some("parachute") if args.len() > 1 => quit(pilot::parachute::run(&args[1..])),
        Some("wind") if args.len() > 1 => quit(pilot::wind::run(&args[1..])),
        Some("airspeed") if args.len() > 1 => quit(pilot::airspeed::run(&args[1..])),
        Some("kml") if args.len() > 1 => quit(pilot::kml::run(&args[1..])),
        Some("weather") if args.len() > 1 => quit(pilot::weather::run(&args[1..])),
        Some("robot") if args.len() > 1 => quit(pilot::robot::run(&args[1..])),
        Some("margins") if args.len() > 1 => quit(pilot::margins::run(&args[1..])),
        Some("joints") if args.len() > 1 => quit(pilot::joints::run(&args[1..])),
        Some("arm") if args.len() > 1 => quit(pilot::arm::run(&args[1..])),
        Some("path") if args.len() > 1 => quit(pilot::path::run(&args[1..])),
        Some("loop") if args.len() > 1 => quit(pilot::looptime::run(&args[1..])),
        Some("stop") if args.len() > 1 => quit(pilot::stopping::run(&args[1..])),
        Some("thrust") if args.len() > 1 => quit(pilot::thrust::run(&args[1..])),
        Some("battery") if args.len() > 1 => quit(pilot::battery::run(&args[1..])),
        Some("noise") if args.len() > 1 => quit(pilot::noise::run(&args[1..])),
        Some("flutter") if args.len() > 1 => quit(pilot::flutter::run(&args[1..])),
        Some("testpoints") if args.len() > 1 => quit(pilot::testpoints::run(&args[1..])),
        Some("sources") if args.len() > 1 => quit(pilot::sources::run(&args[1..])),
        Some("calibrations") if args.len() > 1 => quit(pilot::calibrations::run(&args[1..])),
        Some("buildup") if args.len() > 1 => quit(pilot::buildup::run(&args[1..])),
        Some("mission") if args.len() > 1 => quit(pilot::mission::run(&args[1..])),
        Some("hover") if args.len() > 1 => quit(pilot::hover::run(&args[1..])),
        Some("bandwidth") if args.len() > 1 => quit(pilot::bandwidth::run(&args[1..])),
        Some("motor-current") if args.len() > 1 => quit(pilot::motorload::run(&args[1..])),
        Some("squawks") if args.len() > 1 => quit(pilot::squawks::run(&args[1..])),
        Some("packs") if args.len() > 1 => quit(pilot::packs::run(&args[1..])),
        Some("hazards") if args.len() > 1 => quit(pilot::hazards::run(&args[1..])),
        Some("permits") if args.len() > 1 => quit(pilot::permits::run(&args[1..])),
        Some("briefing") if args.len() > 1 => quit(pilot::briefing::run(&args[1..])),
        Some("accident") if args.len() > 1 => quit(pilot::accident::run(&args[1..])),
        Some("gains") if args.len() > 1 => quit(pilot::gains::run(&args[1..])),
        Some("restore") if args.len() > 1 => quit(pilot::gains::restore(&args[1..])),
        Some("motorclass") if args.len() > 1 => quit(pilot::motorclass::run(&args[1..])),
        Some("landing") if args.len() > 1 => quit(pilot::landing::run(&args[1..])),
        Some("urdf") if args.len() > 1 => quit(pilot::urdf::run(&args[1..])),
        Some("limits") if args.len() > 1 => quit(pilot::vehicle_limits::run(&args[1..])),
        Some("derive") if args.len() > 1 => quit(pilot::formulas::run(&args[1..])),
        Some("find") if args.len() > 1 => quit(pilot::formulas::find(&args[1..])),
        Some("mavlink") if args.len() > 1 => quit(pilot::mavlink::run(&args[1..])),
        Some("inputs") if args.len() > 1 => quit(pilot::inputs::run(&args[1..])),
        Some("inertia") if args.len() > 1 => quit(pilot::inertia::run(&args[1..])),
        Some("survey") if args.len() > 1 => quit(pilot::survey::run(&args[1..])),
        Some("simcheck") if args.len() > 1 => quit(pilot::simcheck::run(&args[1..])),
        Some("gonogo") if args.len() > 1 => quit(pilot::gonogo::run(&args[1..])),
        Some("site") if args.len() > 1 => quit(pilot::gonogo::site(&args[1..])),
        Some("drag") if args.len() > 1 => quit(pilot::drag::run(&args[1..])),
        Some("repairs") if args.len() > 1 => quit(pilot::repairs::run(&args[1..])),
        Some("flightconfig") if args.len() > 1 => quit(pilot::flightconfig::run(&args[1..])),
        Some("archive") if args.len() > 1 => quit(pilot::archive::run(&args[1..])),
        Some("obj") if args.len() > 1 => quit(pilot::obj::run(&args[1..])),
        Some("datacheck") if args.len() > 1 => quit(pilot::datacheck::run(&args[1..])),
        Some("notch") if args.len() > 1 => quit(pilot::notch::run(&args[1..])),
        Some("require") if args.len() > 1 => quit(pilot::require::run(&args[1..])),
        Some("model") if args.len() > 1 => quit(pilot::model::run(&args[1..])),
        Some("identify") if args.len() > 1 => quit(pilot::identify::run(&args[1..])),
        Some("sync") if args.len() > 1 => quit(pilot::sync::run(&args[1..])),
        Some("paramhelp") if args.len() > 1 => quit(pilot::paramhelp::run(&args[1..])),
        Some("dualdeploy") if args.len() > 1 => quit(pilot::dualdeploy::run(&args[1..])),
        Some("standard") if args.len() > 1 => quit(pilot::standard::run(&args[1..])),
        Some("loops") if args.len() > 1 => quit(pilot::loops::run(&args[1..])),
        Some("cpcg") if args.len() > 1 => quit(pilot::cpcg::run(&args[1..])),
        Some("optimise") if args.len() > 1 => quit(pilot::optimise::run(&args[1..])),
        Some("failsafes") if args.len() > 1 => quit(pilot::review::failsafes(&args[1..])),
        Some("modes") if args.len() > 1 => quit(pilot::review::modes(&args[1..])),
        Some("logset") if args.len() > 1 => quit(pilot::review::logset(&args[1..])),
        Some("linear") if args.len() > 1 => quit(pilot::linear::run(&args[1..])),
        Some("overpeople") if args.len() > 1 => quit(pilot::rules::over(&args[1..])),
        Some("part107") if args.len() > 1 => quit(pilot::rules::part107(&args[1..])),
        Some("geotag") if args.len() > 1 => quit(pilot::geotag::run(&args[1..])),
        Some("methods") if args.len() > 1 => quit(pilot::methods::run(&args[1..])),
        Some("campaign") if args.len() > 1 => quit(pilot::campaign::run(&args[1..])),
        Some("debrief") if args.len() > 1 => quit(pilot::card::debrief(&args[1..])),
        Some("card") if args.len() > 1 => quit(pilot::card::run(&args[1..])),
        Some("failsafeplan") if args.len() > 1 => quit(pilot::failplan::run(&args[1..])),
        Some("testplan") if args.len() > 1 => quit(pilot::testplan::run(&args[1..])),
        Some("airfoil") if args.len() > 1 => quit(pilot::airfoil::run(&args[1..])),
        Some("descent") if args.len() > 1 => quit(pilot::descent::run(&args[1..])),
        Some("monthly") if args.len() > 1 => quit(pilot::monthly::run(&args[1..])),
        Some("case") if args.len() > 1 => quit(pilot::case::run(&args[1..])),
        Some("link") if args.len() > 1 => quit(pilot::radiolink::run(&args[1..])),
        Some("readiness") if args.len() > 1 => quit(pilot::readiness::run(&args[1..])),
        Some("hazardplan") if args.len() > 1 => quit(pilot::hazardplan::run(&args[1..])),
        Some("rocketcode") if args.len() > 1 => quit(pilot::rocketcode::run(&args[1..])),
        Some("feasibility") if args.len() > 1 => quit(pilot::feasibility::run(&args[1..])),
        Some("loads") if args.len() > 1 => quit(pilot::loadcases::run(&args[1..])),
        Some("stages") if args.len() > 1 => quit(pilot::stages::run(&args[1..])),
        Some("rasaero") if args.len() > 1 => quit(pilot::rasaero::run(&args[1..])),
        Some("estimator") if args.len() > 1 => quit(pilot::estimator::run(&args[1..])),
        Some("logbook") if args.len() > 1 => quit(pilot::logbook::run(&args[1..])),
        Some("bulletin") if args.len() > 1 => quit(pilot::bulletin::run(&args[1..])),
        Some("diagnose") if args.len() > 1 => quit(pilot::diagnose::run(&args[1..])),
        Some("share") if args.len() > 1 => quit(pilot::share::run(&args[1..])),
        Some("live") if args.len() > 1 => quit(pilot::live::run(&args[1..])),
        Some("review") if args.len() > 1 => quit(pilot::marks::run(&args[1..])),
        Some("note") if args.len() > 1 => quit(pilot::notes::run(&args[1..])),
        Some("replay") if args.len() > 1 => quit(pilot::replay::run(&args[1..])),
        Some("-h") | Some("--help") => println!("{USAGE}"),
        None => println!("{USAGE}"),
        // A wrong word, or one without its file. Nothing was done, and a script has to see that.
        // The first command to try is named with its folder, because the page of the app begins there.
        Some(c) => {
            match help_of(c) {
                Some(text) => eprintln!("pilot {c}: a file or an option is missing.\n\n{text}\n\nEvery command: pilot --help. All flights of a folder: pilot flights FOLDER"),
                None => eprintln!("There is no command \"{c}\".\nusage: pilot COMMAND ...\nEvery command: pilot --help. All flights of a folder: pilot flights FOLDER"),
            }
            std::process::exit(2);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_compare_args() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let (a, b, t, o) = parse_args(&s(&["a.csv", "--limit", "alt_m:0:120", "b.csv", "--time", "t", "--tol", "0.5"])).unwrap();
        assert_eq!((a.as_str(), b.as_str(), t.as_deref()), ("a.csv", "b.csv", Some("t")));
        assert_eq!(o.tolerance, 0.5);
        assert_eq!(o.limits[0].max, Some(120.0));
        assert!(parse_args(&s(&["a.csv"])).is_err());
        assert!(parse_args(&s(&["a", "b", "--bogus"])).is_err());
        assert!(parse_args(&s(&["a", "b", "--tol"])).is_err());
    }
}
