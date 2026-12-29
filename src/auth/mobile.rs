// src/auth/mobile.rs
use chrono::{DateTime, Duration, Utc};
use parking_lot::Mutex;
use rand::distr::{Alphanumeric, SampleString};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use utoipa::ToSchema;

#[derive(Debug, Clone)]
pub struct MobilePairingSession {
    pub pair_code: String,
    pub user_id: String,
    pub username: String,
    pub is_admin: bool,
    pub created_at: DateTime<Utc>,
    pub expires_at: DateTime<Utc>,
}

#[derive(Clone, Default)]
pub struct MobilePairingStore {
    inner: Arc<Mutex<HashMap<String, MobilePairingSession>>>,
}

impl MobilePairingStore {
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Generates a new 3-minute pairing session for mobile app QR scan
    pub fn create_session(&self, user_id: &str, username: &str, is_admin: bool) -> MobilePairingSession {
        let mut map = self.inner.lock();
        let now = Utc::now();

        // Evict expired sessions and cap total pending codes.
        map.retain(|_, s| s.expires_at > now);
        const MAX_PENDING_PAIRS: usize = 500;
        if map.len() >= MAX_PENDING_PAIRS {
            let mut by_age: Vec<(String, DateTime<Utc>)> = map.iter().map(|(k, s)| (k.clone(), s.created_at)).collect();
            by_age.sort_by_key(|(_, at)| *at);
            let drop_count = map.len() - MAX_PENDING_PAIRS / 2;
            for (k, _) in by_age.into_iter().take(drop_count) {
                map.remove(&k);
            }
        }

        let random_part = Alphanumeric.sample_string(&mut rand::rng(), 32);
        let pair_code = format!("conduit_pair_{}", random_part);
        let expires_at = now + Duration::seconds(180);

        let session = MobilePairingSession {
            pair_code: pair_code.clone(),
            user_id: user_id.to_string(),
            username: username.to_string(),
            is_admin,
            created_at: now,
            expires_at,
        };

        map.insert(pair_code, session.clone());
        session
    }

    /// Single-use redemption of mobile pairing session
    pub fn redeem_session(&self, pair_code: &str) -> Option<MobilePairingSession> {
        let mut map = self.inner.lock();
        let now = Utc::now();

        // Clean expired
        map.retain(|_, s| s.expires_at > now);

        if let Some(session) = map.remove(pair_code) {
            if session.expires_at > now {
                return Some(session);
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct CreatePairTokenResponse {
    pub pair_code: String,
    pub qr_payload: String,
    pub server_url: Option<String>,
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MobilePairRequest {
    pub pair_code: String,
    pub device_name: Option<String>,
    /// Made up by the app when it's installed; pairing the same one again replaces its entry.
    pub device_id: Option<String>,
    /// `android` or `ios`.
    #[serde(default)]
    pub platform: Option<String>,
    #[serde(default)]
    pub app_version: Option<String>,
}

/// Sent by the mobile app when signing in with a password, so it's listed as a device too.
#[derive(Debug, Clone, Default, Deserialize, ToSchema)]
pub struct LoginDevice {
    pub name: String,
    pub id: Option<String>,
    pub platform: Option<String>,
    pub app_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
pub struct MobilePairResponse {
    pub token: String,
    pub user: crate::db::UserRecord,
    pub server_version: String,
    pub ws_endpoint: String,
}
