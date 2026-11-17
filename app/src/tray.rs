/*
 * Copyright (c) 2026 Kuroki-Kael / PipeLink Contributors.
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

//! Daemon-side `StatusNotifierItem` tray icon (`org.kde.StatusNotifierItem` + `dbusmenu`)
//! compiled when the `gui` feature is enabled.

mod launcher;
mod menu;

use std::{
    process::Child,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures_lite::StreamExt;
use menu::{TrayMenu, rgba_to_argb};
use tokio::sync::watch;
use tracing::{debug, info, warn};
use zbus::{
    Connection, Proxy,
    connection::Builder,
    interface,
    proxy::{Builder as ProxyBuilder, CacheProperties},
    zvariant::ObjectPath,
};

const ICON_RGBA_64: &[u8] = include_bytes!("../../assets/pipelink-64.rgba");
const WATCHER_BUS_NAME: &str = "org.kde.StatusNotifierWatcher";
const WATCHER_OBJECT_PATH: &str = "/StatusNotifierWatcher";
const DBUS_RECONNECT_DELAY: Duration = Duration::from_secs(5);
const WATCHER_EXPORT_RETRY_DELAY: Duration = Duration::from_millis(200);

#[derive(Clone)]
pub(super) struct TrayController {
    gui_child: Arc<Mutex<Option<Child>>>,
    shutdown_tx: watch::Sender<bool>,
}

impl TrayController {
    pub(super) fn open_gui(&self) {
        launcher::launch_independent_gui(&self.gui_child);
    }

    pub(super) fn quit_daemon(&self) {
        let _ = self.shutdown_tx.send(true);
    }
}

struct StatusNotifierItem {
    controller: TrayController,
    icon_argb: Vec<u8>,
}

#[interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn category(&self) -> &'static str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn id(&self) -> &'static str {
        "pipelink"
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn title(&self) -> &'static str {
        "PipeLink Audio Routing"
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn status(&self) -> &'static str {
        "Active"
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn icon_name(&self) -> &'static str {
        "pipelink"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<(i32, i32, Vec<u8>)> {
        vec![(64, 64, self.icon_argb.clone())]
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn item_is_menu(&self) -> bool {
        false
    }

    #[zbus(property)]
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn menu(&self) -> ObjectPath<'static> {
        ObjectPath::from_static_str_unchecked("/MenuBar")
    }

    fn activate(&self, x: i32, y: i32) {
        let _ = (x, y);
        self.controller.open_gui();
    }

    fn secondary_activate(&self, x: i32, y: i32) {
        let _ = (x, y);
        self.controller.open_gui();
    }
}

/// Runs the daemon's `StatusNotifierItem` tray service until `shutdown_rx` becomes
/// `true`, re-registering automatically whenever `org.kde.StatusNotifierWatcher`
/// appears or restarts on the session bus.
pub(crate) async fn run(shutdown_tx: watch::Sender<bool>, mut shutdown_rx: watch::Receiver<bool>) {
    let controller = TrayController {
        gui_child: Arc::new(Mutex::new(None)),
        shutdown_tx,
    };
    let service_name = format!("org.kde.StatusNotifierItem-{}-1", std::process::id());
    let icon_argb = rgba_to_argb(ICON_RGBA_64);

    while !*shutdown_rx.borrow_and_update() {
        match run_tray_session(&controller, &service_name, &icon_argb, &mut shutdown_rx).await {
            Ok(()) => break,
            Err(err) => warn!("Tray D-Bus session unavailable ({err}); retrying in 5s"),
        }
        tokio::select! {
            () = tokio::time::sleep(DBUS_RECONNECT_DELAY) => {},
            res = shutdown_rx.changed() => {
                if res.is_err() || *shutdown_rx.borrow() {
                    break;
                }
            }
        }
    }
}

async fn run_tray_session(
    controller: &TrayController,
    service_name: &str,
    icon_argb: &[u8],
    shutdown_rx: &mut watch::Receiver<bool>,
) -> zbus::Result<()> {
    let conn = Builder::session()?
        .name(service_name)?
        .serve_at(
            "/StatusNotifierItem",
            StatusNotifierItem {
                controller: controller.clone(),
                icon_argb: icon_argb.to_vec(),
            },
        )?
        .serve_at(
            "/MenuBar",
            TrayMenu {
                controller: controller.clone(),
            },
        )?
        .build()
        .await?;

    let watcher: Proxy<'_> = ProxyBuilder::new(&conn)
        .destination(WATCHER_BUS_NAME)?
        .path(WATCHER_OBJECT_PATH)?
        .interface(WATCHER_BUS_NAME)?
        .cache_properties(CacheProperties::No)
        .build()
        .await?;
    // Subscribe before registering so a watcher starting concurrently is never missed.
    let mut owner_stream = watcher.receive_owner_changed().await?;
    register_tray_item(&conn, service_name).await;

    loop {
        tokio::select! {
            owner = owner_stream.next() => match owner {
                Some(Some(_)) => register_tray_item_on_watcher_start(&conn, service_name).await,
                Some(None) => debug!("StatusNotifierWatcher left session D-Bus; waiting"),
                None => return Err(zbus::Error::Failure("D-Bus owner stream ended".into())),
            },
            res = shutdown_rx.changed() => {
                if res.is_err() || *shutdown_rx.borrow() {
                    return Ok(());
                }
            }
        }
    }
}

async fn register_tray_item_on_watcher_start(conn: &Connection, service_name: &str) {
    if register_tray_item(conn, service_name).await {
        return;
    }
    // Some panels claim the well-known name slightly before exporting
    // /StatusNotifierWatcher.
    tokio::time::sleep(WATCHER_EXPORT_RETRY_DELAY).await;
    register_tray_item(conn, service_name).await;
}

async fn register_tray_item(conn: &Connection, service_name: &str) -> bool {
    match conn
        .call_method(
            Some(WATCHER_BUS_NAME),
            WATCHER_OBJECT_PATH,
            Some(WATCHER_BUS_NAME),
            "RegisterStatusNotifierItem",
            &service_name,
        )
        .await
    {
        Ok(_) => {
            info!("Registered StatusNotifierItem tray icon ({service_name})");
            true
        },
        Err(err) => {
            debug!("StatusNotifierWatcher unavailable ({err}); waiting for watcher");
            false
        },
    }
}
