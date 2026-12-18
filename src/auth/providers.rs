use super::crypto::{build_query, pkce_challenge, random_urlsafe};
use super::http::{get_json, open_browser, post_form};
use super::loopback::LoopbackServer;
use super::{now_unix_secs, AuthEvent, AuthProvider, AuthSession, OAuthConfig};
use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use std::time::Duration;
use tokio::sync::{mpsc, oneshot};

pub async fn run_oauth_flow(
    provider: AuthProvider,
    config: OAuthConfig,
    events: mpsc::UnboundedSender<AuthEvent>,
    cancel_rx: oneshot::Receiver<()>,
) -> Result<AuthSession> {
    match provider {
        AuthProvider::Google => google_login(config, events, cancel_rx).await,
        AuthProvider::GitHub => github_login(config, events, cancel_rx).await,
        AuthProvider::Microsoft => microsoft_login(config, events, cancel_rx).await,
        AuthProvider::Guest => Ok(AuthSession::guest()),
    }
}

fn verify_callback(
    params: super::loopback::CallbackParams,
    expected_state: &str,
) -> Result<String> {
    if let Some(err) = params.error {
        let desc = params.error_description.unwrap_or_else(|| err.clone());
        anyhow::bail!("Authorization denied: {desc}");
    }
    let state = params
        .state
        .context("Missing OAuth state parameter in callback")?;
    ensure!(
        state == expected_state,
        "OAuth state mismatch. Please restart sign-in."
    );
    params
        .code
        .context("Authorization code missing in OAuth callback")
}

#[derive(Deserialize)]
struct OAuthTokenResponse {
    access_token: Option<String>,
    refresh_token: Option<String>,
    expires_in: Option<i64>,
    error: Option<String>,
    error_description: Option<String>,
}

fn extract_token(status: i32, body: &str, provider: &str) -> Result<OAuthTokenResponse> {
    let parsed: OAuthTokenResponse = serde_json::from_str(body)
        .with_context(|| format!("{provider} token response was not valid JSON (HTTP {status})"))?;
    if let Some(err) = &parsed.error {
        let detail = parsed.error_description.as_deref().unwrap_or(err.as_str());
        anyhow::bail!("{provider} token exchange failed: {detail}");
    }
    ensure!(
        (200..300).contains(&status) && parsed.access_token.as_ref().is_some_and(|t| !t.is_empty()),
        "{provider} token exchange failed (HTTP {status})"
    );
    Ok(parsed)
}

async fn google_login(
    config: OAuthConfig,
    events: mpsc::UnboundedSender<AuthEvent>,
    cancel_rx: oneshot::Receiver<()>,
) -> Result<AuthSession> {
    ensure!(
        !config.google_client_id.is_empty(),
        "Google login requires GOOGLE_CLIENT_ID in .env (or environment variables). See .env.example."
    );

    let server = LoopbackServer::bind(config.redirect_port).await?;
    let redirect_uri = server.redirect_uri();
    let state = random_urlsafe(24)?;
    let verifier = random_urlsafe(32)?;
    let challenge = pkce_challenge(&verifier);

    let auth_url = format!(
        "https://accounts.google.com/o/oauth2/v2/auth?{}",
        build_query(&[
            ("client_id", &config.google_client_id),
            ("redirect_uri", &redirect_uri),
            ("response_type", "code"),
            ("scope", "openid email profile"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ])
    );

    let _ = events.send(AuthEvent::WaitingBrowser(AuthProvider::Google));
    open_browser(&auth_url)?;

    let params = server.wait_for_callback(cancel_rx, &state).await?;
    let code = verify_callback(params, &state)?;
    let _ = events.send(AuthEvent::Exchanging(AuthProvider::Google));

    let mut form_fields = vec![
        ("code", code.as_str()),
        ("client_id", config.google_client_id.as_str()),
        ("redirect_uri", redirect_uri.as_str()),
        ("grant_type", "authorization_code"),
        ("code_verifier", verifier.as_str()),
    ];
    if !config.google_client_secret.is_empty() {
        form_fields.push(("client_secret", config.google_client_secret.as_str()));
    }

    let token_res = post_form(
        "https://oauth2.googleapis.com/token",
        build_query(&form_fields),
    )
    .await?;
    let token = extract_token(token_res.status, &token_res.body, "Google")?;
    let access_token = token.access_token.unwrap();
    let expires_at = token
        .expires_in
        .map(|secs| now_unix_secs().saturating_add(secs));

    let user_res = get_json(
        "https://openidconnect.googleapis.com/v1/userinfo",
        &access_token,
        &[],
    )
    .await?;
    ensure!(
        (200..300).contains(&user_res.status),
        "Could not fetch Google user profile (HTTP {})",
        user_res.status
    );

    #[derive(Deserialize)]
    struct GoogleUser {
        sub: String,
        name: Option<String>,
        email: Option<String>,
        picture: Option<String>,
    }
    let user: GoogleUser =
        serde_json::from_str(&user_res.body).context("Invalid Google userinfo JSON")?;
    let display_name = user
        .name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| user.email.clone())
        .unwrap_or_else(|| "Google User".to_string());

    Ok(AuthSession {
        id: user.sub,
        name: display_name,
        email: user.email,
        avatar_url: user.picture,
        provider: AuthProvider::Google,
        is_guest: false,
        access_token: Some(access_token),
        refresh_token: token.refresh_token,
        expires_at,
    })
}

async fn github_login(
    config: OAuthConfig,
    events: mpsc::UnboundedSender<AuthEvent>,
    cancel_rx: oneshot::Receiver<()>,
) -> Result<AuthSession> {
    ensure!(
        !config.github_client_id.is_empty(),
        "GitHub login requires GITHUB_CLIENT_ID in .env (or environment variables). See .env.example."
    );

    let token = if !config.github_client_secret.is_empty() {
        github_loopback_token(&config, &events, cancel_rx).await?
    } else {
        github_device_flow_token(&config, &events, cancel_rx).await?
    };

    let _ = events.send(AuthEvent::Exchanging(AuthProvider::GitHub));
    let access_token = token.access_token.context("Missing GitHub token")?;
    let gh_headers = [("Accept", "application/vnd.github+json")];
    let user_res = get_json("https://api.github.com/user", &access_token, &gh_headers).await?;
    ensure!(
        (200..300).contains(&user_res.status),
        "Could not fetch GitHub profile (HTTP {})",
        user_res.status
    );

    #[derive(Deserialize)]
    struct GitHubUser {
        id: u64,
        login: String,
        name: Option<String>,
        email: Option<String>,
        avatar_url: Option<String>,
    }
    let user: GitHubUser =
        serde_json::from_str(&user_res.body).context("Invalid GitHub user JSON")?;

    let mut email = user.email.filter(|e| !e.trim().is_empty());
    if email.is_none() {
        if let Ok(emails_res) = get_json(
            "https://api.github.com/user/emails",
            &access_token,
            &gh_headers,
        )
        .await
        {
            if (200..300).contains(&emails_res.status) {
                #[derive(Deserialize)]
                struct GhEmail {
                    email: String,
                    primary: bool,
                    verified: bool,
                }
                if let Ok(list) = serde_json::from_str::<Vec<GhEmail>>(&emails_res.body) {
                    email = list
                        .iter()
                        .find(|e| e.primary && e.verified)
                        .or_else(|| list.iter().find(|e| e.verified))
                        .or_else(|| list.first())
                        .map(|e| e.email.clone());
                }
            }
        }
    }

    let display_name = user
        .name
        .filter(|s| !s.trim().is_empty())
        .unwrap_or(user.login);

    Ok(AuthSession {
        id: user.id.to_string(),
        name: display_name,
        email,
        avatar_url: user.avatar_url,
        provider: AuthProvider::GitHub,
        is_guest: false,
        access_token: Some(access_token),
        refresh_token: token.refresh_token,
        expires_at: token.expires_in.map(|s| now_unix_secs().saturating_add(s)),
    })
}

async fn github_loopback_token(
    config: &OAuthConfig,
    events: &mpsc::UnboundedSender<AuthEvent>,
    cancel_rx: oneshot::Receiver<()>,
) -> Result<OAuthTokenResponse> {
    let server = LoopbackServer::bind(config.redirect_port).await?;
    let redirect_uri = server.redirect_uri();
    let state = random_urlsafe(24)?;

    let auth_url = format!(
        "https://github.com/login/oauth/authorize?{}",
        build_query(&[
            ("client_id", &config.github_client_id),
            ("redirect_uri", &redirect_uri),
            ("scope", "read:user user:email"),
            ("state", &state),
        ])
    );

    let _ = events.send(AuthEvent::WaitingBrowser(AuthProvider::GitHub));
    open_browser(&auth_url)?;

    let params = server.wait_for_callback(cancel_rx, &state).await?;
    let code = verify_callback(params, &state)?;
    let _ = events.send(AuthEvent::Exchanging(AuthProvider::GitHub));

    let body = build_query(&[
        ("client_id", &config.github_client_id),
        ("client_secret", &config.github_client_secret),
        ("code", &code),
        ("redirect_uri", &redirect_uri),
    ]);
    let res = post_form("https://github.com/login/oauth/access_token", body).await?;
    extract_token(res.status, &res.body, "GitHub")
}

async fn github_device_flow_token(
    config: &OAuthConfig,
    events: &mpsc::UnboundedSender<AuthEvent>,
    mut cancel_rx: oneshot::Receiver<()>,
) -> Result<OAuthTokenResponse> {
    let code_res = post_form(
        "https://github.com/login/device/code",
        build_query(&[
            ("client_id", &config.github_client_id),
            ("scope", "read:user user:email"),
        ]),
    )
    .await?;

    #[derive(Deserialize)]
    struct DeviceCodeResponse {
        device_code: Option<String>,
        user_code: Option<String>,
        verification_uri: Option<String>,
        expires_in: Option<u64>,
        interval: Option<u64>,
        error: Option<String>,
        error_description: Option<String>,
    }

    let dc: DeviceCodeResponse = serde_json::from_str(&code_res.body).with_context(|| {
        format!(
            "Invalid GitHub device code response (HTTP {})",
            code_res.status
        )
    })?;
    if let Some(err) = dc.error {
        let desc = dc.error_description.unwrap_or(err);
        anyhow::bail!("GitHub Device Flow failed: {desc}");
    }
    ensure!(
        (200..300).contains(&code_res.status),
        "GitHub Device Flow unavailable (HTTP {})",
        code_res.status
    );

    let device_code = dc.device_code.context("Missing GitHub device_code")?;
    let user_code = dc.user_code.context("Missing GitHub user_code")?;
    let verification_uri = dc
        .verification_uri
        .unwrap_or_else(|| "https://github.com/login/device".into());
    ensure!(
        verification_uri == "https://github.com/login/device",
        "Unexpected GitHub verification page"
    );
    let mut interval = dc.interval.unwrap_or(5).max(1);
    let expires_in = dc.expires_in.unwrap_or(900).min(3600);
    let deadline = tokio::time::Instant::now() + Duration::from_secs(expires_in);

    let _ = events.send(AuthEvent::DeviceCode {
        provider: AuthProvider::GitHub,
        user_code,
        verification_uri: verification_uri.clone(),
        deadline: deadline.into_std(),
    });
    // Wait for the user to copy the code before opening the device page.

    loop {
        tokio::select! {
            _ = &mut cancel_rx => anyhow::bail!("GitHub sign-in cancelled."),
            _ = tokio::time::sleep_until(deadline) => anyhow::bail!("GitHub device code expired. Please try again."),
            _ = tokio::time::sleep(Duration::from_secs(interval)) => {}
        }

        let poll_res = post_form(
            "https://github.com/login/oauth/access_token",
            build_query(&[
                ("client_id", &config.github_client_id),
                ("device_code", &device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ]),
        )
        .await?;

        let parsed: OAuthTokenResponse =
            serde_json::from_str(&poll_res.body).context("Invalid GitHub device poll response")?;
        if parsed.access_token.is_some() {
            return extract_token(poll_res.status, &poll_res.body, "GitHub");
        }
        match parsed.error.as_deref() {
            Some("authorization_pending") => continue,
            Some("slow_down") => {
                interval += 5;
                continue;
            }
            Some("expired_token") => {
                anyhow::bail!("GitHub device code expired. Please try again.")
            }
            Some("access_denied") => anyhow::bail!("GitHub authorization was denied."),
            Some(other) => {
                let desc = parsed
                    .error_description
                    .unwrap_or_else(|| other.to_string());
                anyhow::bail!("GitHub Device Flow error: {desc}");
            }
            None => anyhow::bail!("Unexpected GitHub Device Flow response"),
        }
    }
}

async fn microsoft_login(
    config: OAuthConfig,
    events: mpsc::UnboundedSender<AuthEvent>,
    cancel_rx: oneshot::Receiver<()>,
) -> Result<AuthSession> {
    ensure!(
        !config.microsoft_client_id.is_empty(),
        "Microsoft login requires MICROSOFT_CLIENT_ID in .env (or environment variables). See .env.example."
    );

    let server = LoopbackServer::bind(config.redirect_port).await?;
    let redirect_uri = server.redirect_uri();
    let state = random_urlsafe(24)?;
    let verifier = random_urlsafe(32)?;
    let challenge = pkce_challenge(&verifier);
    let scopes = "openid profile email User.Read";

    let auth_url = format!(
        "https://login.microsoftonline.com/common/oauth2/v2.0/authorize?{}",
        build_query(&[
            ("client_id", &config.microsoft_client_id),
            ("response_type", "code"),
            ("redirect_uri", &redirect_uri),
            ("response_mode", "query"),
            ("scope", scopes),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
        ])
    );

    let _ = events.send(AuthEvent::WaitingBrowser(AuthProvider::Microsoft));
    open_browser(&auth_url)?;

    let params = server.wait_for_callback(cancel_rx, &state).await?;
    let code = verify_callback(params, &state)?;
    let _ = events.send(AuthEvent::Exchanging(AuthProvider::Microsoft));

    let body = build_query(&[
        ("client_id", &config.microsoft_client_id),
        ("scope", scopes),
        ("code", &code),
        ("redirect_uri", &redirect_uri),
        ("grant_type", "authorization_code"),
        ("code_verifier", &verifier),
    ]);
    let token_res = post_form(
        "https://login.microsoftonline.com/common/oauth2/v2.0/token",
        body,
    )
    .await?;
    let token = extract_token(token_res.status, &token_res.body, "Microsoft")?;
    let access_token = token.access_token.unwrap();
    let expires_at = token
        .expires_in
        .map(|secs| now_unix_secs().saturating_add(secs));

    let me_res = get_json("https://graph.microsoft.com/v1.0/me", &access_token, &[]).await?;
    ensure!(
        (200..300).contains(&me_res.status),
        "Could not fetch Microsoft profile (HTTP {})",
        me_res.status
    );

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct MsUser {
        id: String,
        display_name: Option<String>,
        mail: Option<String>,
        user_principal_name: Option<String>,
    }
    let user: MsUser =
        serde_json::from_str(&me_res.body).context("Invalid Microsoft Graph response")?;
    let email = user
        .mail
        .filter(|s| !s.trim().is_empty())
        .or_else(|| user.user_principal_name.filter(|s| !s.trim().is_empty()));
    let display_name = user
        .display_name
        .filter(|s| !s.trim().is_empty())
        .or_else(|| email.clone())
        .unwrap_or_else(|| "Microsoft User".to_string());

    Ok(AuthSession {
        id: user.id,
        name: display_name,
        email,
        avatar_url: None,
        provider: AuthProvider::Microsoft,
        is_guest: false,
        access_token: Some(access_token),
        refresh_token: token.refresh_token,
        expires_at,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::auth::loopback::CallbackParams;

    #[test]
    fn reject_bad_token_responses() {
        for (status, body) in [
            (401, r#"{"access_token":"sample"}"#),
            (200, r#"{"access_token":""}"#),
            (200, r#"{"error":"access_denied"}"#),
            (200, "bad response"),
        ] {
            assert!(extract_token(status, body, "Test").is_err());
        }
    }

    #[test]
    fn verify_callback_checks_state_and_errors() {
        let err = verify_callback(
            CallbackParams {
                code: Some("c".into()),
                state: Some("wrong".into()),
                error: None,
                error_description: None,
            },
            "expected",
        );
        assert!(err.is_err());

        let denied = verify_callback(
            CallbackParams {
                code: None,
                state: Some("expected".into()),
                error: Some("access_denied".into()),
                error_description: Some("User cancelled".into()),
            },
            "expected",
        );
        assert!(denied.unwrap_err().to_string().contains("User cancelled"));

        let ok = verify_callback(
            CallbackParams {
                code: Some("auth_code".into()),
                state: Some("expected".into()),
                error: None,
                error_description: None,
            },
            "expected",
        )
        .unwrap();
        assert_eq!(ok, "auth_code");
    }
}
