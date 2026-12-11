<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    id: string;
    title: string;
    subtitle: string;
    icon: 'wan' | 'dns' | 'vpn' | 'update';
    tone: 'ok' | 'warning' | 'error' | 'neutral';
    label: string;
    children: Snippet;
  }

  let { id, title, subtitle, icon, tone, label, children }: Props = $props();
</script>

<section class="status-card" aria-labelledby={id}>
  <header class="card-header">
    <span class="card-icon" aria-hidden="true"><span class="icon {icon}"></span></span>
    <div class="card-title">
      <h2 {id}>{title}</h2>
      <p>{subtitle}</p>
    </div>
    <span class="pill {tone}">{label}</span>
  </header>
  {@render children()}
</section>
