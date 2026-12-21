import assert from 'node:assert/strict';
import test from 'node:test';
import { project, unproject } from '../ui/map.js';

test('map clicks round-trip at world and street zoom levels', () => {
	for (const zoom of [1, 7, 14, 19]) {
		for (const [lat, lon] of [[0, 0], [41.65, 41.63], [-45, -172.52], [84, 179.99]]) {
			const pixel = project({ lat, lon }, zoom);
			const result = unproject(pixel.x, pixel.y, zoom);
			assert.ok(Math.abs(result.lat - lat) < 1e-7);
			assert.ok(Math.abs(result.lon - lon) < 1e-7);
		}
	}
});

test('pan across the date line and clamp out-of-map clicks', () => {
	assert.equal(unproject(256 + 128, 128, 0).lon, 0);
	assert.equal(unproject(-128, 128, 0).lon, 0);
	assert.ok(unproject(0, -1, 0).lat < 86);
	assert.ok(unproject(0, 300, 0).lat > -86);
});
