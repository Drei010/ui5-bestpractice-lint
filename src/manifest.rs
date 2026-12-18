use std::collections::BTreeMap;

use serde_json::value::RawValue;

use crate::{Error, Report, Warning};

// Borrow the JSON values so repeated keys like "async" retain their own source offsets.
fn property<'a>(object: &'a RawValue, name: &str) -> Option<&'a RawValue> {
    serde_json::from_str::<BTreeMap<String, &RawValue>>(object.get())
        .ok()?
        .get(name)
        .copied()
}

fn nonempty_string(value: &RawValue) -> bool {
    serde_json::from_str::<String>(value.get()).is_ok_and(|s| !s.trim().is_empty())
}

pub fn check(report: &mut Report) {
    let source = report.source;
    let root = match serde_json::from_str::<&RawValue>(source) {
        Ok(value) => value,
        Err(err) => {
            let start = report
                .lines
                .get(err.line().saturating_sub(1))
                .copied()
                .unwrap_or(0);
            // serde_json includes the byte column in its display string.
            let message = err.to_string();
            report.at(
                start + err.column().saturating_sub(1),
                Error,
                "syntax",
                message.split(" at line ").next().unwrap_or(&message),
            );
            return;
        }
    };
    let at = |value: &RawValue| value.get().as_ptr() as usize - source.as_ptr() as usize;
    let app = property(root, "sap.app");
    let ui5 = property(root, "sap.ui5");
    if app.is_none() && ui5.is_none() {
        return;
    }
    let app_id = app.and_then(|a| property(a, "id"));
    if !app_id.is_some_and(nonempty_string) {
        report.at(
            at(app_id.or(app).unwrap_or(root)),
            Error,
            "app-id",
            "Set sap.app/id to the component's unique namespace.",
        );
    }
    let Some(ui5) = ui5 else { return };
    application(root, ui5, report);
    let v2 = property(root, "_version")
        .and_then(|v| serde_json::from_str::<String>(v.get()).ok())
        .is_some_and(|s| s.starts_with("2."));

    let dependencies = property(ui5, "dependencies");
    let minimum = dependencies.and_then(|d| property(d, "minUI5Version"));
    if !minimum.is_some_and(|v| {
        nonempty_string(v)
            || serde_json::from_str::<Vec<&RawValue>>(v.get())
                .is_ok_and(|items| !items.is_empty() && items.into_iter().all(nonempty_string))
    }) {
        report.at(
            at(minimum.or(dependencies).unwrap_or(ui5)),
            Warning,
            "min-ui5-version",
            "Declare sap.ui5/dependencies/minUI5Version for your supported UI5 releases.",
        );
    }
    for (path, section) in [
        ("rootView", property(ui5, "rootView")),
        (
            "routing/config",
            property(ui5, "routing").and_then(|r| property(r, "config")),
        ),
    ] {
        let Some(flag) = section.and_then(|s| property(s, "async")) else {
            continue;
        };
        if v2 {
            report.at(
                at(flag),
                Error,
                "async-loading",
                format!("Remove sap.ui5/{path}/async. Manifest V2 always loads asynchronously."),
            );
        } else if flag.get() != "true" {
            report.at(
                at(flag),
                Warning,
                "async-loading",
                format!("Set sap.ui5/{path}/async to true."),
            );
        }
    }
    if let Some(js) = property(ui5, "resources").and_then(|r| property(r, "js"))
        && (v2 || !serde_json::from_str::<Vec<&RawValue>>(js.get()).is_ok_and(|v| v.is_empty()))
    {
        report.at(
            at(js),
            if v2 { Error } else { Warning },
            "no-manifest-js",
            "Remove sap.ui5/resources/js and load scripts as module dependencies.",
        );
    }
}

fn application(root: &RawValue, ui5: &RawValue, report: &mut Report) {
    let source = report.source;
    let at = |v: &RawValue| v.get().as_ptr() as usize - source.as_ptr() as usize;
    let app = property(root, "sap.app");
    report.project.manifest = true;
    if let Some(app) = app {
        for name in ["title", "description", "subTitle"] {
            if let Some(field) = property(app, name)
                && let Ok(text) = serde_json::from_str::<String>(field.get())
            {
                if let Some(key) = text.strip_prefix("{{").and_then(|v| v.strip_suffix("}}")) {
                    report.key(at(field), key);
                } else {
                    report.text(at(field), &text);
                }
            }
        }
    }
    if let Some(routes) = property(ui5, "routing").and_then(|r| property(r, "routes")) {
        report.project.routes = serde_json::from_str::<serde_json::Value>(routes.get()).is_ok_and(
            |routes| match routes {
                serde_json::Value::Array(list) => !list.is_empty(),
                serde_json::Value::Object(map) => !map.is_empty(),
                _ => false,
            },
        );
    }
    if let Some(libs) = property(ui5, "dependencies").and_then(|d| property(d, "libs")) {
        if property(libs, "sap.m").is_none()
            && app.is_some_and(|a| string(a, "type") == "application")
        {
            report.at(
                at(libs),
                Warning,
                "responsive-layout",
                "Review whether this app should declare sap.m for responsive controls.",
            );
        }
        for (name, lib) in entries(libs) {
            report.namespace(at(lib), &name);
            if !name.starts_with("sap.") {
                report.library(at(lib), &name);
            }
            if name == "sap.ui.table" && property(lib, "lazy").is_none_or(|v| v.get() != "true") {
                report.at(
                    at(lib),
                    Warning,
                    "initial-dependencies",
                    "Check whether sap.ui.table can load lazily for value help.",
                );
            }
        }
    }
    if let Some(devices) = property(root, "sap.ui").and_then(|ui| property(ui, "deviceTypes"))
        && ["phone", "tablet", "desktop"]
            .iter()
            .any(|d| property(devices, d).is_some_and(|v| v.get() == "false"))
    {
        report.at(
            at(devices),
            Warning,
            "responsive-layout",
            "Check whether the app can support all device types.",
        );
    }
    let sources = app.and_then(|a| property(a, "dataSources"));
    let Some(models) = property(ui5, "models") else {
        return;
    };
    let mut models = entries(models).into_iter().collect::<Vec<_>>();
    models.sort_by_key(|(_, m)| at(m));
    for (name, model) in models {
        if name.eq_ignore_ascii_case("device") {
            report.project.device = true;
        }
        let source_name = string(model, "dataSource");
        let data = sources.and_then(|obj| property(obj, &source_name));
        if let Some(data) = data
            && !matches!(string(data, "type").as_str(), "OData" | "")
        {
            continue;
        }
        let uri = data.map(|v| string(v, "uri")).unwrap_or_default();
        let service = if !uri.is_empty() {
            uri
        } else if !source_name.is_empty() {
            source_name
        } else if string(model, "type").ends_with("ODataModel") {
            property(model, "settings")
                .map(|s| string(s, "serviceUrl"))
                .unwrap_or_default()
        } else {
            continue;
        };
        report.service(at(model), &service);
    }
}

fn entries(value: &RawValue) -> BTreeMap<String, &RawValue> {
    serde_json::from_str(value.get()).unwrap_or_default()
}
fn string(value: &RawValue, name: &str) -> String {
    property(value, name)
        .and_then(|p| serde_json::from_str(p.get()).ok())
        .unwrap_or_default()
}
