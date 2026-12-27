/* global document */
//! Linux CI exercises the actual embedded editor, Rust filename validation and
//! local draft writes. Intercept all routes which would contact third parties.
import assert from 'node:assert/strict';
import { spawn } from 'node:child_process';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { once } from 'node:events';
import test from 'node:test';
import { chromium, webkit } from 'playwright';

/** Use a temporary desktop URL handler to obtain the generated session link. */
async function launch(home, files, t) {
	await writeFile(join(home, 'xdg-open'), '#!/bin/sh\necho "$1"\n', { mode: 0o755 });
	const child = spawn('target/debug/commons-uploader', files, {
		env: { ...process.env, HOME: home, PATH: home + ':' + process.env.PATH },
		stdio: ['ignore', 'pipe', 'inherit'],
	});
	t.after(() => child.kill());
	const [bytes] = await once(child.stdout, 'data');
	return bytes.toString().trim();
}

for (const engine of [chromium, webkit]) {
	test(engine.name() + ' reviews and restores exports without a real account', { timeout: 60000 }, async t => {
		const home = await mkdtemp(join(tmpdir(), 'commons-ui-'));
		t.after(() => rm(home, { recursive: true, force: true }));
		const browser = await engine.launch();
		t.after(() => browser.close());
		const page = await browser.newPage();
		const errors = [];
		page.on('pageerror', e => errors.push(e.message));
		const images = ['IMG_0001.jpg', 'IMG_0002.PNG'].map(name => join(home, name));
		for (const [i, path] of images.entries()) {
			const data = await page.evaluate(n => {
				const canvas = document.createElement('canvas');
				canvas.width = canvas.height = 10;
				const ctx = canvas.getContext('2d');
				ctx.fillStyle = n ? 'navy' : 'tan';
				ctx.fillRect(0, 0, 10, 10);
				return canvas.toDataURL(n ? 'image/png' : 'image/jpeg').split(',')[1];
			}, i);
			await writeFile(path, Buffer.from(data, 'base64'));
		}
		// 3 x 2 RGB TIFF with LZW compression.
		images.push(join(home, 'IMG_0003.tiff'));
		await writeFile(images[2], Buffer.from('SUkqABYAAACAP9rgCBQSBwWEQOAgAAoAAAEDAAEAAAADAAAAAQEDAAEAAAACAAAAAgEDAAMAAACUAAAAAwEDAAEAAAAFAAAABgEDAAEAAAACAAAAEQEEAAEAAAAIAAAAFQEDAAEAAAADAAAAFgEDAAEAAAACAAAAFwEEAAEAAAANAAAAHAEDAAEAAAABAAAAAAAAAAgACAAIAA==', 'base64'));
		const submissions = [];
		const existing = { duplicate: true, url: 'https://commons.wikimedia.org/wiki/File:Old.jpg' };
		await page.route('**/api/check/*', r => r.fulfill({ contentType: 'application/json', body: r.request().url().endsWith('/1') ? JSON.stringify(existing) : 'null' }));
		await page.route('**/api/categories?*', r => r.fulfill({ json: ['Batumi', 'Batumi Boulevard'] }));
		await page.route('**/api/signin', r => r.fulfill({ json: 'Editor' }));
		await page.route('**/api/publish/*', r => {
			submissions.push(r.request().postDataJSON());
			return r.fulfill({ json: { url: 'https://commons.wikimedia.org/wiki/File:Batumi.jpg', duplicate: false } });
		});
		await page.route('https://tile.openstreetmap.org/**', r => r.fulfill({ status: 204 }));
		await page.goto(await launch(home, images, t));
		await page.getByText('Generic filename', { exact: false }).first().waitFor();
		assert.equal(await page.inputValue('#license'), 'cc-by-4.0');
		assert.ok(await page.isDisabled('#upload'));
		await page.fill('#pattern', '^IMG_');
		await page.fill('#replacement', 'Batumi_');
		await page.locator('output', { hasText: 'Batumi_0001.jpg' }).waitFor();
		await page.fill('#description', 'Evening on the promenade');
		await page.fill('#author', 'Test author');
		await page.fill('#category', 'Bat');
		await page.getByRole('button', { name: 'Batumi', exact: true }).click();
		assert.match(await page.getAttribute('#chips a', 'href'), /Category:Batumi$/);
		await page.click('#toggleMap');
		await page.locator('#map').click({ position: { x: 190, y: 155 } });
		assert.ok(await page.inputValue('#lon'));
		await page.click('#finish');
		await page.getByText('You can close this tab.', { exact: false }).waitFor();
		await page.goto(await launch(home, [], t));
		await page.getByText('Draft restored').waitFor();
		assert.equal(await page.inputValue('#author'), 'Test author');
		await page.getByRole('button', { name: 'Batumi_0003.tiff' }).click();
		await page.waitForFunction(() => document.getElementById('preview').naturalWidth === 3);
		assert.equal(await page.inputValue('#title'), 'IMG_0003');
		await page.getByRole('button', { name: 'Batumi_0002.png' }).click();
		await page.waitForFunction(() => document.getElementById('preview').naturalWidth === 10);
		await page.getByText('Already on Commons', { exact: false }).waitFor();
		assert.equal(await page.getAttribute('#result a', 'href'), existing.url);
		await page.locator('#queue button').first().click();
		await page.fill('#username', 'Editor');
		await page.fill('#password', 'mock');
		await page.getByRole('button', { name: 'Sign in', exact: true }).click();
		await page.check('#own');
		await page.click('#upload');
		await page.getByText('View on Commons', { exact: false }).waitFor();
		assert.equal(submissions.length, 1);
		assert.deepEqual(submissions[0].page.categories, ['Batumi']);
		assert.equal(submissions[0].page.rename.replacement, 'Batumi_');
		assert.equal(submissions[0].page.description, 'Evening on the promenade');
		assert.ok(submissions[0].page.location);
		assert.deepEqual(errors, []);
	});
}
