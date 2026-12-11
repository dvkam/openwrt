# Isolated smart-home Wi-Fi

Give the Raspberry Pi running Home Assistant a stable LAN IPv4 address.
Enter that address and an unused private subnet in Network > InvizBox
smart home. Select a radio already enabled on the router.

The form creates a separate WPA2 network and DHCP scope. The firewall
allows IPv4 DHCP and DNS to the router. It allows TCP and UDP from the
single Home Assistant host to IoT devices. The zone has no forwarding to
the LAN or WAN. The access point also isolates wireless clients.

Add devices to Home Assistant by IP address. This profile leaves
broadcast and multicast discovery on their original networks. Test the
firewall on the router before connecting smart-home devices.

The IoT RPC entry point shares the network setup Rust executable and its
UCI transaction lock. Install both packages from the same build.
