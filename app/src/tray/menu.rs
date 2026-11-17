/*
 * Copyright (c) 2026 Kuroki-Kael / PipeLink Contributors.
 * SPDX-License-Identifier: GPL-3.0-or-later
 */

//! `com.canonical.dbusmenu` menu server and icon pixel format conversion for the tray.

use std::collections::HashMap;

use zbus::{
    interface,
    zvariant::{OwnedValue, Value},
};

use super::TrayController;

const MENU_OPEN_GUI_ID: i32 = 1;
const MENU_SEPARATOR_ID: i32 = 2;
const MENU_QUIT_DAEMON_ID: i32 = 3;

type MenuProps = HashMap<String, OwnedValue>;
type MenuLayoutNode = (i32, MenuProps, Vec<OwnedValue>);

pub(super) struct TrayMenu {
    pub(super) controller: TrayController,
}

#[interface(name = "com.canonical.dbusmenu")]
impl TrayMenu {
    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn version(&self) -> u32 {
        3
    }

    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn get_layout(
        &self,
        parent_id: i32,
        recursion_depth: i32,
        property_names: Vec<String>,
    ) -> (u32, MenuLayoutNode) {
        let _ = (recursion_depth, property_names);
        let open_item = menu_item_value(MENU_OPEN_GUI_ID, Some("Open PipeLink Mixer"), None);
        let separator = menu_item_value(MENU_SEPARATOR_ID, None, Some("separator"));
        let quit_item = menu_item_value(MENU_QUIT_DAEMON_ID, Some("Quit Daemon"), None);

        let root_children = if parent_id == 0 {
            vec![open_item, separator, quit_item]
        } else {
            Vec::new()
        };

        let mut root_props = HashMap::new();
        if let Ok(val) = OwnedValue::try_from(Value::from("submenu")) {
            root_props.insert("children-display".to_string(), val);
        }

        (1, (parent_id, root_props, root_children))
    }

    #[expect(clippy::unused_self, reason = "zbus interface macro requires &self")]
    fn about_to_show(&self, id: i32) -> bool {
        let _ = id;
        false
    }

    fn event(&self, id: i32, event_id: &str, data: OwnedValue, timestamp: u32) {
        let _ = (data, timestamp);
        if event_id != "clicked" {
            return;
        }
        match id {
            MENU_OPEN_GUI_ID => self.controller.open_gui(),
            MENU_QUIT_DAEMON_ID => self.controller.quit_daemon(),
            _ => {},
        }
    }
}

pub(super) fn rgba_to_argb(rgba: &[u8]) -> Vec<u8> {
    let mut argb = Vec::with_capacity(rgba.len());
    let (chunks, _) = rgba.as_chunks::<4>();
    for px in chunks {
        argb.push(px[3]);
        argb.push(px[0]);
        argb.push(px[1]);
        argb.push(px[2]);
    }
    argb
}

fn menu_item_value(id: i32, label: Option<&str>, item_type: Option<&str>) -> OwnedValue {
    let mut props: MenuProps = HashMap::new();
    if let Some(text) = label
        && let Ok(v) = OwnedValue::try_from(Value::from(text))
    {
        props.insert("label".to_string(), v);
    }
    if let Some(kind) = item_type
        && let Ok(v) = OwnedValue::try_from(Value::from(kind))
    {
        props.insert("type".to_string(), v);
    }
    if let Ok(v) = OwnedValue::try_from(Value::from(true)) {
        props.insert("enabled".to_string(), v.clone());
        props.insert("visible".to_string(), v);
    }

    let tuple: MenuLayoutNode = (id, props, Vec::new());
    OwnedValue::try_from(Value::from(tuple))
        .unwrap_or_else(|_| OwnedValue::from(zbus::zvariant::Str::from("")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_rgba_to_argb_preserves_dimensions_and_reorders_channels() {
        let rgba = include_bytes!("../../../assets/pipelink-64.rgba");
        let argb = rgba_to_argb(rgba);
        assert_eq!(argb.len(), 64 * 64 * 4);
        assert_eq!(rgba_to_argb(&[10, 20, 30, 255]), vec![255, 10, 20, 30]);
    }
}
