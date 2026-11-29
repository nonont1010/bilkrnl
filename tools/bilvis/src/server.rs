//! Local HTTP API + static HUD for bilvis.

use std::sync::{Arc, Mutex};

use tiny_http::{Header, Method, Request, Response, Server, StatusCode};

use crate::session::Session;

const INDEX: &str = include_str!("../static/index.html");
const CSS: &str = include_str!("../static/style.css");
const JS: &str = include_str!("../static/app.js");

pub fn serve(addr: &str, session: Arc<Mutex<Session>>) -> Result<(), Box<dyn std::error::Error>> {
    let server = Server::http(addr).map_err(|e| format!("bind {addr}: {e}"))?;
    eprintln!("bilvis: HUD at http://{addr}/");
    eprintln!("bilvis: load a job → step/run → dispose → ratify");

    for request in server.incoming_requests() {
        if let Err(e) = dispatch(request, &session) {
            eprintln!("bilvis: request error: {e}");
        }
    }
    Ok(())
}

fn dispatch(
    request: Request,
    session: &Arc<Mutex<Session>>,
) -> Result<(), Box<dyn std::error::Error>> {
    let url = request.url().to_string();
    let method = request.method().clone();
    let path = url.split('?').next().unwrap_or("/");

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
        (Method::Get, "/api/state") => {
            let snap = session.lock().map_err(|e| e.to_string())?.snapshot();
            respond_json(request, &snap)
        }
        (Method::Get, "/api/jobs") => {
            let snap = session.lock().map_err(|e| e.to_string())?.snapshot();
            respond_json(request, &snap.jobs)
        }
        (Method::Post, _) => handle_post(request, path, session),
        _ => {
            let resp = Response::from_string("not found").with_status_code(StatusCode(404));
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

    let mut s = session.lock().map_err(|e| e.to_string())?;
    let result = match path {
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
    };

    match result {
        Ok(snap) => respond_json(request, &snap),
        Err(e) if e == "not found" => {
            let resp = Response::from_string("not found").with_status_code(StatusCode(404));
            request.respond(resp)?;
            Ok(())
        }
        Err(e) => {
            let body = serde_json::json!({ "error": e }).to_string();
            let resp = Response::from_string(body)
                .with_status_code(StatusCode(400))
                .with_header(ctype_json());
            request.respond(resp)?;
            Ok(())
        }
    }
}

fn ctype_json() -> Header {
    Header::from_bytes(&b"Content-Type"[..], &b"application/json; charset=utf-8"[..]).unwrap()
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
    let resp = Response::from_data(body.to_vec()).with_header(
        Header::from_bytes(&b"Content-Type"[..], content_type.as_bytes()).unwrap(),
    );
    request.respond(resp)?;
    Ok(())
}
