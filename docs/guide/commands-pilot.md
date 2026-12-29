# Pilot: every command

The command line of Pilot, as the program itself lists it. Type `pilot help` to print it. Every command answers `--help` with what it takes and one example, such as `pilot mission --help`. Nothing is read or written then.

In a plain folder on Windows it is `Pilot\cli\pilot.exe`; after an installer it is `%LOCALAPPDATA%\Programs\Quarter\Pilot\cli\pilot.exe`. On a Mac it is `Pilot.app/Contents/MacOS/cli/pilot`, and on Linux `Pilot/cli/pilot`. Nothing is added to your PATH: name the whole path.

Exit codes: 0 passed or the same, 1 different or failed, 2 refused or could not run, 3 a limit failed, 5 something was not checked. Where a line in the list gives others, that line counts.

A value and its unit can be one word or two: `--reserve 20%`, `--reserve 20 %` and `--reserve "20 %"` are the same. A value of more words, such as `"30 s to 90 s"`, needs the quotes.

## New on 24 December 2026

These have not been through a full test run yet. Check their answers by hand, and [report what is wrong](report.md).

`airfoil`, `bulletin`, `campaign`, `card`, `case`, `cpcg`, `datacheck`, `debrief`, `descent`, `diagnose`, `dualdeploy`, `estimator`, `failsafeplan`, `failsafes`, `feasibility`, `geotag`, `hazardplan`, `identify`, `limits`, `linear`, `link`, `live`, `loads`, `logbook`, `logset`, `loops`, `methods`, `model`, `monthly`, `notch`, `obj`, `optimise`, `overpeople`, `paramhelp`, `part107`, `rasaero`, `readiness`, `replay`, `require`, `review`, `rocketcode`, `share`, `stages`, `standard`, `sync`, `testplan`

## The list

```text
pilot plane FILE.plane [--json]
  calculates an aircraft: CG, stall speed, range, climb rate and stability; exit 0 no stop, 1 a check says stop, 2 could not start
pilot plane --new FILE.plane
  writes an example aircraft
pilot step LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  step response of control loops in a log (CSV, ULog, ArduPilot, ROS): rise time, overshoot, settling time and final error against the limits of step.txt beside it (or LOG.step.txt)
pilot vibe LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  vibration (RMS and peak per axis) of the accelerometers in vibe.txt beside a log (or LOG.vibe.txt), against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot gps LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  GPS quality (satellites, fix type, HDOP, accuracy, longest gap) of the receivers in gps.txt beside a log (or LOG.gps.txt), against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot sensors LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  sensor health (compass change at full throttle, clipping events, innovation ratios) against the limits of sensors.txt beside a log (or LOG.sensors.txt); exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot track LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  attitude tracking (worst error, RMS error, time beyond a band) of the axes in track.txt beside a log (or LOG.track.txt), angle against setpoint, held against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot config LOG [--baseline FILE.params] [--keep VEHICLE.toml] [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME]
  settings of a log held against a baseline parameter file: those new, gone and changed, and PASS or FAIL for each setting named in config.txt beside the log (or LOG.config.txt) that must not change; --keep adds a line with the firmware and the changed values to a vehicle book; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot rate LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  rate tracking (worst error, RMS error, time beyond a band, in deg/s) of the axes in rate.txt beside a log (or LOG.rate.txt), gyro rate against its setpoint, held against the limits written there; exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot ending LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  how the flight ended and whether the file is whole (height above takeoff at the end, longest gap, damaged bytes, dropped messages) against the limits in ending.txt beside a log (or LOG.ending.txt); exit 0 all PASS, 3 a check FAILS, 5 something not checked, 2 could not start
pilot failsafe LOG [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME] [--time COLUMN]
  failsafe response: for each rule in failsafe.txt beside a log (or LOG.failsafe.txt), the mode the vehicle must be in within N s of a trigger (radio lost, battery warning); prints the mode timeline; exit 0 all PASS, 3 a rule FAILS, 5 something not checked, 2 could not start
pilot balance FILE.plane [--json] [--to PAGE.html|TABLE.xlsx]... [--company NAME]
  weight and balance of every load case in balance.txt beside the aircraft (or FILE.balance.txt): mass, CG, and margins to the limits. A wing, body or item with no mass is not checked; when a wing is weighed as part of an item, write the line In the items: Wing
  exit 0 all PASS, 2 could not start, 3 a case FAILS, 5 something not checked
pilot rocket FILE.ork [--config ID] [--json | --csv] [--rod METRES] [--wind M/S] [--angle DEGREES [--direction into|with]]
pilot rocket FILE.ork --motors FOLDER --height METRES [--max-class LETTER] [--rod METRES] [--wind M/S] [--angle DEGREES] [--json]
  flies every motor of every .eng file in FOLDER in the rocket and lists the ones that reach the height, with rod exit speed and best delay; every other motor is named with why it was left out (diameter or length that does not fit, a class above --max-class, too low, a check that says stop, a curve that may be cut); exit 0 some reach it and all were judged, 1 none does, 2 could not start, 5 a motor could not be judged
  simulates a rocket with the motor of its default configuration, and names it and the others; --config takes another one by its id or name (rod 1 m, wind 2 m/s and straight up unless --rod, --wind and --angle say otherwise; --angle is the lean of the rod from straight up, 0 to 45, into the wind unless --direction with); says the rod exit speed and the thrust-to-weight ratio against the usual 13 m/s and 5; --csv writes the flight as a table; exit 0 no stop, 1 a check says stop, 2 could not start
pilot rocket A.ork --against B.ork
  what changed between two versions of a rocket (parts, motor) and what it does to the flight; exit 0 no difference found, 1 different, 2 could not start
pilot motor FILE.eng
  reads the thrust curves of a RASP .eng file: burn time, total impulse and class, average and peak thrust; exit 0, 5 a curve that may be cut is not vouched for, 2 could not start
pilot params LOG [--json]
  the settings that were changed while the log ran, with both values and the time; exit 0, 5 not checked (no settings in the log, a telemetry log, or the end of the file was not read), 2 could not start
pilot params A B [--json]
  two files of settings (.param, .params) or logs side by side; exit 0 the same, 1 different, 5 not compared, 2 could not start
pilot params SRC --write OUT.param|OUT.params [--values start|end]
  writes the settings of a log or file for ArduPilot and Mission Planner (.param) or QGroundControl (.params); never over a file that is there, and no digit is lost. QGroundControl ignores a setting of a different type, so a .params file needs a source that says the types: a PX4 log or a .params file. A telemetry log (.tlog) is refused: it has only the settings that were sent over the link. --values chooses between the start and the end of a log; without it a log in which a setting changed is refused
pilot flight LOG [--json]
  LOG: PX4 (.ulg), ArduPilot (.bin) or ROS (.mcap, .bag, .db3) log, or a table
  lists flight data, problems and warnings; exit 0 read, 1 a problem in the flight, 2 could not start
pilot launch LOG [--against ROCKET.ork [--config ID] | OTHER LOG [--within "Apogee: 10 %"]...] [--json]
  LOG: altimeter table (AltOS, Blue Raven, Eggtimer, StratoLogger), or a table of time and altitude
  launch, burnout, apogee, parachutes and landing, compared with a simulation or a different flight; exit 0 read, 1 a problem, 2 could not start
  --within: how far the flight may be from the prediction, in percent of it, for one number or ("10 %") for all; then also exit 3 one is outside, 5 one is Not checked
  do not use this for safety decisions
pilot report LOG OUT.html|OUT.md [BEFORE]
  writes a flight report, compared with the flight before
pilot flights FOLDER [--limits FILE] [--to PAGE.html|TABLE.xlsx|TABLE.csv]... [--company NAME] [--json] [--since FLIGHT] [--keep FILE] [--kept FILE]
  check every log in a folder against limits, one per line: Altitude max <= 120 m, Roll -30..30 deg. Default: FOLDER/limits.txt
  a line can join conditions with and, or, while and brackets, and have a formula in place of a signal: Never: Battery current > 40 A while Cell voltage < 3.5 V for 2 s
  a line about a trend takes one number of each flight, in their order of time: Trend: Vibration mean in Mission rises <= 0.5 m/s² per flight, or Trend: Vibration max <= 30 m/s² for 5 more flights with 10 % to spare
  --since FLIGHT: instead of the list, the last good flight before FLIGHT and what is different (same exit codes)
  --keep FILE: keep the result, with the hash of every log. --kept FILE: which checks of a kept result no longer count, because a
  log, a limit or the version of Pilot is another one now (3 a limit fails now, 5 the kept result is not the whole answer any more)
  exit 0 all passed, 2 could not start, 3 a limit failed, 5 something not checked or no limit to check
pilot limits LOG_OR_FOLDER [--list] [--take 1,3] [--to limits.txt] [--json]
  a first limits.txt from the vehicle's own settings in the log, each limit under the setting that it came from; a person has to read it; --list shows them with numbers and writes nothing, --take keeps only those with these numbers; exit 0 written or printed, 5 Not checked: no limit could be filled or a log was not read, 2 bad input or the file is there already
pilot book FOLDER
  lists every flight in a folder, the flight hours, and the hours of the parts in its vehicle.toml, each against its limit; hours that may be too low (a log that is cut, a flight that could not be read or has no time, a book that begins after the part) are said, as at least so many hours; exit 0 no part is at its limit, 3 a part is at its limit, 5 a part with a limit may be at it and the hours do not say, a part has its interval only in its name, or a part of the folder was not searched, 2 a folder or a vehicle.toml that cannot be read
pilot margins SWEEP.csv [--open-loop] [--gm-min DB] [--pm-min DEG] [--max-step DECADES] [--json]
  gain and phase margin of a measured OPEN loop (CSV: frequency, gain dB, phase deg); the file or --open-loop must say it is the open loop; crossings are interpolated in log frequency, the worst counts and all are named; no crossing, a coarse step, a hole or a cut file is Not checked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot parachute --mass M --cd CD (--altitude H | --density RHO) [--rate V] [--energy E] [--diameter D] [--json]
  sizes a round canopy for a descent rate and/or a landing energy (diameter that holds both), or with --diameter checks that canopy against each limit; steady descent in the standard atmosphere or the density you state, Cd stated and never assumed; exit 0 sized or PASS, 3 FAIL, 2 bad input
pilot wind --wind-from 090T --wind-speed 20 kt --tas 100 kt --course 360T [--variation 10E] [--json]
pilot wind --tas 100 kt --heading 011.5T --track 360T --gs 97.98 kt [--variation 10E] [--json]
  the wind triangle. Forward: heading to fly and ground speed for a course. Back: the wind from a heading, a track and the ground speed. The wind direction is where it blows FROM; every direction says T (true) or M (magnetic); a wind that cannot be held is said; exit 0 answered, 3 cannot be held, 2 bad input
pilot airspeed LEGS.csv --unit kt --tracks true|magnetic --indicated 100 kt [--altitude 3000 ft --temperature 12 C | --density 1.1 kg/m3] [--json]
  true airspeed and wind from three or more GPS legs (ground speed, track) flown at one constant indicated speed: a circle through the ground vectors, with the residual when there are more than three legs; legs within 90 degrees of each other are refused; exit 0 answered, 5 Not checked, 2 bad input
pilot kml LOG OUT.kml [--name NAME] [--altitude absolute|relative|none] [--overwrite] [--json]
  writes the track of a flight log (PX4 .ulg, .tlog, ArduPilot .bin, or a table with lat and lon) as KML: longitude first, altitude mode stated, points with no fix or no position not used and counted, a cut log marked in the file; never over a file that is there without --overwrite; exit 0 written, 5 written with something not checked, 2 nothing written
pilot weather LIMITS.txt [--values FILE] [--wind 12 kt] [--gust 18 kt] [--ceiling 1500 ft] [--visibility 5 sm] [--wind-direction 270] [--runway 31] [--time 2026-12-22T09:00Z] [--now TIME] [--json]
  weather values (typed, or a file of Name: value lines, each with its unit) against the limits of LIMITS.txt (Wind, Gust, Ceiling, Visibility, Crosswind, Age); crosswind only with the runway and the wind direction; a value not given is Not checked, never 0; the observation time is shown; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot robot POINTS.csv --unit mm [--ap-max 0.5 mm] [--rp-max 0.1 mm] [--min-repeats 30] [--json]
  position accuracy AP and repeatability RP of a robot from measured points, as I recall ISO 9283 (the standard was not opened): AP the distance from the command to the mean, RP the mean distance from the mean + 3 standard deviations (n - 1); a pose is judged from at least 30 repeats (my choice), with fewer nothing passes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot joints LOG --joint NAME [--pos SIGNAL [--pos-unit rad] [--pos-min 1 rad] [--pos-max 2 rad]] [--speed SIGNAL [--speed-unit rad/s] [--speed-max 3 rad/s]] [--torque SIGNAL [--torque-unit Nm] [--torque-max 40 Nm]] [--joint NAME2 ...] [--allow 20 ms] [--time COLUMN] [--json]
  how close each joint came to its limits in the log, how often it went beyond and for how long. Each limit is typed with its unit; a signal's unit is in its heading, in the log or on the command line, never guessed. Speed and torque are judged by size. Exactly at a limit passes; with --allow, a run beyond a limit that is not longer passes. A gap, fewer than 3 samples or a log that may be cut makes a PASS Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot arm LOG --joint NAME --command SIGNAL --answer SIGNAL [--unit rad] [--joint NAME2 ...] [--worst-max 0.05 rad] [--rms-max 0.02 rad] [--settled-from 2 s --settled-max 0.001 rad] [--delay-max 40 ms] [--delay-search 0.5 s] [--from 1 s] [--to 20 s] [--time COLUMN] [--json]
  tracking error of the joints of an arm: answer minus command at each answer sample, worst and RMS, the settled part from a time you type, and the delay between command and answer worked out and told apart from the error (the limits are held against the error as it is; the report says what is left of it once the delay is taken out). Units from the headings, the log or --unit, never guessed. At least one limit.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot path LOG --x SIGNAL --y SIGNAL [--unit m] --path PLAN.csv [--path-unit m] --end-max 0.2 m [--cross-max 0.1 m] [--rms-max 0.05 m] [--time COLUMN] [--json]
  cross-track error (worst and RMS, distance to the nearest point of the planned polyline) and end-point error (last logged point to the last corner) of a mobile robot, in the flat frame of the plan. PLAN.csv: a heading with x and y (units in the heading or --path-unit) and one row per corner. A log that does not reach the end of the plan, or does not begin at its start, is told, and then nothing PASSES.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot loop LOG --period 10 ms --deadline 12 ms [--jitter-max 1 ms] [--missed-max 0] [--jump 1 s] [--stamps COLUMN [--stamps-unit ms]] [--signal NAME] [--time COLUMN] [--json]
  control loop timing from the time stamps of a log: jitter (how far the intervals are from the period) and missed deadlines (intervals longer than the deadline). THIS IS THE LOGGED RATE, not a measurement of when the loop ran. A table (CSV) is read strictly; --stamps names its time column and the unit is in the heading or --stamps-unit. A ULog, bag or other binary log needs --signal NAME. A log that was thinned out, or whose clock jumps (back, repeated or by --jump), is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot stop LOG --speed SIGNAL [--speed-unit m/s] (--stop-signal SIGNAL --stop-above 0.5 | --stop-at 12.4 s) --standstill 0.01 m/s --at-speed 1.5 m/s [--hold 0.2 s] [--max-distance 0.8 m] [--max-time 1.2 s] [--time COLUMN] [--json]
  stopping distance and time from the stop command until standstill, held against the requirement you type. THIS IS A CHECK OF ONE LOG, NOT A SAFETY CERTIFICATE. The requirement holds from a speed (--at-speed): a log that started slower cannot PASS. A log that ends before standstill, a stop command that never comes or is on at the start, a gap or a cut log is Not checked. At least one of --max-distance and --max-time.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot thrust STAND.csv --x COLUMN --y COLUMN --tolerance 0.5 N [--model parabola|line|power] [--x-unit %] [--y-unit N] [--at 60 %]... [--json]
  fits a curve y(x) to a stand test (thrust against throttle, speed or current): the numbers with their 95 % intervals, the residual of every point, and the range where the curve holds (the points within --tolerance); --at X gives y only inside that range. Units in the headings or on the command line, never guessed. --tolerance is a y of the same unit or a percent of the largest y. Fewer than 6 points is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot battery MISSION.txt --capacity 5000 mAh --reserve 20 % [--voltage 22.2 V] [--json]
  MISSION.txt: lines `Phase: NAME | 30 s | 40 A` (a typed current or power) or `Phase: NAME | 12 min | log FILE | COLUMN [| 60 s to 400 s]` (the mean of a column of your own log over a span). The mission fits when the charge or energy of the phases is at most the capacity less the reserve you type (a percent or an amount). --voltage is needed to change between current and power, one nominal voltage. No correction for discharge rate, cold or age is made.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot noise LOG --signal NAME [--unit deg/s] --motion-max 0.5 deg/s [--reference 0 deg/s] [--noise-max 0.1 deg/s] [--bias-max 0.2 deg/s] [--min-clusters 10] [--from 5 s] [--to 60 s] [--time COLUMN] [--json]
  noise (standard deviation) and bias (mean less the reference value) of a sensor from a log where it stood still, and its Allan deviation where the log is long enough. A log is still when no sample is farther from the median than --motion-max; a log that is not still is Not checked. The unit is in the heading, the log or --unit, and limits must be in it. Allan needs even samples and at least 4 points: otherwise Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot motor-current LOG --current NAME --continuous 20 A --i2t 400 A2s [--speed NAME --command NAME --stall-current 15 A --command-min 20 % --speed-low 500 rpm --stall-time 0.5 s] [--current-unit A] [--speed-unit rpm] [--command-unit %] [--time COLUMN] [--json]
  thermal: the part of the current above --continuous is added up as I squared t (A2s) and judged against --i2t; no cooling is counted, the sign of the current is ignored. stall (needs --speed and --command): current high while the speed is low against the command, for longer than --stall-time. A log without speed judges the thermal part only. Every limit is typed by you; units are in the headings or on the command line.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot bandwidth SWEEP.csv --command NAME --answer NAME --band 0.5 .. 20 Hz --reference 0 dB|lowest [--bandwidth-min 5 Hz] [--peak-max 3 dB] [--rejection "-20 dB at 1 Hz"]... [--segment 1024] [--min-coherence 0.8] [--time COLUMN] [--json]
pilot bandwidth TABLE.csv --table --reference 0 dB|lowest [limits as above]
  closed-loop bandwidth (-3 dB), peak and disturbance rejection |1 - T| of a loop that is closed against its command. From a logged sweep (command and answer in one kind of unit; averaged spectra; bins of low coherence are never used for a PASS) or from a typed table with frequency, gain (dB or ratio) and phase (deg or rad) in its heading. The reference is typed. Nothing is extrapolated; a bandwidth, peak or frequency that the data cannot show is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot hover TABLE.csv --mass 1.2 kg --rotors 4 --capacity 5000 mAh --reserve 20 % --other-load 5 W [--voltage 22.2 V] [--min-thrust-ratio 2] [--min-time 8 min] [--max-throttle 70 %] [--json]
  motor and propeller of a multirotor in hover: TABLE.csv is the stand test of one motor with its propeller (a heading with units: thrust, power or current, and throttle if you want --max-throttle). The hover point is found by interpolation inside the table only; the thrust margin is the largest thrust of all rotors over the weight; the hover time is the battery less the reserve you type over the draw at the hover point and --other-load. Still air, the voltage of the stand test, no ground effect. At least one limit is needed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot mission check FILE [--alt-frame relative|amsl|terrain --alt-min 10 m --alt-max 120 m] [--leg-min 1 m] [--leg-max 500 m] [--fence "LAT,LON LAT,LON LAT,LON ..."] [--json]
  check: takeoff and landing, jumps that lead nowhere or never end, altitude frames, and the limits and fence that you type. The items inside a survey or a corridor are read too. An altitude above sea level is held to a limit above the home, and the other way round, when the mission states the height of its home.
pilot mission convert IN OUT [--json]
  OUT ends in .plan, .waypoints, .wpl or .txt; nothing is written over a file that is there. The mission is written again in the other format, or the same, and read back to see that no item was lost.
pilot mission compare A B [--json]
  compare: item by item, for a QGroundControl .plan (JSON) or a QGC WPL 110 waypoint file. Unknown commands are kept and said. Coordinates of the examples are made up.
pilot mission fly FILE --speed 10 m/s --climb 3 m/s --sink 1.5 m/s [--wind "5 m/s from 270"] [--return-height 40 m] [--max-time 15 min] [--max-distance 500 m] [--max-height 120 m] [--battery 90 Wh --power 250 W --reserve 20 %] [--out SIM.csv] [--json]
  fly: the mission in a simulation before the flight, against the wind: time, distance, height, geofence and battery. Not the software of the autopilot.
pilot mission fence IN OUT.plan --polygon "LAT,LON LAT,LON LAT,LON" [--keep-out "..."] [--rally "LAT,LON 30 m"] [--json]
  fence: checks the mission against your geofence and rally points and writes them into a new .plan.
  exit 0 PASS (or the same), 1 different, 3 FAIL, 5 Not checked, 2 bad input
pilot buildup STEPS.txt [--json]
  STEPS.txt: `Quantity: NAME | limit <= 30 m/s2`, then `Step: 1 | at 20 m/s | measured 8 m/s2` (no `measured`: not flown yet; a step may carry its own `limit <= X u`), and the last line `End: N` (the number of steps; a file that lacks it may be cut and is refused). Says whether each step flown holds, with its margin and trend, and whether it is clear to go to the next step: only when all before were flown, in order, and hold. The estimate to the next step is an estimate only: a trend that would pass the limit at the next step stops it, and no trend ever makes a step clear.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot testpoints PLAN.txt --record RECORD.txt [--json]
  PLAN.txt: `Tolerance: speed 2 m/s | altitude 30 m | weight 20 kg | cg 0.01 m`, then `Point: A | speed 20 m/s | altitude 500 m | weight 1200 kg | cg 0.25 m` for each planned point, and `End: N`. RECORD.txt: `Flown: f1 | speed 20.5 m/s | altitude 510 m | weight 1195 kg | cg 0.25 m` (typed) or `Flight: f2 | log flight2.csv | speed IAS | altitude alt | weight 1190 kg | cg 0.248 m | hold 10 s` (the speed and altitude from the log, held for the time you type), and `End: N`. A point is flown when every axis is within its tolerance. A point that no record flew is FAIL and the nearest one is named; a log with a gap or a cut makes a missing point Not checked.
  exit 0 every point flown, 3 a point is missing, 5 not checked, 2 bad input
pilot calibrations CAL.txt (--date 2026-12-22 | --log FLIGHT.ulg | --today) [--need NAME]... [--json]
  CAL.txt: `Instrument: NAME | serial S | last 2026-03-01 | next 2027-03-01` for each calibration, and the last line `End: N` (the number of records; a file that lacks it may be cut and is refused). Each instrument is compared with the day: PASS up to and on the day it is due, FAIL after it, Not checked with no record for that day. The day is typed (--date), the day a flight log began by its GPS (--log), or the clock of this computer when you write --today (and the output says so). --need NAME: an instrument that must be listed.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot sources keep SRC KEEP [--skip NAME]... [--json]
  reads every file under the folder SRC, writes KEEP/manifest.txt with the SHA-256 and size of each, and a copy of each under KEEP/copy/ (read back and hashed again). KEEP must not be there yet. Links are refused; --skip NAME skips files and folders of that name.
pilot sources check KEEP SRC [--json]
  holds the files of SRC against KEEP/manifest.txt: which file changed (both hashes), is missing or is new, and whether the kept copy still matches. The manifest ends with a line `End: N` that counts the files; one that lacks it may be cut and is refused.
  exit 0 nothing differs, 1 something differs, 5 a file could not be read, 2 bad input
pilot flutter --shear-modulus 2.6 GPa --root-chord 150 mm --tip-chord 75 mm --span 100 mm --thickness 3 mm --factor 1.5 (--max-speed 250 m/s [--at-altitude 1500 m] | --sim FLIGHT.csv --speed COLUMN --altitude COLUMN [--launch-altitude 300 m]) [--load 5 kPa --allowable 20 MPa] [--json]
  flutter speed of a trapezoidal rocket fin by the formula that rocketry takes from NACA TN 4197, as I recall it (the report was not opened), in the standard atmosphere, against the highest speed times your factor; and, with --allowable, the root bending stress under a uniform pressure. Outside the limits of the formula (printed) the flutter check is Not checked.
  exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot drag LOG --mass KG --area M2 --density KGM3 --alt NAME --tas NAME --speed-band BAND --glide FROM:TO... (--throttle NAME --off-below N | --no-motor) [--fit-cl-range N] [--json]
  CL and CD from steady power-off glides, and CD = CD0 + k CL^2 from three or more
pilot repairs LIST.txt --today DAY [--vehicle NAME] [--json]
  crashes, broken parts, repairs and the check after them; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot flightconfig record LOG --out RECORD.json ... | pilot flightconfig compare A.json B.json
  firmware, settings, payload and propeller of each flight
pilot archive add REPORT --folder FOLDER ... | pilot archive list FOLDER
  reports kept for later, each with its SHA-256
pilot squawks LIST.txt --today DAY [--vehicle NAME] [--json]
  the squawk and discrepancy list: what is open, and which vehicle is grounded
pilot packs PACKS.txt [--json]
  battery pack records: cycles, temperatures, capacity and retirement against your limits
pilot hazards HAZARDS.txt [--json]
  hazard analysis: score before and after each control, and who accepted the risk that is left
pilot permits RECORD.txt --date DAY --place LAT,LON --height 100 m --need airspace|range|site|other [--json]
pilot briefing BRIEFING.txt [--sheet OUT.txt] [--json]
pilot accident FACTS.txt --today DAY [--sent DAY] [--out REPORT.txt] [--json]
  whether 14 CFR 107.9 asks for a report, by which day, and the report
pilot gains keep LOG RECORD.txt --why TEXT --date DAY --vehicle NAME --name NAME... [--json] | pilot gains check RECORD.txt LOG [--json]
pilot restore LOG --to OUT.param|OUT.params [--json] | pilot restore BEFORE AFTER --to OUT [--json]
pilot derive LOG --let "NAME = FORMULA"... [--script FILE] [--out FILE.csv] [--json]
  signals of your own, worked out from those of a log
pilot find FOLDER --where "FORMULA > FORMULA" [--for 2 s] [--json]
  every flight of a folder in which something happened
pilot mavlink FILE.tlog [--definition FILE.xml] [--id N] [--json]
  the raw MAVLink messages of a telemetry log, with names, fields and units for every message of your definition file
pilot inputs doublet|sweep ... --out FILE.csv
  the input signal of a system identification test
pilot inertia bifilar|pendulum|ballast ... [--json]
  moments of inertia from a swing test, and ballast cases
pilot survey grid|corridor|structure ... --out FILE.waypoints
  scan patterns as a waypoint file
pilot simcheck SIM REAL --signal "NAME:0.5 m"... (--align start | --offset "1 s") [--json]
  a simulated run against the real one
pilot gonogo POLL.txt --weather LIMITS.txt --values VALUES.txt --now TIME --max-poll-age "30 min" [--out PAGE.txt] [--json]
  the poll of the stations and the weather, and the page to sign
pilot site ASSESSMENT.txt --date DAY --place LAT,LON --max-age-days 30 [--json]
  the assessment of airspace, people and ground hazards
pilot motorclass FILE.eng --liftoff-mass 900 g [--motor NAME]... [--max-propellant 125 g] [--max-mass 1500 g] [--max-impulse 160 Ns] [--json]
pilot landing --touchdown LAT,LON --heading 270 --height 40 m --slope 6 deg --radius 75 m --turn left|right --min-radius 60 m --max-slope 8 deg --out FILE.waypoints [--json]
pilot urdf MODEL.urdf PARTS.txt [--tolerance 5 %] [--json]
pilot obj FILE.ork --out FOLDER [--json]
  each solid part of a rocket design as an OBJ file in millimeters, for 3D printing; FOLDER must not be there yet
pilot datacheck LOG --signal NAME [--min X] [--max X] [--max-gap 1 s] [--max-flat 5 s] [--signal NAME2 ...] [--json]
  whether the data of a sensor can be used: inside your range, no silence, not stuck; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot notch LOG --signal NAME --low 40 Hz --high 200 Hz [--loop 15 Hz] [--from 10 s] [--to 60 s] [--json]
  center, width and Q of a notch filter for the strongest vibration in the band, and the phase that it takes from your loop; exit 0 found, 5 no clear answer, 2 bad input
pilot require REQS.txt FILE.plane [FILE2.plane ...] [--json]
  aircraft designs compared with your requirements, side by side; exit 0 all met, 3 one is not, 5 Not checked, 2 bad input
pilot model --num "1" --den "1 3 2 0" [--gain K] [--pm-min 45 deg] [--gm-min 6 dB] [--locus "1 2 6"] [--page PAGE.html] [--json]
  stability, Bode margins and root locus of a loop from its transfer function; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot identify LOG --input NAME --output NAME --fit-min 80 % [--order 1|2] [--delay-max 0.5 s] [--from 2 s] [--to 20 s] [--json] | pilot identify LOG --states "p, r" --inputs "aileron, rudder" --fit-min 80 % [--check-from 30 s] [--json]
  a model (gain, time constant or natural frequency and damping, dead time) from a logged input and output, or the A and B of an aircraft with several states and inputs; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot sync LOG --mark "0:12.5 = 34.2 s" [--mark ...] [--at 1:30] [--signal NAME ... --video-length 2:00 --out VIDEO.srt] [--json]
  ties a video or recorder to the log clock and writes subtitles with log values; exit 0 done, 5 in doubt, 2 bad input
pilot paramhelp --meta FILE [SRC] [--name NAME ...] [--json]
  what a setting is and its documented range, from apm.pdef.xml or parameters.json that you bring; exit 0 PASS, 3 outside, 5 Not checked, 2 bad input
pilot dualdeploy --mass 3 kg --apogee 1000 m --main-at 150 m --ground 0 m --drogue "0.5 m | 1.5" --main "2 m | 2" --max-at-main 25 m/s --max-landing 6 m/s --bay "NAME | 98 mm | 300 mm | 3 x 150 N | 40 N" --factor 1.5 [--json]
  the way down under drogue and main, and the black powder of each ejection charge; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot standard POINTS.txt --mass 2.2 kg --altitude 0 m [--json]
  level, climb, take-off and landing test points at one mass and one standard altitude, each with its uncertainty; exit 0 reduced, 5 Not checked, 2 bad input
pilot loops DESIGN.txt --pm-min 45 deg [--json]
  the gains of roll, course, pitch, altitude and speed loops by successive loop closure, each whole loop checked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot cpcg FILE.ork [--config ID] [--set "PART | FIELD | VALUE"]... [--min-stability 1] [--max-stability 2.5] [--json]
  center of gravity and center of pressure of a rocket, what each part does to them, and both before and after a change; exit 0 shown, 3 outside your limits, 5 Not checked, 2 bad input
pilot optimise FILE.ork --for altitude|speed --vary "PART | FIELD | FROM | TO" [--vary ...] --min-stability 1 --min-rod-speed 13 m/s --max-landing 6 m/s [--config ID] [--out NEW.ork] [--json]
  one or two numbers of a rocket chosen for the most altitude or speed inside your limits; exit 0 found, 3 none keeps the limits, 5 Not checked, 2 bad input
pilot failsafes SRC --meta FILE [--want LIST.txt] [--json]
  every failsafe setting in words, compared with what you want; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot modes SRC --meta FILE [--want LIST.txt] [--json]
  the flight mode of each position of the mode switch, and what every other switch does, in words, compared with what you want; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot logset SRC --meta FILE --want LIST.txt [--out CHANGES.param] [--json]
  whether the logging settings record what you need, and the file that sets them; exit 0 as wanted, 3 not yet, 5 Not checked, 2 bad input
pilot linear FILE.plane [--speed 18 m/s] [--out MODEL.json|MODEL.m] [--json]
  trim in level flight and the linear model of small motions about it (A and B matrices); exit 0 trimmed, 3 no trim, 5 Not checked, 2 bad input
pilot overpeople AIRCRAFT.txt [--json]
  whether an aircraft and its flight meet a category of 14 CFR part 107 for flight over people; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot part107 MISSION.txt --date 2026-12-24 [--json]
  what 14 CFR part 107 asks of a mission: each rule met, or the waiver or permission it needs; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot geotag LOG PHOTOS --mark "IMG_0001.jpg = 34.2 s" --out FOLDER [--json]
  copies of the photos of a folder with the position of the aircraft in them; exit 0 every photo has one, 5 some have none, 2 bad input
pilot campaign PLAN.txt --today 2026-12-24 [--out REPORT.html] [--json]
  a test campaign: criteria, tests in their order, flights, results with uncertainty, and the report; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot methods PLAN.txt --today 2026-12-24 [--out METHODS.html] [--json]
  the design criteria held to the needs they come from, and the test method of each: setup, instruments that are good enough, steps, when to stop; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot debrief CARD.txt DEBRIEF.txt [--out NEXT.txt] [--json]
  what was seen in a flight against its test card, and the next card with the changes in it; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot card CARD.txt [--out PAGE.txt] [--json]
  a test card: purpose, limits, abort calls, roles, steps, data and what to do after the flight; exit 0 PASS, 3 a part is missing, 2 bad input
pilot failsafeplan PLAN.txt SRC --meta FILE [--out failsafe.txt] [--json]
  the plan of the failsafe tests compared with the settings of the vehicle, and the rules for the check of the log; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot testplan performance|stability FILE.plane ... --highest-speed 25 m/s --stall-margin 1.3 ... [--out PAGE.txt] [--json]
  the test points for climb, level speed, endurance, range and take-off, or the maneuvers for static, dynamic and lateral stability, each with what the design is calculated to do; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot airfoil NAME NAME2 ... --re 200000 --cl 0.6 [--clmax-min 1.2] [--ld-min 50] [--thickness-min 10 %] [--cm-min -0.08] [--polars OUT.csv] [--json]
  airfoils side by side at the lift of a design, the ones that meet your needs ranked, and their polars; exit 0 one fits, 3 none does, 5 Not checked, 2 bad input
pilot descent LOG --mass 3 kg --max-landing 6 m/s [--main-above 120 m] [--max-at-main 25 m/s] [--canopy "2 m | 1.5" --within 20 %] [--json]
  the way down of a flown rocket: when the main opened, how fast it fell, the drag of the parachute and the size that is needed; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot monthly FOLDER NOTES.txt --month 2026-12 --today 2027-01-04 [--out REPORT.txt] [--json]
  the monthly report of the holder of an authorization, from the logs and your notes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot case CASE.txt --today 2026-12-24 [--out REPORT.txt [--interim]] [--json]
  a problem that was reported: evidence, events, causes and actions, and the anomaly report; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot link LOG --channel NAME ... --travel 600 --max-gap "0.5 s" --last-minutes 2 [--strength NAME --least 40] [--json]
  the control link confirmed from the log of a ground test: every stick, no silence, signal strength, no lost link; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot readiness REVIEW.txt --today 2026-12-24 [--out PACK.txt] [--json]
  the pack for a test, design, flight or launch readiness review: subjects, documents, results of Pilot, actions; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot hazardplan PLAN.txt [--out PAGE.txt] [--json]
  the plan of stall, dive, spin and flutter tests: steps, heights, calls to stop, recovery and a way out; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot rocketcode LAUNCH.txt [--json]
  a high power rocket launch compared with the safety code of the NAR (August 2012) or of Tripoli (1.04): thrust, angle, wind, distances, site; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot feasibility PLAN.txt [--json]
  whether a design meets its requirements, for the money and in the time that there is; exit 0 feasible, 3 not, 5 Not checked, 2 bad input
pilot loads FILE.plane LOADS.txt [--out TABLE.csv] [--json]
  the load cases of the flight envelope with gusts, the largest load on each part and its margin; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot stages FILE.ork --min-thrust 5 --min-stability 1 [--config ID] [--motors FILE.eng] [--rod 2 m] [--json]
  a rocket with stages or clusters: mass, stability and ignition of each combination, and how high it goes; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot rasaero FILE.ork --out FILE.CDX1 [--json]
  a rocket design written for RASAero II, in inches, and read back; exit 0 written, 5 written but not all of it exactly, 2 nothing written
pilot estimator LOG --compare "ESTIMATE | REFERENCE | rms 1 deg | max 3 deg" ... --ratio "NAME | 1" ... --jump "NAME | 0.5 m" ... [--from 10 s] [--to 200 s] [--json]
  the attitude and position filter against a reference, its innovation ratios and its jumps; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot logbook FOLDER --notes NOTES.txt --squawks LIST.txt --today 2026-12-24 [--out BOOK.txt] [--json]
  one book for one vehicle: flights with time, firmware and payload, hours, parts, work done and squawks; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot bulletin FILE.txt --out PAGE.html|PAGE.md [--json]
  a technical report or a service bulletin from a text file: headings, numbered tables and figures, revisions, approval, and numbers taken from your result files; exit 0 PASS, 3 FAIL, 5 written as a draft, 2 bad input
pilot diagnose PROBLEM.txt [--json]
  a performance problem from field logs: whether it is there, what else is different, which cause fits, and whether the repair worked; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot share REPORT [REPORT2 ...] --out PACK.zip --title TEXT [--hide TEXT]... [--json] | pilot share check PACK.zip [--json] | pilot share serve PACK.zip [--lan] [--port 8080]
  reports in one zip with a first page for any browser and the SHA-256 of each; serve shows a pack to the browsers of others in your network; nothing goes to a service; exit 0 PASS, 3 FAIL, 5 Not checked, 2 bad input
pilot live --rules RULES.txt [--port 14445] [--record FLIGHT.tlog] [--for 20 min] [--json]
  the telemetry that a ground station forwards to this computer, held against your rules while the flight goes on, and recorded; it only listens; exit 0 no call, 3 a rule was broken, 5 something never came, 2 bad input
pilot review FOLDER [--limits FILE] [--check 1,2 --accept REASON|--action REASON --by NAME | --check 1,2 --clear] [--json]
  a person's review of the checks of a folder that failed or were not checked: accepted with a reason, or needs action, with name and date, kept in review.txt beside the logs; --check 3.2 is only breach 2 of check 3; a check is not accepted as a whole while a breach of it is marked as needing action; a mark changes no result, and it does not count any more when the log, the limit or the result changes; exit codes as flights
pilot note LOG [--at 34.2 s --text TEXT] [--json]
  a note at a second of a log, kept in a text file beside it, and the list of them; the window shows them on the curves; exit 0 written or listed, 2 bad input
pilot replay LOG --out PAGE.html [--ground MAP.geojson] [--json] | pilot replay LOG --at 34.2 s [--json]
  a flight played again on a map to scale and in 3D, with its height and a slider for the time, in a page that needs no internet; exit 0 done, 5 a part has no valid position, height or speed, 2 bad input
pilot compare A B [--time COLUMN] [--tol X] [--limit signal:min:max]... [--json]
  A, B: flight test CSV (time column plus signals) or PX4 ULog (.ulg)
  compares the new flight B with the old flight A; exit 0 same, 1 different, 2 could not start, 3 a limit failed in B, 5 something not checked
```

Back to [Pilot: how to](pilot.md) and [getting started](start-pilot.md).
