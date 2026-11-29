//! Local HTTP API + static HUD for bilvis.

use std::panic::{catch_unwind, AssertUnwindSafe};
use std::sync::{Arc, Mutex};

use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::session::{Session, Snapshot};

const INDEX: &str = include_str!("../static/index.html");
const CSS: &str = include_str!("../static/style.css");
const JS: &str = include_str!("../static/app.js");

pub fn serve(addr: &str, session: Arc<Mutex<Session>>) -> Result<(), Box<dyn std::error::Error>> {
    let server = Server::http(addr).map_err(|e| format!("bind {addr}: {e}"))?;
    eprintln!("bilvis: HUD at http://127.0.0.1:{}/  (bound {addr})", port_of(addr));
    eprintln!("bilvis: load a job → step/run → dispose → ratify");
    eprintln!("bilvis: keep this process running; closing it → browser 'Failed to fetch'");

    for request in server.incoming_requests() {
        // Never let a handler panic tear down the accept loop (browser then sees Failed to fetch).
        let session = Arc::clone(&session);
        let result = catch_unwind(AssertUnwindSafe(|| dispatch(request, &session)));
        match result {
            Ok(Ok(())) => {}
            Ok(Err(e)) => eprintln!("bilvis: request error: {e}"),
            Err(_) => eprintln!("bilvis: handler panicked; session recovered if poisoned"),
        }
    }
    Ok(())
}

fn port_of(addr: &str) -> &str {
    addr.rsplit(':').next().unwrap_or("7780")
}

fn lock_session(session: &Arc<Mutex<Session>>) -> std::sync::MutexGuard<'_, Session> {
    match session.lock() {
        Ok(g) => g,
        Err(poisoned) => {
            eprintln!("bilvis: recovering poisoned session mutex");
            poisoned.into_inner()
        }
    }
}

fn dispatch(
    request: Request,
    session: &Arc<Mutex<Session>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let url = request.url().to_string();
    let method = request.method().clone();
    let path = url.split('?').next().unwrap_or("/");

    // CORS / preflight so http://localhost vs http://127.0.0.1 both work from the HUD.
    if method == Method::Options {
        return respond_options(request);
    }

    match (&method, path) {
        (Method::Get, "/") | (Method::Get, "/index.html") => {
            respond(request, "text/html; charset=utf-8", INDEX.as_bytes())
        }
        (Method::Get, "/style.css") => {
            respond(request, "text/css; charset=utf-8", CSS.as_bytes())
        }
        (Method::Get, "/app.js") => respond(
            request,
            "application/javascript; charset=utf-8",
            JS.as_bytes(),
        ),
        (Method::Get, "/api/health") => {
            respond(request, "application/json; charset=utf-8", br#"{"ok":true}"#)
        }
        (Method::Get, "/api/state") => {
            let snap = lock_session(session).snapshot();
            respond_json(request, &snap)
        }
        (Method::Get, "/api/jobs") => {
            let snap = lock_session(session).snapshot();
            respond_json(request, &snap.jobs)
        }
        (Method::Post, _) => handle_post(request, path, session),
        _ => {
            let resp = with_cors(
                Response::from_string("not found").with_status_code(StatusCode(404)),
            );
            request.respond(resp)?;
            Ok(())
        }
    }
}

fn handle_post(
    mut request: Request,
    path: &str,
    session: &Arc<Mutex<Session>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut buf = Vec::new();
    std::io::Read::read_to_end(&mut request.as_reader(), &mut buf)?;
    let json: serde_json::Value = if buf.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_slice(&buf).unwrap_or_else(|_| serde_json::json!({}))
    };

    let result: Result<Snapshot, String> = {
        let mut s = lock_session(session);
        match path {
            "/api/load" => {
                let job = json
                    .get("job")
                    .and_then(|v| v.as_str())
                    .unwrap_or("policy");
                s.load(job).map(|_| s.snapshot())
            }
            "/api/step" => s.step().map(|_| s.snapshot()),
            "/api/run" => {
                let max = json
                    .get("max_steps")
                    .and_then(|v| v.as_u64())
                    .unwrap_or(10_000) as u32;
                s.run(max).map(|_| s.snapshot())
            }
            "/api/dispose" => s.dispose().map(|_| s.snapshot()),
            "/api/ratify" => s.ratify().map(|_| s.snapshot()),
            "/api/reset" => {
                s.reset();
                Ok(s.snapshot())
            }
            _ => Err("not found".into()),
        }
    };

    match result {
        Ok(snap) => respond_json(request, &snap),
        Err(e) if e == "not found" => {
            let resp = with_cors(
                Response::from_string("not found").with_status_code(StatusCode(404)),
            );
            request.respond(resp)?;
            Ok(())
        }
        Err(e) => {
            let body = serde_json::json!({ "error": e }).to_string();
            let resp = with_cors(
                Response::from_string(body)
                    .with_status_code(StatusCode(400))
                    .with_header(ctype_json()),
            );
            request.respond(resp)?;
            Ok(())
        }
    }
}

fn header(name: &str, value: &str) -> Header {
    Header::from_bytes(name.as_bytes(), value.as_bytes()).expect("header")
}

fn ctype_json() -> Header {
    header("Content-Type", "application/json; charset=utf-8")
}

fn with_cors<R: std::io::Read>(resp: Response<R>) -> Response<R> {
    resp.with_header(header("Access-Control-Allow-Origin", "*"))
        .with_header(header(
            "Access-Control-Allow-Methods",
            "GET, POST, OPTIONS",
        ))
        .with_header(header(
            "Access-Control-Allow-Headers",
            "Content-Type",
        ))
}

fn respond_options(request: Request) -> Result<(), Box<dyn std::error::Error>> {
    let resp = with_cors(Response::from_data(Vec::new()).with_status_code(StatusCode(204)));
    request.respond(resp)?;
    Ok(())
}

fn respond_json<T: serde::Serialize>(
    request: Request,
    val: &T,
) -> Result<(), Box<dyn std::error::Error>> {
    let body = serde_json::to_vec(val)?;
    respond(request, "application/json; charset=utf-8", &body)
}

fn respond(
    request: Request,
    content_type: &str,
    body: &[u8],
) -> Result<(), Box<dyn std::error::Error>> {
    let resp = with_cors(
        Response::from_data(body.to_vec()).with_header(header("Content-Type", content_type)),
    );
    request.respond(resp)?;
    Ok(())
}
