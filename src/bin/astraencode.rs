//! astraencode encode TEXT        the bits of TEXT, as 0s and 1s
//! astraencode decode BITS        the text of BITS
//! astraencode measure [FLOOR]    for each line of standard input: its bits, and whether it
//!                                decodes back ("ok" or "MISMATCH"), tab-separated

use std::io::{self, BufRead, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("encode") if args.len() == 2 => {
            let bits = astraencode::encode(&args[1]);
            println!("{}", bits.iter().map(|&b| if b { '1' } else { '0' }).collect::<String>());
        }
        Some("decode") if args.len() == 2 => {
            let bits: Vec<bool> = args[1].chars().filter(|c| !c.is_whitespace()).map(|c| c == '1').collect();
            match astraencode::decode(&bits) {
                Ok(text) => println!("{text}"),
                Err(e) => {
                    eprintln!("astraencode: cannot decode: {e:?}");
                    return ExitCode::FAILURE;
                }
            }
        }
        Some("measure") if args.len() <= 2 => {
            let floor = args.get(1).map_or(Ok(None), |f| f.parse().map(Some));
            let Ok(floor) = floor else {
                eprintln!("astraencode: FLOOR must be a number");
                return ExitCode::FAILURE;
            };
            let out = io::stdout();
            let mut out = out.lock();
            for line in io::stdin().lock().lines() {
                let line = line.expect("reading standard input");
                let (bits, back) = match floor {
                    None => {
                        let b = astraencode::encode(&line);
                        let back = astraencode::decode(&b);
                        (b, back)
                    }
                    Some(f) => {
                        let b = astraencode::encode_with(&line, f);
                        let back = astraencode::decode_with(&b, f);
                        (b, back)
                    }
                };
                let ok = if back.as_deref() == Ok(line.as_str()) { "ok" } else { "MISMATCH" };
                writeln!(out, "{}\t{ok}", bits.len()).expect("writing standard output");
            }
        }
        _ => {
            eprintln!("usage: astraencode encode TEXT | decode BITS | measure [FLOOR] < lines");
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
