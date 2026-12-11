'use strict';
'require view';
'require rpc';

const radios = rpc.declare({object: 'invizbox.iot', method: 'radios'});
const apply = rpc.declare({
	object: 'invizbox.iot',
	method: 'apply',
	params: ['radio', 'ssid', 'password', 'subnet', 'controller']
});

return view.extend({
	load() {
		return radios();
	},

	render(inventory) {
		const radio = E('select', {}, (inventory.radios || []).map((name) => E('option', {value: name}, name)));
		const ssid = E('input', {type: 'text', value: 'InvizBox IoT'});
		const password = E('input', {type: 'password', autocomplete: 'new-password'});
		const subnet = E('input', {type: 'text', value: '10.77.0.1/24'});
		const controller = E('input', {type: 'text', placeholder: '192.168.1.25'});
		const message = E('p', {role: 'status'});
		const button = E('button', {class: 'cbi-button cbi-button-apply'}, _('Create isolated Wi-Fi'));
		button.onclick = async () => {
			button.disabled = true;
			message.textContent = _('Applying network settings…');
			try {
				const result = await apply(radio.value, ssid.value, password.value, subnet.value, controller.value);
				message.textContent = result.error || result.message;
				if (!result.error)
					password.value = '';
			} catch (error) {
				message.textContent = _('The router did not return a result.');
			} finally {
				button.disabled = false;
			}
		};

		const fields = [
			[_('Radio'), radio], [_('Network name'), ssid], [_('Wi-Fi password'), password],
			[_('IoT router address and prefix'), subnet], [_('Home Assistant LAN address'), controller]
		];
		return E('div', {}, [
			E('h2', {}, _('InvizBox smart home')),
			E('p', {}, _('The firewall accepts connections from the Home Assistant LAN address.')),
			...fields.map(([title, field]) => E('p', {}, E('label', {}, [title, ' ', field]))),
			button, message
		]);
	},
	handleSave: null,
	handleSaveApply: null,
	handleReset: null
});
