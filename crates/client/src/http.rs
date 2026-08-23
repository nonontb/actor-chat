use anyhow::{Context, Result, bail};
use reqwest::Client;
use serde::Deserialize;

#[derive(Deserialize)]
struct LoggedResponse {
    #[serde(rename = "Logged")]
    logged: LoggedPayload,
}

#[derive(Deserialize)]
struct LoggedPayload {
    login: String,
    token: String,
}

pub struct Session {
    pub login: String,
    pub token: String,
}

pub async fn register(client: &Client, base_url: &str, login: &str, password: &str) -> Result<()> {
    let res = client
        .post(format!("{base_url}/user/register"))
        .json(&serde_json::json!({
            "user_name": login,
            "login":     login,
            "pwd":       password,
        }))
        .send()
        .await
        .context("POST /user/register")?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        bail!("register failed ({status}): {body}");
    }

    Ok(())
}

pub async fn login(
    client: &Client,
    base_url: &str,
    login: &str,
    password: &str,
) -> Result<Session> {
    let res = client
        .post(format!("{base_url}/user/login"))
        .json(&serde_json::json!({
            "login": login,
            "pwd":   password,
        }))
        .send()
        .await
        .context("POST /user/login")?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        bail!("login failed ({status}): {body}");
    }

    let payload: LoggedResponse = res.json().await.context("parse login response")?;
    Ok(Session {
        login: payload.logged.login,
        token: payload.logged.token,
    })
}

pub async fn logout(client: &Client, base_url: &str, token: &str) -> Result<()> {
    let res = client
        .post(format!("{base_url}/user/logout"))
        .header("Authorization", format!("Bearer {token}"))
        .send()
        .await
        .context("POST /user/logout")?;

    if !res.status().is_success() {
        let status = res.status();
        let body = res.text().await.unwrap_or_default();
        bail!("logout failed ({status}): {body}");
    }

    Ok(())
}
