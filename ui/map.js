/** Web Mercator pixels at an integer OpenStreetMap zoom level. */
export function project({ lat, lon }, zoom) {
	const size = 256 * 2 ** zoom;
	const radians = Math.min(85.05112878, Math.max(-85.05112878, lat)) * Math.PI / 180;
	return {
		x: (lon + 180) / 360 * size,
		y: (1 - Math.asinh(Math.tan(radians)) / Math.PI) / 2 * size,
	};
}

/** Wrap the date line and clamp clicks outside the tiled polar limits. */
export function unproject(x, y, zoom) {
	const size = 256 * 2 ** zoom;
	const angle = Math.PI * (1 - 2 * Math.min(1, Math.max(0, y / size)));
	return {
		lat: Math.atan(Math.sinh(angle)) * 180 / Math.PI,
		lon: ((x % size + size) % size) / size * 360 - 180,
	};
}

/** Load only visible tiles, on explicit request. Panning never changes the pin. */
export function mapPicker(getPoint, setPoint) {
	const map = document.querySelector('#map');
	const pin = document.querySelector('#pin');
	const tiles = document.querySelector('#tiles');
	const panel = document.querySelector('#mapPanel');
	const toggle = document.querySelector('#toggleMap');
	let zoom, center, drag;

	function draw() {
		if (panel.hidden) return;
		const { x, y } = project(center, zoom);
		const left = x - map.clientWidth / 2;
		const top = y - map.clientHeight / 2;
		const count = 2 ** zoom;
		const visible = new Set();
		for (let i = Math.floor(left / 256); i * 256 < left + map.clientWidth; i++) {
			for (let j = Math.max(0, Math.floor(top / 256)); j < count && j * 256 < top + map.clientHeight; j++) {
				const id = 'tile-' + [zoom, i, j].join('-');
				visible.add(id);
				let tile = document.getElementById(id);
				if (!tile) {
					tile = new Image();
					tile.alt = '';
					tile.id = id;
					tile.src = ['https://tile.openstreetmap.org', zoom, (i % count + count) % count, j].join('/') + '.png';
					tiles.append(tile);
				}
				tile.style.left = Math.round(i * 256 - left) + 'px';
				tile.style.top = Math.round(j * 256 - top) + 'px';
			}
		}
		for (const tile of [...tiles.children]) if (!visible.has(tile.id)) tile.remove();
		const point = getPoint();
		pin.hidden = !point;
		if (point) {
			const pixel = project(point, zoom);
			const dx = pixel.x - x;
			pin.style.left = map.clientWidth / 2 + dx - Math.round(dx / (256 * count)) * 256 * count + 'px';
			pin.style.top = pixel.y - top + 'px';
		}
	}

	function show(open) {
		panel.hidden = !open;
		toggle.setAttribute('aria-expanded', String(open));
		toggle.textContent = open ? 'Hide map' : 'Pick on map';
		center = getPoint() || { lat: 25, lon: 0 };
		zoom = getPoint() ? 14 : 1;
		draw();
	}
	toggle.onclick = () => show(panel.hidden);
	document.querySelector('#plus').onclick = () => { zoom = Math.min(19, zoom + 1); draw(); };
	document.querySelector('#minus').onclick = () => { zoom = Math.max(1, zoom - 1); draw(); };
	map.onpointerdown = event => {
		if (event.target.closest('button,a') || event.button !== 0) return;
		map.setPointerCapture(event.pointerId);
		drag = { x: event.clientX, y: event.clientY, start: project(center, zoom) };
	};
	map.onpointermove = event => {
		if (!drag) return;
		const dx = drag.x - event.clientX;
		const dy = drag.y - event.clientY;
		if (!drag.moved && Math.hypot(dx, dy) < 4) return;
		drag.moved = true;
		center = unproject(drag.start.x + dx, drag.start.y + dy, zoom);
		draw();
	};
	map.onpointerup = event => {
		if (drag && !drag.moved) {
			const rect = map.getBoundingClientRect();
			const x = event.clientX - rect.left - rect.width / 2;
			const y = event.clientY - rect.top - rect.height / 2;
			setPoint(unproject(drag.start.x + x, drag.start.y + y, zoom));
			draw();
		}
		drag = null;
	};
	map.onpointercancel = () => { drag = null; };
	window.addEventListener('resize', draw);
	return { close: () => show(false), draw };
}
