<script lang="ts">
  import StatusCard from './StatusCard.svelte';
  import { mockSnapshot, overview, scenarioOptions, type Scenario } from './status';

  const initialScenario: Scenario = 'update-available';
  let scenario: Scenario = $state(initialScenario);
  let snapshot = $state(mockSnapshot(initialScenario));
  let summary = $derived(overview(snapshot));
  let checked = $derived(
    new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', second: '2-digit' })
      .format(snapshot.observedAt),
  );

  function refresh() {
    snapshot = mockSnapshot(scenario);
  }
  function selectScenario(event: Event) {
    const value = (event.currentTarget as HTMLSelectElement).value;
    const option = scenarioOptions.find(({ id }) => id === value);
    if (option) {
      scenario = option.id;
      refresh();
    }
  }
</script>

<header class="topbar">
  <div class="frame bar-content">
    <div class="brand">
      <span class="brand-mark" aria-hidden="true"><i></i><i></i><i></i></span>
      <span>InvizBox <strong>2</strong></span>
    </div>
    <span class="mock-label"><span></span>Mock data</span>
  </div>
</header>

<main class="frame">
  <div class="overview-heading">
    <h1>Connection overview</h1>
    <div class="controls">
      <label class="scenario-control">
        <span>Scenario</span>
        <select value={scenario} onchange={selectScenario}>
          {#each scenarioOptions as option (option.id)}
            <option value={option.id}>{option.label}</option>
          {/each}
        </select>
      </label>
      <button onclick={refresh}><span aria-hidden="true">↻</span> Refresh</button>
    </div>
  </div>

  <section class="summary {summary.tone}" aria-labelledby="summary-title">
    <div class="summary-main">
      <span class="signal" aria-hidden="true"><span></span></span>
      <div aria-live="polite">
        <h2 id="summary-title">{summary.title}</h2>
        <p>{summary.detail}</p>
      </div>
    </div>
    <div class="checked">
      <span>Last checked</span>
      <time datetime={snapshot.observedAt.toISOString()}>{checked}</time>
    </div>
  </section>

  <div class="card-grid">
    <StatusCard
      id="wan-status"
      title="WAN"
      subtitle="Internet uplink"
      icon="wan"
      tone={snapshot.wan.state === 'online' ? 'ok' : 'error'}
      label={snapshot.wan.state === 'online' ? 'Online' : 'Offline'}
    >
      {#if snapshot.wan.state === 'online'}
        <dl class="facts">
          <div><dt>WAN IPv4</dt><dd class="numeric">{snapshot.wan.address}</dd></div>
          <div><dt>Gateway</dt><dd class="numeric">{snapshot.wan.gateway}</dd></div>
        </dl>
        <div class="latency">
          <div><span>Latest round-trip</span><strong>{snapshot.wan.latency.at(-1)} ms</strong></div>
          <div class="bars"
            role="img"
            aria-label={'Recent WAN round-trip times in milliseconds: ' + snapshot.wan.latency.join(', ')}
          >
            {#each snapshot.wan.latency as sample, index (index)}
              <span style:--height={(sample / 26) * 100 + '%'}></span>
            {/each}
          </div>
        </div>
      {:else}
        <p class="card-note">No WAN address or gateway detected.</p>
      {/if}
    </StatusCard>

    <StatusCard
      id="dns-status"
      title="DNS"
      subtitle="Name resolution"
      icon="dns"
      tone={snapshot.dns.state === 'resolving' ? 'ok' : snapshot.dns.state === 'failed' ? 'error' : 'neutral'}
      label={snapshot.dns.state === 'resolving' ? 'Resolving' : snapshot.dns.state === 'failed' ? 'Failed' : 'Unknown'}
    >
      {#if snapshot.dns.state === 'unknown'}
        <p class="card-note">DNS status is unavailable while WAN is offline.</p>
      {:else}
        <dl class="facts">
          <div><dt>Resolver</dt><dd class="numeric">{snapshot.dns.resolver}</dd></div>
          <div><dt>Test lookup</dt><dd class="numeric">{snapshot.dns.query}</dd></div>
          <div><dt>Response</dt><dd>{snapshot.dns.state === 'resolving' ? snapshot.dns.responseMs + ' ms' : 'Timed out'}</dd></div>
        </dl>
      {/if}
    </StatusCard>

    <StatusCard
      id="vpn-status"
      title="VPN"
      subtitle="Tunnel status"
      icon="vpn"
      tone={snapshot.vpn.state === 'connected' ? 'ok' : snapshot.vpn.state === 'disconnected' ? 'warning' : 'neutral'}
      label={snapshot.vpn.state === 'connected' ? 'Connected' : snapshot.vpn.state === 'disconnected' ? 'Disconnected' : 'Disabled'}
    >
      {#if snapshot.vpn.state === 'disabled'}
        <dl class="facts"><div><dt>Profile</dt><dd>None active</dd></div></dl>
      {:else}
        <dl class="facts">
          <div><dt>Profile</dt><dd>{snapshot.vpn.profile}</dd></div>
          <div><dt>Protocol</dt><dd>{snapshot.vpn.protocol}</dd></div>
          <div><dt>Last handshake</dt><dd>{snapshot.vpn.state === 'connected' ? snapshot.vpn.handshakeSeconds + ' s ago' : 'Unavailable'}</dd></div>
        </dl>
      {/if}
    </StatusCard>

    <StatusCard
      id="update-status"
      title="Firmware"
      subtitle="Stable update channel"
      icon="update"
      tone={snapshot.update.state === 'current' ? 'ok' : snapshot.update.state === 'available' ? 'warning' : 'neutral'}
      label={snapshot.update.state === 'current' ? 'Up to date' : snapshot.update.state === 'available' ? 'Update available' : 'Unavailable'}
    >
      <dl class="facts">
        <div><dt>Installed</dt><dd class="numeric">v{snapshot.update.installed}</dd></div>
        {#if snapshot.update.state === 'available'}
          <div><dt>Available</dt><dd class="numeric accent">v{snapshot.update.available}</dd></div>
        {/if}
      </dl>
      {#if snapshot.update.state === 'unreachable'}
        <p class="card-note">The release server could not be reached.</p>
      {/if}
    </StatusCard>
  </div>
</main>
