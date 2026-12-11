#!/usr/bin/python3
"""Configure isolated IPv4 smart-home Wi-Fi on InvizBox 2."""

import ipaddress
import json
from pathlib import Path
import re
import shlex
import subprocess
import sys
import tempfile

NETWORK = "invizbox_iot"
ZONE = "ib_iot"
LAN = "lan"
RFC1918 = tuple(map(ipaddress.IPv4Network, ("10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16")))


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate_network(subnet, controller, lan, other_networks=()):
    iot = ipaddress.IPv4Interface(subnet)
    ha = ipaddress.IPv4Address(controller)
    require(any(iot.network.subnet_of(block) for block in RFC1918), "Use a private IPv4 subnet.")
    require(24 <= iot.network.prefixlen <= 28 and str(iot.ip) == str(iot.network.network_address + 1),
            "Use the first host address of a /24 to /28 subnet.")
    require(not iot.network.overlaps(lan.network)
            and not any(iot.network.overlaps(network) for network in other_networks),
            "IoT subnet overlaps a connected network.")
    require(ha in lan.network and ha not in (lan.ip, lan.network.network_address, lan.network.broadcast_address),
            "Use the Home Assistant server's individual LAN address.")
    return iot, ha


def render_sections(iot, ha, radio, ssid, password):
    return {
        "firewall": {
            NETWORK: ("zone", {"name": ZONE, "network": NETWORK, "input": "REJECT",
                               "output": "ACCEPT", "forward": "REJECT"}),
            "invizbox_iot_dhcp": ("rule", {"name": "InvizBox IoT DHCP", "family": "ipv4", "src": ZONE,
                                          "proto": "udp", "src_port": "68", "dest_port": "67", "target": "ACCEPT"}),
            "invizbox_iot_dns": ("rule", {"name": "InvizBox IoT DNS", "family": "ipv4", "src": ZONE,
                                         "proto": "tcp udp", "dest_port": "53", "target": "ACCEPT"}),
            "invizbox_iot_ha": ("rule", {"name": "Home Assistant to InvizBox IoT", "family": "ipv4",
                                        "src": LAN, "src_ip": str(ha), "dest": ZONE,
                                        "dest_ip": str(iot.network), "proto": "tcp udp", "target": "ACCEPT"}),
        },
        "dhcp": {
            NETWORK: ("dhcp", {"interface": NETWORK, "start": "2",
                               "limit": str(iot.network.num_addresses - 3), "leasetime": "12h",
                               "ra": "disabled", "dhcpv6": "disabled", "ndp": "disabled"}),
        },
        "network": {
            "invizbox_iot_bridge": ("device", {"name": "br-ib-iot", "type": "bridge", "bridge_empty": "1"}),
            NETWORK: ("interface", {"device": "br-ib-iot", "proto": "static", "ipaddr": str(iot.ip),
                                    "netmask": str(iot.netmask), "delegate": "0", "ip6assign": "0"}),
        },
        "wireless": {
            NETWORK: ("wifi-iface", {"device": radio, "mode": "ap", "network": NETWORK, "ssid": ssid,
                                     "encryption": "psk2", "key": password, "disabled": "0", "isolate": "1"}),
        },
    }


def call(*args, **kwargs):
    return subprocess.run(args, text=True, capture_output=True, timeout=12, **kwargs)


def uci(key):
    return call("uci", "-q", "get", key).stdout.strip()


def validate_inventory(subnet):
    lan_address = uci("network.lan.ipaddr")
    lan_mask = uci("network.lan.netmask")
    require(bool(lan_address), "An IPv4 LAN interface is required.")
    lan = ipaddress.IPv4Interface(lan_address if "/" in lan_address else f"{lan_address}/{lan_mask}")
    interfaces = json.loads(call("ubus", "call", "network.interface", "dump", check=True).stdout)["interface"]
    other = []
    for interface in interfaces:
        if interface.get("interface") == NETWORK:
            continue
        for address in interface.get("ipv4-address", []):
            other.append(ipaddress.IPv4Network(f"{address['address']}/{address['mask']}", strict=False))
    result = call("uci", "-q", "show", "firewall", check=True).stdout
    zones = [line.split("=", 1)[0].removesuffix(".name") for line in result.splitlines()
             if line.endswith(".name='lan'")]
    require(any(LAN in uci(f"{zone}.network").split() for zone in zones),
            "The default LAN firewall zone is required.")
    return lan, other


def apply_network(args):
    radio, ssid, password = (args.get(key) for key in ("radio", "ssid", "password"))
    require(isinstance(radio, str) and re.fullmatch(r"[a-zA-Z0-9_]+", radio), "Select a wireless radio.")
    require(uci(f"wireless.{radio}") == "wifi-device", "Unknown wireless radio.")
    require(uci(f"wireless.{radio}.disabled") != "1", "Enable the selected wireless radio first.")
    require(isinstance(ssid, str) and ssid.isprintable() and 1 <= len(ssid.encode()) <= 32, "Invalid SSID.")
    require(isinstance(password, str) and re.fullmatch(r"[ -~]{12,63}", password),
            "Use a Wi-Fi password of 12 to 63 printable characters.")
    lan, other = validate_inventory(args.get("subnet"))
    iot, ha = validate_network(args.get("subnet"), args.get("controller"), lan, other)
    config = render_sections(iot, ha, radio, ssid, password)
    with tempfile.TemporaryDirectory() as directory:
        entries = []
        for package, sections in config.items():
            for section, (kind, fields) in sections.items():
                target = f"{package}.{section}"
                require(uci(target) in ("", kind), "The IoT section name conflicts with an existing configuration.")
                entries.append(f"set {target}={kind}")
                entries.extend(f"set {target}.{key}={shlex.quote(value)}" for key, value in fields.items())
        entries.extend(f"commit {package}" for package in config)
        call("uci", "-P", directory, "batch", input="\n".join(entries) + "\n", check=True)
    # Apply the restrictive zone before bringing up the new access point.
    call("/etc/init.d/firewall", "reload", check=True)
    call("ubus", "call", "network", "reload", check=True)
    call("/etc/init.d/dnsmasq", "reload", check=True)
    call("wifi", "reload", check=True)
    return {"message": "Isolated Wi-Fi is configured. Use device IPs in Home Assistant."}


def main():
    if sys.argv[1:] == ["list"]:
        print(json.dumps({"apply": {name: "String" for name in
                                    ("radio", "ssid", "password", "subnet", "controller")}}))
        return
    if sys.argv[1:] != ["call", "apply"]:
        raise SystemExit(1)
    try:
        result = apply_network(json.load(sys.stdin))
    except ValueError as error:
        result = {"error": str(error)}
    except (OSError, KeyError, subprocess.SubprocessError):
        result = {"error": "IoT configuration failed. Check the router's network and firewall settings."}
    print(json.dumps(result))


if __name__ == "__main__":
    main()
