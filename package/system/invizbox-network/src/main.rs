// SPDX-License-Identifier: GPL-2.0-only

mod config;
mod iot;
mod vpn;

use config::{Section, capture, checked_edits, radios, run, uci};
use serde::Deserialize;
use serde_json::{Value, json};
use std::io::{self, Read};
use unicode_general_category::{GeneralCategory, get_general_category};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const MAX_REQUEST: u64 = 256 * 1024;

#[derive(Deserialize)]
struct Wifi {
    radio: String,
    ssid: String,
    password: String,
}

impl Wifi {
    fn validate(&self) -> Result<()> {
        require(
            !self.radio.is_empty()
                && self
                    .radio
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_'),
            "Select a wireless radio.",
        )?;
        require(
            (1..=32).contains(&self.ssid.len())
                && self.ssid.chars().all(|ch| {
                    ch == ' '
                        || !matches!(
                            get_general_category(ch),
                            GeneralCategory::Control
                                | GeneralCategory::Format
                                | GeneralCategory::PrivateUse
                                | GeneralCategory::Unassigned
                                | GeneralCategory::Surrogate
                                | GeneralCategory::SpaceSeparator
                                | GeneralCategory::LineSeparator
                                | GeneralCategory::ParagraphSeparator
                        )
                }),
            "Invalid SSID.",
        )?;
        require(
            (12..=63).contains(&self.password.len())
                && self
                    .password
                    .bytes()
                    .all(|byte| (b' '..=b'~').contains(&byte)),
            "Use a Wi-Fi password of 12 to 63 printable characters.",
        )
    }

    fn verify_radio(&self) -> Result<()> {
        let status = capture("uci", &["-q", "get", &format!("wireless.{}", self.radio)])?;
        require(
            status.success && status.stdout.trim() == "wifi-device",
            "Unknown wireless radio.",
        )
    }

    fn options(&self, network: &'static str) -> Vec<(&'static str, &str)> {
        vec![
            ("device", &self.radio),
            ("mode", "ap"),
            ("network", network),
            ("ssid", &self.ssid),
            ("encryption", "psk2"),
            ("key", &self.password),
            ("disabled", "0"),
        ]
    }
}

fn require(condition: bool, message: &'static str) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(message.into())
    }
}

fn clear_profile(wifi: Wifi) -> Result<Value> {
    wifi.validate()?;
    wifi.verify_radio()?;
    let existing = capture("uci", &["show", "wireless"])?.checked()?;
    let factory_name = format!("default_{}", wifi.radio);
    let mut settings = Vec::new();
    for name in existing
        .lines()
        .filter_map(|line| line.strip_prefix("wireless.")?.strip_suffix("=wifi-iface"))
    {
        if name == "invizbox_clear" {
            continue;
        }
        let get = |option| uci(&format!("wireless.{name}.{option}"));
        if get("device")? != wifi.radio
            || get("disabled")? == "1"
            || get("mode")? != "ap"
            || !matches!(get("encryption")?.as_str(), "" | "none")
        {
            continue;
        }
        require(
            name == factory_name && get("ssid")? == "OpenWrt",
            "Disable the other unsecured access point on this radio first.",
        )?;
        settings.push(Section {
            name,
            kind: "wifi-iface",
            fields: vec![("disabled", "1")],
        });
    }
    settings.extend([
        Section {
            name: "invizbox_clear",
            kind: "wifi-iface",
            fields: wifi.options("lan"),
        },
        Section {
            name: &wifi.radio,
            kind: "wifi-device",
            fields: vec![("disabled", "0")],
        },
    ]);
    checked_edits(&[("wireless", settings)], || run("wifi", &["reload"]))?;
    Ok(json!({"message": "Clear Wi-Fi is configured on the existing LAN."}))
}

fn probe(args: &[&str], interpret: impl FnOnce(&str) -> Result<bool>) -> Option<bool> {
    let output = capture(args[0], &args[1..]).ok()?;
    if !output.success {
        Some(false)
    } else {
        interpret(&output.stdout).ok()
    }
}

fn interface(status: &str) -> Result<bool> {
    let status: Value = serde_json::from_str(status)?;
    Ok(status["up"].as_bool().unwrap_or(false))
}

fn diagnostics() -> Value {
    json!({
        "lan": probe(&["ubus", "call", "network.interface.lan", "status"], interface),
        "wan": probe(&["ubus", "call", "network.interface.wan", "status"], interface),
        "dns": probe(&["nslookup", "github.com"], |_| Ok(true)),
        "openvpn_running": probe(&["ubus", "call", "service", "list", r#"{"name":"openvpn"}"#], |text| {
            let status: Value = serde_json::from_str(text)?;
            Ok(status["openvpn"]["instances"].as_object().is_some_and(|instances| {
                instances.values().any(|instance| instance["running"].as_bool() == Some(true))
            }))
        }),
        "wireguard_configured": probe(&["wg", "show", "interfaces"], |text| Ok(!text.trim().is_empty())),
    })
}

fn payload<T: for<'a> Deserialize<'a>>() -> Result<T> {
    let mut bytes = Vec::new();
    io::stdin().take(MAX_REQUEST + 1).read_to_end(&mut bytes)?;
    require(
        bytes.len() as u64 <= MAX_REQUEST,
        "Request exceeds its size limit.",
    )?;
    serde_json::from_slice(&bytes)
        .map_err(|_| "Expected the network form fields as strings.".into())
}

fn rpc(args: &[String]) -> Option<Result<Value>> {
    match args {
        [verb] if verb == "list" => Some(Ok(json!({
            "diagnostics": {}, "radios": {},
            "clear": {"radio": "String", "ssid": "String", "password": "String"},
            "stage_vpn": {"kind": "String", "profile": "String"},
        }))),
        [verb, method] if verb == "call" => match method.as_str() {
            "diagnostics" => Some(Ok(diagnostics())),
            "radios" => Some(radios()),
            "clear" => Some(payload().and_then(clear_profile)),
            "stage_vpn" => Some(payload().and_then(vpn::store)),
            _ => None,
        },
        _ => None,
    }
}

fn main() -> std::process::ExitCode {
    let mut args = std::env::args();
    let program = args.next().unwrap_or_default();
    let is_iot = std::path::Path::new(&program)
        .file_name()
        .is_some_and(|name| name == "invizbox.iot");
    let args: Vec<_> = args.collect();
    let response = if is_iot { iot::rpc(&args) } else { rpc(&args) };
    let Some(result) = response else {
        return std::process::ExitCode::FAILURE;
    };
    let response = result.unwrap_or_else(|error| {
        if config::is_io_error(error.as_ref()) {
            json!({"error": "The network operation failed."})
        } else {
            json!({"error": error.to_string()})
        }
    });
    println!("{response}");
    std::process::ExitCode::SUCCESS
}
