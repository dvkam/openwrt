import { expect, test } from '@playwright/test';

test('shows the four connections from local mock data', async ({ page }) => {
  const unexpectedRequests: string[] = [];
  const pageErrors: string[] = [];
  page.on('request', (request) => {
    if (!request.url().startsWith('http://127.0.0.1:4173/')) unexpectedRequests.push(request.url());
  });
  page.on('pageerror', (error) => pageErrors.push(error.message));
  await page.goto('/');
  await expect(page.getByRole('heading', { name: 'Connection overview' })).toBeVisible();
  await expect(page.getByText('Mock data')).toBeVisible();
  await expect(page.getByRole('region', { name: 'WAN', exact: true })).toContainText('Online');
  await expect(page.getByRole('region', { name: 'DNS', exact: true })).toContainText('Resolving');
  await expect(page.getByRole('region', { name: 'VPN', exact: true })).toContainText('Disabled');
  await expect(page.getByRole('region', { name: 'Firmware' })).toContainText('v5.0.1');
  expect(unexpectedRequests).toEqual([]);
  expect(pageErrors).toEqual([]);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(
    await page.evaluate(() => document.documentElement.clientWidth),
  );
});

test('scenario changes distinguish WAN, DNS, VPN and update failures', async ({ page }) => {
  await page.goto('/');
  const scenario = page.getByLabel('Scenario');
  await scenario.selectOption('wan-offline');
  await expect(page.getByRole('heading', { name: 'Internet disconnected' })).toBeVisible();
  await expect(page.getByRole('region', { name: 'DNS', exact: true })).toContainText('Unknown');
  await expect(page.getByRole('region', { name: 'Firmware' })).toContainText('Unavailable');
  await scenario.selectOption('dns-failure');
  await expect(page.getByRole('heading', { name: 'DNS needs attention' })).toBeVisible();
  await expect(page.getByRole('region', { name: 'WAN', exact: true })).toContainText('Online');
  await expect(page.getByRole('region', { name: 'DNS', exact: true })).toContainText('Timed out');
  await scenario.selectOption('vpn-connected');
  await expect(page.getByRole('region', { name: 'VPN', exact: true })).toContainText('24 s ago');
  await scenario.selectOption('vpn-disconnected');
  await expect(page.getByRole('heading', { name: 'VPN needs attention' })).toBeVisible();
  await scenario.selectOption('normal');
  await expect(page.getByRole('region', { name: 'Firmware' })).toContainText('Up to date');
});

test('refresh keeps the selected scenario and updates the check timestamp', async ({ page }) => {
  await page.clock.install({ time: new Date('2026-12-11T09:00:00Z') });
  await page.goto('/');
  await page.getByLabel('Scenario').selectOption('dns-failure');
  const timestamp = page.locator('time');
  const before = await timestamp.getAttribute('datetime');
  await page.clock.fastForward(10_000);
  await page.getByRole('button', { name: 'Refresh' }).click();
  await expect(timestamp).not.toHaveAttribute('datetime', before!);
  await expect(page.getByRole('heading', { name: 'DNS needs attention' })).toBeVisible();
});
