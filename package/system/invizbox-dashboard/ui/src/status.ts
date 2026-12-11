export type WanStatus =
  | { state: 'online'; address: string; gateway: string; latency: readonly number[] }
  | { state: 'offline' };

export type DnsStatus =
  | { state: 'resolving'; resolver: string; query: string; responseMs: number }
  | { state: 'failed'; resolver: string; query: string }
  | { state: 'unknown' };

export type VpnStatus =
  | { state: 'disabled' }
  | { state: 'connected'; protocol: 'WireGuard'; profile: string; handshakeSeconds: number }
  | { state: 'disconnected'; protocol: 'WireGuard'; profile: string };

export type UpdateStatus =
  | { state: 'current' | 'unreachable'; installed: string }
  | { state: 'available'; installed: string; available: string };

export interface RouterSnapshot {
  wan: WanStatus;
  dns: DnsStatus;
  vpn: VpnStatus;
  update: UpdateStatus;
  observedAt: Date;
}

export const scenarioOptions = [
  { id: 'normal', label: 'Normal operation' },
  { id: 'wan-offline', label: 'WAN offline' },
  { id: 'dns-failure', label: 'DNS failure' },
  { id: 'vpn-connected', label: 'VPN connected' },
  { id: 'vpn-disconnected', label: 'VPN disconnected' },
  { id: 'update-available', label: 'Update available' },
] as const;

export type Scenario = (typeof scenarioOptions)[number]['id'];

export function mockSnapshot(scenario: Scenario, observedAt = new Date()): RouterSnapshot {
  const snapshot: RouterSnapshot = {
    wan: {
      state: 'online',
      address: '198.51.100.27',
      gateway: '198.51.100.1',
      latency: [13, 16, 11, 14, 12, 21, 17, 15, 20, 19, 16, 18],
    },
    dns: { state: 'resolving', resolver: '192.0.2.53', query: 'example.net', responseMs: 12 },
    vpn: { state: 'disabled' },
    update: { state: 'current', installed: '5.0.0' },
    observedAt,
  };

  switch (scenario) {
    case 'wan-offline':
      return {
        ...snapshot,
        wan: { state: 'offline' },
        dns: { state: 'unknown' },
        update: { state: 'unreachable', installed: snapshot.update.installed },
      };
    case 'dns-failure':
      return { ...snapshot, dns: { state: 'failed', resolver: '192.0.2.53', query: 'example.net' } };
    case 'vpn-connected':
      return {
        ...snapshot,
        vpn: { state: 'connected', protocol: 'WireGuard', profile: 'Home VPN', handshakeSeconds: 24 },
      };
    case 'vpn-disconnected':
      return { ...snapshot, vpn: { state: 'disconnected', protocol: 'WireGuard', profile: 'Home VPN' } };
    case 'update-available':
      return {
        ...snapshot,
        update: { state: 'available', installed: snapshot.update.installed, available: '5.0.1' },
      };
    default:
      return snapshot;
  }
}

export function overview(snapshot: RouterSnapshot) {
  if (snapshot.wan.state === 'offline') {
    return { tone: 'error', title: 'Internet disconnected', detail: 'The WAN link is down.' } as const;
  }
  if (snapshot.dns.state === 'failed') {
    return { tone: 'warning', title: 'DNS needs attention', detail: 'WAN is online, but DNS queries time out.' } as const;
  }
  if (snapshot.vpn.state === 'disconnected') {
    return {
      tone: 'warning', title: 'VPN needs attention', detail: 'WAN and DNS are working. The VPN tunnel is down.',
    } as const;
  }
  return {
    tone: 'ok',
    title: 'Internet connected',
    detail: snapshot.vpn.state === 'connected'
      ? 'WAN and DNS are working. The VPN tunnel is connected.'
      : 'WAN and DNS are working. VPN is disabled.',
  } as const;
}
