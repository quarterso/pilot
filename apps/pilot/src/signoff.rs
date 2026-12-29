//! The names under a test day's page: who flew, who checked, who approved. They are kept in a plain text file beside the
//! logs, so Git shows who changed them. The decision is not kept anywhere: a person ticks it on the page.

use quarter_report::{Sign, Signer};

/// The file beside the logs and the limits.
pub const FILE: &str = "signoff.txt";

/// The three roles of the page, in the order of its lines.
pub const ROLES: [&str; 3] = ["Flown by", "Checked by", "Approved by"];

/// A line of the same file that is no name: what a person wants done before the next flight. It stands on the one page.
pub const NEXT: &str = "Next step";

/// What is written for each role: the name, and the date when it is known. Empty when nobody wrote it.
pub type Names = [(String, String); 3];

/// Reads the lines `Flown by: Ana Ruiz` or `Checked by: Ben Lee | 2026-12-18`. A line that is not one of the three roles is
/// ignored, and a role that is not there stays empty.
pub fn read(text: &str) -> Names {
    read_as(&ROLES, text)
}

/// The same for another page with three roles, such as the weight and balance sheet.
pub fn read_as(roles: &[&str; 3], text: &str) -> Names {
    let mut out: Names = Default::default();
    for line in text.lines() {
        let Some((role, rest)) = line.split_once(':') else { continue };
        let Some(i) = roles.iter().position(|r| r.eq_ignore_ascii_case(role.trim())) else { continue };
        let (name, date) = rest.split_once('|').unwrap_or((rest, ""));
        out[i] = (name.trim().into(), date.trim().into());
    }
    out
}

/// The file as it is written. A role without a name is still a line, so that the file shows what can be filled in.
pub fn write(n: &Names) -> String {
    write_as(&ROLES, n)
}

pub fn write_as(roles: &[&str; 3], n: &Names) -> String {
    roles.iter().zip(n).map(|(r, (name, date))| if date.is_empty() { format!("{r}: {name}\n") } else { format!("{r}: {name} | {date}\n") }).collect()
}

/// The names to write when a page is signed again: what somebody typed into a box, and for a box that nobody changed,
/// what stands in the file now. `shown` is what each box was given from the file. The dates are always the file's.
pub fn merged(file: &Names, shown: &[String; 3], typed: &[String; 3]) -> Names {
    std::array::from_fn(|i| {
        let name = if typed[i] == shown[i] { &file[i].0 } else { &typed[i] };
        (name.clone(), file[i].1.clone())
    })
}

/// The file with the names written into it: in the lines of the roles that are there, else at its end. Every other line
/// stays.
pub fn with_names(text: &str, n: &Names) -> String {
    let lines: Vec<String> = write(n).lines().map(String::from).collect();
    let (mut out, mut done) = (vec![], [false; 3]);
    for l in text.lines() {
        match l.split_once(':').and_then(|(role, _)| ROLES.iter().position(|r| r.eq_ignore_ascii_case(role.trim()))) {
            Some(i) if !done[i] => {
                out.push(lines[i].clone());
                done[i] = true;
            }
            // A role written twice: the one above holds the name now.
            Some(_) => {}
            None => out.push(l.to_string()),
        }
    }
    out.extend((0..3).filter(|i| !done[*i]).map(|i| lines[i].clone()));
    out.join("\n") + "\n"
}

fn is_next(line: &str) -> bool {
    line.split_once(':').is_some_and(|(what, _)| NEXT.eq_ignore_ascii_case(what.trim()))
}

/// The next step that somebody typed. Empty when there is none.
pub fn next_step(text: &str) -> String {
    text.lines().find(|l| is_next(l)).and_then(|l| l.split_once(':')).map(|(_, step)| step.trim().to_string()).unwrap_or_default()
}

/// The file with this next step in it: in its line when there is one, else at the end. Every other line stays.
pub fn with_next(text: &str, next: &str) -> String {
    let line = format!("{NEXT}: {next}").trim_end().to_string();
    let (mut out, mut done): (Vec<String>, bool) = (vec![], false);
    for l in text.lines() {
        if !is_next(l) {
            out.push(l.into());
        } else if !done {
            out.push(line.clone());
            done = true;
        }
    }
    if !done && !next.is_empty() {
        out.push(line);
    }
    out.join("\n") + "\n"
}

/// The block that the page ends with.
pub fn block(n: &Names) -> Sign {
    block_as(&ROLES, n)
}

pub fn block_as(roles: &[&str; 3], n: &Names) -> Sign {
    Sign { signers: roles.iter().zip(n).map(|(r, (name, date))| Signer { role: (*r).into(), name: name.clone(), date: date.clone() }).collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_written_and_read_back() {
        let n: Names = [("Ana Ruiz".into(), String::new()), (String::new(), String::new()), ("Cy Doe".into(), "2026-12-18".into())];
        let text = write(&n);
        assert_eq!(text, "Flown by: Ana Ruiz\nChecked by: \nApproved by: Cy Doe | 2026-12-18\n");
        assert_eq!(read(&text), n);
        assert_eq!(read("nothing: here\nflown by:  Ana \n")[0].0, "Ana");
        assert_eq!(read("")[1], Default::default());
    }

    #[test]
    fn the_next_step_is_one_more_line_and_nothing_else_changes() {
        let was = "# after debrief\nFlown by: Ana Ruiz\nApproved by: Cy Doe | 2026-12-18\n";
        let now = with_next(was, "Fly flight 3 again: gains at 6.5");
        assert_eq!(now, format!("{was}Next step: Fly flight 3 again: gains at 6.5\n"));
        assert_eq!(next_step(&now), "Fly flight 3 again: gains at 6.5");
        assert_eq!(read(&now), read(was), "it is no name");
        assert_eq!(next_step(&with_names(&now, &read(was))), "Fly flight 3 again: gains at 6.5", "writing the names keeps it");
        assert_eq!(with_next(&now, "Weigh it"), format!("{was}Next step: Weigh it\n"));
        assert_eq!((with_next(&now, ""), next_step(&with_next(&now, ""))), (format!("{was}Next step:\n"), String::new()));
        assert_eq!((with_next(was, ""), next_step(was), with_next("", "Weigh it")), (was.to_string(), String::new(), "Next step: Weigh it\n".to_string()));
    }

    #[test]
    fn the_block_has_the_three_roles_and_no_decision() {
        let b = block(&Default::default());
        assert_eq!(b.signers.iter().map(|s| s.role.as_str()).collect::<Vec<_>>(), ROLES);
        assert!(b.signers.iter().all(|s| s.name.is_empty() && s.date.is_empty()));
    }
}
