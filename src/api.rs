//! The Twitch API over HTTPS: stream status (app token), linking accounts (device code) and
//! sending chat messages as the linked user.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

/// The scope players grant: sending chat messages as them, nothing else.
pub const SCOPE: &str = "user:write:chat";

pub struct Api {
    id: String,
    secret: String,
    agent: ureq::Agent,
    token: Option<(String, Instant)>,
}

/// A user's tokens.
#[derive(Clone, Debug, PartialEq)]
pub struct Tokens {
    pub access: String,
    pub refresh: String,
}

pub struct Device {
    pub device_code: String,
    pub user_code: String,
    pub url: String,
    pub interval: u64,
    pub expires_in: u64,
}

pub enum Poll {
    Done(Tokens),
    Pending,
    SlowDown,
    /// Expired or refused.
    Failed,
}

pub enum Sent {
    Ok,
    /// Twitch dropped it, with its reason.
    Dropped(String),
    /// The access token no longer works.
    Unauthorized,
}

fn parse(body: &str) -> Result<Value, String> {
    serde_json::from_str(body).map_err(|e| format!("Twitch answered something unreadable: {e}"))
}

impl Api {
    pub fn new(id: &str, secret: &str) -> Api {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(10)))
            .http_status_as_error(false)
            .build()
            .into();
        Api {
            id: id.to_owned(),
            secret: secret.to_owned(),
            agent,
            token: None,
        }
    }

    fn form(&self, url: &str, fields: &[(&str, &str)]) -> Result<(u16, Value), String> {
        let mut response = self
            .agent
            .post(url)
            .send_form(fields.iter().copied())
            .map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        Ok((status, parse(&body)?))
    }

    /// A Helix request: POST with a JSON `body`, GET without.
    fn helix(&self, url: &str, bearer: &str, body: Option<Value>) -> Result<(u16, Value), String> {
        let auth = format!("Bearer {bearer}");
        let result = match body {
            Some(body) => self
                .agent
                .post(url)
                .header("Client-Id", &self.id)
                .header("Authorization", &auth)
                .send_json(body),
            None => self
                .agent
                .get(url)
                .header("Client-Id", &self.id)
                .header("Authorization", &auth)
                .call(),
        };
        let mut response = result.map_err(|e| e.to_string())?;
        let status = response.status().as_u16();
        let text = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        Ok((status, parse(&text).unwrap_or(Value::Null)))
    }

    /// The app token, fetched again when it expires.
    fn app_token(&mut self) -> Result<String, String> {
        if let Some((token, until)) = &self.token
            && Instant::now() < *until
        {
            return Ok(token.clone());
        }
        let (status, value) = self.form(
            "https://id.twitch.tv/oauth2/token",
            &[
                ("client_id", &self.id),
                ("client_secret", &self.secret),
                ("grant_type", "client_credentials"),
            ],
        )?;
        if status != 200 {
            return Err("client-id or client-secret is wrong".to_owned());
        }
        let token = value["access_token"]
            .as_str()
            .ok_or("no access_token in Twitch's answer")?
            .to_owned();
        let seconds = value["expires_in"].as_u64().unwrap_or(3600);
        let until = Instant::now() + Duration::from_secs(seconds.saturating_sub(300));
        self.token = Some((token.clone(), until));
        Ok(token)
    }

    /// A Helix GET with the app token; anything but 200 is an error. A 401 drops the token, so
    /// the next call fetches a new one (after the secret was changed, say).
    fn app_get(&mut self, url: &str) -> Result<Value, String> {
        let token = self.app_token()?;
        let (status, value) = self.helix(url, &token, None)?;
        match status {
            200 => Ok(value),
            401 => {
                self.token = None;
                Err("Twitch didn't accept the app token".to_owned())
            }
            _ => Err(format!("Twitch answered {status}")),
        }
    }

    /// The live channels among `logins`, with their stream titles.
    pub fn live(&mut self, logins: &[String]) -> Result<HashMap<String, String>, String> {
        let query: Vec<String> = logins.iter().map(|l| format!("user_login={l}")).collect();
        let url = format!(
            "https://api.twitch.tv/helix/streams?first=100&{}",
            query.join("&")
        );
        streams(&self.app_get(&url)?)
    }

    /// The user ID of a channel.
    pub fn user_id(&mut self, login: &str) -> Result<String, String> {
        let url = format!("https://api.twitch.tv/helix/users?login={login}");
        self.app_get(&url)?["data"][0]["id"]
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| format!("no Twitch channel {login}"))
    }

    /// Chat badges: the global ones, or a channel's with its user ID.
    pub fn badges(&mut self, broadcaster: Option<&str>) -> Result<Vec<Badge>, String> {
        let url = match broadcaster {
            Some(id) => format!("https://api.twitch.tv/helix/chat/badges?broadcaster_id={id}"),
            None => "https://api.twitch.tv/helix/chat/badges/global".to_owned(),
        };
        Ok(badges(&self.app_get(&url)?))
    }

    /// A file, at most 1 MB.
    pub fn download(&self, url: &str) -> Result<Vec<u8>, String> {
        let mut response = self.agent.get(url).call().map_err(|e| e.to_string())?;
        if response.status().as_u16() != 200 {
            return Err(format!("{url} answered {}", response.status()));
        }
        response
            .body_mut()
            .with_config()
            .limit(1 << 20)
            .read_to_vec()
            .map_err(|e| e.to_string())
    }

    /// Starts linking an account: the code the user confirms on twitch.tv/activate.
    pub fn device(&self) -> Result<Device, String> {
        let (status, v) = self.form(
            "https://id.twitch.tv/oauth2/device",
            &[("client_id", &self.id), ("scopes", SCOPE)],
        )?;
        if status != 200 {
            return Err(format!("Twitch answered {status}: {}", v["message"]));
        }
        let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
        Ok(Device {
            device_code: text("device_code"),
            user_code: text("user_code"),
            url: text("verification_uri"),
            interval: v["interval"].as_u64().unwrap_or(5),
            expires_in: v["expires_in"].as_u64().unwrap_or(1800),
        })
    }

    /// Whether the user confirmed the code yet.
    pub fn poll(&self, device_code: &str) -> Result<Poll, String> {
        let (status, v) = self.form(
            "https://id.twitch.tv/oauth2/token",
            &[
                ("client_id", &self.id),
                ("scopes", SCOPE),
                ("device_code", device_code),
                ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ],
        )?;
        Ok(match (status, v["message"].as_str().unwrap_or_default()) {
            (200, _) => Poll::Done(tokens(&v)?),
            (_, "authorization_pending") => Poll::Pending,
            (_, "slow_down") => Poll::SlowDown,
            _ => Poll::Failed,
        })
    }

    /// New tokens for a user, or `None` when the refresh token no longer works.
    pub fn refresh(&self, refresh: &str) -> Result<Option<Tokens>, String> {
        let (status, v) = self.form(
            "https://id.twitch.tv/oauth2/token",
            &[
                ("client_id", &self.id),
                ("client_secret", &self.secret),
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh),
            ],
        )?;
        match status {
            200 => tokens(&v).map(Some),
            400 | 401 => Ok(None),
            _ => Err(format!("Twitch answered {status}")),
        }
    }

    /// Ends a user's link on Twitch's side.
    pub fn revoke(&self, access: &str) -> Result<(), String> {
        let fields = [("client_id", self.id.as_str()), ("token", access)];
        let response = self
            .agent
            .post("https://id.twitch.tv/oauth2/revoke")
            .send_form(fields)
            .map_err(|e| e.to_string())?;
        match response.status().as_u16() {
            // 400: the token was already dead.
            200 | 400 => Ok(()),
            status => Err(format!("Twitch answered {status}")),
        }
    }

    /// The login and user ID behind an access token.
    pub fn whoami(&self, access: &str) -> Result<(String, String), String> {
        let mut response = self
            .agent
            .get("https://id.twitch.tv/oauth2/validate")
            .header("Authorization", &format!("OAuth {access}"))
            .call()
            .map_err(|e| e.to_string())?;
        let body = response
            .body_mut()
            .read_to_string()
            .map_err(|e| e.to_string())?;
        let v = parse(&body)?;
        match (v["login"].as_str(), v["user_id"].as_str()) {
            (Some(login), Some(id)) => Ok((login.to_owned(), id.to_owned())),
            _ => Err("Twitch did not accept the token".to_owned()),
        }
    }

    /// Sends a chat message as the user.
    pub fn send(
        &self,
        access: &str,
        broadcaster: &str,
        sender: &str,
        text: &str,
    ) -> Result<Sent, String> {
        let body = json!({ "broadcaster_id": broadcaster, "sender_id": sender, "message": text });
        let url = "https://api.twitch.tv/helix/chat/messages";
        let (status, v) = self.helix(url, access, Some(body))?;
        Ok(match status {
            200 if v["data"][0]["is_sent"] == true => Sent::Ok,
            200 => Sent::Dropped(
                v["data"][0]["drop_reason"]["message"]
                    .as_str()
                    .unwrap_or("dropped")
                    .to_owned(),
            ),
            401 => Sent::Unauthorized,
            429 => Sent::Dropped("too many messages".to_owned()),
            _ => Sent::Dropped(
                v["message"]
                    .as_str()
                    .map_or_else(|| format!("Twitch answered {status}"), str::to_owned),
            ),
        })
    }
}

/// A chat badge version: `set/version`, its title and 18×18 image.
#[derive(Clone, Debug, PartialEq)]
pub struct Badge {
    pub key: String,
    pub title: String,
    pub image: String,
}

fn badges(value: &Value) -> Vec<Badge> {
    let mut out = Vec::new();
    for set in value["data"].as_array().into_iter().flatten() {
        let set_id = set["set_id"].as_str().unwrap_or_default();
        for v in set["versions"].as_array().into_iter().flatten() {
            let text = |key: &str| v[key].as_str().unwrap_or_default().to_owned();
            out.push(Badge {
                key: format!("{set_id}/{}", text("id")),
                title: text("title"),
                image: text("image_url_1x"),
            });
        }
    }
    out
}

fn tokens(v: &Value) -> Result<Tokens, String> {
    match (v["access_token"].as_str(), v["refresh_token"].as_str()) {
        (Some(access), Some(refresh)) => Ok(Tokens {
            access: access.to_owned(),
            refresh: refresh.to_owned(),
        }),
        _ => Err("no tokens in Twitch's answer".to_owned()),
    }
}

/// `login -> title` from a Helix `streams` answer.
fn streams(value: &Value) -> Result<HashMap<String, String>, String> {
    let data = value["data"]
        .as_array()
        .ok_or("no data in Twitch's answer")?;
    Ok(data
        .iter()
        .filter(|s| s["type"] == "live")
        .filter_map(|s| {
            let login = s["user_login"].as_str()?.to_lowercase();
            Some((login, s["title"].as_str().unwrap_or("").trim().to_owned()))
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_streams() {
        let body = r#"{"data":[{"user_login":"Your_Channel","type":"live","title":" Майн "},{"user_login":"x","type":""}],"pagination":{}}"#;
        let live = streams(&parse(body).unwrap()).unwrap();
        assert_eq!(live.len(), 1);
        assert_eq!(live["your_channel"], "Майн");
        assert!(
            streams(&parse(r#"{"data":[]}"#).unwrap())
                .unwrap()
                .is_empty()
        );
        assert!(streams(&parse("{}").unwrap()).is_err());
    }

    #[test]
    fn reads_badges() {
        let body = r#"{"data":[{"set_id":"vip","versions":[{"id":"1","title":"VIP","image_url_1x":"https://x/1"}]}]}"#;
        assert_eq!(
            badges(&parse(body).unwrap()),
            [Badge {
                key: "vip/1".into(),
                title: "VIP".into(),
                image: "https://x/1".into()
            }]
        );
    }

    #[test]
    fn reads_tokens() {
        let v = parse(r#"{"access_token":"a","refresh_token":"r","expires_in":1}"#).unwrap();
        assert_eq!(
            tokens(&v).unwrap(),
            Tokens {
                access: "a".into(),
                refresh: "r".into()
            }
        );
        assert!(tokens(&parse("{}").unwrap()).is_err());
    }
}
