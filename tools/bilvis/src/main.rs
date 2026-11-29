//! bilvis — host visual SoftISA / blast-chamber debugger (not part of UEFI TCB).

mod decode;
mod server;
mod session;

use std::env;
use std::process;
use std::sync::{Arc, Mutex};

use session::Session;

fn main() {
    let mut args = env::args().skip(1);
    let cmd = args.next().unwrap_or_else(|| "help".into());
    match cmd.as_str() {
        "serve" => {
            // Bind all interfaces so both 127.0.0.1 and localhost (::1) can reach us.
            let mut host = "0.0.0.0".to_string();
            let mut port = 7780u16;
            while let Some(a) = args.next() {
                match a.as_str() {
                    "--host" => host = args.next().unwrap_or(host),
                    "--port" => {
                        port = args
                            .next()
                            .and_then(|p| p.parse().ok())
                            .unwrap_or(port);
                    }
                    "--open" => {
                        env::set_var("BILVIS_OPEN", "1");
                    }
                    other => {
                        eprintln!("unknown flag: {other}");
                        process::exit(2);
                    }
                }
            }
            let addr = format!("{host}:{port}");
            if env::var_os("BILVIS_OPEN").is_some() {
                // Prefer IPv4 loopback URL (matches common xdg-open / Chrome behavior).
                let url = format!("http://127.0.0.1:{port}/");
                let _ = process::Command::new("xdg-open").arg(&url).spawn();
            }
            let session = Arc::new(Mutex::new(Session::new()));
            if let Err(e) = server::serve(&addr, session) {
                eprintln!("bilvis: {e}");
                process::exit(1);
            }
        }
        "help" | "--help" | "-h" => {
            print_help();
        }
        other => {
            eprintln!("unknown command: {other}");
            print_help();
            process::exit(2);
        }
    }
}

fn print_help() {
    eprintln!(
        "\
bilvis — visual SoftISA / chamber debugger (host only)

Usage:
  bilvis serve [--host 127.0.0.1] [--port 7780] [--open]

Opens a neon HUD that drives real bilkrnl-core:
  load job → step/run SoftISA → dispose → chamber_ratify

Not linked into the UEFI kernel; stock verify.sh does not require it.
"
    );
}
