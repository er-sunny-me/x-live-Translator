use anyhow::{Context, Result};
use std::time::Duration;

#[derive(Debug)]
pub struct HttpResponse {
    pub status: i32,
    pub body: String,
}

#[cfg(windows)]
fn build_client() -> Result<windows::Web::Http::HttpClient> {
    use windows::Web::Http::{Filters::*, HttpClient};
    let filter = HttpBaseProtocolFilter::new()?;
    filter.SetAllowAutoRedirect(false)?;
    filter.SetAllowUI(false)?;
    filter.SetCookieUsageBehavior(HttpCookieUsageBehavior::NoCookies)?;
    filter
        .CacheControl()?
        .SetReadBehavior(HttpCacheReadBehavior::NoCache)?;
    filter
        .CacheControl()?
        .SetWriteBehavior(HttpCacheWriteBehavior::NoCache)?;
    Ok(HttpClient::Create(&filter)?)
}

#[cfg(windows)]
fn send_blocking(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    form_body: Option<&str>,
) -> Result<HttpResponse> {
    use windows::{
        core::HSTRING,
        Foundation::Uri,
        Storage::Streams::UnicodeEncoding,
        Web::Http::{HttpMethod, HttpRequestMessage, HttpStringContent},
    };

    let client = build_client()?;
    let uri = Uri::CreateUri(&HSTRING::from(url)).context("Invalid request URL")?;
    let http_method = match method {
        "POST" => HttpMethod::Post()?,
        _ => HttpMethod::Get()?,
    };
    let req = HttpRequestMessage::Create(&http_method, &uri)?;
    let req_headers = req.Headers()?;
    let _ = req_headers
        .TryAppendWithoutValidation(&"User-Agent".into(), &"x-live-Translator/1.0".into());
    for &(name, value) in headers {
        if !req_headers.TryAppendWithoutValidation(&HSTRING::from(name), &HSTRING::from(value))? {
            anyhow::bail!("Failed to set header {name}");
        }
    }
    if let Some(body) = form_body {
        let content = HttpStringContent::CreateFromStringWithEncodingAndMediaType(
            &HSTRING::from(body),
            UnicodeEncoding::Utf8,
            &"application/x-www-form-urlencoded".into(),
        )?;
        req.SetContent(&content)?;
    }

    let res = client
        .SendRequestAsync(&req)?
        .get()
        .context("Network request failed")?;
    let status = res.StatusCode()?.0;
    let body = res.Content()?.ReadAsStringAsync()?.get()?.to_string_lossy();
    Ok(HttpResponse { status, body })
}

#[cfg(not(windows))]
fn send_blocking(
    _method: &str,
    _url: &str,
    _headers: &[(&str, &str)],
    _form_body: Option<&str>,
) -> Result<HttpResponse> {
    anyhow::bail!("OAuth HTTP client requires Windows")
}

pub async fn get_json(
    url: &str,
    bearer_token: &str,
    extra_headers: &[(&str, &str)],
) -> Result<HttpResponse> {
    let url = url.to_owned();
    let auth = format!("Bearer {bearer_token}");
    let mut headers: Vec<(String, String)> = vec![
        ("Authorization".into(), auth),
        ("Accept".into(), "application/json".into()),
    ];
    for &(k, v) in extra_headers {
        headers.push((k.to_owned(), v.to_owned()));
    }
    let op = tokio::task::spawn_blocking(move || {
        let refs: Vec<(&str, &str)> = headers
            .iter()
            .map(|(k, v)| (k.as_str(), v.as_str()))
            .collect();
        send_blocking("GET", &url, &refs, None)
    });
    tokio::time::timeout(Duration::from_secs(20), op)
        .await
        .context("HTTP GET timed out")?
        .context("HTTP task panicked")?
}

pub async fn post_form(url: &str, form_body: String) -> Result<HttpResponse> {
    let url = url.to_owned();
    let op = tokio::task::spawn_blocking(move || {
        send_blocking(
            "POST",
            &url,
            &[("Accept", "application/json")],
            Some(&form_body),
        )
    });
    tokio::time::timeout(Duration::from_secs(20), op)
        .await
        .context("HTTP POST timed out")?
        .context("HTTP task panicked")?
}

/// Open a provider's browser authorization page.
pub fn open_browser(url: &str) -> Result<()> {
    anyhow::ensure!(
        url.starts_with("https://"),
        "Expected an HTTPS sign-in URL."
    );
    open_url(url)
}

/// Use the Windows protocol handler for web links and support email drafts.
pub(crate) fn open_url(url: &str) -> Result<()> {
    #[cfg(windows)]
    {
        use windows::{
            core::PCWSTR, Win32::UI::Shell::ShellExecuteW,
            Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        };
        let verb: Vec<u16> = "open\0".encode_utf16().collect();
        let target: Vec<u16> = url.encode_utf16().chain(std::iter::once(0)).collect();
        let result = unsafe {
            ShellExecuteW(
                None,
                PCWSTR(verb.as_ptr()),
                PCWSTR(target.as_ptr()),
                PCWSTR::null(),
                PCWSTR::null(),
                SW_SHOWNORMAL,
            )
        };
        anyhow::ensure!(
            result.0 as isize > 32,
            "Could not open the default application (code {})",
            result.0 as isize
        );
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        anyhow::bail!("Opening links is only supported on Windows")
    }
}
