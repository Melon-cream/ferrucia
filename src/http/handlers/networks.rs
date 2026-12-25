use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::Sometimes;
use serde_json::json;

use laravel::container::Inject;

use crate::irc::codec::EncodingName;
use crate::irc::sasl::{self, PlainCredentials};
use crate::models::Network;
use crate::services::irc_manager::IrcManager;

#[laravel::input]
#[validate(anyone)]
pub struct StoreNetwork {
    #[validate(required, max_length(120))]
    pub name: String,
    #[validate(required, max_length(255))]
    pub server_host: String,
    #[validate(min_value(1), max_value(65535))]
    pub server_port: Option<i64>,
    pub use_tls: Option<bool>,
    pub encoding: Option<String>,
    #[validate(required, max_length(120))]
    pub nickname: String,
    pub username: Option<String>,
    pub realname: Option<String>,
    pub password: Option<String>,
    #[transform(uppercase)]
    #[validate(one_of(["PLAIN"]))]
    pub sasl_mechanism: Option<String>,
    #[validate(max_length(255))]
    pub sasl_username: Option<String>,
    pub sasl_password: Option<String>,
}

#[laravel::input]
#[validate(anyone)]
pub struct UpdateNetwork {
    #[validate(max_length(120))]
    pub name: Sometimes<String>,
    #[validate(max_length(255))]
    pub server_host: Sometimes<String>,
    #[validate(min_value(1), max_value(65535))]
    pub server_port: Sometimes<i64>,
    pub use_tls: Sometimes<bool>,
    pub encoding: Sometimes<String>,
    #[validate(max_length(120))]
    pub nickname: Sometimes<String>,
    pub username: Sometimes<Option<String>>,
    pub realname: Sometimes<Option<String>>,
    pub password: Sometimes<Option<String>>,
    #[transform(uppercase)]
    #[validate(one_of(["PLAIN"]))]
    pub sasl_mechanism: Sometimes<Option<String>>,
    #[validate(max_length(255))]
    pub sasl_username: Sometimes<Option<String>>,
    pub sasl_password: Sometimes<Option<String>>,
}

pub async fn index(manager: Inject<IrcManager>) -> laravel::Result<Json<serde_json::Value>> {
    let networks = Network::query().order_by(Network::id).get().await?;
    let networks: Vec<serde_json::Value> = networks
        .into_iter()
        .map(|network| {
            let status = manager.status(network.id).as_str();
            let mut value = network_json(&network);
            value["status"] = json!(status);
            value
        })
        .collect();

    Ok(Json(ok_body(json!({ "networks": networks }))))
}

pub async fn show(network: Network) -> Json<serde_json::Value> {
    Json(ok_body(json!({ "network": network_json(&network) })))
}

pub async fn store(
    Valid(form): Valid<StoreNetwork>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let encoding = match EncodingName::parse(form.encoding.as_deref().unwrap_or("utf-8")) {
        Ok(encoding) => encoding.as_str().to_owned(),
        Err(_) => {
            return Ok((
                StatusCode::UNPROCESSABLE_ENTITY,
                Json(error_body(
                    "VALIDATION_ERROR",
                    "Invalid encoding specified",
                    json!({ "field": "encoding", "value": form.encoding }),
                )),
            ));
        }
    };

    let new_credentials = match sasl_credentials(form.sasl_username.as_deref(), form.sasl_password.as_deref()) {
        Ok(credentials) => credentials,
        Err(response) => return Ok(response),
    };
    if form.sasl_mechanism.is_some() != new_credentials.is_some() {
        return Ok(sasl_mismatch());
    }
    let sasl_credentials = new_credentials.map(|credentials| credentials.to_stored());

    let network = create!(Network {
        name: form.name,
        server_host: form.server_host,
        server_port: form.server_port.unwrap_or(6667),
        use_tls: form.use_tls.unwrap_or(true),
        encoding,
        nickname: form.nickname,
        username: form.username,
        realname: form.realname,
        password: form.password,
        sasl_mechanism: form.sasl_mechanism,
        sasl_credentials,
    })
    .await?;

    Ok((
        StatusCode::CREATED,
        Json(ok_body(json!({ "network": network_json(&network) }))),
    ))
}

pub async fn update(
    mut network: Network,
    Valid(form): Valid<UpdateNetwork>,
) -> laravel::Result<(StatusCode, Json<serde_json::Value>)> {
    let new_credentials = match sasl_credentials(
        form.sasl_username.present().cloned().flatten().as_deref(),
        form.sasl_password.present().cloned().flatten().as_deref(),
    ) {
        Ok(credentials) => credentials,
        Err(response) => return Ok(response),
    };
    let mechanism = match form.sasl_mechanism.present() {
        Some(mechanism) => mechanism.clone(),
        None => network.sasl_mechanism.clone(),
    };
    let has_credentials = new_credentials.is_some() || (network.sasl_credentials.is_some() && !form.sasl_mechanism.is_null());
    let sasl_sent = !form.sasl_mechanism.is_missing() || new_credentials.is_some();
    if sasl_sent && mechanism.is_some() != has_credentials {
        return Ok(sasl_mismatch());
    }

    if let Some(raw_encoding) = form.encoding.present().cloned() {
        match EncodingName::parse(&raw_encoding) {
            Ok(parsed) => {
                update!(network { encoding: parsed.as_str().to_owned() }).await?;
            }
            Err(_) => {
                return Ok((
                    StatusCode::UNPROCESSABLE_ENTITY,
                    Json(error_body(
                        "VALIDATION_ERROR",
                        "Invalid encoding specified",
                        json!({ "field": "encoding", "value": raw_encoding }),
                    )),
                ));
            }
        }
    }

    if let Some(name) = form.name.present().cloned() {
        update!(network { name }).await?;
    }
    if let Some(server_host) = form.server_host.present().cloned() {
        update!(network { server_host }).await?;
    }
    if let Some(server_port) = form.server_port.present().cloned() {
        update!(network { server_port }).await?;
    }
    if let Some(use_tls) = form.use_tls.present().cloned() {
        update!(network { use_tls }).await?;
    }
    if let Some(nickname) = form.nickname.present().cloned() {
        update!(network { nickname }).await?;
    }
    if let Some(username) = form.username.present().cloned() {
        update!(network { username }).await?;
    }
    if let Some(realname) = form.realname.present().cloned() {
        update!(network { realname }).await?;
    }
    if let Some(password) = form.password.present().cloned() {
        update!(network { password }).await?;
    }
    if let Some(sasl_mechanism) = form.sasl_mechanism.present().cloned() {
        let sasl_credentials: Option<String> = None;
        if sasl_mechanism.is_none() {
            update!(network { sasl_mechanism, sasl_credentials }).await?;
        } else {
            update!(network { sasl_mechanism }).await?;
        }
    }
    if let Some(credentials) = new_credentials {
        let sasl_credentials = Some(credentials.to_stored());
        update!(network { sasl_credentials }).await?;
    }

    Ok((StatusCode::OK, Json(ok_body(json!({ "network": network_json(&network) })))))
}

pub async fn destroy(
    manager: laravel::container::Inject<crate::services::irc_manager::IrcManager>,
    network: Network,
) -> laravel::Result<Json<serde_json::Value>> {
    manager.disconnect(network.id);
    network.delete().await?;

    Ok(Json(ok_body(json!({ "deleted": true }))))
}

/// Secrets stay out (`#[serde(skip)]`); the UI only learns whether they are set.
fn network_json(network: &Network) -> serde_json::Value {
    let mut value = json!(network);
    value["has_password"] = json!(network.password.is_some());
    value["has_sasl_credentials"] = json!(network.sasl_credentials.is_some());
    value
}

fn sasl_credentials(
    account: Option<&str>,
    password: Option<&str>,
) -> Result<Option<PlainCredentials>, (StatusCode, Json<serde_json::Value>)> {
    match (account, password) {
        (None, None) => Ok(None),
        (Some(account), Some(password)) => PlainCredentials::new(account, password).map(Some).ok_or_else(|| {
            invalid("sasl_username", "The SASL account name and password must not contain NUL characters")
        }),
        (Some(_), None) => Err(invalid("sasl_password", "The SASL password is required with the account name")),
        (None, Some(_)) => Err(invalid("sasl_username", "The SASL account name is required with the password")),
    }
}

fn sasl_mismatch() -> (StatusCode, Json<serde_json::Value>) {
    invalid(
        "sasl_mechanism",
        &format!("SASL needs the {} mechanism together with an account name and password", sasl::PLAIN),
    )
}

fn invalid(field: &str, message: &str) -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::UNPROCESSABLE_ENTITY,
        Json(error_body("VALIDATION_ERROR", message, json!({ "field": field }))),
    )
}

pub fn ok_body(data: serde_json::Value) -> serde_json::Value {
    json!({
        "success": true,
        "data": data,
        "meta": { "timestamp": laravel::now().timestamp().to_string() }
    })
}

pub fn error_body(code: &str, message: &str, details: serde_json::Value) -> serde_json::Value {
    json!({
        "success": false,
        "error": {
            "code": code,
            "message": message,
            "details": details
        }
    })
}
