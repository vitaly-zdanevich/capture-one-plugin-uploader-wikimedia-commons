import { mapPicker } from './map.js';

const el = id => document.getElementById(id);
const key = location.hash.slice(1);
const fields = ['title', 'description', 'license', 'author', 'date'];
const renameFields = ['prefix', 'pattern', 'replacement'];
let rows = [], recent = [], current, active, stored;
let previewUrl, lookup = 0, revision = 0;
let busy = false;

/** Require the per-launch secret on every operation that touches local data. */
async function api(path, body, method = body === undefined ? 'GET' : 'POST') {
	const response = await fetch('/api/' + path, {
		method,
		headers: { 'X-Session': key, 'Content-Type': 'application/json' },
		body: JSON.stringify(body),
	});
	if (!response.ok) throw new Error((await response.text()) || 'Please reopen the uploader.');
	if (path.startsWith('preview/')) return response.blob();
	const text = await response.text();
	return text ? JSON.parse(text) : null;
}

function notice(error) {
	el('notice').textContent = error.message || String(error);
}

function link(url, text) {
	const a = document.createElement('a');
	a.textContent = text;
	a.href = url;
	a.target = '_blank';
	a.rel = 'noopener';
	return a;
}

function button(text, handler) {
	const b = document.createElement('button');
	b.type = 'button';
	b.textContent = text;
	b.onclick = handler;
	return b;
}

/** Draft writes are serialized per photo so an old response cannot undo a later edit. */
function save(row) {
	clearTimeout(row.timer);
	if (row.done) return row.writing;
	const page = structuredClone(row.page);
	row.writing = (row.writing || Promise.resolve()).catch(() => {}).then(() => api('draft/' + row.id, page));
	const writing = row.writing;
	writing.then(() => {
		if (current === row && row.writing === writing) el('saved').textContent = 'Draft saved';
	}, () => notice('Could not save the draft. Check the local data directory.'));
	return writing;
}

function changed(row = current) {
	clearTimeout(row.timer);
	el('saved').textContent = 'Saving…';
	row.timer = setTimeout(() => save(row), 350);
}

function point() {
	if (!el('lat').value || !el('lon').value || !el('lat').validity.valid || !el('lon').validity.valid) return null;
	return { lat: Number(el('lat').value), lon: Number(el('lon').value) };
}

function setPoint(value) {
	el('lat').value = value?.lat ?? '';
	el('lon').value = value?.lon ?? '';
}

const picker = mapPicker(point, position => {
	setPoint({ lat: position.lat.toFixed(6), lon: position.lon.toFixed(6) });
	current.page.location = point();
	changed();
});

function renderQueue() {
	el('queue').replaceChildren(...rows.map(row => {
		const text = row.done ? '✓ ' + row.photo.name : row.name || row.photo.name;
		const item = button(text, () => select(row));
		item.classList.toggle('warn', Boolean(row.issue) && !row.done);
		item.setAttribute('aria-current', String(current === row));
		return item;
	}));
	el('filename').textContent = current.issue || current.name || 'Checking name…';
	el('filename').classList.toggle('warn', Boolean(current.issue));
	el('upload').disabled = busy || !current.name || Boolean(current.issue || current.done || !active || !el('own').checked);
}

/** The preview and the final upload use the same Rust filename validator. */
async function previewNames() {
	const version = ++revision;
	for (const row of rows) row.name = row.issue = '';
	renderQueue();
	const groups = Map.groupBy(rows, r => JSON.stringify(r.page.rename));
	await Promise.all([...groups.values()].map(async group => {
		try {
			const data = await api('names', { rename: group[0].page.rename, titles: group.map(r => [r.id, r.page.title]) });
			if (version !== revision) return;
			group.forEach((row, i) => {
				row.name = data[i].name;
				row.issue = data[i].error;
			});
		} catch (error) {
			if (version === revision) for (const row of group) row.issue = error.message;
		}
	}));
	if (version !== revision) return;
	const seen = new Map();
	for (const row of rows) {
		if (!row.name || row.done) continue;
		const name = row.name.replaceAll('_', ' ').toLowerCase();
		if (seen.has(name)) row.issue = seen.get(name).issue = 'Two exports have the same title. Rename one of them.';
		seen.set(name, row);
	}
	renderQueue();
}

function normalize(value) {
	return value.trim().replace(/^category:/i, '').replaceAll('_', ' ').trim().replace(/\s+/g, ' ');
}

function chips() {
	el('chips').replaceChildren(...current.page.categories.map(name => {
		const tag = document.createElement('span');
		const remove = button('×', () => {
			current.page.categories = current.page.categories.filter(c => c !== name);
			chips();
			changed();
		});
		remove.setAttribute('aria-label', 'Remove ' + name);
		tag.append(link('https://commons.wikimedia.org/wiki/Category:' + encodeURIComponent(name), name), remove);
		return tag;
	}));
}

function addCategory(value) {
	const name = normalize(value);
	if (name && !current.page.categories.some(c => c.toLowerCase() === name.toLowerCase())) {
		current.page.categories.push(name);
		changed();
		chips();
	}
	el('category').value = '';
	closeMenu();
}

function closeMenu() {
	lookup++;
	el('suggestions').hidden = true;
}

/** Show local history immediately and merge remote results only while the query is current. */
function suggest() {
	const version = ++lookup;
	const query = normalize(el('category').value);
	const menu = el('suggestions');
	const choices = recent.filter(c => c.toLowerCase().includes(query.toLowerCase()));
	function update(names) {
		const selected = new Set(current.page.categories.map(c => c.toLowerCase()));
		const buttons = [];
		for (const name of names) {
			if (selected.has(name.toLowerCase())) continue;
			selected.add(name.toLowerCase());
			buttons.push(button(name, () => addCategory(name)));
			if (buttons.length === 10) break;
		}
		menu.replaceChildren(...buttons);
		menu.hidden = !buttons.length;
	}
	update(choices);
	if (!query) return;
	setTimeout(async () => {
		if (lookup !== version) return;
		try {
			const more = await api('categories?q=' + encodeURIComponent(query));
			if (lookup === version) update([...choices.slice(0, 5), ...more, ...choices]);
		} catch {
			if (lookup === version) {
				menu.append('Search unavailable. Press Enter to add manually.');
				menu.hidden = false;
			}
		}
	}, 250);
}

function message(value, warning = false) {
	el('result').replaceChildren(value);
	el('result').classList.toggle('warn', warning);
}

function completed(row, result) {
	row.done = result;
	if (current !== row) return;
	message(link(result.url, result.duplicate ? 'Already on Commons · Open the existing file ↗' : 'Uploaded · View on Commons ↗'));
	el('saved').textContent = '';
	renderQueue();
}

/** Switching files never transfers a previous photo's confirmation or GPS. */
async function select(row) {
	if (busy) return;
	current = row;
	picker.close();
	closeMenu();
	el('category').value = '';
	el('own').checked = false;
	el('saved').textContent = row.restored && !row.done ? 'Draft restored' : '';
	for (const field of fields) el(field).value = row.page[field];
	for (const field of renameFields) el(field).value = row.page.rename[field];
	setPoint(row.page.location);
	const gps = row.photo.location;
	el('exif').textContent = gps
		? 'EXIF GPS · ' + gps.lat.toFixed(6) + ', ' + gps.lon.toFixed(6) + '. Editing the pin changes the Commons page only. The embedded GPS remains public.'
		: 'No camera coordinates detected. The original export and its embedded metadata will be public.';
	el('original').textContent = row.photo.name;
	el('size').textContent = (row.photo.bytes / 1048576).toFixed(2) + ' MiB';
	chips();
	renderQueue();
	if (previewUrl) URL.revokeObjectURL(previewUrl);
	el('preview').removeAttribute('src');
	api('preview/' + row.id).then(blob => {
		if (current === row) el('preview').src = previewUrl = URL.createObjectURL(blob);
	}).catch(error => { if (current === row) notice(error); });
	if (row.done) return completed(row, row.done);
	message('Checking for an exact match on Commons…');
	try {
		const existing = await api('check/' + row.id);
		if (existing) {
			completed(row, existing);
			await row.writing;
			await api('draft/' + row.id, undefined, 'DELETE');
			return;
		}
		const bytes = await api('progress/' + row.id);
		if (current === row && !busy) message(bytes ? 'Saved upload · ' + Math.floor(bytes / row.photo.bytes * 100) + '% transferred. Upload to resume.' : '');
	} catch {
		if (current === row && !busy) message('Duplicate check unavailable. It will run again before uploading.', true);
	}
}

function account() {
	el('accountTitle').textContent = active ? 'Signed in as ' + active : 'Commons account';
	el('login').hidden = Boolean(active);
	el('forget').hidden = !active && !stored;
	const bot = el('method').value === 'bot';
	el('otp').hidden = bot;
	el('help').hidden = !bot;
	el('username').placeholder = bot ? 'Name@App' : 'Wikimedia username';
	const saved = stored && stored.username === el('username').value && stored.bot === bot;
	el('password').placeholder = saved ? 'Use saved password' : '';
	el('password').required = !saved;
	if (current) renderQueue();
}

el('login').onsubmit = async event => {
	event.preventDefault();
	const submit = el('login').querySelector('button');
	submit.disabled = true;
	el('loginMessage').textContent = 'Signing in…';
	try {
		const username = el('username').value.trim();
		const bot = el('method').value === 'bot';
		active = await api('signin', { username, bot, password: el('password').value, code: el('code').value, remember: el('remember').checked });
		if (el('remember').checked) stored = { username, bot };
		el('password').value = el('loginMessage').textContent = '';
		account();
	} catch (error) { el('loginMessage').textContent = error.message; }
	finally { submit.disabled = false; el('code').value = ''; }
};

el('forget').onclick = async () => {
	try {
		await api('forget', {});
		active = stored = null;
		el('login').reset();
		el('loginMessage').textContent = '';
		account();
	} catch (error) { notice(error); }
};

el('upload').onclick = async () => {
	const row = current;
	if (!el('description').reportValidity() || !el('date').reportValidity()) return;
	if ((el('lat').value || el('lon').value || el('lat').validity.badInput || el('lon').validity.badInput) && !point()) {
		return message('Enter both coordinates within range, or clear both.', true);
	}
	if (el('category').value.trim()) addCategory(el('category').value);
	busy = el('workspace').disabled = el('finish').disabled = true;
	el('progress').hidden = false;
	message('Uploading to Commons…');
	const timer = setInterval(async () => {
		try {
			const offset = await api('progress/' + row.id);
			if (offset) el('progress').value = offset / row.photo.bytes;
		} catch { /* Progress is advisory. The publish response is authoritative. */ }
	}, 1200);
	try {
		await save(row);
		const result = await api('publish/' + row.id, { page: row.page, own: el('own').checked });
		if (!result.duplicate) recent = [...new Set([...row.page.categories, ...recent])];
		completed(row, result);
	} catch (error) { message(error.message, true); }
	finally {
		clearInterval(timer);
		el('progress').hidden = true;
		el('progress').removeAttribute('value');
		busy = el('workspace').disabled = el('finish').disabled = false;
		renderQueue();
	}
};

el('discard').onclick = async () => {
	const row = current;
	if (!confirm('Remove the saved draft and upload progress? The export will stay on disk.')) return;
	clearTimeout(row.timer);
	await row.writing?.catch(() => {});
	try { await api('draft/' + row.id, undefined, 'DELETE'); }
	catch (error) { notice(error); return; }
	rows = rows.filter(item => item !== row);
	el('count').textContent = rows.length + (rows.length === 1 ? ' export' : ' exports');
	if (rows.length) { select(rows[0]); previewNames(); }
	else { el('workspace').hidden = true; el('notice').textContent = 'No pending files.'; }
};

el('finish').onclick = async () => {
	try {
		await Promise.all(rows.map(save));
		await api('close', {});
		el('login').reset();
		el('workspace').hidden = true;
		el('notice').textContent = 'You can close this tab. Open the uploader again to resume saved drafts.';
	} catch (error) { notice(error); }
};

for (const field of fields) el(field).oninput = () => {
	current.page[field] = el(field).value;
	changed();
	if (field === 'title') previewNames();
};
for (const field of renameFields) el(field).oninput = () => {
	for (const row of rows) {
		if (row.done) continue;
		row.page.rename = Object.fromEntries(renameFields.map(id => [id, el(id).value]));
		changed(row);
	}
	previewNames();
};
for (const id of ['lat', 'lon']) el(id).oninput = () => {
	current.page.location = point();
	picker.draw();
	changed();
};
el('own').onchange = renderQueue;
el('username').oninput = el('method').onchange = account;
el('category').onfocus = el('category').oninput = suggest;
el('categories').onfocusout = event => { if (!el('categories').contains(event.relatedTarget)) closeMenu(); };
el('suggestions').onmousedown = event => event.preventDefault();
el('category').onkeydown = event => {
	if (event.key === 'Enter') { event.preventDefault(); addCategory(event.target.value); }
	if (event.key === 'Escape') closeMenu();
	if (event.key === 'ArrowDown') el('suggestions').querySelector('button')?.focus();
};

/** Rehydrate only editable metadata. Consent and passwords are never restored from drafts. */
async function start() {
	const data = await api('photos');
	recent = data.recent;
	stored = data.saved;
	active = data.active;
	el('notice').textContent = data.skipped.join('\n');
	el('rememberLabel').hidden = !data.canRemember;
	if (stored) {
		el('username').value = stored.username;
		el('method').value = stored.bot ? 'bot' : 'regular';
		el('remember').checked = true;
	}
	account();
	rows = data.photos.map((photo, id) => ({
		id, photo, restored: Boolean(data.drafts[id]),
		page: data.drafts[id] || {
			title: photo.name.slice(0, photo.name.lastIndexOf('.')), description: photo.description || '',
			date: photo.date || '', author: photo.author || '', location: photo.location,
			categories: [], license: 'cc-by-4.0', rename: { prefix: '', pattern: '', replacement: '' },
		},
	}));
	if (!rows.length) return;
	for (const row of rows) if (!row.restored) save(row);
	el('workspace').hidden = false;
	el('count').textContent = rows.length + (rows.length === 1 ? ' export' : ' exports');
	select(rows[0]);
	previewNames();
}
start().catch(notice);
