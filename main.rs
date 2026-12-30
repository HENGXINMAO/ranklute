#[cfg(test)]
mod tests;
mod tune;

use std::error::Error;
use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::process::ExitCode;
use tune::Batch;

const USAGE: &str = "ranklute <cases.json|-> [options]\nranklute <response.json|-> --target ID --k N [--minimum SCORE] [options]\nOptions: [--at 0..10000] [--html new-file.html] [--require-all]\nPrint JSON on stdout. Exit 1 if the selected probe misses a required target under --require-all, 2 on input or I/O errors.";
const SIZE: u64 = 16 * 1024 * 1024;
fn html(json: &str) -> String {
    let safe = json
        .replace('&', "\\u0026")
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    include_str!("viewer.html").replacen("<!--DATA-->", &safe, 1)
}

fn run() -> Result<bool, Box<dyn Error>> {
    let mut args = std::env::args().skip(1);
    let input = args.next().ok_or(USAGE)?;
    if input == "--help" || input == "-h" {
        println!("{USAGE}");
        return Ok(true);
    }
    let (mut probe, mut output, mut gate) = (None, None, false);
    let (mut target, mut k, mut minimum) = (None, None, None);
    while let Some(opt) = args.next() {
        match opt.as_str() {
            "--target" if target.is_none() => target = Some(args.next().ok_or(USAGE)?),
            "--k" if k.is_none() => k = Some(args.next().ok_or(USAGE)?.parse::<usize>()?),
            "--minimum" if minimum.is_none() => {
                minimum = Some(args.next().ok_or(USAGE)?.parse::<f64>()?)
            }
            "--at" if probe.is_none() => probe = Some(args.next().ok_or(USAGE)?.parse::<usize>()?),
            "--html" if output.is_none() => {
                let file = args.next().ok_or(USAGE)?;
                if !file.ends_with(".html") {
                    return Err("use a new .html filename".into());
                }
                output = Some(file);
            }
            "--require-all" if !gate => gate = true,
            _ => return Err(USAGE.into()),
        }
    }
    let reader: Box<dyn Read> = if input == "-" {
        Box::new(io::stdin())
    } else {
        Box::new(File::open(input)?)
    };
    let mut bytes = vec![];
    reader.take(SIZE + 1).read_to_end(&mut bytes)?;
    if bytes.len() as u64 > SIZE {
        return Err("input exceeds 16 MiB".into());
    }
    let src = bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes);
    let batch: Batch = match (target, k, minimum) {
        (None, None, None) => serde_json::from_slice(src)?,
        (Some(id), Some(k), floor) => Batch {
            cases: vec![tune::Case {
                name: "Retrieval response".into(),
                target: id,
                k,
                minimum: floor.unwrap_or(0.2),
                response: serde_json::from_slice(src)?,
            }],
        },
        _ => return Err("raw response mode requires --target ID and --k N together".into()),
    };
    let report = tune::solve(&batch, probe)?;
    let json = serde_json::to_string(&report)?;
    if let Some(path) = output {
        let mut file = OpenOptions::new().write(true).create_new(true).open(path)?;
        file.write_all(html(&json).as_bytes())?;
    }
    writeln!(io::stdout().lock(), "{json}")?;
    Ok(!gate || report.probe_hits == report.cases.len())
}
fn main() -> ExitCode {
    match run() {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::from(1),
        Err(e) => {
            eprintln!("ranklute: {e}");
            ExitCode::from(2)
        }
    }
}
