'use strict';
'require view';
'require rpc';
'require ui';

const status = rpc.declare({object: 'invizbox.update', method: 'status'});
const check = rpc.declare({object: 'invizbox.update', method: 'check'});
const install = rpc.declare({object: 'invizbox.update', method: 'install', params: ['version']});

return view.extend({
	load() {
		return status();
	},

	render(initial) {
		const message = E('p', { 'role': 'status' });
		const installed = E('p');
		const apply = E('button', { 'class': 'cbi-button cbi-button-apply', 'disabled': true }, _('Install update'));
		const refresh = E('button', { 'class': 'cbi-button' }, _('Check for updates'));
		let candidate;

		let pollTimer;
		const renderResult = (result) => {
			clearTimeout(pollTimer);
			if (result.installed)
				installed.textContent = _('Installed firmware: %s').format(result.installed);
			if (result.state === 'installing' || result.state === 'checking') {
				pollTimer = setTimeout(async () => {
					try {
						renderResult(await status());
					} catch (error) {
						message.textContent = _('Reconnect after the router restarts.');
					}
				}, 2000);
			}
			candidate = result.state === 'available' ? result.version : null;
			apply.disabled = !candidate;
			message.textContent = result.message || ({
				available: _('Update available: %s').format(result.version),
				current: _('Your firmware is up to date.'),
				installing: _('Verifying and installing firmware…'),
				checking: _('Checking for updates…'),
				rebooting: _('The router is rebooting.')
			}[result.state] || _('Waiting for the first update check.'));
		};

		const run = async (action, pendingMessage) => {
			apply.disabled = refresh.disabled = true;
			message.textContent = pendingMessage;
			try {
				renderResult(await action());
			} catch (error) {
				message.textContent = _('The router did not return an update result.');
			} finally {
				refresh.disabled = false;
			}
		};

		refresh.onclick = () => run(check, _('Checking for updates…'));
		apply.onclick = () => {
			const version = candidate;
			ui.showModal(_('Install firmware %s').format(version), [
				E('p', {}, _('The router will reboot and disconnect its clients.')),
				E('button', { 'class': 'cbi-button', 'click': () => ui.hideModal() }, _('Cancel')),
				E('button', { 'class': 'cbi-button cbi-button-apply', 'click': () => {
					ui.hideModal();
					return run(() => install(version), _('Verifying and installing firmware…'));
				} }, _('Install and reboot'))
			]);
		};
		renderResult(initial);
		return E('div', {}, [E('h2', {}, _('Firmware updates')), installed, message, refresh, ' ', apply]);
	},

	handleSave: null,
	handleSaveApply: null,
	handleReset: null
});
