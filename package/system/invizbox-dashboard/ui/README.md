# InvizBox 2 dashboard

A local Svelte dashboard prototype for the InvizBox 2. The scenario menu
shows WAN, DNS, VPN, and firmware conditions using mock data. Refresh
records a new observation time for the selected scenario.

## Run locally

Use Node.js 24 and run the following commands from this directory.

    npm ci
    npm run dev

The development server binds to localhost by default.

## Test the production build

    npm exec -- playwright install --only-shell chromium
    npm run build
    npm test

Playwright serves the production output locally and runs the same tests
at desktop and mobile viewport sizes in Chromium. The Vite build writes
static assets to dist with relative asset URLs.

This draft adds frontend source and browser tests. Router packaging,
authenticated RPC integration, and hardware tests are separate steps.
