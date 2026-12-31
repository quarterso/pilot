# Pilot

Pilot is a desktop app for flight, written in Rust. It reads PX4 and ArduPilot flight logs, checks them against limits, compares flights, and models small aircraft and rockets. It also has a command line, `pilot`. It needs no account.

## How far it is

From our own list of the daily and weekly jobs of this field, as of 14 to 16 December 2026. "Works" means done from start to end in the app and checked by a test, a second program or by hand. It does not mean an engineer has used it. Later changes are not all in this list, and some were never run.

**Works:** opening PX4 logs (19 real logs) and ArduPilot logs (5 real logs), both changed since and not all read again; preflight checklist; shape, balance, stall and range of an aircraft; mass list; trim; small rocket design, height and landing; comparing two flights; test cards.

**Partly:** ROS bags and MCAP (no recording of a real robot); limits for a flight; reading and keeping parameters; vibration; vehicle records; flight report; maintenance log.

**Not there:** running the autopilot in simulation, explaining a parameter, tuning a controller, root locus and Bode, mission planning, replay in 3D, wind and failures in simulation.

## What is not proven

- **This is pre-release software, built with Claude Code.** No engineer outside the project is known to have used it for real work. Do not rely on an answer without your own check.
- This copy was built and its tests were run on 30 December 2026 on Ubuntu under Windows (WSL). It has not been tried by a person on Windows or macOS, and the ten minute try below has not been run on it.
- **No rocket motor file is included**, because the one we had came without a licence. A design that carries its own thrust curve still flies, and `pilot motor FILE.eng` and `--motors FILE.eng` read your own files. The sample rockets are not flown.
- Some tests need files that are not in this repository. They were removed, and other tests may fail for the same reason.

The app answers PASS, FAIL or Not checked. Something that is missing or cannot be read is meant to show as Not checked, never as a pass. If you see otherwise, that is a bug. What it never checks is in [docs/guide/pilot-limits.md](docs/guide/pilot-limits.md).

## Install

Downloads are under [Releases](../../releases). If there are none yet, build the app as shown below.

| System | File | Steps |
|---|---|---|
| Windows 10 or 11, 64 bit | `Pilot-VERSION-windows-x64.exe` | Run it. It installs for you only and needs no administrator |
| The same, without installing | `Pilot-VERSION-windows-x64.zip` | Unpack it and open `Pilot\Pilot.exe`. Keep the folder together |
| macOS 12 or newer | `Pilot-VERSION-macos-arm64.dmg` for Apple Silicon, `-macos-x64.dmg` for Intel | Open it and drag Pilot to Applications |
| Linux, 64 bit, glibc 2.35 or newer | `Pilot-VERSION-linux-x64.tar.gz` | Unpack it and start `Pilot/Pilot`. `./add-to-menu.sh` in that folder adds it to your menu. You need a Vulkan driver |

**The builds are not signed.** Windows and macOS cannot tell who made them, and they warn you:

- **Windows** shows "Windows protected your PC" (SmartScreen). Choose **More info**, then **Run anyway**.
- **macOS** says that Apple could not verify the app (Gatekeeper). Close the message with **Done**. Open **System Settings**, **Privacy & Security**, scroll down, and choose **Open Anyway** beside Pilot. You do this once for each version.

That allows this one app. Leave SmartScreen and Gatekeeper switched on. Take the file only from the Releases page of this repository, and compare it with `SHA256SUMS` there: `Get-FileHash FILE` on Windows, `shasum -a 256 FILE` on macOS, `sha256sum FILE` on Linux. If you see a different warning, or a virus scanner removes the file, do not go around it: open an issue.

## Build

You need Git and [rustup](https://rustup.rs). The system packages for Linux, Windows and macOS are in [BUILD.md](BUILD.md).

    cargo app

This is short for a release build of the window and the command line. Do not add `--locked`: the lock file was trimmed from a larger workspace, and Cargo drops what is not needed on the first build. The versions that stay do not change.

## Try it in ten minutes

After the build, start `target/release/pilot-app`.

1. On the first page click **Try an example**. A made-up test day opens, with three logs and their limits.
2. The failed flight is the first row, and the curve under the list has the limit in it.
3. Click **Save one page…**.

Before you load anything Pilot wrote onto a vehicle, read it line by line.

## More

The guide starts at [docs/guide](docs/guide/README.md). To send a change, read [CONTRIBUTING.md](CONTRIBUTING.md). The licence is Apache 2.0, in [LICENSE](LICENSE), with [NOTICE](NOTICE).
