//! Crash reports, ask first. A panic or a fatal signal writes one file under `<data>/indiecrumb/crashes/`;
//! the next launch asks "Hushpen quit unexpectedly." (Report…, Ignore). Report… shows the Problem
//! Report window with the exact text; nothing is sent unless the person presses Send to Developer.
//! Ignore, Don't Send, or closing the window deletes the report.
//!
//! The same client sends the IndieCrumb daily usage ping, see [`ping_daily`].

use crate::updater::Updater;
use gpui_kit::{App, WeakEntity};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

/// The public IndieCrumb ingest key: it ships in the app and can only submit reports.
const KEY: &str = "ic_pub_e02ef20e5bf29972c8ce2a943c407ddf";

/// Opens the client and installs the panic hook. Call once, early, before the window opens.
pub fn start(data: &Path) -> Option<Arc<indiecrumb::Client>> {
    let client = indiecrumb::Client::new(indiecrumb::Config {
        endpoint: "https://crumb.samhq.app".into(),
        key: KEY.into(),
        version: env!("CARGO_PKG_VERSION").into(),
        // The same integer build the update check sends (2.6.1 is 2006001).
        build: hushpen_core::update::Version::parse(hushpen_core::VERSION)
            .map(|v| v.build().to_string())
            .unwrap_or_default(),
        dir: data.join("indiecrumb"),
        // The hook only writes a local file; sending always waits for Send.
        enabled: true,
        transport: Box::new(indiecrumb::Ureq::default()),
    });
    match client {
        Ok(client) => {
            client.install_panic_hook();
            // Release candidates (`2.7.0-rc.1`) count as beta, debug builds (`-dev`) as internal.
            client.set_channel(match hushpen_core::BUILD_VERSION {
                v if v.ends_with("-dev") => indiecrumb::usage::Channel::Internal,
                v if v.contains('-') => indiecrumb::usage::Channel::Beta,
                _ => indiecrumb::usage::Channel::Production,
            });
            Some(Arc::new(client))
        }
        Err(error) => {
            eprintln!("hushpen: crash reports are off: {error}");
            None
        }
    }
}

/// Shows the waiting crash report, if there is one, without activating the app.
pub fn ask(client: &Arc<indiecrumb::Client>, cx: &mut App) {
    indiecrumb::ui::ask_crash(Arc::clone(client), "Hushpen", cx);
}

/// The daily usage ping: 30 s after launch, then every hour; the client sends at most one a UTC day
/// (plus one move ping after an update the same day). It goes only while "Share anonymous usage"
/// is on (the default); "Check for updates" does not matter.
pub fn ping_daily(client: Arc<indiecrumb::Client>, updater: WeakEntity<Updater>, cx: &mut App) {
    cx.spawn(async move |cx| {
        let mut wait = Duration::from_secs(30);
        loop {
            cx.background_executor().timer(wait).await;
            wait = Duration::from_secs(60 * 60);
            let Ok(on) = updater.update(cx, |updater, _| updater.usage_ping_on()) else {
                break;
            };
            if on {
                let client = Arc::clone(&client);
                // Hushpen has no paid tier, so `pro` is always false.
                cx.background_executor()
                    .spawn(async move { client.ping_if_due(false) })
                    .await;
            }
        }
    })
    .detach();
}
