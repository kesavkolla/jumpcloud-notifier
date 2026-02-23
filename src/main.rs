use crate::checker::{PasswordStatus, Severity};
use crate::config::CONFIG;
use ksni::TrayMethods;
use std::time::Duration;
use tokio::sync::mpsc;
use tokio::time;

mod checker;
mod config;
mod icon;

/// The tray state — ksni calls trait methods on this to render.
#[derive(Debug)]
struct PasswordTray {
    status: Option<PasswordStatus>,
    refresh_tx: mpsc::UnboundedSender<()>,
}

impl PasswordTray {
    fn severity(&self) -> Severity {
        match &self.status {
            Some(st) => st.severity(CONFIG.watcher.warn_days),
            None => Severity::Safe,
        }
    }

    fn status_text(&self) -> String {
        match &self.status {
            Some(st) if st.days_left <= 0 => {
                format!("⚠ PASSWORD EXPIRED on {}", st.expires_on)
            }
            Some(st) if st.days_left <= CONFIG.watcher.warn_days => {
                format!(
                    "⏰ Expires in {} day{}",
                    st.days_left,
                    if st.days_left == 1 { "" } else { "s" }
                )
            }
            Some(st) => format!("✅ {} days until expiry", st.days_left),
            None => "No expiration data".to_string(),
        }
    }

    fn detail_text(&self) -> String {
        match &self.status {
            Some(st) => format!(
                "Changed: {} → Expires: {} ({}d policy)",
                st.last_changed, st.expires_on, CONFIG.policy.password_max_age_days
            ),
            None => "Run: chage -l $USER to debug".to_string(),
        }
    }
}

impl ksni::Tray for PasswordTray {
    fn id(&self) -> String {
        "jc-password-watcher".into()
    }

    fn title(&self) -> String {
        "JC Password Watcher".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        let days = self.status.as_ref().map(|s| s.days_left);
        vec![icon::generate_icon(days, self.severity())]
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip {
            title: self.status_text(),
            description: self.detail_text(),
            icon_name: String::new(),
            icon_pixmap: Vec::new(),
        }
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::*;
        vec![
            StandardItem {
                label: self.status_text(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: self.detail_text(),
                enabled: false,
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Refresh Now".into(),
                activate: Box::new(|tray: &mut PasswordTray| {
                    let _ = tray.refresh_tx.send(());
                }),
                ..Default::default()
            }
            .into(),
            StandardItem {
                label: "Open Config".into(),
                activate: Box::new(|_: &mut PasswordTray| {
                    let path = config::config_path();
                    let _ = std::process::Command::new("xdg-open").arg(path).spawn();
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit".into(),
                activate: Box::new(|_: &mut PasswordTray| {
                    std::process::exit(0);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

async fn send_notification(status: &PasswordStatus) {
    let days_left = status.days_left;
    let expires_on = status.expires_on.to_string();

    // notify-rust is sync D-Bus — offload to blocking thread
    let result = tokio::task::spawn_blocking(move || {
        let (title, body, urgency) = if days_left <= 0 {
            (
                "🔒 JumpCloud Password Expired!".to_string(),
                format!("Your password expired on {expires_on}. Reset it immediately."),
                notify_rust::Urgency::Critical,
            )
        } else if days_left <= 3 {
            (
                format!(
                    "🔒 Password Expires in {} Day{}!",
                    days_left,
                    if days_left == 1 { "" } else { "s" }
                ),
                format!("Your password expires on {expires_on}. Change it now."),
                notify_rust::Urgency::Critical,
            )
        } else {
            (
                format!("🔒 Password Expires in {days_left} Days"),
                format!("Your password expires on {expires_on}."),
                notify_rust::Urgency::Normal,
            )
        };

        notify_rust::Notification::new()
            .appname("JC Password Watcher")
            .summary(&title)
            .body(&body)
            .icon("dialog-password")
            .urgency(urgency)
            .timeout(10_000)
            .show()
    })
    .await;

    match result {
        Ok(Err(e)) => tracing::error!("Failed to send notification: {e}"),
        Err(e) => tracing::error!("Notification task panicked: {e}"),
        _ => {}
    }
}

/// Run a password check and optionally send notification. Returns the status.
async fn refresh(last_notified_day: &mut Option<u8>) -> Option<PasswordStatus> {
    tracing::info!("Checking password expiration…");
    let status = checker::check(CONFIG.policy.password_max_age_days).await?;

    if status.days_left <= CONFIG.watcher.notify_days
        && *last_notified_day != Some(status.days_left)
    {
        send_notification(&status).await;
        *last_notified_day = Some(status.days_left);
    }

    Some(status)
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::from_default_env()
                .add_directive("jc_password_watcher=info".parse().unwrap()),
        )
        .init();

    tracing::info!(
        "Config loaded: max_age={}d, warn={}d, notify={}d, interval={}m",
        CONFIG.policy.password_max_age_days,
        CONFIG.watcher.warn_days,
        CONFIG.watcher.notify_days,
        CONFIG.watcher.check_interval_minutes,
    );

    let (refresh_tx, mut refresh_rx) = mpsc::unbounded_channel::<()>();
    // Initial check
    let mut last_notified_day: Option<u8> = None;
    let initial_status = refresh(&mut last_notified_day).await;

    // Build and spawn tray
    let tray = PasswordTray {
        status: initial_status,
        refresh_tx,
    };
    let handle = tray
        .spawn()
        .await
        .expect("Failed to spawn tray icon on D-Bus");

    // Event loop: interval tick OR manual refresh signal
    let mut interval = time::interval(Duration::from_secs(
        u64::from(CONFIG.watcher.check_interval_minutes) * 60,
    ));
    interval.tick().await; // consume immediate first tick

    loop {
        tokio::select! {
            _ = interval.tick() => {},
            _ = refresh_rx.recv() => {},
        }

        if let Some(status) = refresh(&mut last_notified_day).await {
            handle
                .update(|tray| {
                    tray.status = Some(status);
                })
                .await;
        }
    }
}
