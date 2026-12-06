import { createPublicKey, verify } from 'node:crypto';
import { createConnection } from 'node:net';

export const commands = [{ name: 'leonida', description: 'Leonida server administration', default_member_permissions: '0', contexts: [0], options: [
  { type: 1, name: 'status', description: 'List connected players' },
  ...['kick', 'ban', 'unban'].map(name => ({ type: 1, name, description: `${name} a Leonida ${name === 'unban' ? 'account' : 'player'}`, options: [
    { type: 3, name: 'target', description: name === 'unban' ? 'Account ID' : 'Player ID from status', required: true },
    ...(name === 'unban' ? [] : [{ type: 3, name: 'reason', description: 'Audit reason', required: true, min_length: 1, max_length: 200 }]),
  ] })),
] }];

export function verifyInteraction(publicKey, signature, timestamp, raw, now = Date.now()) {
  if (!/^[a-f0-9]{64}$/i.test(publicKey) || !/^[a-f0-9]{128}$/i.test(signature ?? '') || !/^\d{10}$/.test(timestamp ?? '')) return false;
  if (Math.abs(now / 1000 - Number(timestamp)) > 300) return false;
  const key = createPublicKey({ key: Buffer.from(`302a300506032b6570032100${publicKey}`, 'hex'), format: 'der', type: 'spki' });
  return verify(null, Buffer.concat([Buffer.from(timestamp), raw]), key, Buffer.from(signature, 'hex'));
}

export function authorize(interaction, config) {
  if (interaction.type !== 2 || interaction.application_id !== config.applicationId || interaction.guild_id !== config.guildId || interaction.data?.name !== 'leonida') throw new Error('Not authorized');
  const actor = interaction.member?.user?.id;
  const roles = interaction.member?.roles;
  if (!actor || (!config.users.includes(actor) && !(Array.isArray(roles) && roles.some(role => config.roles.includes(role))))) throw new Error('Not authorized');
  const options = interaction.data.options;
  if (!Array.isArray(options) || options.length !== 1 || options[0].type !== 1) throw new Error('Invalid command');
  const action = options[0].name;
  if (!['status', 'kick', 'ban', 'unban'].includes(action)) throw new Error('Unsupported command');
  const args = Object.create(null);
  for (const option of options[0].options ?? []) {
    if (!['target', 'reason'].includes(option.name) || option.type !== 3 || typeof option.value !== 'string' || Object.hasOwn(args, option.name)) throw new Error('Invalid argument');
    args[option.name] = option.value;
  }
  if (action !== 'status' && (!/^[1-9]\d{0,19}$/.test(args.target ?? '') || BigInt(args.target) > 18446744073709551615n)) throw new Error('Invalid target');
  if (['kick', 'ban'].includes(action) && (typeof args.reason !== 'string' || !args.reason.trim() || Buffer.byteLength(args.reason) > 256 || /[\x00-\x1f\x7f]/.test(args.reason))) throw new Error('Invalid reason');
  return { action, actor, ...args };
}

export function bridgeRequest(config, request) {
  return new Promise((resolve, reject) => {
    const socket = createConnection({ host: '127.0.0.1', port: config.bridgePort });
    let response = '';
    socket.setTimeout(3000, () => socket.destroy(new Error('Bridge timeout; check server status before repeating moderation')));
    socket.on('error', reject);
    socket.on('connect', () => socket.write(`${JSON.stringify({ ...request, token: config.bridgeToken })}\n`));
    socket.on('data', data => {
      response += data.toString('utf8');
      if (Buffer.byteLength(response) > 262144) { socket.destroy(new Error('Oversized bridge response')); return; }
      if (!response.includes('\n')) return;
      try {
        const reply = JSON.parse(response.slice(0, response.indexOf('\n')));
        if (reply.ok !== true) throw new Error(reply.error ?? 'Bridge refused');
        resolve(reply.result);
      } catch (error) { reject(error); }
      socket.destroy();
    });
    socket.on('end', () => { if (!response.includes('\n')) reject(new Error('Bridge closed without response')); });
  });
}

export class DiscordRest {
  constructor(token, { fetcher = fetch, sleep = ms => new Promise(resolve => setTimeout(resolve, ms)), now = Date.now, endpoint = 'https://discord.com/api/v10' } = {}) {
    this.token = token; this.fetcher = fetcher; this.sleep = sleep; this.now = now; this.next = 0;
    this.endpoint = endpoint;
    this.pending = 0; this.tail = Promise.resolve();
  }
  request(method, route, body) {
    if (this.pending >= 64) return Promise.reject(new Error('Discord queue full'));
    this.pending++;
    const job = this.tail.then(() => this.send(method, route, body));
    this.tail = job.catch(() => {});
    return job.finally(() => this.pending--);
  }
  async send(method, route, body) {
    for (let attempt = 0; attempt < 4; attempt++) {
      if (this.next > this.now()) await this.sleep(this.next - this.now());
      const headers = { 'Content-Type': 'application/json' };
      if (this.token !== null) headers.Authorization = `Bot ${this.token}`;
      const response = await this.fetcher(`${this.endpoint}${route}`, { method, headers, body: JSON.stringify(body), signal: AbortSignal.timeout(10000), redirect: 'error' });
      if (response.status === 429) {
        const data = await response.json();
        const delay = Number(data.retry_after ?? response.headers.get('retry-after'));
        if (!Number.isFinite(delay) || delay < 0 || delay > 3600) throw new Error('Invalid Discord retry interval');
        this.next = this.now() + Math.ceil(delay * 1000);
        continue;
      }
      if (response.headers.get('x-ratelimit-remaining') === '0') {
        const delay = Number(response.headers.get('x-ratelimit-reset-after'));
        if (Number.isFinite(delay) && delay > 0) this.next = this.now() + Math.ceil(delay * 1000);
      }
      if (!response.ok){await response.body?.cancel();throw new Error(`Discord HTTP ${response.status}`);}
      await response.body?.cancel();
      return;
    }
    throw new Error('Discord retry budget exhausted');
  }
}

export class WebhookRest {
  constructor(webhookUrl, options = {}) {
    let url;
    try { url = new URL(webhookUrl); } catch { throw new Error('Invalid private webhook configuration'); }
    if (url.protocol !== 'https:' || url.hostname !== 'discord.com' || url.port || url.username || url.password || url.search || url.hash || !/^\/api\/webhooks\/\d{1,20}\/[A-Za-z0-9._-]{20,256}$/.test(url.pathname)) throw new Error('Invalid private webhook configuration');
    url.searchParams.set('wait', 'true');
    this.rest = new DiscordRest(null, { ...options, endpoint: url.href });
  }
  request(_method, _route, body) {
    return this.rest.request('POST', '', { ...body, allowed_mentions: { parse: [] } }).catch(() => { throw new Error('Webhook delivery failed'); });
  }
}

export function formatResult(result) {
  if (Array.isArray(result.players)) return `Connected: ${result.players.length}/${result.capacity}\n${result.players.map(player => `${player.id}: ${player.name}`).join('\n')}`.slice(0, 1900);
  return String(result.message ?? 'Completed').slice(0, 1900);
}
