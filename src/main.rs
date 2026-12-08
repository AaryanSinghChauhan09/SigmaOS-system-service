#![forbid(unsafe_code)]
// SPDX-License-Identifier: GPL-3.0-or-later
//! sigmaos-system-service — systemd unit-file catalog tool.

use std::process::ExitCode;
use system_service as lib;

fn usage() -> ! {
    eprintln!("usage: sigmaos-system-service <cmd> [args]");
    eprintln!("  stats               state counts");
    eprintln!("  state <state>       list units in a state");
    eprintln!("  enabled             units enabled at boot");
    eprintln!("  masked              masked units");
    eprintln!("  search <needle>     substring search");
    eprintln!("  get <unit>          show one unit");
    eprintln!("  is-enabled <unit>   live systemctl is-enabled");
    std::process::exit(2);
}

fn print_entries(v: Vec<&lib::CatalogEntry>) {
    for e in v {
        let preset = e.preset.as_deref().unwrap_or("-");
        println!("{:<45} {:<18} {}", e.unit_file, e.state, preset);
    }
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        usage();
    }
    match args[1].as_str() {
        "stats" => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            println!("{} unit files", c.len());
            for (s, n) in c.state_counts() {
                println!("  {:<18} {}", s, n);
            }
            ExitCode::SUCCESS
        }
        "state" if args.len() == 3 => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            let st = lib::UnitState::parse(&args[2]);
            let v = c.by_state(st);
            if v.is_empty() {
                println!("no units in state {}", st);
            } else {
                print_entries(v);
            }
            ExitCode::SUCCESS
        }
        "enabled" => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            print_entries(c.enabled_at_boot());
            ExitCode::SUCCESS
        }
        "masked" => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            print_entries(c.masked());
            ExitCode::SUCCESS
        }
        "search" if args.len() == 3 => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            print_entries(c.search(&args[2]));
            ExitCode::SUCCESS
        }
        "get" if args.len() == 3 => {
            let c = match lib::load_catalog() {
                Ok(c) => c,
                Err(e) => {
                    eprintln!("error: {e}");
                    return ExitCode::FAILURE;
                }
            };
            match c.get(&args[2]) {
                Some(e) => {
                    println!("{}", e.unit_file);
                    println!("  state:  {}", e.state);
                    println!("  preset: {}", e.preset.as_deref().unwrap_or("-"));
                    println!("  boot:   {}", e.state.enabled_at_boot());
                    ExitCode::SUCCESS
                }
                None => ExitCode::FAILURE,
            }
        }
        "is-enabled" if args.len() == 3 => match lib::is_enabled(&args[2]) {
            Some(s) => {
                println!("{s}");
                ExitCode::SUCCESS
            }
            None => ExitCode::FAILURE,
        },
        _ => usage(),
    }
}
