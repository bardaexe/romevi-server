import test from 'node:test';
import assert from 'node:assert/strict';
import { generateKeyPairSync, sign } from 'node:crypto';
import { createServer } from 'node:net';
import { authorize, bridgeRequest, DiscordRest, WebhookRest, verifyInteraction } from './core.mjs';
import { createInteractionServer, pollEvents } from './bot.mjs';

const config = { applicationId: '10', guildId: '20', users: ['30'], roles: ['40'], bridgeToken: 'x'.repeat(64) };
function interaction(overrides = {}) { return { id: '100', token: 'fixture-token', type: 2, application_id: '10', guild_id: '20', member: { user: { id: '30' }, roles: [] }, data: { name: 'leonida', options: [{ type: 1, name: 'kick', options: [{ type: 3, name: 'target', value: '18446744073709551615' }, { type: 3, name: 'reason', value: 'Fixture reason' }] }] }, ...overrides }; }
function keys() { const pair = generateKeyPairSync('ed25519'); return { ...pair, publicHex: pair.publicKey.export({ type: 'spki', format: 'der' }).subarray(-32).toString('hex') }; }
function signature(pair, raw, timestamp) { return sign(null, Buffer.concat([Buffer.from(timestamp), raw]), pair.privateKey).toString('hex'); }

test('preserves full precision IDs when an allowed user moderates', () => {
  // Given an allowed user and a 64-bit target; when authorized; then no numeric truncation occurs.
  assert.equal(authorize(interaction(), config).target, '18446744073709551615');
});
for (const [name, override] of [
  ['wrong guild', { guild_id: '99' }], ['wrong application', { application_id: '99' }],
  ['DM', { guild_id: undefined, member: undefined }], ['unlisted user', { member: { user: { id: '99' }, roles: [] } }],
]) test(`denies ${name} before admin dispatch`, () => {
  // Given an unauthorized interaction; when authorized; then it is rejected.
  assert.throws(() => authorize(interaction(override), config));
});
test('allows an explicit administrator role', () => {
  // Given a listed role; when authorized; then the actual operator identity is retained.
  assert.equal(authorize(interaction({ member: { user: { id: '99' }, roles: ['40'] } }), config).actor, '99');
});
test('rejects a control-character reason', () => {
  // Given a newline injection; when parsed; then it cannot become a console command.
  const input = interaction(); input.data.options[0].options[1].value = 'reason\nunban 1';
  assert.throws(() => authorize(input, config));
});
test('rejects an oversized 64-bit target', () => {
  // Given an overflowing ID; when parsed; then it cannot reach the server.
  const input = interaction(); input.data.options[0].options[0].value = '18446744073709551616';
  assert.throws(() => authorize(input, config));
});
test('accepts a signed fresh raw body', () => {
  // Given a generated signer; when verifying its exact body; then authentication succeeds.
  const pair = keys(); const raw = Buffer.from('{"type":1}'); const stamp = '1800000000';
  assert.equal(verifyInteraction(pair.publicHex, signature(pair, raw, stamp), stamp, raw, 1800000000000), true);
});
test('rejects a changed signed body', () => {
  // Given a valid signature; when the body changes; then authentication fails.
  const pair = keys(); const raw = Buffer.from('{"type":1}'); const stamp = '1800000000';
  assert.equal(verifyInteraction(pair.publicHex, signature(pair, raw, stamp), stamp, Buffer.from('{"type":2}'), 1800000000000), false);
});
test('rejects a stale signature', () => {
  // Given a valid old signature; when checked outside freshness; then authentication fails.
  const pair = keys(); const raw = Buffer.from('{}'); const stamp = '1800000000';
  assert.equal(verifyInteraction(pair.publicHex, signature(pair, raw, stamp), stamp, raw, 1800000400000), false);
});
test('honors Discord retry_after when rate limited', async () => {
  // Given a wire-level 429 fixture followed by success.
  let now = 0; const waits = []; const requests = [];
  const rest = new DiscordRest('fixture', { now: () => now, sleep: async ms => { waits.push(ms); now += ms; }, fetcher: async (url, options) => { requests.push({ url, options }); return requests.length === 1 ? new Response('{"retry_after":2.5}', { status: 429 }) : new Response(null, { status: 204 }); } });
  // When sending; then it waits for the server-provided interval before retry.
  await rest.request('POST', '/channels/1/messages', { content: 'fixture' });
  assert.deepEqual(waits, [2500]); assert.equal(requests.length, 2);
});
test('does not blindly retry ambiguous Discord server failures', async () => {
  // Given an HTTP 500 response; when posting; then no repeated message is sent.
  let calls = 0; const rest = new DiscordRest('fixture', { fetcher: async () => { calls++; return new Response(null, { status: 500 }); } });
  await assert.rejects(rest.request('POST', '/channels/1/messages', {})); assert.equal(calls, 1);
});
test('bounds queued outbound work', async () => {
  // Given a blocked first request and a full queue.
  let release; const gate = new Promise(resolve => { release = resolve; });
  const rest = new DiscordRest('fixture', { fetcher: async () => { await gate; return new Response(null, { status: 204 }); } });
  const pending = Array.from({ length: 64 }, () => rest.request('POST', '/fixture', {}));
  // When another request arrives; then it is refused rather than retained unboundedly.
  await assert.rejects(rest.request('POST', '/fixture', {}), /queue full/); release(); await Promise.all(pending);
});
test('uses authenticated newline protocol over a real local socket', async t => {
  // Given an ephemeral local bridge fixture.
  let received;
  const server = createServer(socket => socket.once('data', data => { received = JSON.parse(data); socket.end('{"ok":true,"result":{"capacity":2,"players":[]}}\n'); }));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve)); t.after(() => server.close());
  // When status crosses the socket; then the parsed response and secret match the contract.
  const result = await bridgeRequest({ ...config, bridgePort: server.address().port }, { action: 'status' });
  assert.equal(result.capacity, 2); assert.equal(received.token, config.bridgeToken); assert.equal(received.action, 'status');
});
test('signed HTTP replay executes moderation only once', async t => {
  // Given a real local interaction listener and signed operator command.
  const pair = keys(); const invoked = []; const deliveries = [];
  const server = createInteractionServer({ ...config, publicKey: pair.publicHex }, { bridge: async command => { invoked.push(command); return { message: 'Applied' }; }, rest: { request: async (...args) => { deliveries.push(args); } } });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve)); t.after(() => server.close());
  const raw = Buffer.from(JSON.stringify(interaction())); const stamp = String(Math.floor(Date.now() / 1000));
  const send = () => fetch(`http://127.0.0.1:${server.address().port}/interactions`, { method: 'POST', body: raw, headers: { 'x-signature-ed25519': signature(pair, raw, stamp), 'x-signature-timestamp': stamp } });
  // When Discord repeats the identical interaction; then the bridge has one mutation and replies disable mentions.
  assert.equal((await (await send()).json()).type, 5);
  assert.equal((await (await send()).json()).type, 5);
  assert.equal(invoked.length, 1); assert.deepEqual(deliveries[0][2].allowed_mentions, { parse: [] });
});
test('unsigned HTTP never reaches moderation', async t => {
  // Given a local listener and an unsigned body.
  const pair = keys(); let invoked = false;
  const server = createInteractionServer({ ...config, publicKey: pair.publicHex }, { bridge: async () => { invoked = true; }, rest: {} });
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve)); t.after(() => server.close());
  // When POSTed without signatures; then HTTP 401 is returned and no bridge call occurs.
  const response = await fetch(`http://127.0.0.1:${server.address().port}/interactions`, { method: 'POST', body: JSON.stringify(interaction()) });
  assert.equal(response.status, 401); assert.equal(invoked, false);
});

test('webhook mode retries a fixture rate limit without bot authorization or mentions', async () => {
  // Given a synthetic webhook and rate-limited HTTP fixture, never a real webhook credential.
  const waits = []; const requests = []; let now = 0;
  const webhook = new WebhookRest(`https://discord.com/api/webhooks/1/${'fixture'.repeat(5)}`, { now: () => now, sleep: async ms => { waits.push(ms); now += ms; }, fetcher: async (url, options) => { requests.push({ url, options }); return requests.length === 1 ? new Response('{"retry_after":1.25}', { status: 429 }) : new Response('{}', { status: 200 }); } });
  // When an alert is delivered, then retry timing follows Discord and the webhook never gets a bot token.
  await webhook.request('POST', '/ignored', { content: '@everyone fixture', allowed_mentions: { parse: ['everyone'] } });
  assert.deepEqual(waits, [1250]); assert.equal(requests.length, 2);
  assert.equal(requests[0].options.headers.Authorization, undefined);
  assert.deepEqual(JSON.parse(requests[0].options.body).allowed_mentions, { parse: [] });
  assert.equal(new URL(requests[0].url).searchParams.get('wait'), 'true');
});
test('webhook validation refuses non-Discord endpoints', () => {
  // Given an attacker-controlled destination; when constructing the adapter; then no fetch is possible.
  assert.throws(() => new WebhookRest(`https://example.invalid/api/webhooks/1/${'fixture'.repeat(5)}`), /Invalid private webhook configuration/);
});
test('webhook errors redact secret-bearing transport exception messages', async () => {
  // Given a transport exception containing a secret; when delivery fails; then it is replaced by a fixed error.
  const webhook = new WebhookRest(`https://discord.com/api/webhooks/1/${'fixture'.repeat(5)}`, { fetcher: async () => { throw new Error('SECRET_FIXTURE_URL'); } });
  await assert.rejects(webhook.request('POST', '', { content: 'fixture' }), { message: 'Webhook delivery failed' });
});
test('polling delivers every event across bounded Discord message chunks', async t => {
  // Given a full server batch whose combined text exceeds one Discord message.
  const events = Array.from({ length: 128 }, (_, i) => ({ sequence: String(i + 1), category: 'resource_refused', player: '1', detail: 'x'.repeat(256) }));
  const server = createServer(socket => socket.once('data', () => socket.end(`${JSON.stringify({ ok: true, result: { instance: 'fixture', cursor: '128', gap: false, events } })}\n`)));
  await new Promise(resolve => server.listen(0, '127.0.0.1', resolve)); t.after(() => server.close());
  const stop = new AbortController(); const delivered = [];
  const rest = { request: async (_method, _route, body) => { assert.ok(body.content.length <= 1900); delivered.push(...body.content.trim().split('\n')); if (delivered.length === 128) stop.abort(); } };
  // When polling that batch; then all 128 sequence numbers arrive with no truncation.
  await pollEvents({ ...config, bridgePort: server.address().port }, rest, stop.signal, () => {});
  assert.equal(delivered.length, 128); assert.match(delivered[127], /^\[128\]/);
});
