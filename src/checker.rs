use chrono::NaiveDate;
use tokio::process::Command;

/// Result of checking password expiration.
#[derive(Debug, Clone)]
pub struct PasswordStatus {
    pub last_changed: NaiveDate,
    pub expires_on: NaiveDate,
    pub days_left: u8,
}

/// Severity level for UI display.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// More than 7 days — all good
    Safe,
    /// 4–7 days remaining
    Warning,
    /// 1–3 days remaining
    Critical,
    /// Already expired (≤ 0 days)
    Expired,
}

impl PasswordStatus {
    pub fn severity(&self, warn_days: u8) -> Severity {
        if self.days_left <= 0 {
            Severity::Expired
        } else if self.days_left <= 3 {
            Severity::Critical
        } else if self.days_left <= warn_days {
            Severity::Warning
        } else {
            Severity::Safe
        }
    }
}

/// Parse the "Last password change" date from `chage -l $USER`.
///
/// Example line: `Last password change                    : Nov 27, 2025`
fn parse_last_change(output: &str) -> Option<NaiveDate> {
    for line in output.lines() {
        if line.contains("Last password change") {
            let value = line
                .split(':')
                .skip(1)
                .collect::<Vec<_>>()
                .join(":")
                .trim()
                .to_string();
            if value.eq_ignore_ascii_case("never") || value.is_empty() {
                tracing::warn!("Last password change is 'never'");
                return None;
            }
            // Try common formats: "Nov 27, 2025", "2025-11-27", etc.
            let formats = ["%b %d, %Y", "%Y-%m-%d", "%m/%d/%Y", "%d %b %Y"];
            for fmt in &formats {
                if let Ok(d) = NaiveDate::parse_from_str(&value, fmt) {
                    return Some(d);
                }
            }
            tracing::error!("Could not parse date: '{value}'");
            return None;
        }
    }
    tracing::warn!("'Last password change' not found in chage output");
    None
}

/// Run `chage -l $USER` asynchronously and compute password expiry.
pub async fn check(max_age_days: u8) -> Option<PasswordStatus> {
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("LOGNAME"))
        .unwrap_or_else(|_| "root".into());

    let output = Command::new("chage")
        .args(["-l", &user])
        .output()
        .await
        .map_err(|e| tracing::error!("Failed to run chage: {e}"))
        .ok()?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        tracing::error!("chage failed: {stderr}");
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_changed = parse_last_change(&stdout)?;
    let expires_on = last_changed + chrono::Duration::days(i64::from(max_age_days));
    let days_raw = (expires_on - chrono::Local::now().date_naive()).num_days();
    let days_left =
        u8::try_from(days_raw.clamp(i64::from(i16::MIN), i64::from(i16::MAX))).unwrap_or(u8::MAX);

    tracing::info!(
        "Last changed: {last_changed} | Policy: {max_age_days}d | Expires: {expires_on} | Days left: {days_left}"
    );

    Some(PasswordStatus {
        last_changed,
        expires_on,
        days_left,
    })
}
