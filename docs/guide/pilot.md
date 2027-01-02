# Pilot: how to

Pilot is the app for flight. It opens flight logs, lists problems and warnings, and compares two flights. It also designs and simulates aircraft and small rockets. It is one of six apps: Statics, Voltage, Pilot, Entropy, Kernel and Wave.

New here? [Getting started](start-pilot.md). Many more jobs are on the command line: [every command](commands-pilot.md). An answer looks wrong? [Report it](report.md).

## Ten minutes with no file of your own
The flights here are made up by Pilot. No log of a real flight is needed.

1. Open Pilot and click **Try an example**. A folder with three flights and their limits opens. The third one fails: it climbs to 24 m, over its limit of 20 m.
2. On the right, the first row is the failed flight. Click it to see the curve with the limit drawn in it.
3. Click **Open flight**, then **Replay in 3D** at the top. The page opens in your browser. The times out of limits are red on the track. Click a time to go there, drag the 3D view to turn it, and press **Play**.
4. Go back to Pilot and click the arrow at the top left to return to the folder.
5. Write a **Next step**, then **Save one page…** (`Ctrl+Shift+E`). That is the page to hand in.

## The job: find where a limit was crossed, and when
Pilot's one job: open a flight log, or a log saved as a table, and find where a limit was crossed, and when. You end with a saved report that names the moment, the signal and the limit.

1. Put the log in a folder of its own. A PX4 log (`.ulg`), an ArduPilot log (`.bin`) or a CSV table with a time column all work. A PLC log works when you save it as CSV with a time column. The units can stand in the names, `acc_z (g)`, or in a line of their own right under them, `s,g,g,g`.
2. On the first page click **Check folder of logs…** (`Ctrl+D`) and select the folder. To try it first, click **Try an example**: it opens a made-up test day with three logs and their limits.
3. Write the limits at the left, one per line, such as `Altitude max <= 120 m` or `Battery voltage >= 14 V`. Pilot suggests the names that the logs have. **Tab** takes one.
4. Read the list on the right. **Flights** has one row for each flight: PASS, FAIL or Not checked, and the worst of it in one line. **Checks** has one row for each check, with the time it was out of limits and when it was worst. The worst failure is first in both, and the headline names it.
5. Select a flight to see the curve of its worst moment, with the limit drawn in it. **Enter**, a double click or **Open flight** shows the whole flight there.
6. Write the **Next step** in its box if there is one, then **Save one page…** (`Ctrl+Shift+E`). It writes [the page to hand over](#the-one-page). **Full report…** (`Ctrl+E`) writes every check, and **Export to Excel…** writes a workbook. **Save** keeps the limits in `limits.txt` beside the logs.

To look at one log without limits, click **Open file…**. **Findings** on the right lists problems and warnings, and a click moves the curves to that moment. **Check folder of this log**, on the same page, opens the folder of the log so that you can write limits. Pilot then reads every log in that folder.

If a table has no Battery voltage or Battery current, the answer is Not checked and lists the columns of the table in V or in A. Write the name of the right column in the limit, such as `vbatLatest (V) min >= 14 V`. Pilot does not know what a column measures, so it does not choose one. For Cell voltage it lists none: a column with the voltage of the whole battery would pass a limit for one cell.

What you type as limits or as the **Next step** comes back after a crash when you open the folder again. If `signoff.txt` has another next step by then, the first **Save** shows it and does not replace it. The names under the page do not: type them again.

## What Not checked means
Not checked means Pilot could not decide. It is never a pass. Anything blank, missing or unreadable is Not checked, and the report names it. It happens when the log has no such channel, when the channel has a long gap, when the log is damaged or starts or ends in flight, when a line of your limits cannot be read, or when a value is closer to its limit than the log can resolve. A failed limit stays failed, whatever else is missing. The headline never says all passed while one thing is not checked. The full list is under "Not checked, and never passed" below. Exit code on the command line: 5.

## Design a rocket
**Design rocket** starts with an example: 163 g at liftoff, 119 g without the motor, a D12 motor and room for a flight computer. You can also open your own OpenRocket file (`.ork`).

- The drawing is to scale. The blue dot is the center of gravity (CG), the red one the center of pressure (CP). The CP must be behind the CG.
- **New** starts a rocket of your own from a nose and one tube. **Add a part** under the list puts in fins, a motor tube, a parachute, a weight, a launch lug or another tube; it goes into or behind the part that is picked. **Remove part** takes one out, with what is in it. **From nose tip** moves a part.
- **Open motor file** on **Motor and launch** reads a thrust curve of your own (`.eng` or `.rse`) and puts its motor into the design. A curve that may be cut is not used. The `.ork` file keeps the name of the motor, not its curve, so open the motor file again after you start Pilot again.
- Select a part on the left and change it. Apogee, speed, landing speed and the checks update at once. **Ctrl+Z** undoes a change, **Ctrl+Y** redoes it.
- A shoulder that fits into its tube changes with the diameter of the nose or transition beside it. The checks say when a shoulder is wider than its tube is inside. A part with an automatic radius in the file gets the new radius of the part beside it, also when a part is added or removed.
- **Weighed** replaces the calculated mass. Enter the measured mass as soon as a part exists.
- **Motor and launch** has the delay, the rod, the wind and the launch site. **No motor file is included in this build**, so a design flies only when its file carries the thrust curve of its motor. Launch conditions are not part of a rocket file. Pilot asks before they are lost.
- A design with several motor configurations is flown with the default one of the file. Without a default, or when the default has no motor, it is the first one that has a motor. **Motor and launch** names the configuration and the others. `pilot rocket FILE.ork --config ID` flies another one. `--motors` names the configuration too, and `--against` compares only that one of each file and says so.
- **Save** writes an OpenRocket file as plain text, so Git can show each changed line. Content that Pilot does not support stays in the file.

**How it was checked:** against the results that OpenRocket stored in its example files. For rockets with one stage and one motor, the mass agrees to the gram, the apogee within 3 %, the speed within 2 %. Stages, boosters, pods and several motors at once are not simulated there, and the page says so. The command `pilot stages` works out stages and clusters of motors, but not side boosters or pods. Saved files were opened again in Pilot, not yet in OpenRocket itself.

This is a design aid. It does not prove that a rocket may be launched. Weigh the finished rocket, measure its CG, and follow the rules of the launch site. Use certified commercial motors only.

## Design an aircraft
**Design aircraft** starts with a small survey plane: 2 m wingspan, 2.5 kg and a camera. Click a part in the picture or in the list and change it.

- **Wings, tail and fin** are made of stations. Each has a position, a chord, a twist and an airfoil: a NACA number such as `naca2412`, or a `.dat` file in the folder of the aircraft.
- **Payload and systems** is everything else with a mass. Move the battery to change the CG.
- The blue pin is the CG, the red one the neutral point. The CG must be ahead of the neutral point.
- The curves below show power and range over speed, the parts of the drag, the lift distribution with the maximum of each airfoil, and the airfoil itself.
- **Stability** shows the response to a disturbance without control input, and the control derivatives.
- **Save** writes a `.plane` file: plain text, so Git shows each change.
- Pilot keeps a new aircraft, rocket or checklist that you did not save before a crash. Start Pilot without a file, or click **Design aircraft**, **Design rocket** or **Preflight checklist**, to get it back.

```
pilot plane --new first.plane
pilot plane first.plane
pilot plane first.plane --json
```
The command ends with 1 if a check says stop.

In the file, `usable` and `efficiency` under `[power]` are parts from 0 to 1: 0.8 is 80 %. Anything outside that range is refused. A battery above 500 Wh for each kg of the aircraft gives no range and no flight time, and a motor that would make it climb faster than it flies at every speed gives no climb rate. They stand under Not checked. Other wrong numbers in the file are not noticed. A file that ends in a number with no line end after it may be cut, so Pilot does not open it: complete the last line and end it with Enter. In the window, a value with which the file could not be opened again, such as a chord fraction of 1, is not used, and the page says why.

**Weight and balance, per load:** the **Balance** tab weighs the load cases of a plain text file beside the aircraft, `balance.txt` (or `NAME.balance.txt` for `NAME.plane`), so that Git shows who changed a limit. Click **Create the file**, then write the CG limits (`Forward limit: 150 mm` or `25 % MAC`, `Aft limit: 200 mm`), `Max mass: 3000 g`, and the cases: `Case: Full payload`, then `add Camera 300 g at 480 mm` or `remove Battery` (an item the aircraft has). x is millimetres from the nose, to the back. Each case shows its mass, CG, margins and PASS, FAIL (which limit, by how much) or Not checked. A limit that is not written, an item without its mass or place, or an item that is not in the aircraft is Not checked, never PASS. **Save report…** and **Export to Excel…** give the page to sign: the worst margin first, the table of cases, what was not checked, and Weighed by, Checked by and Approved by; the names and dates are kept in `balance.txt`, and **Save** writes the names there too. The page lists the SHA-256 of both files. If the aircraft file changed since you opened it, no report is written: open it again first. Pilot plans no ballast, reads no scale and writes no limit.

```
pilot balance first.plane
pilot balance first.plane --json --to sheet.html
```
It ends with 0 if all PASS, 3 if a case FAILS, 5 if something was not checked, and 2 if the files cannot be read.

**Method:** a vortex lattice for lift and induced drag, a network trained on XFOIL (NeuralFoil) for drag and stall of each section, and small motions around steady flight for stability.

**How it was checked:** lift and moment of the Warren 12 wing agree with the published values within 2 %. The zero-lift angle of three airfoils agrees with theory within 0.12°. The modes of the aircraft in Nelson's textbook match the printed values. The example was compared with AeroSandbox: lift slope, roll due to sideslip and roll damping agree within 1 %, the side force differs by 10 %. It was not yet compared with an aircraft that flew.

**Not included on this page:** strength, flutter, propeller wash, interference drag between wing and fuselage, and compressibility. On the command line, `pilot loads` works the load cases and the margin of each part from a loads file that you write. This is a design aid, not permission to fly.

## Open a log
Click **Open file…**, or give the file name after `pilot-app` on the command line. Pilot reads PX4 logs (`.ulg`), ArduPilot logs (`.bin`) and tables (`.csv`) with a time column. Nothing leaves this computer.

**Betaflight:** open the raw log (`.bbl`, `.bfl`), see Betaflight logs below. A table that `blackbox_decode` made of it opens too. A table from Blackbox Explorer does not say that its time is in microseconds, so Pilot refuses it. In a text editor, delete every line above the one that begins with `loopIteration` and change the name `time` in that line to `time (us)`. Its other columns have no units: write such a limit with `no unit`. This was tried with made-up tables, not yet with a log of a real flight.

When the log changes on disk, a line above the flight says so, and the findings and the tabs say Not checked. Pilot looks every 2 seconds, also while another window is in front. It reads the log again when nobody writes it any more, so a log that is still being recorded or copied has to rest for some seconds first. Your view, the cursors and a note that you are typing stay. The limits of a tab, such as `gps.txt`, and the flight that you compare with are followed in the same way. So is the `-wal` or `-journal` file beside a `.db3` recording, also when it arrives after the recording.

## Findings
**Findings** on the right lists problems, warnings and notes, the most severe first. Click one to move the curves to that moment. Each gives the limit and its source: the vehicle's own parameter if it has one.

| Check | What is reported |
|---|---|
| Failsafes and errors | When a failsafe was active, and the messages of the vehicle |
| End of the log | A log that ends well above takeoff |
| Battery | Time below the vehicle's own limit for a cell: the weakest cell when the log has them, else the mean of the pack |
| Motors | A motor at its limit, or one with output over 15 % above the average (multirotors only) |
| Attitude tracking | Roll or pitch more than 10° off the setpoint (multirotors only). Time without a setpoint is listed under Not checked |
| Vibration | Accelerometer clipping events |
| Board voltage | Outside 4.3 to 5.8 V, or a swing of more than 0.15 V while airborne (Pilot's reading of ArduPilot's log guide) |
| Compass | How much the field's size changes at full throttle: 30 % or more is a warning, 60 % or more a problem (Pilot's reading of ArduPilot's compass interference guide). When full throttle was not flown the number is extrapolated, and says so |
| Radio link | Radio and ground station failsafes, a lost radio or link, late radio frames, with the time of the first |
| GPS and EKF | Too few satellites, estimated accuracy over the limit, and innovation test ratios over 1 |
| The log itself | Gaps, damage, parameters changed during the log |

**Not checked** lists what this log has no data for. Without findings, the page says **No warnings from the checks that ran** and how many points were not checked. It shows no green check mark. Of several batteries this page looks at the first one, and says so. Receivers, vibration sensors and EKF cores are all checked.

## Curves
**Views** has the usual curves: altitude, roll, pitch, speed, battery, motors, vibration, GPS. After them come the views for tuning and review, each only when the log has its signals: roll, pitch and yaw rate with their setpoints, yaw angle, position, outputs, sticks, the P, I, D and feed forward terms, power use, magnetometer, airspeed, estimator, computer load, temperature, radio and motor speed. Every signal of the log is listed below. Type a part of its name to find it. Scroll to zoom, drag to move, click to set a cursor, double-click to show everything. Flight modes are shown above the curves.

## Replay in 3D
**Replay in 3D**, at the top of a flight, writes a page and opens it in your browser: the track from above and to scale, the same in 3D that you can turn, the height, and a slider for the time. It needs a position in the log: from the GPS, or the local position of a PX4. A flight that was opened from a folder has its times out of limits in red, listed with a button each. Without limits the page says that none were held against the flight. It works without the internet and holds the positions of the flight, so think before you share it. The page is kept in Pilot's own folder, and Pilot says where. On the command line, `pilot replay LOG --out PAGE.html` writes the same page without the limits, and takes a map of the ground with `--ground`.

## Vibration spectrum
For the spectrum of any other signal, pick it and click **Spectrum of these curves** above the curves. **Spectrum**, under Views, shows which frequencies shake the gyros and the accelerometers, each axis a curve. It takes the fastest data the log has: ArduPilot's batch samples (ISBD, logged with `INS_LOG_BAT_MASK`), else PX4's `sensor_combined`, else ArduPilot's IMU. It is worked out over the time in the air, or between two cursors that you set on the time curves before you open it. A sine shows as a peak at its frequency, within one step of the list (the sample rate / 1024), about as tall as the sine. With another flight to compare, its spectrum is dashed. When the data is logged slower than 200 a second, the band of the motors is not seen, and Not checked says so with the rate.

## Rate loop response
**Roll response**, **Pitch response** and **Yaw response**, under Views, show how each rate loop answers its setpoint over frequency: gain, phase and coherence. Above the curves are the bandwidth (where the gain is 3 dB down), the phase margin and the gain margin. They need the rate setpoint and the measured rate in the log (PX4 `vehicle_rates_setpoint` and `vehicle_angular_velocity`, ArduPilot `RATE`, or the `setpoint` and `gyroADC` columns of a Betaflight blackbox table). The time in the air is used, or the time between two cursors. With another flight to compare, its curves are dashed. Where coherence is under 0.8, gain and phase are not drawn, and a number that needs those frequencies is Not checked, with the reason. The margins assume the loop acts on setpoint minus rate; with feed forward, or a D term on the rate only, the controller's own margins differ. To try it, open **Examples** and then **Rate loops, two tunes**.

## Step response from a flight
**Roll step**, **Pitch step** and **Yaw step**, under Views, show how the rate loop would answer a step in its setpoint, estimated from the whole flight, with no special maneuver: the delay to half of the step, the overshoot and the level it settles at. A second flight is dashed beside it. A Betaflight table with the unfiltered gyro also gives the delay of the gyro filters. It needs coherence up to 5 Hz or more, else it is Not checked.

## Noise maps
**Roll noise**, **Pitch noise** and **Yaw noise**, under Views, draw where the noise of the gyro is: frequency upwards, time to the right in the first map and throttle in the second. Brighter is louder. A line that rises with the throttle is from the motors; a level line is of the frame or of a part. The gyro before its filters is used when the log has it. A second flight stands beside the first, each with its own color scale.

## Numbers between two cursors
On the curves over time, click to set cursor A and Shift-click to set cursor B. Under the names of the curves stand the least, the most, the mean and the RMS of each between them. **Save curves as CSV…** writes the picked curves as a table for a spreadsheet or MATLAB: between A and B when both are set, else what is in sight. A row has a blank where a signal has no sample at that time.

## Signals of your own
Under the signal search, type a name and a formula and press Enter, such as `error = RATE.RDes - RATE.R`. The new signal is drawn and listed with the others until the log is read again. Signal names are as the list shows them; put braces around one with spaces. The formulas are those of `pilot derive`: the four operations, powers, `abs`, `sqrt`, the angle functions, `min`, `max`, `deriv`, `integral`, `lowpass(x, seconds)` and `mean(x, seconds)`.

## Betaflight logs
Open a `.bbl` or `.bfl` file as it comes off the flight controller; no other program is needed. The signals are named as in the tables of `blackbox_decode`, and the PID and filter settings of the log are under Parameters, so two tunes can be compared. Of a file with several flights the longest is shown. Frames that cannot be read are left out and said. GPS frames are not shown. This reader has not yet been compared with a file of a real flight. To try it, open **Examples** and then **Raw Betaflight log**.

## One signal against a different one
Pick two signals and click **Plot one against the other**: the first goes to the right, the second upwards. Set cursors A and B first to plot only that span. When both have the same unit they have the same scale, so a track of north against east keeps its shape. A second flight is drawn in its own color.

## Compare two flights
**Compare with…** opens the log before this one in its folder. **Compare…** opens any other. Both start at takeoff, and the second one is dashed. **Parameters** then lists only the differences.

## Step response of a control loop
To see how well a loop follows its command, open the log (a PX4 or ArduPilot log, a CSV from a test rig or a robot, a ROS bag) and click **Steps** beside Findings. Write what to check in `step.txt` beside the log (or `NAME.step.txt` for `NAME.ulg`); the **Write step.txt here** button starts one. A loop is a command and the signal that follows it, as the log names them:

```
Loop: Roll | vehicle_attitude_setpoint.roll, ° | vehicle_attitude.roll, °
Settling band: 2 %
Rise time <= 0.3 s
Overshoot <= 10 %
Settling time <= 1.5 s
Final error <= 2 %
Tested by: Ana Ruiz | 2026-12-20
```

`Command: NAME` and `Response: NAME` are a shorter way for one loop. A table whose columns have bare names can have its unit written after a comma, `Loop: Speed | command, rpm | speed, rpm`: the unit has to be the one of the table, and the same for both. Rise time is from 10 to 90 % of the way from where the response was to where it ended. Overshoot is the peak beyond the end value, in percent of that way. Settling time runs from the step until the response stays within the band of its end value (2 % unless written). Final error is the end value against the command, in percent of the step, and only means something when the response is in the unit of the command. Limits can be `<=`, `>=` or a range such as `0.1..0.3 s`; times may be in s or ms.

Each limit of each loop says PASS, FAIL with how far it is beyond the limit, or Not checked with the reason. Pilot is never sure for you: it does not guess a step. These are Not checked, with the reason written: a command that steps more than once (write `Step at: 12.5 s` to say which), a command that moves in small parts instead of one step, a response that is still moving when the record ends or a record that is too short after the step (let it run on until the response has clearly settled, for a simple lag about nine times its time constant), a response that was not at rest before the step, noise as large as the step, a response that goes far beyond its end value and comes back (a disturbance), a signal that is not in the log. The end value is the mean of the last fifth of the time after the step, and it has to agree with the fifth before it to an eighth of the settling band, or a little more in noise. Pilot does not see a drift that is slower than that, and then the numbers are only true for the end value in the record: when you know that a loop creeps, record it for longer. A slow swing that goes on all the time, under about 2 Hz in a record of 5 s, can also be taken for a response that still moves. **Save report…** writes the page with the worst margin first and **Tested by, Checked by, Approved by** to sign; `pilot step LOG [--json] [--to PAGE.html|TABLE.xlsx]` does the same and ends 0 all passed, 3 a limit failed, 5 something was not checked, 2 it could not run. An example with a made-up motor drive is in `apps/pilot/examples/step-response`. Pilot does not drive a vehicle, command a step or design a controller, and it does not check that the loop is stable in other conditions than the one in the log. Not tried on a real flight log with a deliberate step yet.

## Vibration of an accelerometer
To see how hard the airframe shakes, open the log and click **Shake** (the fifth tab). Write what to check in `vibe.txt` beside the log (or `NAME.vibe.txt`); the **Write vibe.txt here** button starts one:

```
Sensor: Accel | sensor_combined.accelerometer_m_s2[0] | sensor_combined.accelerometer_m_s2[1] | sensor_combined.accelerometer_m_s2[2]
Span: 30 s to 90 s
RMS <= 3 m/s2
Peak <= 15 m/s2
Tested by: Ana Ruiz | 2026-12-20
```

Each axis is cut into blocks of a second (`Block: 1 s` changes that). The mean of each block is taken off, which removes gravity and the slow movement of the vehicle, and the rest is the vibration. RMS is its root mean square. Peak is its largest single value, over every sample in the Span: one in a block that the RMS leaves out (the last part of a second, or a second with rows missing) is measured from the mean of the nearest whole block. An RMS is not PASS when the RMS with those blocks in it is beyond the limit. Limits are in m/s2 or g. A table that names a unit in its heading, such as `az (g)`, is read in that unit; a unit that is no acceleration is Not checked. Write the **Span** of the flight: the time on the ground lowers the RMS, so an RMS with no Span can say FAIL but never PASS (`Span: whole record` says the whole record is the test).

Each limit of each axis says PASS, FAIL with how far it is beyond the limit, or Not checked with the reason: a log written under 200 samples a second (`Least rate: 100 Hz` changes it), a log that drops samples, a signal the log gives in another unit, a span with no whole block, a missing signal. Pilot cannot tell a gyro from an accelerometer in a CSV: write the right signals. **Save report…** and `pilot vibe LOG` give the page to sign.

## GPS quality
To see whether the GPS was good enough, open the log and click **GPS** (the sixth tab). Write what to check in `gps.txt` beside the log (or `NAME.gps.txt`); the **Write gps.txt here** button starts one:

```
Receiver: GPS | satellites = vehicle_gps_position.satellites_used | accuracy = vehicle_gps_position.eph | fix = vehicle_gps_position.fix_type
Span: 30 s to 90 s
Satellites >= 10
Accuracy <= 2 m
HDOP <= 1.5
Fix >= 3
Gap <= 1 s
Tested by: Ana Ruiz | 2026-12-20
```

A receiver names the signals it has, as the log names them: `satellites`, `hdop`, `accuracy` and `fix` (for ArduPilot: `GPS.NSats`, `GPS.HDop`, `GPA.HAcc`, `GPS.Status`). Write one `Receiver` line for each receiver. Each limit is held against the worst value in the **Span**: the fewest satellites, the lowest fix type (3 is a 3D fix), the largest HDOP or accuracy, the longest time between two samples. Nothing is averaged. Accuracy may be written in m, cm or mm and the gap in s or ms.

Each limit says PASS, FAIL with how far it is beyond the limit, or Not checked with the reason: a missing signal, a signal that stops before the Span ends or begins after it starts, fewer than 3 samples in the Span, an accuracy in a unit that is not a length. A signal with a gap longer than 3 of its usual steps, and longer than 0.1 s, is not PASS for satellites, fix type, HDOP or accuracy: what it did there is not known. With no Span written, a worst value beyond its limit is Not checked and not FAIL, because it may be the time on the ground before the receiver had a fix; a value inside its limit is still PASS when the record has no such gap. **Save report…** and `pilot gps LOG` give the page to sign. 

## Attitude tracking
To see how well an angle followed its setpoint, open the log and click **Track** (the seventh tab; the side tabs are named Finds, Event, Param, Step, Shake, GPS and Track so that all seven fit the panel). Write what to check in `track.txt` beside the log (or `NAME.track.txt`); the **Write track.txt here** button starts one:

```
Axis: Roll | measured = vehicle_attitude.roll, ° | setpoint = vehicle_attitude_setpoint.roll, °
Axis: Pitch | measured = vehicle_attitude.pitch, ° | setpoint = vehicle_attitude_setpoint.pitch, °
Span: 30 s to 90 s
Worst error <= 10 deg
RMS error <= 3 deg
Time beyond 5 deg <= 1 s
Tested by: Ana Ruiz | 2026-12-20
```

The error is the angle minus its setpoint at the same time, turned into -180 to 180 degrees (359 against 1 is 2). **Worst error** is the largest size of it, **RMS error** the root of the mean of its squares, **Time beyond** the time of the intervals that start at a sample whose error is larger than the band. Limits may be written in deg or rad. A table that names a unit in its heading, such as `roll (rad)`, is read in that unit. Where neither the log nor the name gives the unit, write it after a comma: `measured = roll, deg`. Without it the axis is Not checked, because PX4 logs angles in radians and gives no unit. The setpoint is read between its samples the short way round the circle. Write the **Span** of the part flown in an angle mode: Acro and other rate modes have no angle setpoint. ArduPilot: `ATT.Roll` and `ATT.DesRoll`.

Each limit says PASS, FAIL with how far it is beyond the limit, or Not checked with the reason: a missing signal, a gap in the angle or in the setpoint (more than three usual steps and more than 0.1 s), a signal that stops before the Span ends, a setpoint that does not cover the angle, fewer than 3 samples, a unit that is not an angle or is not given. With no Span written, a worst error or a time beyond its limit is Not checked (it may be the ground), and an RMS inside its limit is Not checked (ground time lowers it). **Save report…** and `pilot track LOG` give the page to sign.

## Sensor health
To hold the sensors of a flight against your own limits, open the log and click **Sensors** (second row of tabs). Write the limits in `sensors.txt` beside the log (or `NAME.sensors.txt`); the **Write sensors.txt here** button starts one:

```
Span: 30 s to 90 s
Compass change at full throttle <= 30 %
Clipping events <= 0
Innovation ratio <= 1 for 1 s
Leave out: MAG_1
Tested by: Ana Ruiz | 2026-12-21
```

Pilot finds the signals itself by the names of PX4 and ArduPilot, every compass, accelerometer and estimator core. **Leave out** names one that the autopilot does not use.

**Compass change at full throttle** is how much the size of the magnetic field changes with throttle, in percent. It can say PASS only when 95 % throttle or more was flown in the Span. Otherwise Pilot carries a straight line on to full throttle and calls the number **extrapolated**, with the throttle it came from. Such a number can FAIL and is otherwise Not checked. With less than 40 % of the throttle flown, or a field that does not follow the throttle (R squared under 0.5), there is no number at all. The check sees the size of the field, not its direction: compassmot on the ground does.

**Clipping events** are those inside the Span. **Innovation ratio <= 1 for 1 s** allows the ratio to be over 1 for one second in all; without "for" the worst value counts. A signal that is missing, has a hole or does not cover the Span is Not checked. **Save report…** and `pilot sensors LOG` give the page to sign. Not tried yet on a real flight with a known compass problem.

## Check a folder of logs against limits
Put the logs of a test day into one folder. On the first page, click **Check folder of logs…** and select the folder. Pilot reads every log in it and in its subfolders, one after the other, and shows each result as soon as it is ready. To try it first, click **Try an example** on the first page: three small logs and their limits. They are example data, not real flights.

Write the limits on the left, one per line. While you type a name, Pilot suggests the names that the logs have. **Tab** accepts one. The result appears beside each line. A line with an error says **not read**, with the reason below, and the other lines are still checked. As long as a line cannot be read, the headline says so and never says that all checks passed. The results update with every key. The box shows at least six lines, and the line that you type stays in view. **How to write limits** under the box opens a short help. Parts of the curve outside the checked time are shaded.

**Flights** answers which flights failed. Each flight has its result, its name, when the log began (UTC from its GPS, or the date in its name, or "time not known"), its flight time, how many of its checks are not checked, and the worst of it in one line, such as `Altitude max 24 m, limit ≤ 20 m`. Failed flights are first, then those with a problem, then Not checked and not read, then PASS. **All, Failed, Problems, Not checked** and **Passed** above the list show only those, with their number. A failed flight that also has a problem is under both. A copy of a log has no row of its own.

A **problem** is what Pilot finds without a limit: the problems and warnings of [Findings](#findings), such as a failsafe, a motor at its limit or a log that ends well above takeoff. A flight that passed its limits and has one says, for example, `PASS`, `1 problem: the log ends 12 m above takeoff`, with an amber mark and never a green one. The headline and the saved report say it too. The exit code of `pilot flights` is about the limits only, so it does not change. Before you write any limit, the list is there with the problems that Pilot found.

A flight that no limit covers is Not checked, and so is each flight that a limit covers when no log has its signal. A limit for a log that is not in the folder stands above the list: the first eight, then the number of the others, which are under **Checks**. While a line of the limits cannot be read, no flight says PASS, because that line may be about it.

**Up** and **Down** move through the flights, and the curve goes along. **Enter** opens the whole flight at that moment, and the arrow at the top left leads back to the same row.

**Checks** has one row for each check, the worst failed one first. Each says when it was out of limits and when it was worst. Select one to see its curve with the limit in it.

```
# Test day 12, quad 2
Roll -30..30 deg
Altitude max <= 120 m
Battery voltage >= 14 V
Vibration <= 30 m/s2
flight-0*.ulg: Ground speed max <= 15 m/s
battery_status.remaining >= 0.2 no unit
```

A limit has a channel, then `max`, `min` or `mean`, then the number with its unit. The units can be words too: `50 meters`, `14 volts`, `30 degrees`, `20 meters per second`. `14 v` is read as volts. A unit that is missing is never guessed: the line is not read, and the reason shows how to write it. To limit one log only, start with its name and a colon. `*` matches any letters.

| Word | What is checked |
|---|---|
| none | Every sample. The worst one is shown |
| `max`, `min` | That one value. `Altitude max >= 80 m` checks that the flight reached 80 m |
| `mean` | The mean over time |

A limit can allow a short crossing, `Roll -30..30 deg for 2 s`, and can hold in one flight mode only. Write the mode behind the limit or in front of it:

```
actuator_motors.control[0] max <= 0.85 in Mission
in Loiter: Altitude max <= 50 m
Roll -30..30 deg for 2 s in Position
```

The name of the mode is the one that Pilot shows for the flight (`pilot flight LOG` lists them). Every stretch in that mode is checked, and the result says for how long and in how many stretches. A mode that was never flown is Not checked, and the answer lists the modes of the log.

**Joined conditions.** Some limits are about two things at once. Write `Never:` and what must not happen:

```
Never: Battery current > 40 A while Cell voltage < 3.5 V
Never: (Roll > 40 deg or Roll < -40 deg) and Altitude < 10 m for 1 s
Battery current <= 20 A while Altitude < 2 m
```

- `and`, `or` and brackets join comparisons. `and` binds tighter than `or`. `while` stands once, between the two halves.
- The signs are `>`, `<`, `>=` and `<=`. Behind `Never:` the words `over`, `above`, `under` and `below` work too.
- `for 1 s` allows it for that long. A longer one is a FAIL. It means the same in every limit: a breach lasts from the first sample of a signal outside until two samples in a row are inside again. One sample inside does not end it: `for 2 s` fails 1.5 s outside, one sample inside and 1.5 s outside. When the log begins or ends while the signal is outside, how long that lasted is not known: the result is Not checked, or FAIL when the part in the log is too long already.
- Every comparison is checked at every sample, so `max` and `min` can be left out. `Altitude max <= 120 m while Ground speed > 1 m/s` and `Never: Altitude max > 120 m` are read as the same without them. A `mean` needs a limit of its own.
- A 0 needs no unit: `Never: Climb rate < 0`.
- Without `Never:` the line must hold at every moment. With `while` it must hold only as long as the second half is so. If that never happened in the flight, the result is Not checked.
- `in Mission` and the name of a log in front work as in the other limits.

The result is the time of the longest breach, and the curve shows how long each one lasted. With `<` or `>` in place of `<=` or `>=`, a limit on one channel is such a rule too: `Altitude < 50 m`. Its result also names the highest value and its time, or the lowest for `>`.

**A formula in place of a signal.** It has the signs and functions of `pilot find`, and every number has its unit:

```
Battery voltage * Battery current <= 900 W
abs(battery_status.current_a - battery_status_1.current_a) <= 5 A
integral(Battery current) <= 4000 mAh
deriv({Motor temp (°C)}) <= 2 °C/s
```

- Pilot works out the unit of the formula. Volts times amperes are watts. A value in amperes held against one in volts is Not checked, with the reason. More units for a formula: W, kW, Wh, J, Ah, mAh, Ohm, V/s, A/s, °C/s.
- `sin`, `cos` and `tan` take radians: write `cos(rad(Roll))`.
- A number beside an angle in radians needs its unit, because it can be meant in degrees: `abs(roll_rad - roll_cmd_rad) <= 0.1 rad`, or `deg(abs(roll_rad - roll_cmd_rad)) <= 5 deg`. Without one the result is Not checked.
- A name with spaces or signs in it stands in braces, `{Motor temp (°C)}`. The channels of Pilot need none.
- `integral` and the other functions along the time begin with the log and not with the takeoff.
- With two batteries, `Battery voltage * Battery current` is checked for each of them. As soon as one name has a number, `Battery current + Battery current 2`, there is one result. When the log has several batteries and a numbered name stands beside another one without a number, such as `Battery current 2` and `Cell voltage`, the result is Not checked: write a number on each.

**Signals with different rates.** The limit is checked whenever one of its signals has a sample. The others are read there on a straight line between their two samples around it. A count or a state keeps its last value until the next one. That is done only across a gap that is usual for that signal. In a longer gap the signal is not known. That does not always matter: with 5 A of current the battery was not over 40 A and weak, whatever its cells did. Where it could hide a breach, the result is Not checked, with the signal, the time and the length of the gap.

Over the whole log a signal may begin up to five seconds late, as in every other limit. But when the rest of the condition is so in that time, the missing piece counts as a gap: with 100 A before the first voltage, nobody knows whether the cell was weak. The same goes for a formula or a comparison of two signals: `Battery voltage * Battery current` is not known while one of them is missing.

**Altitudes from different places.** An altitude above sea level and one above home are both in meters, but their difference is the height of the field. So two altitudes or positions are added, subtracted or compared only when they are measured from the same place and count in the same direction. Otherwise the limit is Not checked, and the reason names both. The places that Pilot knows are sea level, the ellipsoid of the GPS, home, takeoff, the ground, the zero of the barometer and the origin of the position estimate. In a table it goes by words in the name of the column, such as `alt_msl_m`, `height_agl_m`, `alt_above_sea_level` and `height_above_ground`. A column named only `altitude_m` says nothing about that: Pilot compares two of those, but not one of them with a known one.

A PX4 log has what it takes to convert one. `vehicle_local_position.z` counts down from the origin, and `ref_alt` is the altitude of that origin, so this is above sea level:

```
vehicle_local_position.ref_alt - vehicle_local_position.z <= 620 no unit
```

Two altitudes with a number each are fine: `Never: GPS.Alt > 600 m and Altitude > 100 m`.

With `for 2 s`, a breach of a slow signal is as long as in a limit on that signal alone. A fast signal beside it does not make it shorter. When two signals with different times both leave open how long it was, the result is Not checked.

**Trends over the flights.** One flight can keep every limit while the airframe slowly gets worse. A line that begins with `Trend:` takes one number of each flight of the folder and looks at how it changes:

```
Trend: Vibration mean in hover rises <= 0.5 m/s² per flight
Trend: Cell voltage min while Battery current > 20 A falls <= 0.02 V per flight
Trend: Vibration max in Mission <= 30 m/s² for 5 more flights with 10 % to spare
Trend: Vibration standard deviation in hover
```

- The number is `mean`, `max`, `min`, `worst` (the furthest from 0) or `standard deviation`. The mean is over time. The standard deviation is that of the samples, with n - 1.
- The part of the flight is `in Mission` or another mode of the log, or `while` and a condition. For cruise write the speed that you mean: `while Ground speed > 12 m/s`. `in hover` is the time under 1 m/s over the ground and under 0.5 m/s up or down, or the mode of that name when the log has one. Stretches shorter than 2 s are left out.
- The rule is `rises`, `falls` or `changes`, then `<=` and how much `per flight`. Or it is a limit `for 5 more flights`, and with `with 10 % to spare` the value has to stay that far from it. The last line has no rule: its numbers are only shown.
- The flights stand in their order of time, by the GPS time of their logs or by the date and time in their names, such as `2026-12-24_09-30-00.ulg`. One log is one flight, and a copy counts once. If the order is not known, the result is Not checked.

Pilot draws a straight line through the numbers and works out how far off its slope may be with 95 % confidence. The trend is a PASS when all of that range keeps the rule, a FAIL when none of it does, and Not checked in between: it takes more flights to tell. It needs 5 flights at least, and it looks ahead by no more flights than there are. A flight whose number is not known, because of a gap for example, does not count, and with it a trend that held is Not checked. A flight that was never in hover needs no number. A flight whose log gives the signal in another unit than the others, or in none, does not count either, also for units that Pilot does not know, such as W and mW. The report has a table and a chart for every trend, the window the table.

Limit files with the earlier words still work and give the same results: `stays`, `highest`, `lowest`, Height, Climb, Battery, Cell, Current, GPS error.

- **Channels** with the same name for every autopilot: Roll, Pitch, Altitude, Ground speed, Climb rate, Battery voltage, Cell voltage, Battery current, Vibration, Clipping, Satellites, GPS horizontal accuracy. For any other signal, use its name in the log. If a log has its own column called `altitude`, the limit is checked against that column, and a note says so.
- **Other names for a channel.** `Voltage >= 14 V` is checked against the battery voltage, when each log that the limit is for has one battery and no signal called Voltage, and the limit is 5 V or more. A lower limit can be meant for one cell, so it is Not checked. For a name that can mean more than one thing, such as `Speed`, and for `Max altitude <= 50 m`, the result is Not checked and shows the line to write: Write "Altitude max <= 50 m".
- **Cell voltage** is the lowest connected cell at each moment, and the result says which cell it was. PX4 logs have the cells in `battery_status.voltage_cell_v`, ArduPilot logs in `BCL`. An upper limit is held against the highest cell. A cell that is always 0 is not connected, and a connected cell with a hole is a hole. Many logs have only the voltage of the pack. Pilot then divides it by the number of cells: a limit that this mean goes below is a FAIL, and one that it keeps is Not checked, because one weak cell cannot be seen.
- **Every battery is checked,** and every GPS of an ArduPilot log. `Battery voltage` covers all batteries, `Battery voltage 2` only the second one. For a PX4 log it is the GPS that the autopilot used. Ground speed and climb rate come from the GPS in use. A log signal covers that signal only: `XKF4.SV` is the first core, `XKF4*.SV` is all cores, and a note says if there are more.
- **Altitude** is above takeoff, measured again for each flight in a log if the vehicle was disarmed in between. An autopilot sometimes resets its altitude in flight although the vehicle did not move. Pilot checks the limit with and without these resets. The distance sensor, the GPS and the barometer are listed beside every altitude if the log has them. If a limit passes but the distance sensor is outside it for a second or more, or the GPS by more than its vertical accuracy and at least half a meter, the result is **not checked**, with both numbers. Otherwise the page says why the other number does not change the result. The barometer drifts with the weather and is shown only. A failed limit stays failed, because a distance sensor measures to whatever is below.
- **After the GPS is lost** in flight, the speeds of a PX4 log are the autopilot's own estimate and can run away. The report says so when the largest value lies there, and gives the largest before it. A failed limit stays failed.
- **Ground speed and climb rate** of a PX4 log are held against the speed that the GPS measured itself, while it had a fix and knew its speed to 1 m/s. If a limit passes but the GPS is outside it for a second or more, the result is Not checked. A note says when the two are more than 5 m/s apart for a second or more. When the largest ground speed of the autopilot and that of the GPS are more than 1.5 times and more than 5 m/s apart, the summary of the flight says so beside the number, and a limit on the largest ground speed that passes is Not checked. The distance is not compared with the GPS. A failed limit stays failed.
- **Vibration** of a PX4 log is read from version 1.13 on. PX4 1.11 and 1.12 log it as a change of speed in m/s, and older versions in another signal, also in m/s. A limit in m/s² is Not checked there.
- **Every passed check** lists the number of samples and the longest gap between two. Judge yourself whether that is enough. If a limit covers several batteries, receivers or signals, the table of results by flight shows the worst one, with its name and how many there are.
- **Clipping** is the total number of clipping events on all accelerometers since takeoff. `Clipping max <= 0` allows none.
- **From takeoff to landing** or **Whole log:** select it above the limits. The report says which one was used. Takeoff and landing come from the vehicle's own landing detector. In `limits.txt`, write `over the whole log` in a line of its own, above the limits:

  ```
  over the whole log
  alt_m max <= 120 m
  airspeed_mps min >= 14 m/s
  ```

  A table does not show the takeoff. A table without a vehicle in it, such as one of a test bench, is checked from its first row to its last without that line, and the report says so. A table with a column of a flight, such as a height, an airspeed, an attitude or a position, needs the line. There is one exception: when the height goes up and comes down once, like that of a rocket, the table is checked from the launch to the landing, and a note gives both times. ArduPlane only estimates whether it is flying, and the estimate can stay on while the plane rolls out and taxis. Pilot then ends the flight where GPS speed stays under 5 m/s at constant altitude, and a note gives both times. For a VTOL, or without a GPS fix, it uses the time of the autopilot.
- **Units come from the log.** ArduPilot logs give them. PX4 logs do not, so Pilot knows a unit only for the channels above and for names that end with one, such as `voltage_v`. For anything else, write `no unit` after the number to check the raw value.

**Full report…** (Ctrl+E, **Save report…** in the File menu) writes a page that prints as PDF: the result of every check, what was out of limits and when, the curves, what was not read or not checked, and the SHA-256 of every log. For a page to hand over, see [The one page](#the-one-page). **Export to Excel…** writes the same as a workbook, with the min, max and mean of every channel for each flight, and every exceedance. **Save** keeps the limits in `limits.txt` beside the logs for next time.

```
pilot flights day-12
pilot flights day-12 --limits quad.txt --to report.html --to table.xlsx --company "My company"
```
Without `--limits` it uses `limits.txt` in the folder. Exit code: 0 all passed, 3 a limit failed, 5 something was not checked, 2 it could not start.

**No limits yet?** Start from what the vehicle itself is set to:

```
pilot limits day-12 --list
pilot limits day-12 --take 1,3 --to day-12/limits.txt
```
Pilot reads the settings in the logs and offers a limit for those that it knows, each with the name and the value of its setting. `--list` shows them with numbers and writes nothing. `--take` writes the ones that you accept, and the file names the others. Without `--take` all of them are written. In the window, **Start from the vehicle's settings** above the empty box opens the same list. Press **Include** at each limit that counts for your test, then **Add included**, or press **Add all**. Nothing is saved until you press **Save**. Read every line: these are the vehicle's settings, not the limits of your test. A good flight can go over one for a moment, for example when the battery sags at full throttle. If you accept that, write for how long: `for 2 s`.

| Setting in the log | Limit |
|---|---|
| `ANGLE_MAX` (ArduPilot copter), `MPC_TILTMAX_AIR` (PX4 multirotor) | The tilt of roll and pitch together: `deg(acos(cos(rad(Roll)) * cos(rad(Pitch)))) <= 35 deg` |
| `ROLL_LIMIT_DEG`, `PTCH_LIM_MAX_DEG`, `PTCH_LIM_MIN_DEG`, and before them `LIM_ROLL_CD`, `LIM_PITCH_MAX`, `LIM_PITCH_MIN` (ArduPlane), `FW_R_LIM`, `FW_P_LIM_MAX`, `FW_P_LIM_MIN` (PX4, when `MAV_TYPE` is a plane) | Roll, Pitch up and Pitch down |
| `FENCE_ALT_MAX` (ArduPilot), when `FENCE_ENABLE` is on and `FENCE_TYPE` has the highest altitude | Altitude |
| `GF_MAX_VER_DIST` (PX4), when `GF_ACTION` is not 0 | Altitude |
| `BATT_LOW_VOLT`, `BATT_CRT_VOLT` (ArduPilot), for the seconds of `BATT_LOW_TIMER` | Battery voltage |
| `LOIT_SPEED` (ArduPilot), when every log was flown in Loiter | Ground speed in Loiter |
| `BAT1_V_EMPTY` or `BAT_V_EMPTY` (PX4), when the log has the number of cells | Cell voltage |
| `BAT_LOW_THR`, `BAT_CRIT_THR` (PX4), when the log has `battery_status.remaining` | The charge that is left |
| `MPC_Z_VEL_MAX_UP`, `MPC_Z_VEL_MAX_DN`, `MPC_XY_VEL_MAX` (PX4 multirotor) | Climb rate up and down, Ground speed |
| `EKF2_REQ_NSATS`, `EKF2_REQ_EPH` (PX4) | Satellites, GPS horizontal accuracy |

The largest tilt of a multirotor is one limit and not one on Roll and one on Pitch: with a roll of 30° and a pitch of 30° the vehicle tilts by 41.4°, so both would pass a setting of 35°. An ArduPlane setting with an old and a new name is one setting. Pilot converts both values to degrees and compares them. With ArduCopter and ArduPlane logs in one folder, neither the largest tilt nor the angles of the plane are offered. Run `pilot limits` on the logs of each vehicle by themselves.

A setting that is off, missing, or not the same in all the logs gives no limit. So does one for something that no log has, such as the satellites of a vehicle without a GPS. The file says which limits are not filled and why. A limit on the distance from the takeoff is never filled. A fence counts its altitude from the home, and a limit counts from the takeoff: correct the number when the two are not at the same height. Settings that Pilot does not turn into a limit, such as `WPNAV_SPEED` or a different setting of the fence, are listed with their values. `ATC_ANGLE_MAX` and `LOIT_SPEED_MS` are among them, because Pilot does not know their units. When a log of the folder has `ATC_ANGLE_MAX`, `ANGLE_MAX` gives no limit, and `LOIT_SPEED` gives none when one has `LOIT_SPEED_MS`. Pilot never takes a limit from what was flown, and never writes over a `limits.txt` that is there. Exit code: 0 there is a limit, 5 no limit could be filled or a log was not read, 2 it could not start.

**Times** are in seconds from the start of the log, the same in the window and in `flights`, `find`, `failsafe`, `track`, `rate`, `step`, `vibe` and `gps`, also in the `Span` that you write. For a table they count from its first row. When that row is not at 0 s, the answer says how much to add to find a time in the table.

**Signals that begin late.** The topics of a PX4 or ArduPilot log do not all begin and end together. With `Span: whole record`, and in `find`, a signal has to be there from the first takeoff to the last landing. What it lacks on the ground is named in the answer. A signal that lacks a part of a flight is Not checked.

**Not checked, and never passed:**
- The log does not have the channel, or has it in a different unit.
- The channel has a gap of over five times its usual sample interval and over a tenth of a second (over one second for a signal that is only written when it changes), or of over two intervals and one second at its first or last sample. With fewer than three intervals there is no usual one, and one second is the most allowed. A gap that hides the takeoff or the landing counts too.
- The log starts or ends in flight, or the file is damaged. If a log ends within 2 m of the takeoff altitude, the limits count, and a note says that the log does not show a landing. For a rocket, a limit on the largest altitude also counts when the log ends on the way down: the highest point is more than 5 s before the end, and until 2 s before the end the rocket was always higher than at the end. A table that does not say what flew ends in flight when it climbed at more than 8 m/s, has no landing, and ends more than 2 m above its first altitude. With fewer than about two rows a second, it must have climbed at more than 20 m/s between two rows. With a slower climb, Pilot does not see that it ends in flight: look at its last row yourself. A table that ends less than 5 m up ends in flight when its last row is the highest and more than 2 m above that of a quarter of a second before.
- A table of an altitude begins on the way up: its first altitude is not 0, and it climbs at 20 m/s or more from there. The altitude of the ground is then not known. The same goes for a table that does not say what flew when its altitude falls by over 20 m/s, and over 3 m, from its first row to the next, and for a table of a rocket with a second or less before the launch when it falls by over 3 m there. With a slower climb, Pilot does not see that it begins in flight: look at its first row yourself.
- The table of a rocket gives no unit for its altitude, its speed or its acceleration. Write it in the heading, such as `Altitude (m)`.
- Over the whole log, the channel starts more than five seconds late.
- A table of an altimeter has a damaged row, such as one that lost a cell or has decimal commas, or its last number may be cut because no line end stands behind it. Pilot names the line or the column. A row with a decimal comma can look like a good row when the last column is filled in only some rows and another row has a number there, and a row of words with fewer cells than there are names is taken for a note: look at such a file yourself. A word or a blank in one cell holds back only the limits on its column. In the time or the height column it holds back all limits.
- The autopilot marks its speed or its altitude as not valid, the GPS has no fix, or the receiver gives an accuracy of 0, which means that it does not know it. Such samples before the first valid one, on the ground, are ignored.
- One of several sensors has invalid samples, stops, or has samples with the same timestamp and different values.
- Roll, pitch, climb rate or vibration does not change for ten seconds or more while other signals do, or altitude does not change while the climb rate adds up to more than two meters. For a battery, a current, a speed, an altitude in level flight or a log signal it is only a note, after thirty seconds.
- The value is closer to its limit than the resolution of the log.

A failed limit stays failed, whatever else is missing. Shorter dropouts are listed with the flight.

**Not included:** a peak between two samples. A note says when the distance sensor differs from the altitude by more than 1 m and 10 % for a second or more, or the GPS by more than 5 m, 10 % and three times its own accuracy. Pilot chose these numbers itself. A distance sensor counts only if it points down. If it had no reading on the ground, it counts if its first reading comes within five seconds of the takeoff and is under 1 m. Otherwise a note says that the altitude was not compared with it. Altitude resets are known for PX4 only. PX4 and ArduPilot calculate vibration in different ways, so do not compare one with the other. A sensor that is wrong but still changes is not found. ArduPilot text logs (`.log`) are listed as not read. A ground station's telemetry log (`.tlog`, MAVLink 1 or 2) is read as an ArduPilot log: attitude, GPS, battery, height, outputs, vibration, mode, parameters and messages; its checksums are not checked, and a packet that does not fit is skipped and counted. A battery voltage or a count of satellites that the vehicle sends as unknown is read as no number, so a limit on it is not PASS. Links and folders more than four levels deep are listed and not searched. Two copies of a file count as one flight.

**How it was checked:** on 27 public logs, 20 from PX4 and 7 from ArduPilot, against a second reader written for this (`tools/check/flights.py`). 19 of them are real, and 12 of those have both a takeoff and a landing: ten flights of one survey drone, one of a small plane, and a hop of one second. The other 8 come from simulators. Every number, result, exceedance and flight time was the same, and so were the altitude without its resets and the readings of the distance sensor and the GPS. If the maker of a log published its start, duration and dropouts, they agree.

The full report ends with a page to sign. It says the result of the day: all checks PASS, or which FAILED and which were Not checked. Under it is a box **Decision** with Go, No-go and Go with conditions, and lines for the reason. Pilot never ticks it: a person does, on paper. Then come **Flown by**, **Checked by** and **Approved by**, each with name, signature and date. Type the three names above the buttons. Pilot keeps them in `signoff.txt` in the folder of the logs, one line each (`Flown by: Ana Ruiz`), so Git shows who changed them. **Save** and every saved page write them. The page also lists the SHA-256 of every log and the Pilot version. The example test day has a `signoff.txt` with one made-up name and a made-up next step.

**Review what failed.** Under **Checks**, every row that is a FAIL or Not checked has a button **Review**. Write the reason and your name, then click **Accept** or **Needs action**. The line above the list says how far the review is, such as "7 of 20 reviewed, 2 need action", and the full report has a table with every row, its mark, the name, the date and the reason.

- A check that was beyond its limit more than once lists each breach. Choose one of them, or **The whole check**, before you click **Accept** or **Needs action**. The check counts as reviewed when all of it, or each of its breaches, has a mark. It needs action as soon as one breach does.
- **Accept** on the whole check is refused while a breach of it is marked **Needs action**. Accept that breach or take its mark away first, then accept the whole check. A later version of Pilot can divide the same log into different breaches. A **Needs action** on a breach that the check does not have any more does not stop you. Pilot lists that mark with its reason, and it stays in `review.txt`. A mark on the whole check replaces the accepted marks on its breaches.
- A mark changes no result. An accepted FAIL stays a FAIL, on the page, in the report and in the exit code of the command line.
- The marks are in `review.txt` in the folder of the logs. It is plain text, so Git shows who wrote what.
- A mark is bound to the SHA-256 of the log, to the line of the limits, to the time that is checked and to the result. When one of them is different, the mark does not count any more, and Pilot says which mark and why. It stays in the file until you delete it. A log with a new name keeps its marks.
- A trend, and a limit that fits no flight, is bound to all logs of the folder. After the next flight you review it again.
- If a line of `review.txt` cannot be read, Pilot uses no mark at all and names the line.

The file is no signature: anyone who can write in the folder can change it. On the command line, `pilot review logs` lists the rows with their numbers, and `pilot review logs --check 1,3 --accept "gust in the landing" --by "Ana Ruiz"` marks two of them. `--check 3.2` is only breach 2 of row 3.

## The one page
**Save one page…** (Ctrl+Shift+E) writes the short page of a flying day, to hand over or to print as PDF. From top to bottom:
- The result in one sentence, the same as in the full report.
- **Failed flights**, one row each: every check that failed with its value, its limit and when, the problems that Pilot found, the notes typed in the flight, and what is different [since the last good flight](#since-the-last-good-flight). At most five changed settings are listed, then the number of the rest.
- Problems in the other flights.
- **Not checked**, with the same limit and the same reason in one row. The row has the number of flights and the name of each, and none is dropped.
- The number of checks that passed, and the names of the flights that passed every one.
- **Next step**, marked as typed by a person. Pilot never writes one. Without one there is a line to write on.
- The box **Decision**, which Pilot never ticks, and the three signatures.

The foot has the Pilot version and how many logs were read. The page does not have the curves, the values of the checks that passed, or the SHA-256 of the logs: those are in the full report. A day with many failed flights takes more than one sheet.

Notes are the ones you type at the cursor in an open flight: press Enter to keep one. **Ctrl+S** keeps it too, and Pilot asks before a note that is not kept is lost. The page reads them from the file beside the log, such as `flight-3.ulg.notes.txt`. If such a file cannot be read, the page says so.

Type the next step in the box under the three names. It is one more line in `signoff.txt` (`Next step: Fly flight 3 again`). **Save** and every saved page write it there, and all other lines of the file stay. If somebody else wrote another next step meanwhile, Pilot says so when you save and writes nothing until you save again.

While a log is still being read, or a line of the limits cannot be read, no page is written, and the message says why. The same holds when a log was added, taken out or replaced after the folder was read: a line above the list names the logs, and their checks are Not checked. Pilot looks at the names, sizes and times of the files every 2 seconds, and every 10 seconds while another window is in front. It reads the new and changed logs when nobody writes them any more. The other logs are not read again. A log that another program holds is tried again. Pilot looks once more after you chose the name of a page, and saves nothing when a log or `limits.txt` changed meanwhile.

When somebody else changes `limits.txt`, the new version is shown and checked. Limits that you typed and did not save stay, and Save asks before it overwrites the file. When the file is gone, its limits stay in the box and are not saved. Press **Save** to keep them: after a crash only limits that you typed come back.

## Start a new flying day
Drag the folder of the day onto the window, or its logs all at once: the whole folder is opened, and Pilot says how many logs it has. Logs from more than one folder are not opened together, because the limits and the names belong to one folder. One log opens as a single flight.

If the folder has no `limits.txt`, a strip above the empty box names the nearest earlier folder: "No limits in this folder. The folder day-23 (last changed 2026-12-23) has 8 limits." When the name of the folder has a date, that is the day. **Use these limits** puts them into the box, with `# From day-23/limits.txt` as the first line, and the flights are checked at once. **Show others** lists up to three earlier folders. Nothing is taken over without your click. The limits are not saved until you press **Save**, which writes `limits.txt` into the folder of today. The file of the earlier day is never changed. While the cursor is in the box, **Ctrl+Z** takes them out again.

Earlier folders are those beside this one with a date in the name or the same name with a lower number, and those that you opened lately. A folder beside this one with another kind of name is not looked into.

To try it: on the **Examples** page, open **Morning of a new flying day**. It is example data, not real flights.

## Since the last good flight
A flight failed a limit. What is different since it last passed? In **Check folder of logs**, pick the flight that failed, then press the tab **Since the last good flight** (the other tab is **Curve**).

The tab says in one sentence which flight was the last good one (it passed every limit that was checked on it, with nothing Not checked), how long before it was, and what differs. Under it: the limits of both flights side by side with both answers; the flights between the two that did not pass everything, each with its reason; what the vehicle logbook has from that time (`vehicle.toml` in the same folder: work done, and parts that were new); firmware and hardware, was and now (two builds of one version count as two); the settings that differ with both values; sensor calibration values on one line with the count, and values that the vehicle writes itself (such as PX4's flight counter), both apart and quieter; settings that changed during a flight; and what could not be compared, each with its reason.

Only flights of the same aircraft are used (PX4 logs carry an id; when one log has none, the page says it does not know). Flights are ordered by the GPS time in the log, or else by a date and time in the file name; a date alone orders only different days. A flight whose order is not known is left out, and said. Pilot shows what is different. It does not say what caused the failure, and when the firmware differs too, a value may have come with it. A good flight is one that passed its limits. When Pilot found a problem in it that no limit asked about, such as a failsafe, the sentence says that too.

No good flight in the folder of today? The tab offers the nearest earlier folder: **Look in day-23 (6 logs)**. Pilot reads those logs one after the other and checks them against the limits of today, not against those of that day. **Stop** leaves the page as it was. The good flight is then named with its folder, such as `day-23/flight-06.ulg`, and the page says that it is from there. If that folder has none either, the page gives the reason for each flight and offers the next one, up to three folders. The list, the counts, the headline and the saved report of today do not change. If only the earlier folder has a `vehicle.toml`, its logbook is used, and the page says so. When you change a limit, the comparison is thrown away, because the earlier flights were not checked against it.

On the command line: `pilot flights FOLDER --since flight-012.ulg` (add `--json`). The exit code is that of the day. The report has the same section for each flight that failed, with at most 40 settings on the page and all of them in the workbook.

### Keep a result
`pilot flights FOLDER --keep FOLDER/kept-result.json` keeps the result: every check with its answer, the hash of every log, and the version of Pilot. Later, `pilot flights FOLDER --kept FOLDER/kept-result.json` checks the folder anew and says which kept checks no longer count, and why: the log has changed, is gone or cannot be read, the limit is not there any more, the version is another one, or the same log and limit give another answer. A log with a new name still counts. A kept file is not written over, and it is no signature: a person can change it. In the window, click **Keep result**. The next time you open the folder, the page says under the result what still counts.

## Keys
| Key | Does |
|---|---|
| Ctrl+D | Check folder of logs… |
| Ctrl+O | Open file… |
| Up, Down | Next flight in the list of a folder |
| Enter | Open the marked flight |
| Ctrl+B | Vehicle logbook… |
| Ctrl+L | Preflight checklist |
| Ctrl+Shift+O | Compare with a flight or an OpenRocket file… |
| Ctrl+S | Save |
| Ctrl+E | Save report…, the full one for a folder |
| Ctrl+Shift+E | Save one page…, for a folder |
| Ctrl+Alt+S | Versions of this project… |
| Ctrl+Z, Ctrl+Shift+Z | Undo, redo |
| F | Show the whole flight |
| N | Next finding |
| Ctrl+, | Settings |

On a Mac, Cmd takes the place of Ctrl. [All settings and keys](settings.md).

## Recordings of robots
`.mcap` files, ROS 1 `.bag` files and ROS 2 `.db3` files open like a flight. The numbers of every topic are signals, without lists of more than 32 values, such as pictures and scans. Roll, pitch and yaw are calculated from quaternions. Pilot reads messages of ROS 1, ROS 2, protobuf and JSON. A topic that cannot be decoded is listed with the reason. `flights`, `flight`, `compare`, `find`, `derive`, `monthly`, `launch` and the checks of one log name it beside their answer. A limit on a topic that was read in full can still pass. When a recording has one topic name twice and Pilot can read only one of the two, a limit on that topic is Not checked. A limit that the numbers do not keep is still a FAIL. Bags compressed with bz2 are not supported yet.

**Large recordings.** A recording can be larger than the memory of the computer. Pilot reads it from the disk in parts. It does not read attachments, or messages of a topic that it cannot decode. This works in the window for a folder under **Checks**, and in `flights`, `flight`, `compare`, `report`, `limits`, `kml` and `derive`. These still have a limit of 2 GB:
- One recording that you open by itself in the window.
- The commands that check one log with a file of limits beside it, such as `track`, `rate` and `vibe`.
- `launch`, `descent`, `logbook`, `params` and `share`, and commands that write the hash of the log into their answer.
- Every other kind of log (`.ulg`, `.bin`, `.tlog`, tables).

The numbers of a recording can use up to 2 GB of memory, which is 125 million numbers. While it reads, Pilot needs more memory than that. A recording with more numbers is not read, and the message names its largest topic. Make a copy without that topic, or record shorter files. In `.mcap` and `.bag` files, the descriptions of the messages and the metadata count too. Only a damaged file has so much of them, and the message then says which of the two it is.

Stop the recorder before you check a recording. If the file changes while Pilot reads it, Pilot refuses it. On Windows, Pilot also refuses a recording that a program has open to write to it, and no program can write to it, move it or delete it until Pilot has read it.

**A recording that is not whole.** When a part of a recording is damaged or missing, Pilot reads the rest and says what is wrong. A limit that fails in the rest is a FAIL. Every other limit is Not checked, because the missing messages can be the ones that fail it. That goes for:
- An `.mcap` file or a `.bag` file with a damaged record or a missing end.
- An `.mcap` file with a wrong checksum (CRC). The messages of a chunk with a wrong checksum are not used. A checksum of 0 means that the recorder did not write one, and changes nothing.
- An `.mcap` file with fewer messages or chunks than it says it has, and a `.bag` file with fewer messages than its index names.
- A `.db3` file whose index of times does not name each message of its table once.
- A `.db3` file with messages that cannot be read, or with a `-wal` file beside it that is not empty. The recorder was then not closed, and a part of the recording is in the second file. Put both files in one folder, open the `.db3` file with a program that can write it, such as `sqlite3`, and enter `PRAGMA wal_checkpoint(TRUNCATE);`. Then check it again.

A `.db3` file over 2 GB that is cut is not read at all, so every limit on it is Not checked. Copy it again.

When only some messages of one topic cannot be read, only the limits on that topic are Not checked. When only the end of a recording is missing, a check with a `Span` that ends before that still counts.

An ArduPilot `.bin` log or a telemetry log (`.tlog`) with damaged bytes inside is treated the same way. Zeros at the end of a `.bin` log are not damage. In a telemetry log, Pilot does not use a message whose checksum is wrong.

The battery comes from a `BatteryState` topic. Its `cell_voltage` list gives Cell voltage, the lowest cell at each moment. A cell that is NaN there is one that the robot does not know: a limit on the cells is then Not checked, unless a cell that is known fails it. That also goes for a cell that is NaN only for the first seconds. When the pack has more than half a cell over the sum of the cells in the list, the log does not have every cell, and the limit is Not checked too. Zeros at the end of the list are not counted as cells when the others add up to the pack. Without a sensor for each cell, some autopilots write the voltage of the whole pack in the first place of the list: Pilot then checks Battery voltage, and Cell voltage is Not checked. A second `BatteryState` topic is Battery voltage 2 and Cell voltage 2, in the order of the names of the topics. A recording does not show a takeoff, so write `over the whole log` above the limits.

## Raw MAVLink messages
`pilot mavlink FLIGHT.tlog` lists every message of a telemetry log: who sent it, how many and how often. With `--id 30` it shows the messages with that number one by one, with their time, their bytes in hex and their fields.

Without more, Pilot knows the fields of nine messages: HEARTBEAT (0), SYS_STATUS (1), PARAM_VALUE (22), GPS_RAW_INT (24), ATTITUDE (30), GLOBAL_POSITION_INT (33), SERVO_OUTPUT_RAW (36), VIBRATION (241) and STATUSTEXT (253). Every other message is a number and hex.

For all the others, give Pilot the MAVLink definition that your vehicle was built from:

```
pilot mavlink FLIGHT.tlog --definition ardupilotmega.xml --id 147
```

- The file is in the `message_definitions` folder of MAVLink, or it is your own. The files that it names in `<include>` have to be beside it. Pilot downloads nothing.
- Each field has its value as it was sent, with the unit of the definition, such as `mV` or `cdegC`, and the name of the value when it is one of a list. A single value that the definition calls invalid has "not known" beside it. In a list the numbers are shown as they were sent.
- Pilot works out a number from the names and types of the fields (CRC_EXTRA) and compares the checksum of each packet with it. When they do not fit, the vehicle used a different version of the message or the packet is damaged. Pilot does not decode it then, and the command ends with 5.
- A vehicle that is newer than the definition can send more fields at the end of a message. Pilot says how many bytes it did not decode.
- A message that is not in the files either stays a number and hex, and the last line names it.
- Limits and curves of a `.tlog` do not use the definition. They come from the nine messages.

## Preflight checklist
**Preflight checklist** has four examples: multirotor, aircraft, small rocket, and a test card. Click an item when it is done, enter the number if one is needed, or enter why it was not done. **Not met** on the right lists what is open.

**Save record** writes a text file. **Edit checklist** shows the text of the checklist: a line with `!` is required, and `Battery >= 4.1 V` asks for a number and checks it.

The record shows what was checked. The decision to fly is yours.

## Vehicle logbook
**Vehicle logbook…** opens the folder with the logs of one vehicle. It shows every flight, the flight hours, and the hours of each part. Logs that do not show the flight time, such as those of a robot or a Betaflight table, are counted separately, and a part is then Not checked until it is due. The logbook does not count the hours of a raw Betaflight log (`.bbl`, `.bfl`). With a day in its name, such as `2026-12-05 a.bbl`, it makes only the parts from that day or before Not checked. Without a day in its own name it is listed as not searched, also when its folder has a day, and every part is Not checked until it is due. Pilot does not notice other files that it cannot read as a flight, such as a text `.log`. Parts and maintenance are saved in `vehicle.toml` in that folder. You can edit the file by hand: Pilot keeps the rest of it and your comments. **Ctrl+Z** undoes the last entry or removal. Two copies of a log count as one flight. The day of a flight is the one in the name of its file. The day of its folder counts only when the GPS time in the log agrees with it, since a folder can have the day of a copy or of the build. A log without a GPS time counts by its folder only under the names that PX4 itself gives, such as `2026-12-10/14_02_10.ulg`, which are in UTC: do not move such a file into a folder with a different date. With no day in any name, the GPS time gives the day, by the time zone of your computer. When only a folder or the date of the file gives the day, or the flight was before the part here and on its first day in another time zone, and that could hide hours of a part up to its limit, the part is Not checked: write the day in the name of the file. `pilot monthly` is Not checked in the same way when it was a different month somewhere on earth at the time of the flight: from 10:00 UTC on the last day of a month to 12:00 UTC on the first.

To add a part, type its name and then its service interval in flight hours, such as `Propellers 25` or `Propellers 25 h`, and press Enter. The line under the box says before that how it will be read. For a name that ends in a number and has no interval, type a 0 after it: `Motor 2 0`. Other units, such as flights, are not read. A part whose interval stands only in its name is Not checked: write `hours = 25` under it in `vehicle.toml`. **Replaced today** restarts the hours of a part and adds a maintenance entry, and one **Ctrl+Z** takes back both.

## Flight report and parameters
**Save report…** writes one web page, or Markdown when the name that you type ends in `.md`: flight data, altitude and battery, findings, and what was not checked. If you compare two flights, it lists the parameters that differ. If a list is too long for the page, the page says how many more there are.

In **Parameters**, **Compare with parameter file…** compares the flight with a parameter file, and **Export…** writes the parameters of this flight. When parameters changed during the log there are two buttons, for the values at the start and at the end of the log. A file with sensor calibrations or device IDs begins with a warning that it is for this vehicle only. What cannot be written with confidence is refused, with the reason.

## Mass from Statics
Select an item under **Payload and systems**, then **Use mass from a Statics part…** and choose a `.part` file saved in Statics. When the part is changed and saved in Statics, the aircraft has the new mass as soon as you return to Pilot.

## Command line
```
pilot flight LOG
pilot flight LOG --json
pilot report LOG OUT.html [BEFORE]
pilot book FOLDER
pilot flights FOLDER
pilot step LOG
pilot vibe LOG
pilot gps LOG
pilot track LOG
pilot compare A B
pilot compare A B --limit vehicle_attitude.roll:-30:30 --json
```
`flight` ends with 1 if there was a problem in the flight, so a script can stop there.

`compare` compares the new flight B with the old flight A. Two autopilot logs are aligned at takeoff. A table keeps its own time; a `timestamp` column in whole numbers needs its unit in the name, such as `timestamp (ms)`, unless its steps can only be PX4's microseconds. The output has the failed limits first, then the largest differences of the main signals: altitude, roll, speed, battery, motors. `--json` gives all numbers. A limit has a signal, a minimum and a maximum, and one of them may be empty. It ends with 3 if B fails a limit, and with 2 if B does not have the signal: a limit that was not checked never passes silently. A limit on a signal with a gap in the new flight is Not checked, with the time of the gap. When no difference is seen, it ends with 5 if a topic of a recording or a message kind of a log could not be read, because the two flights may differ there. If all messages of the topics that cannot be decoded are the same in both recordings, byte for byte, it says so and can end with 0.

In a recording of a robot, text, lists of more than 32 values and numbers after the first 20,000 signals are not signals. When one signal has two numbers at the same moment, only the later one is in it. When no difference is seen, `compare` reads both files once more and compares the messages of the topics that have such values, byte for byte. If they are not the same, it ends with 5 and names the topics. Compare those topics in a program that shows the messages. With `--tol`, two recordings that are not exact copies usually end with 5 for this reason, because most messages of ROS have text in them.

## How it was checked
Pilot was run on 24 real logs: 19 from PX4, from its public database and its tools, and 5 from ArduPilot. It flagged all six that their owners had marked as crashes. It helps you review a log. It does not prove that a vehicle is fit to fly.
