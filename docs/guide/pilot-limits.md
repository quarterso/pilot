# Pilot: what it never checks

A PASS from Pilot is about the lines you wrote and the files you gave it. It is not a sign-off.

- That a vehicle is fit to fly, or a rocket fit to launch.
- Why something happened. It shows when a limit was crossed. `diagnose` weighs only the causes that you wrote.
- A peak between two samples of a log.
- A sensor that is wrong but still changes, when no limit of yours catches it.
- In `limits.txt`, all the seconds beyond a limit added up. `Roll -30..30 deg for 2 s` looks at each crossing alone: it FAILS when one of them is longer than 2 s, and ten of 1 s each still pass. A `mean` takes no seconds.
- A limit for a flight mode outside that mode. `Altitude max <= 50 m in Loiter` looks only at the time in Loiter. If the vehicle was never in Loiter, the answer is Not checked.
- In a limit with joined conditions, what a signal did between two of its samples. It is read there on a straight line. A cell voltage with one sample a second does not show a dip of half a second, and a current with 50 samples a second beside it does not change that.
- In a formula over the whole log, the first seconds before all of its signals have begun. Up to five seconds are allowed, as for a signal alone.
- Whether a formula is the right one. Pilot checks its units and nothing else.
- Why a trend goes up, and whether it goes on in a straight line. A bearing can get worse slowly for ten flights and fail on the next one. Wind, payload and battery change from flight to flight too, and Pilot does not take them out.
- Whether a review was right, or who wrote it. `review.txt` is plain text, and an accepted FAIL stays a FAIL.
- Whether the vehicle's own settings are the right limits. `pilot limits` copies them into a first `limits.txt`, and a person has to read every line. A height of a geofence is above the home, and Altitude in a limit is above the takeoff. It does not read a distance from the home, an airspeed, `WPNAV_SPEED`, `LOIT_SPEED_MS`, `ATC_ANGLE_MAX` or `MPC_MAN_TILT_MAX`: it lists such settings with their values for you to read.
- In a telemetry log (`.tlog`), the checksums of messages that Pilot does not use, and the time in front of each message, which has no checksum.
- Whether every number in a log is as it was recorded. `.ulg` and `.bin` logs, `.bag` and `.db3` files, and `.mcap` files without a checksum have nothing that shows a wrong digit.
- What is in the attachments of a recording, in its pictures and scans, and in topics that Pilot cannot decode. Pilot does not read them, even when they are most of the file. A limit on a topic that was read in full can still pass. Damage in the topics that were not read can go unnoticed, so the answer names those topics.
- What differs between two recordings in text, in lists of more than 32 values, in numbers after the first 20,000 signals, or in the first of two numbers that one signal has at the same moment. `compare` only says for a topic whether its messages are the same, byte for byte. If they are not, the answer is Not checked, also when the difference has no meaning, such as different fill bytes between two numbers.
- That nobody changed a recording while Pilot read it, in every case. On a Mac and on Linux, Pilot compares the size, the time of writing, the time of the last change and the number of the file (inode) before and after. A disk that keeps no exact times, such as some memory cards and network drives, can hide a change that keeps the size. On Windows no other program on the computer can write to the recording while Pilot reads it, but a different computer may be able to when it is on a network drive. A new name or new permissions during the read count as a change too: check the recording again.
- A `.db3` recording over 2 GB that is cut, and a recording whose numbers, descriptions of messages and metadata need more than 2 GB of memory. That is 125 million numbers. Pilot does not read them and says why.
- The other files of a recording that was split into several. Each file is checked by itself.
- Side boosters, pods, and two kinds of motor in one stage. Stages and clusters are worked only by `stages`, straight up and without wind. **Design rocket** simulates them as one stage with one motor.

Read every parameter that you export before you load it onto a vehicle.

What it could not decide is shown as Not checked, never as a pass. More in [Pilot: how to](pilot.md).
