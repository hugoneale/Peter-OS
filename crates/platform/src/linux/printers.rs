//! Printers, through CUPS, which every Linux desktop uses.

use super::command;
use crate::{Paper, PrintJob, Printer, Result};
use std::process::Stdio;

fn ask(tool: &str, words: &[&str]) -> Option<String> {
    let mut command = command(tool);
    let out = command.args(words).env("LC_ALL", "C.UTF-8").stdout(Stdio::piped()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// Every printer this computer can use, with the usual one first. This can take
/// a few seconds, so not for the drawing thread.
pub fn printers() -> Vec<Printer> {
    let usual = usual();
    let names = ask("lpstat", &["-e"]).unwrap_or_default();
    let mut found: Vec<Printer> = names.lines().filter(|name| is_name(name)).map(|name| look_at(name, usual.as_deref())).collect();
    found.sort_by_key(|printer| !printer.usual);
    found
}

fn usual() -> Option<String> {
    ask("lpstat", &["-d"])?.trim().rsplit_once(": ").map(|(_, name)| name.to_owned())
}

/// Names come from the network, so anything odd is left out.
fn is_name(name: &str) -> bool {
    !name.is_empty() && !name.starts_with('-') && name.chars().all(|c| c.is_alphanumeric() || "-_.@".contains(c))
}

fn look_at(name: &str, usual: Option<&str>) -> Printer {
    let about = ask("lpoptions", &["-p", name]).unwrap_or_default();
    let choices = ask("lpoptions", &["-p", name, "-l"]).unwrap_or_default();
    describe(name, usual == Some(name), &about, &choices)
}

fn describe(name: &str, usual: bool, about: &str, choices: &str) -> Printer {
    let about = pairs(about);
    let value = |key: &str| about.iter().find(|(name, _)| name == key).map(|(_, value)| value.as_str()).unwrap_or_default();
    let shown = [value("printer-info"), &name.replace('_', " ")].into_iter().find(|name| !name.trim().is_empty()).unwrap_or(name).to_owned();
    let choice = |key: &str| choices.lines().find(|line| line.starts_with(key)).unwrap_or_default();
    let trouble = trouble(value("printer-state-reasons"), value("printer-state") == "5");
    Printer {
        id: name.to_owned(),
        name: shown,
        make: value("printer-make-and-model").to_owned(),
        usual,
        ready: trouble.is_none(),
        note: trouble.or_else(|| low(value("printer-state-reasons"))).unwrap_or_else(|| "Ready".into()),
        colour: ["rgb", "color", "cmyk"].iter().any(|kind| choice("ColorModel").split_once(':').is_some_and(|(_, choices)| choices.to_lowercase().contains(kind))) || value("color-supported") == "true",
        both_sides: choice("Duplex").contains("DuplexNoTumble") || value("sides-supported").contains("two-sided"),
    }
}

/// `name=value name='two words'`, as printed by lpoptions.
fn pairs(text: &str) -> Vec<(String, String)> {
    let (mut words, mut word, mut quote, mut escaped) = (Vec::new(), String::new(), None, false);
    for c in text.chars() {
        match (c, quote) {
            _ if escaped => {
                word.push(c);
                escaped = false;
            }
            ('\\', _) => escaped = true,
            ('\'' | '"', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            (c, None) if c.is_whitespace() => words.push(std::mem::take(&mut word)),
            _ => word.push(c),
        }
    }
    words.push(word);
    words.into_iter().filter_map(|word| word.split_once('=').map(|(name, value)| (name.to_owned(), value.to_owned()))).collect()
}

fn trouble(reasons: &str, stopped: bool) -> Option<String> {
    const KNOWN: &[(&str, &str)] = &[
        ("media-empty", "It has no paper. Put some in and it will carry on"),
        ("media-needed", "It has no paper. Put some in and it will carry on"),
        ("media-jam", "Paper is stuck inside it"),
        ("cover-open", "Its lid is open"),
        ("door-open", "Its door is open"),
        ("interlock-open", "Its door is open"),
        ("input-tray-missing", "Its paper tray is out"),
        ("output-area-full", "Take away the paper it has printed"),
        ("marker-supply-empty", "It has run out of ink"),
        ("toner-empty", "It has run out of ink"),
        ("offline", "I can't reach it. Is it switched on?"),
        ("shutdown", "I can't reach it. Is it switched on?"),
        ("connecting-to-device", "I am trying to reach it. Is it switched on?"),
        ("timed-out", "I can't reach it. Is it switched on?"),
        ("paused", "It has been paused"),
    ];
    // A warning does not stop it printing.
    let mut stopping = reasons.split(',').filter(|reason| !reason.ends_with("-warning"));
    let known = stopping.find_map(|reason| KNOWN.iter().find(|(sign, _)| reason.starts_with(sign)));
    known.map(|(_, words)| (*words).to_owned()).or_else(|| stopped.then(|| "It has stopped. Try switching it off and on again".into()))
}

fn low(reasons: &str) -> Option<String> {
    let low = |sign| reasons.contains(sign);
    if low("marker-supply-low") || low("toner-low") {
        Some("Ready, but the ink is getting low".into())
    } else if low("media-low") {
        Some("Ready, but the paper is getting low".into())
    } else {
        None
    }
}

/// Sends the pages. Gives back a name for the job.
pub fn print(job: &PrintJob, paper: &Paper) -> Result<String> {
    if !is_name(&job.printer) {
        return Err("I don't know that printer.".into());
    }
    let sides = if job.both_sides { "sides=two-sided-long-edge" } else { "sides=one-sided" };
    let copies = job.copies.clamp(1, 99).to_string();
    let mut print = command("lp");
    print.args(["-d", &job.printer, "-n", &copies, "-t", &job.title.chars().filter(|c| !c.is_control()).take(80).collect::<String>()]);
    print.args(["-o", "media=A4", "-o", "fit-to-page", "-o", sides]);
    if !job.colour {
        print.args(["-o", "print-color-mode=monochrome", "-o", "ColorModel=Gray"]);
    }
    print.arg("--").arg(paper.file).env("LC_ALL", "C.UTF-8").stdout(Stdio::piped());
    let out = print.output().map_err(|_| "The part of the computer that prints is missing. A helper can install “cups”.".to_owned())?;
    // "request id is Kitchen-12 (1 file(s))"
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    let id = said.split_whitespace().find(|word| word.starts_with(&format!("{}-", job.printer)));
    match id {
        Some(id) if out.status.success() => Ok(id.to_owned()),
        _ => Err("The printer did not accept it. Please check that it is switched on, then try again.".into()),
    }
}

/// Whether a job is still waiting or being printed.
pub fn is_printing(job: &str) -> bool {
    ask("lpstat", &["-o"]).is_some_and(|jobs| jobs.lines().any(|line| line.split_whitespace().next() == Some(job)))
}

pub fn stop_printing(job: &str) -> Result<()> {
    if is_name(job) && ask("cancel", &[job]).is_some() { Ok(()) } else { Err("I could not stop it. You can switch the printer off.".into()) }
}

/// Uses this one unless another is chosen.
pub fn set_usual_printer(id: &str) -> Result<()> {
    let set = is_name(id) && ask("lpoptions", &["-d", id]).is_some();
    if set { Ok(()) } else { Err("I could not remember that printer.".into()) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn printers_are_described_plainly() {
        let about = "copies=1 device-uri=ipp://x/ipp/print printer-info='Kitchen printer' printer-make-and-model='HP DeskJet 2700 series' printer-state=3 printer-state-reasons=marker-supply-low-warning,none";
        let choices = "PageSize/Media Size: *A4 Letter\nColorModel/Output Mode: *RGB Gray\nDuplex/Duplex: *None DuplexNoTumble DuplexTumble\n";
        let printer = describe("Kitchen", true, about, choices);
        assert_eq!((printer.name.as_str(), printer.ready, printer.colour, printer.both_sides), ("Kitchen printer", true, true, true));
        assert!(printer.note.contains("ink is getting low"));
        let empty = describe("Old_One", false, "printer-state=5 printer-state-reasons=media-empty-error,paused", "");
        assert_eq!((empty.name.as_str(), empty.ready, empty.colour), ("Old One", false, false));
        assert!(empty.note.contains("no paper"));
        assert!(!is_name("-o") && !is_name("a b") && is_name("HP_DeskJet_2700"));
    }
}
