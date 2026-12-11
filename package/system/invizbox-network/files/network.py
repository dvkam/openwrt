#!/usr/bin/python3
"""InvizBox network setup, diagnostics, and disabled VPN profile import."""

import base64
import configparser
from ipaddress import ip_address, ip_interface, ip_network
import json
from pathlib import Path
import re
import shlex
import ssl
import subprocess
import sys
import tempfile

sys.path.insert(0, "/usr/libexec")
from invizbox_config import checked_edits, radios

PROFILES = Path("/etc/invizbox-vpn")
MAX_PROFILE = 32768
WIREGUARD_FIELDS = {
    "Interface": {"privatekey", "address", "dns", "mtu"},
    "Peer": {"publickey", "presharedkey", "allowedips", "endpoint", "persistentkeepalive"},
}
OPENVPN_FIELDS = set("""
    auth auth-user-pass auth-nocache ca cert cipher client comp-lzo connect-retry connect-timeout
    data-ciphers data-ciphers-fallback dev explicit-exit-notify float key key-direction
    link-mtu mssfix nobind persist-key persist-tun ping ping-restart ping-timer-rem proto
    pull remote remote-cert-tls remote-random resolv-retry route-nopull tls-auth tls-client
    tls-crypt tls-version-min tun-mtu verb verify-x509-name
""".split())
INLINE = {"ca", "cert", "key", "tls-auth", "tls-crypt"}
HOST = r"(?:[a-zA-Z0-9][a-zA-Z0-9.-]*|\[[a-fA-F0-9:]+\])"


def require(condition, message):
    if not condition:
        raise ValueError(message)


def validate_port(port):
    require(port.isdecimal() and len(port) <= 5 and 1 <= int(port) <= 65535, "Invalid VPN port.")


def validate_wireguard(text):
    profile = configparser.ConfigParser(interpolation=None)
    profile.read_string(text)
    require(set(profile.sections()) == {"Interface", "Peer"} and not profile.defaults(),
            "Use one WireGuard interface and one peer.")
    for name in profile.sections():
        require(set(profile[name]) <= WIREGUARD_FIELDS[name], "Unsupported WireGuard option.")
    interface, peer = profile["Interface"], profile["Peer"]
    for key in (interface.get("privatekey"), peer.get("publickey"), peer.get("presharedkey", "")):
        if key == "":
            continue
        require(isinstance(key, str) and len(base64.b64decode(key, validate=True)) == 32,
                "Invalid WireGuard key.")
    require(interface.get("privatekey") and peer.get("publickey"), "WireGuard requires both keys.")
    for address in interface.get("address", "").split(","):
        ip_interface(address.strip())
    for subnet in peer.get("allowedips", "").split(","):
        ip_network(subnet.strip(), strict=False)
    endpoint = peer.get("endpoint", "")
    match = re.fullmatch(rf"{HOST}:([0-9]+)", endpoint)
    require(match, "WireGuard requires a peer endpoint with a port.")
    validate_port(match[1])
    if endpoint.startswith("["):
        require(ip_address(endpoint[1:endpoint.index("]")]).version == 6, "Invalid peer IPv6 address.")
    if "dns" in interface:
        for address in interface["dns"].split(","):
            ip_address(address.strip())
    for item, maximum in ((interface.get("mtu", "1420"), 8940),
                          (peer.get("persistentkeepalive", "0"), 65535)):
        require(item.isdecimal() and len(item) <= 5 and int(item) <= maximum,
                "Invalid WireGuard MTU or keepalive.")
    if "mtu" in interface:
        require(int(interface["mtu"]) >= 576, "Invalid WireGuard MTU.")


def validate_openvpn(text):
    seen = set()
    blocks = set()
    inline = None
    content = []
    for line in text.splitlines():
        line = line.strip()
        if inline:
            if line == f"</{inline}>":
                require(content, "OpenVPN inline block is empty.")
                if inline == "ca":
                    ssl.create_default_context(cadata="\n".join(content))
                blocks.add(inline)
                inline = None
            else:
                require(not line.startswith("<"), "Invalid OpenVPN inline block.")
                if line:
                    content.append(line)
            continue
        if not line or line.startswith(("#", ";")):
            continue
        block = re.fullmatch(r"<([a-z-]+)>", line)
        if block:
            inline = block[1]
            require(inline in INLINE and inline not in blocks, "Unsupported OpenVPN inline block.")
            content = []
            continue
        directive, *args = shlex.split(line)
        require(directive in OPENVPN_FIELDS, "Unsupported OpenVPN directive.")
        require(directive not in INLINE, "Use inline OpenVPN certificates and keys.")
        if directive == "auth-user-pass":
            require(not args, "An OpenVPN profile cannot reference a local credential file.")
        if directive == "remote":
            require(len(args) >= 2 and re.fullmatch(HOST, args[0]), "Invalid OpenVPN remote.")
            validate_port(args[1])
        if directive == "dev":
            require(args == ["tun"], "Use an OpenVPN tun device.")
        if directive == "proto":
            require(len(args) == 1 and args[0] in ("udp", "udp4", "udp6", "tcp-client", "tcp4-client", "tcp6-client"),
                    "Use a client transport.")
        if directive == "remote-cert-tls":
            require(args == ["server"], "Verify the OpenVPN server certificate.")
        seen.add(directive)
    require(inline is None and {"client", "dev", "remote", "remote-cert-tls"} <= seen and "ca" in blocks,
            "OpenVPN requires client mode, a remote, and an inline server trust certificate.")


def store_profile(kind, text):
    require(isinstance(text, str) and 1 <= len(text.encode()) <= MAX_PROFILE, "Invalid VPN profile size.")
    require(kind in ("wireguard", "openvpn"), "Unknown VPN profile type.")
    try:
        validators = {"wireguard": validate_wireguard, "openvpn": validate_openvpn}
        validators[kind](text)
    except (ValueError, configparser.Error, ssl.SSLError):
        # Parser diagnostics can quote a private key or profile.
        raise ValueError("VPN profile contains an invalid key, certificate, address, or option.") from None
    PROFILES.mkdir(mode=0o700, exist_ok=True)
    with tempfile.NamedTemporaryFile(mode="w", dir=PROFILES, delete=False) as file:
        file.write(text)
    Path(file.name).replace(PROFILES / f"{kind}.conf")
    return {"message": "VPN profile saved with activation disabled."}


def command(*args):
    return subprocess.run(args, text=True, capture_output=True, timeout=5)


def probe(args, interpret):
    try:
        result = command(*args)
        return interpret(result)
    except (OSError, ValueError, subprocess.SubprocessError):
        return None


def diagnostics():
    def interface(result):
        return result.returncode == 0 and bool(json.loads(result.stdout).get("up"))

    def openvpn(result):
        return result.returncode == 0 and any(
            data.get("running") for data in json.loads(result.stdout).get(
                "openvpn", {}).get("instances", {}).values())

    return {
        "lan": probe(("ubus", "call", "network.interface.lan", "status"), interface),
        "wan": probe(("ubus", "call", "network.interface.wan", "status"), interface),
        "dns": probe(("nslookup", "github.com"), lambda result: result.returncode == 0),
        "openvpn_running": probe(("ubus", "call", "service", "list", '{"name":"openvpn"}'), openvpn),
        "wireguard_configured": probe(("wg", "show", "interfaces"),
                                      lambda result: result.returncode == 0 and bool(result.stdout.strip())),
    }


def remove_open_defaults(radio):
    config = command("uci", "show", "wireless")
    require(config.returncode == 0, "Unable to inspect other access points.")
    sections = {}
    for entry in re.findall(r"^wireless\.([^=]+)=wifi-iface$", config.stdout, re.MULTILINE):
        if entry == "invizbox_clear":
            continue
        def get(option):
            return command("uci", "-q", "get", f"wireless.{entry}.{option}").stdout.strip()
        if get("device") != radio or get("disabled") == "1" or get("mode") != "ap":
            continue
        if get("encryption") not in ("none", ""):
            continue
        require(entry == f"default_{radio}" and get("ssid") == "OpenWrt",
                "Disable the other unsecured access point on this radio first.")
        sections[entry] = ("wifi-iface", {"disabled": "1"})
    return sections


def clear_profile(radio, ssid, password):
    require(isinstance(radio, str) and re.fullmatch(r"[a-zA-Z0-9_]+", radio), "Select a wireless radio.")
    require(isinstance(ssid, str) and 1 <= len(ssid.encode()) <= 32 and ssid.isprintable(), "Invalid SSID.")
    require(isinstance(password, str) and re.fullmatch(r"[ -~]{12,63}", password),
            "Use a Wi-Fi password of 12 to 63 printable characters.")
    result = command("uci", "-q", "get", f"wireless.{radio}")
    require(result.returncode == 0 and result.stdout.strip() == "wifi-device", "Unknown wireless radio.")
    options = {"device": radio, "mode": "ap", "network": "lan", "ssid": ssid,
               "encryption": "psk2", "key": password, "disabled": "0"}
    changes = remove_open_defaults(radio)
    changes.update({"invizbox_clear": ("wifi-iface", options), radio: ("wifi-device", {"disabled": "0"})})
    checked_edits({"wireless": changes},
                  lambda: subprocess.run(["wifi", "reload"], check=True, timeout=12,
                                         stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL))
    return {"message": "Clear Wi-Fi is configured on the existing LAN."}


def main():
    methods = {"diagnostics": {}, "radios": {}, "clear": {"radio": "String", "ssid": "String", "password": "String"},
               "stage_vpn": {"kind": "String", "profile": "String"}}
    if sys.argv[1:] == ["list"]:
        print(json.dumps(methods))
        return
    if len(sys.argv) != 3 or sys.argv[1] != "call":
        raise SystemExit(1)
    method = sys.argv[2]
    try:
        if method == "diagnostics":
            result = diagnostics()
        elif method == "radios":
            result = {"radios": radios()}
        elif method in ("clear", "stage_vpn"):
            args = json.load(sys.stdin)
            if method == "clear":
                result = clear_profile(args.get("radio"), args.get("ssid"), args.get("password"))
            else:
                result = store_profile(args.get("kind"), args.get("profile"))
        else:
            raise SystemExit(1)
    except ValueError as error:
        result = {"error": str(error)}
    except (OSError, subprocess.SubprocessError):
        result = {"error": "The network operation failed."}
    print(json.dumps(result))


if __name__ == "__main__":
    main()
