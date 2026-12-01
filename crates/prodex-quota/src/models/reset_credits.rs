use super::RateLimitResetCreditsSummary;
use serde::Deserialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum RateLimitResetCreditExpiry {
    #[default]
    Unavailable,
    Never,
    At(i64),
}

#[derive(Deserialize)]
struct ResetCreditDetails {
    credits: Vec<ResetCredit>,
}

#[derive(Deserialize)]
struct ResetCredit {
    status: String,
    #[serde(default, deserialize_with = "deserialize_expiry")]
    expires_at: RateLimitResetCreditExpiry,
}

fn deserialize_expiry<'de, D>(deserializer: D) -> Result<RateLimitResetCreditExpiry, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(match value {
        serde_json::Value::Null => RateLimitResetCreditExpiry::Never,
        serde_json::Value::String(value) => chrono::DateTime::parse_from_rfc3339(&value)
            .map(|value| RateLimitResetCreditExpiry::At(value.timestamp()))
            .unwrap_or_default(),
        _ => RateLimitResetCreditExpiry::Unavailable,
    })
}

impl RateLimitResetCreditsSummary {
    pub fn update_next_expiry_from_details(&mut self, body: &[u8]) -> anyhow::Result<()> {
        self.next_expiry = RateLimitResetCreditExpiry::Unavailable;
        let details: ResetCreditDetails = serde_json::from_slice(body)?;
        anyhow::ensure!(
            details.credits.len() <= 1_000_000,
            "too many reset-credit entries"
        );
        if self.available_count > 0 {
            self.next_expiry = next_expiry(&details.credits);
        }
        Ok(())
    }
}

fn next_expiry(credits: &[ResetCredit]) -> RateLimitResetCreditExpiry {
    use RateLimitResetCreditExpiry::{At, Never, Unavailable};
    let mut next = Unavailable;
    for credit in credits.iter().filter(|credit| credit.status == "available") {
        next = match (next, credit.expires_at) {
            (_, Unavailable) => return Unavailable,
            (Unavailable, Never) => Never,
            (current, Never) => current,
            (At(current), At(candidate)) => At(current.min(candidate)),
            (_, At(candidate)) => At(candidate),
        };
    }
    next
}

#[cfg(test)]
#[path = "../../tests/src/models/reset_credits.rs"]
mod tests;
