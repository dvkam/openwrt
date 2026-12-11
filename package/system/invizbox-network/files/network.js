'use strict';
'require view';
'require rpc';

const read = rpc.declare({object: 'invizbox.network', method: 'diagnostics'});
const radios = rpc.declare({object: 'invizbox.network', method: 'radios'});
const clear = rpc.declare({object: 'invizbox.network', method: 'clear', params: ['radio', 'ssid', 'password']});
const stage = rpc.declare({object: 'invizbox.network', method: 'stage_vpn', params: ['kind', 'profile']});

return view.extend({
	load() {
		return Promise.all([read(), radios()]);
	},

	render([health, inventory]) {
		const message = E('p', {role: 'status'});
		const state = (enabled) => enabled == null ? _('Unknown') : (enabled ? _('Up') : _('Down'));
		const radio = E('select', {}, (inventory.radios || []).map((name) => E('option', {value: name}, name)));
		const ssid = E('input', {type: 'text', value: 'InvizBox Clear'});
		const key = E('input', {type: 'password', autocomplete: 'new-password'});
		const kind = E('select', {}, [E('option', {value: 'wireguard'}, 'WireGuard'),
			E('option', {value: 'openvpn'}, 'OpenVPN')]);
		const profile = E('textarea', {rows: 7, spellcheck: false, autocomplete: 'off'});
		const run = async (action, clearInput) => {
			try {
				const result = await action();
				message.textContent = result.error || result.message;
				if (!result.error)
					clearInput.value = '';
			} catch (error) {
				message.textContent = _('Unable to reach the router.');
			}
		};
		return E('div', {}, [
			E('h2', {}, _('InvizBox setup')),
			E('dl', {}, [
				E('dt', {}, _('Wired LAN')), E('dd', {}, state(health.lan)),
				E('dt', {}, _('WAN')), E('dd', {}, state(health.wan)),
				E('dt', {}, _('DNS resolution')), E('dd', {}, state(health.dns)),
				E('dt', {}, _('OpenVPN service')), E('dd', {}, state(health.openvpn_running)),
				E('dt', {}, _('WireGuard interface')), E('dd', {}, state(health.wireguard_configured))
			]),
			E('h3', {}, _('Clear Wi-Fi')),
			E('label', {}, [_('Radio'), ' ', radio]), ' ',
			E('label', {}, [_('Network name'), ' ', ssid]), ' ',
			E('label', {}, [_('Password'), ' ', key]), ' ',
			E('button', {class: 'cbi-button cbi-button-apply', click: () =>
				run(() => clear(radio.value, ssid.value, key.value), key)}, _('Set up Clear Wi-Fi')),
			E('h3', {}, _('Import a disabled VPN profile')),
			E('label', {}, [_('Type'), ' ', kind]), ' ',
			E('label', {}, [_('Configuration'), ' ', profile]), ' ',
			E('button', {class: 'cbi-button', click: () =>
				run(() => stage(kind.value, profile.value), profile)}, _('Validate and save')),
			message
		]);
	},
	handleSave: null,
	handleSaveApply: null,
	handleReset: null
});
