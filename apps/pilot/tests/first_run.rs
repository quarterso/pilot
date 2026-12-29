//! What a person who opens Pilot for the first time is told: by the readers and by the command line.

mod first_run {
    use std::process::Command;

    use pilot::log::read_bytes;

    /// The text log of ArduPilot is not read. It has to say so and name the file that is read, not fail as a broken table.
    #[test]
    fn a_text_log_of_ardupilot_is_named_and_the_binary_log_asked_for() {
        let text = "FMT, 128, 89, FMT, BBnNZ, Type,Length,Name,Format,Columns\nFMT, 129, 23, PARM, QNf, TimeUS,Name,Value\nPARM, 1, SYSID_THISMAV, 1\n";
        let e = read_bytes(text.as_bytes(), None).unwrap_err().message;
        assert!(e.contains("text log") && e.contains(".bin"), "{e}");
    }

    /// A time that is a clock or a date, or that is left out: the words say what is wrong with it.
    #[test]
    fn a_time_that_is_not_a_number_says_why() {
        let e = read_bytes(b"time,alt_m\n12:00:01,1\n12:00:02,2\n", None).unwrap_err().message;
        assert!(e.contains("line 2") && e.contains("12:00:01") && e.contains("not a number"), "{e}");
        let e = read_bytes(b"time,alt_m\n0,1\n,2\n2,3\n", None).unwrap_err().message;
        assert!(e.contains("line 3") && e.contains("no time"), "{e}");
    }

    /// The message about a missing file of limits tells the person to ask a command for help. That has to work.
    #[test]
    fn every_command_answers_help_with_its_own_usage() {
        for (words, want) in [(&["step", "--help"][..], "usage: pilot step "), (&["vibe", "-h"], "usage: pilot vibe "), (&["flight", "--help"], "usage: pilot flight "), (&["balance", "--help"], "usage: pilot balance "), (&["rocket", "--help"], "usage: pilot rocket ")] {
            let o = Command::new(env!("CARGO_BIN_EXE_pilot")).args(words).output().unwrap();
            let said = String::from_utf8_lossy(&o.stdout);
            assert!(o.status.success(), "{words:?}: {}", String::from_utf8_lossy(&o.stderr).lines().next().unwrap_or(""));
            assert!(said.starts_with(want), "{words:?}: {}", said.lines().next().unwrap_or(""));
            assert!(!said.contains("usage: pilot plane "), "{words:?}: the whole list, not the help of this command");
        }
    }
}
