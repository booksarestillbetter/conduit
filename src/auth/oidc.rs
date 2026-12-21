// src/auth/oidc.rs
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine as _;
use parking_lot::Mutex;
use rand::RngCore;
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::config::model::OidcConfig;

const OIDC_STATE_TTL: Duration = Duration::from_secs(600);
const MAX_PENDING_STATES: usize = 512;

#[derive(Debug, Clone)]
pub struct OidcPendingAuth {
    pub code_verifier: String,
    pub nonce: String,
    pub created_at: Instant,
}

#[derive(Clone, Default)]
pub struct OidcStateStore {
    inner: Arc<Mutex<HashMap<String, OidcPendingAuth>>>,
}

impl OidcStateStore {
    pub fn insert(&self, state: String, pending: OidcPendingAuth) {
        let mut guard = self.inner.lock();
        let now = Instant::now();
        guard.retain(|_, v| now.duration_since(v.created_at) < OIDC_STATE_TTL);
        if guard.len() >= MAX_PENDING_STATES {
            if let Some(oldest_key) = guard
                .iter()
                .min_by_key(|(_, v)| v.created_at)
                .map(|(k, _)| k.clone())
            {
                guard.remove(&oldest_key);
            }
        }
        guard.insert(state, pending);
    }

    pub fn take(&self, state: &str) -> Option<OidcPendingAuth> {
        let mut guard = self.inner.lock();
        let pending = guard.remove(state)?;
        if Instant::now().duration_since(pending.created_at) >= OIDC_STATE_TTL {
            return None;
        }
        Some(pending)
    }
}

#[derive(Debug, Clone, Deserialize)]
pub struct OidcDiscoveryDoc {
    pub issuer: String,
    pub authorization_endpoint: String,
    pub token_endpoint: String,
    #[serde(default)]
    pub userinfo_endpoint: Option<String>,
    pub jwks_uri: String,
}

#[derive(Debug, Deserialize)]
struct OidcTokenResponse {
    #[serde(default)]
    access_token: Option<String>,
    #[serde(default)]
    id_token: Option<String>,
}

#[derive(Debug, Deserialize, Default, Clone)]
pub struct OidcUserClaims {
    #[serde(default)]
    pub sub: Option<String>,
    #[serde(default)]
    pub preferred_username: Option<String>,
    #[serde(default)]
    pub email: Option<String>,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub nonce: Option<String>,
    #[serde(default)]
    pub groups: Vec<String>,
}

/// Who signed in: the provider's stable identity (`issuer`, `sub`) plus the details used to
/// name and place a new account.
#[derive(Debug, Clone)]
pub struct OidcIdentity {
    pub issuer: String,
    pub subject: String,
    pub username: String,
    pub role: String,
}

pub fn random_urlsafe_token(byte_len: usize) -> String {
    let mut bytes = vec![0u8; byte_len];
    rand::rng().fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(&bytes)
}

pub fn generate_pkce_pair() -> (String, String) {
    let verifier = random_urlsafe_token(32);
    let digest = Sha256::digest(verifier.as_bytes());
    let challenge = URL_SAFE_NO_PAD.encode(digest);
    (verifier, challenge)
}

const DISCOVERY_TTL: Duration = Duration::from_secs(3600);

struct CachedProvider {
    fetched: Instant,
    doc: OidcDiscoveryDoc,
    jwks: jsonwebtoken::jwk::JwkSet,
}

static PROVIDERS: std::sync::OnceLock<Mutex<HashMap<String, Arc<CachedProvider>>>> = std::sync::OnceLock::new();

fn providers() -> &'static Mutex<HashMap<String, Arc<CachedProvider>>> {
    PROVIDERS.get_or_init(|| Mutex::new(HashMap::new()))
}

fn check_endpoint(url: &str, cfg: &OidcConfig) -> anyhow::Result<()> {
    let parsed = crate::api::validate_integration_url(url).map_err(|e| anyhow::anyhow!("OIDC address {url}: {e}"))?;
    if parsed.scheme() != "https" && !cfg.allow_http {
        anyhow::bail!("OIDC addresses must use https:// (turn on \"Allow plain http\" only for a provider on a trusted network)");
    }
    Ok(())
}

/// Discovery document and signing keys for the issuer, cached for an hour (so the public
/// sign-in route doesn't make a request to the provider on every hit).
/// The shortest gap between two forced refreshes of a provider's keys.
const FORCED_REFRESH_GAP: std::time::Duration = std::time::Duration::from_secs(60);

async fn provider(client: &reqwest::Client, cfg: &OidcConfig, force_keys: bool) -> anyhow::Result<Arc<CachedProvider>> {
    let base = cfg.issuer_url.trim().trim_end_matches('/').to_string();
    check_endpoint(&base, cfg)?;
    if let Some(p) = providers().lock().get(&base) {
        // A forced refresh (keys may have rotated) still waits a minute between fetches, so a
        // stream of bad tokens can't make Conduit hammer the provider.
        let fresh_enough = if force_keys { FORCED_REFRESH_GAP } else { DISCOVERY_TTL };
        if p.fetched.elapsed() < fresh_enough {
            return Ok(p.clone());
        }
    }
    let url = format!("{base}/.well-known/openid-configuration");
    let resp = client.get(&url).send().await.map_err(|e| anyhow::anyhow!(crate::net::error_text(&e)))?;
    if !resp.status().is_success() {
        anyhow::bail!("OIDC discovery returned HTTP {}", resp.status());
    }
    let doc: OidcDiscoveryDoc = resp.json().await?;
    if doc.issuer.trim_end_matches('/') != base {
        anyhow::bail!("The provider says its issuer is {}, not {}", doc.issuer, base);
    }
    for endpoint in [&doc.authorization_endpoint, &doc.token_endpoint, &doc.jwks_uri] {
        check_endpoint(endpoint, cfg)?;
    }
    if let Some(ui) = &doc.userinfo_endpoint {
        check_endpoint(ui, cfg)?;
    }
    let jwks: jsonwebtoken::jwk::JwkSet = client
        .get(&doc.jwks_uri)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!(crate::net::error_text(&e)))?
        .error_for_status()?
        .json()
        .await?;
    let cached = Arc::new(CachedProvider { fetched: Instant::now(), doc, jwks });
    providers().lock().insert(base, cached.clone());
    Ok(cached)
}

pub async fn discover_endpoints(client: &reqwest::Client, cfg: &OidcConfig) -> anyhow::Result<OidcDiscoveryDoc> {
    Ok(provider(client, cfg, false).await?.doc.clone())
}

/// Checks the ID token's signature against the provider's published keys, and its issuer,
/// audience, expiry and nonce. Returns its claims.
fn verify_id_token(
    id_token: &str,
    jwks: &jsonwebtoken::jwk::JwkSet,
    cfg: &OidcConfig,
    issuer: &str,
    expected_nonce: &str,
) -> anyhow::Result<OidcUserClaims> {
    use jsonwebtoken::{Algorithm, DecodingKey, Validation};
    let header = jsonwebtoken::decode_header(id_token)?;
    let key = match header.alg {
        Algorithm::HS256 | Algorithm::HS384 | Algorithm::HS512 => {
            if cfg.client_secret.is_empty() {
                anyhow::bail!("The ID token is signed with the client secret, but none is configured");
            }
            DecodingKey::from_secret(cfg.client_secret.as_bytes())
        }
        _ => {
            let jwk = match &header.kid {
                Some(kid) => jwks.find(kid),
                None if jwks.keys.len() == 1 => jwks.keys.first(),
                None => None,
            }
            .ok_or_else(|| anyhow::anyhow!("The provider's keys don't include the one this ID token was signed with"))?;
            check_jwk_fits(jwk, header.alg)?;
            DecodingKey::from_jwk(jwk)?
        }
    };
    let mut validation = Validation::new(header.alg);
    validation.set_issuer(&[issuer]);
    validation.set_audience(&[cfg.client_id.as_str()]);
    validation.set_required_spec_claims(&["exp", "iss", "aud", "sub"]);
    validation.leeway = 60;
    let data = jsonwebtoken::decode::<OidcUserClaims>(id_token, &key, &validation)?;
    let claims = data.claims;
    match claims.nonce.as_deref() {
        Some(n) if n == expected_nonce => Ok(claims),
        Some(_) => anyhow::bail!("OIDC ID token nonce mismatch"),
        None => anyhow::bail!("The ID token has no nonce"),
    }
}

/// A published key may only verify signatures (`use` absent or `sig`), and when it names an
/// algorithm, only that one.
fn check_jwk_fits(jwk: &jsonwebtoken::jwk::Jwk, alg: jsonwebtoken::Algorithm) -> anyhow::Result<()> {
    use jsonwebtoken::jwk::PublicKeyUse;
    if let Some(u) = &jwk.common.public_key_use {
        if *u != PublicKeyUse::Signature {
            anyhow::bail!("The provider's key for this ID token isn't a signing key");
        }
    }
    if let Some(ka) = &jwk.common.key_algorithm {
        if format!("{ka:?}") != format!("{alg:?}") {
            anyhow::bail!("The ID token says it uses {alg:?}, but the provider's key is for {ka:?}");
        }
    }
    Ok(())
}

pub async fn exchange_code_for_user(
    client: &reqwest::Client,
    cfg: &OidcConfig,
    code: &str,
    code_verifier: &str,
    expected_nonce: &str,
    redirect_uri: &str,
) -> anyhow::Result<OidcIdentity> {
    let prov = provider(client, cfg, false).await?;
    let doc = &prov.doc;
    let mut form: Vec<(&str, &str)> = vec![
        ("grant_type", "authorization_code"),
        ("code", code),
        ("redirect_uri", redirect_uri),
        ("client_id", cfg.client_id.as_str()),
        ("code_verifier", code_verifier),
    ];
    if !cfg.client_secret.is_empty() {
        form.push(("client_secret", cfg.client_secret.as_str()));
    }

    let token_resp = client
        .post(&doc.token_endpoint)
        .form(&form)
        .send()
        .await
        .map_err(|e| anyhow::anyhow!(crate::net::error_text(&e)))?;
    if !token_resp.status().is_success() {
        let status = token_resp.status();
        anyhow::bail!("OIDC token exchange failed ({})", status);
    }
    let tokens: OidcTokenResponse = token_resp.json().await?;
    let id_token = tokens.id_token.ok_or_else(|| anyhow::anyhow!("The provider sent no ID token"))?;

    let mut claims = match verify_id_token(&id_token, &prov.jwks, cfg, &doc.issuer, expected_nonce) {
        Ok(c) => c,
        Err(_) => {
            // Keys may have rotated since they were cached; fetch them once more.
            let fresh = provider(client, cfg, true).await?;
            verify_id_token(&id_token, &fresh.jwks, cfg, &fresh.doc.issuer, expected_nonce)?
        }
    };
    let subject = claims.sub.clone().filter(|s| !s.is_empty()).ok_or_else(|| anyhow::anyhow!("The ID token has no subject"))?;

    if let (Some(ref userinfo_url), Some(ref access_token)) = (&doc.userinfo_endpoint, &tokens.access_token) {
        if let Ok(ui_resp) = client.get(userinfo_url).bearer_auth(access_token).send().await {
            if ui_resp.status().is_success() {
                if let Ok(ui_claims) = ui_resp.json::<OidcUserClaims>().await {
                    // UserInfo must describe the same person as the ID token.
                    if ui_claims.sub.as_deref() == Some(subject.as_str()) {
                        if claims.preferred_username.is_none() {
                            claims.preferred_username = ui_claims.preferred_username;
                        }
                        if claims.email.is_none() {
                            claims.email = ui_claims.email;
                        }
                        if claims.name.is_none() {
                            claims.name = ui_claims.name;
                        }
                        if claims.groups.is_empty() {
                            claims.groups = ui_claims.groups;
                        }
                    }
                }
            }
        }
    }

    let username = claims
        .preferred_username
        .or(claims.email)
        .or(claims.name)
        .unwrap_or_else(|| subject.clone())
        .trim()
        .to_string();

    let is_admin_group = !cfg.admin_groups.is_empty()
        && claims.groups.iter().any(|g| cfg.admin_groups.iter().any(|ag| ag == g));
    let role = if is_admin_group {
        "admin".to_string()
    } else {
        crate::db::normalize_role(&cfg.default_role).to_string()
    };

    Ok(OidcIdentity { issuer: doc.issuer.clone(), subject, username, role })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_key_must_be_for_signing_with_the_tokens_algorithm() {
        let jwk = |extra: &str| -> jsonwebtoken::jwk::Jwk {
            serde_json::from_str(&format!(r#"{{"kty":"RSA","n":"AQAB","e":"AQAB"{extra}}}"#)).unwrap()
        };
        use jsonwebtoken::Algorithm::{RS256, RS512};
        assert!(super::check_jwk_fits(&jwk(""), RS256).is_ok());
        assert!(super::check_jwk_fits(&jwk(r#","use":"sig","alg":"RS256""#), RS256).is_ok());
        assert!(super::check_jwk_fits(&jwk(r#","use":"enc""#), RS256).is_err());
        assert!(super::check_jwk_fits(&jwk(r#","alg":"RS512""#), RS256).is_err());
        assert!(super::check_jwk_fits(&jwk(r#","alg":"RS512""#), RS512).is_ok());
    }

    use super::*;

    fn cfg() -> OidcConfig {
        OidcConfig { client_id: "conduit".into(), client_secret: "s3cret-s3cret-s3cret-s3cret-123".into(), ..Default::default() }
    }

    fn token(claims: serde_json::Value) -> String {
        jsonwebtoken::encode(
            &jsonwebtoken::Header::new(jsonwebtoken::Algorithm::HS256),
            &claims,
            &jsonwebtoken::EncodingKey::from_secret(cfg().client_secret.as_bytes()),
        )
        .unwrap()
    }

    fn claims(nonce: Option<&str>, aud: &str, iss: &str) -> serde_json::Value {
        let exp = chrono::Utc::now().timestamp() + 300;
        let mut v = serde_json::json!({"sub": "user-1", "aud": aud, "iss": iss, "exp": exp, "preferred_username": "ann"});
        if let Some(n) = nonce {
            v["nonce"] = n.into();
        }
        v
    }

    #[test]
    fn id_tokens_are_checked() {
        let jwks = jsonwebtoken::jwk::JwkSet { keys: vec![] };
        let iss = "https://idp.example.com";
        assert!(verify_id_token(&token(claims(Some("n1"), "conduit", iss)), &jwks, &cfg(), iss, "n1").is_ok());
        assert!(verify_id_token(&token(claims(None, "conduit", iss)), &jwks, &cfg(), iss, "n1").is_err(), "nonce is required");
        assert!(verify_id_token(&token(claims(Some("n2"), "conduit", iss)), &jwks, &cfg(), iss, "n1").is_err());
        assert!(verify_id_token(&token(claims(Some("n1"), "other-app", iss)), &jwks, &cfg(), iss, "n1").is_err());
        assert!(verify_id_token(&token(claims(Some("n1"), "conduit", "https://evil.example")), &jwks, &cfg(), iss, "n1").is_err());
        let mut forged = token(claims(Some("n1"), "conduit", iss));
        forged.push('x');
        assert!(verify_id_token(&forged, &jwks, &cfg(), iss, "n1").is_err());
    }
}
