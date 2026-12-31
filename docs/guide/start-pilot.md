# Pilot: getting started

> Downloads, when there are any, are under Releases. How to install one is under Install in the [README](../../README.md). To build the app yourself, see [BUILD.md](../../BUILD.md).

Pilot is the app for flight: find where a limit was crossed in a log, and when.

## Install: a plain folder
Nothing is installed and no administrator is needed. To remove Pilot, delete the folder. If you added it to the Start menu of Windows, delete that entry too: right-click it, **Open file location**. Your settings stay, [see where](settings.md#files). You need no account.

| System | Steps | The warning, because nothing is signed yet |
|---|---|---|
| Windows 10 or 11, 64 bit | Right-click the zip, **Properties**, tick **Unblock** if it is there. Unpack. Open `Pilot\Pilot.exe` | "Windows protected your PC": **More info**, **Run anyway** |
| macOS 12 or newer | Open the `.dmg`, drag the app to Applications. Open `Pilot.app` | macOS says it cannot check the app: **System Settings**, **Privacy & Security**, **Open Anyway** |
| Linux with a desktop | Unpack. In a terminal: `chmod +x Pilot/Pilot`, then `./Pilot/Pilot` | None |

Run only what you got from us. Check it first with `SHA256SUMS` from the same page ([how](start.md#check-the-download)).

## Your first task
1. On the first page click **Try an example**. A made-up test day opens, with three logs and their limits.
2. The failed flight is the first row, and the curve under the list has the limit in it.
3. Click **Save one page…** (`Ctrl+Shift+E`). The page has the failed flight, what changed since the last good one, and a box for the decision.

Before you load anything Pilot wrote onto a vehicle, read it line by line.

## Next
[Pilot: how to](pilot.md) · [what it never checks](pilot-limits.md) · [every command](commands-pilot.md)

An answer looks wrong? [Tell us](report.md). Every check says PASS, FAIL or Not checked, and Not checked is never a pass.
