use super::crypto::parse_query;
use anyhow::{Context, Result};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::oneshot;

const CALLBACK_TIMEOUT: Duration = Duration::from_secs(180);

#[derive(Debug, Clone)]
pub struct CallbackParams {
    pub code: Option<String>,
    pub state: Option<String>,
    pub error: Option<String>,
    pub error_description: Option<String>,
}

pub struct LoopbackServer {
    listener: TcpListener,
    pub port: u16,
}

impl LoopbackServer {
    pub async fn bind(port: u16) -> Result<Self> {
        let listener = TcpListener::bind(("127.0.0.1", port))
            .await
            .with_context(|| {
                format!(
                    "Could not listen on http://127.0.0.1:{port}/callback. Close any process using port {port} or set OAUTH_REDIRECT_PORT in .env."
                )
            })?;
        let actual_port = listener.local_addr()?.port();
        Ok(Self {
            listener,
            port: actual_port,
        })
    }

    pub fn redirect_uri(&self) -> String {
        format!("http://127.0.0.1:{}/callback", self.port)
    }

    /// Waits for a single `/callback` request, shutting down the listener immediately
    /// after handling it, on cancellation, or after 3 minutes.
    pub async fn wait_for_callback(
        self,
        mut cancel_rx: oneshot::Receiver<()>,
        expected_state: &str,
    ) -> Result<CallbackParams> {
        let deadline = tokio::time::sleep(CALLBACK_TIMEOUT);
        tokio::pin!(deadline);

        loop {
            let accept_res = tokio::select! {
                _ = &mut cancel_rx => {
                    anyhow::bail!("Sign-in cancelled.");
                }
                _ = &mut deadline => {
                    anyhow::bail!("Sign-in timed out after 3 minutes. Please try again.");
                }
                res = self.listener.accept() => res,
            };

            let (mut stream, _) = accept_res.context("Loopback callback accept failed")?;
            let mut buf = [0u8; 8192];
            let mut n = 0;
            while n < buf.len() && !buf[..n].contains(&b'\n') {
                let read = tokio::select! {
                    _=&mut cancel_rx=>anyhow::bail!("Sign-in cancelled."),
                    _=&mut deadline=>anyhow::bail!("Sign-in timed out. Please try again."),
                    res=tokio::time::timeout(Duration::from_secs(3),stream.read(&mut buf[n..]))=>res,
                };
                match read {
                    Ok(Ok(bytes)) if bytes > 0 => n += bytes,
                    _ => break,
                }
            }
            let Some(end) = buf[..n].iter().position(|b| *b == b'\n') else {
                continue;
            };
            let Ok(request_line) = std::str::from_utf8(&buf[..end]) else {
                continue;
            };
            let mut parts = request_line.split_whitespace();
            let method = parts.next().unwrap_or("");
            let target = parts.next().unwrap_or("/");

            if method != "GET" {
                let _ = write_http_response(
                    &mut stream,
                    "405 Method Not Allowed",
                    "Method not allowed",
                )
                .await;
                continue;
            }

            let (path, query) = target.split_once('?').unwrap_or((target, ""));
            if path != "/callback" {
                let _ = write_http_response(&mut stream, "404 Not Found", "Not found").await;
                continue;
            }

            let map = parse_query(query);
            let params = CallbackParams {
                code: map.get("code").cloned().filter(|s| !s.is_empty()),
                state: map.get("state").cloned().filter(|s| !s.is_empty()),
                error: map.get("error").cloned().filter(|s| !s.is_empty()),
                error_description: map
                    .get("error_description")
                    .cloned()
                    .filter(|s| !s.is_empty()),
            };

            if params.state.as_deref() != Some(expected_state)
                || params.code.is_some() == params.error.is_some()
            {
                let html = render_html(
                    "This link is no longer valid",
                    "Return to Xtranslate and use the latest sign-in window.",
                    false,
                );
                let _ = write_http_response(&mut stream, "400 Bad Request", &html).await;
                continue;
            }
            let status = "200 OK";
            let html = if params.error.is_some() {
                render_html(
                    "Sign-in cancelled",
                    "You can close this tab and return to Xtranslate to choose another option.",
                    false,
                )
            } else {
                render_html("Return to Xtranslate","Your browser step is complete. Xtranslate will check your account. You can close this tab.",true)
            };
            let _ = write_http_response(&mut stream, status, &html).await;
            let _ = stream.shutdown().await;
            // Dropping `self` here immediately closes `self.listener`.
            return Ok(params);
        }
    }
}

async fn write_http_response(
    stream: &mut tokio::net::TcpStream,
    status: &str,
    body: &str,
) -> std::io::Result<()> {
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream.write_all(response.as_bytes()).await?;
    stream.flush().await
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn render_html(title: &str, message: &str, success: bool) -> String {
    let accent = if success { "#62e2b7" } else { "#ff7e8e" };
    let title = escape_html(title);
    let message = escape_html(message);
    format!(
        "<!doctype html><html><head><meta charset=\"utf-8\"><title>{title} - Xtranslate</title>\
        <style>body{{margin:0;min-height:100vh;display:flex;align-items:center;justify-content:center;\
        background:#0e1016;color:#f4f6fc;font-family:'Segoe UI',system-ui,sans-serif;}}\
        .card{{max-width:440px;padding:28px 32px;border-radius:14px;background:#181b24;border:1px solid #343948;\
        box-shadow:0 16px 40px rgba(0,0,0,.45);}}\
        .dot{{display:inline-block;width:10px;height:10px;border-radius:50%;background:{accent};margin-right:10px;}}\
        h1{{margin:0 0 12px;font-size:20px;font-weight:600;display:flex;align-items:center;}}\
        p{{margin:0;color:#acb4c8;line-height:1.5;font-size:14px;}}</style></head>\
        <body><div class=\"card\"><h1><span class=\"dot\"></span>{title}</h1><p>{message}</p></div></body></html>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn loopback_receives_callback_and_closes_listener() {
        let server = LoopbackServer::bind(0).await.unwrap();
        let port = server.port;
        let (_tx, rx) = oneshot::channel();
        let handle = tokio::spawn(async move { server.wait_for_callback(rx, "xyz").await });

        // An older browser tab cannot complete or invalidate the current attempt.
        for query in [
            "code=stale&state=other",
            "state=xyz",
            "state=xyz&code=a&error=b",
        ] {
            let mut stale = tokio::net::TcpStream::connect(("127.0.0.1", port))
                .await
                .unwrap();
            stale
                .write_all(format!("GET /callback?{query} HTTP/1.1\r\n\r\n").as_bytes())
                .await
                .unwrap();
            let mut response = String::new();
            stale.read_to_string(&mut response).await.unwrap();
            assert!(response.contains("400 Bad Request"));
        }
        let mut client = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .unwrap();
        client
            .write_all(b"GET /callback?code=abc123&state=xyz HTTP/1.1\r\nHost: 127.0.0.1\r\n\r\n")
            .await
            .unwrap();
        let mut resp = String::new();
        client.read_to_string(&mut resp).await.unwrap();
        assert!(resp.contains("200 OK"));
        assert!(resp.contains("Return to Xtranslate"));

        let params = handle.await.unwrap().unwrap();
        assert_eq!(params.code.as_deref(), Some("abc123"));
        assert_eq!(params.state.as_deref(), Some("xyz"));

        // Port should now be free again.
        let rebound = LoopbackServer::bind(port).await;
        assert!(rebound.is_ok());
    }

    #[tokio::test]
    async fn loopback_shuts_down_on_cancel() {
        let server = LoopbackServer::bind(0).await.unwrap();
        let port = server.port;
        let (tx, rx) = oneshot::channel();
        let handle = tokio::spawn(async move { server.wait_for_callback(rx, "xyz").await });
        tx.send(()).unwrap();
        let res = handle.await.unwrap();
        assert!(res.is_err());
        assert!(LoopbackServer::bind(port).await.is_ok());
    }
}
