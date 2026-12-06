import { createServer } from 'node:http';
import { pathToFileURL } from 'node:url';
import { readFile } from 'node:fs/promises';
import { authorize, bridgeRequest, commands, DiscordRest, WebhookRest, formatResult, verifyInteraction } from './core.mjs';

export function configFromEnv(env) {
  const required = name => { const value = env[name]; if (!value) throw new Error(`Missing ${name}`); return value; };
  const snowflake = name => { const value = required(name); if (!/^\d{1,20}$/.test(value)) throw new Error(`Invalid ${name}`); return value; };
  const list = name => (env[name] ?? '').split(',').map(s => s.trim()).filter(Boolean).map(s => { if (!/^\d{1,20}$/.test(s)) throw new Error(`Invalid ${name}`); return s; });
  const port = name => { const value = Number(required(name)); if (!Number.isInteger(value) || value < 1 || value > 65535) throw new Error(`Invalid ${name}`); return value; };
  const config = { applicationId: snowflake('DISCORD_APPLICATION_ID'), guildId: snowflake('DISCORD_GUILD_ID'), channelId: snowflake('DISCORD_ALERT_CHANNEL_ID'), users: list('DISCORD_ADMIN_USERS'), roles: list('DISCORD_ADMIN_ROLES'), publicKey: required('DISCORD_PUBLIC_KEY'), botToken: required('DISCORD_BOT_TOKEN'), bridgeToken: required('DARNER_ADMIN_TOKEN'), bridgePort: port('DARNER_ADMIN_PORT'), port: port('DISCORD_HTTP_PORT') };
  if (!config.users.length && !config.roles.length) throw new Error('Configure at least one Discord administrator user or role');
  if (!/^[a-f0-9]{64}$/i.test(config.publicKey) || config.bridgeToken.length < 32 || config.bridgeToken.length > 256) throw new Error('Invalid public key or bridge token');
  return config;
}

export function createInteractionServer(config, { bridge = request => bridgeRequest(config, request), rest = new DiscordRest(config.botToken), now = Date.now, report = message => console.error(message) } = {}) {
  const seen = new Map();
  const cooldown = new Map();
  let active = 0;
  const server = createServer(async (req, res) => {
    const reply = (status, data) => { res.writeHead(status, { 'Content-Type': 'application/json' }); res.end(JSON.stringify(data)); };
    if (req.method !== 'POST' || req.url !== '/interactions') { reply(404, {}); return; }
    if (active >= 16) { reply(503, {}); return; }
    active++;
    try {
      const chunks = []; let size = 0;
      for await (const chunk of req) { size += chunk.length; if (size > 65536) { reply(413, {}); return; } chunks.push(chunk); }
      const raw = Buffer.concat(chunks);
      if (!verifyInteraction(config.publicKey, req.headers['x-signature-ed25519'], req.headers['x-signature-timestamp'], raw, now())) { reply(401, {}); return; }
      let interaction;
      try { interaction = JSON.parse(raw); } catch { reply(400, {}); return; }
      if (interaction.type === 1) { reply(200, { type: 1 }); return; }
      let command;
      try { command = authorize(interaction, config); } catch { reply(200, { type: 4, data: { content: 'Command denied or invalid.', flags: 64 } }); return; }
      if (!/^\d{1,20}$/.test(interaction.id ?? '') || typeof interaction.token !== 'string' || !/^[\w.-]{1,512}$/.test(interaction.token)) { reply(400, {}); return; }
      for (const [id, at] of seen) if (now() - at > 600000) seen.delete(id);
      for (const [id, at] of cooldown) if (now() - at > 10000) cooldown.delete(id);
      if (seen.has(interaction.id)) { reply(200, { type: 5, data: { flags: 64 } }); return; }
      if (seen.size >= 4096 || cooldown.has(command.actor)) { reply(200, { type: 4, data: { content: 'Rate limited; retry later.', flags: 64 } }); return; }
      seen.set(interaction.id, now()); cooldown.set(command.actor, now());
      reply(200, { type: 5, data: { flags: 64 } });
      let content;
      try { content = formatResult(await bridge(command)); } catch (error) { content = `Server request failed: ${error.message}`.slice(0, 1900); }
      try { await rest.request('PATCH', `/webhooks/${config.applicationId}/${interaction.token}/messages/@original`, { content, allowed_mentions: { parse: [] } }); }
      catch { report('Discord command reply failed; inspect server audit before repeating moderation.'); }
    } catch { if (!res.headersSent) reply(400, {}); }
    finally { active--; }
  });
  server.requestTimeout = 5000;
  server.headersTimeout = 5000;
  server.timeout = 5000;
  server.maxConnections = 32;
  return server;
}

export async function pollEvents(config, rest, signal, report = message => console.error(message)) {
  let cursor = '0'; let instance; let delay = 1000;
  while (!signal.aborted) {
    try {
      const batch = await bridgeRequest(config, { action: 'events', after: cursor, instance });
      if (batch.gap) report('Server audit history gap or restart; consult server logs.');
      if (instance !== undefined && instance !== batch.instance) cursor = '0';
      instance = batch.instance;
      if (batch.events.length) {
        // Advance only after each complete chunk, so large batches are never silently truncated.
        let content = ''; let last = cursor;
        for (const event of batch.events) {
          const line = `[${event.sequence}] ${event.category} player=${event.player} ${event.detail}\n`;
          if (content.length + line.length > 1900) {
            await rest.request('POST', `/channels/${config.channelId}/messages`, { content, allowed_mentions: { parse: [] } });
            cursor = last; content = '';
          }
          content += line; last = event.sequence;
        }
        if (content) { await rest.request('POST', `/channels/${config.channelId}/messages`, { content, allowed_mentions: { parse: [] } }); cursor = last; }
      }
      cursor = batch.cursor; delay = 1000;
    } catch { report('Admin event delivery unavailable; reconnecting with bounded backoff.'); delay = Math.min(delay * 2, 30000); }
    await new Promise(resolve => { const done = () => { clearTimeout(timer); signal.removeEventListener('abort', done); resolve(); }; const timer = setTimeout(done, delay); signal.addEventListener('abort', done, { once: true }); if (signal.aborted) done(); });
  }
}

async function main() {
  if (process.env.LEONIDA_DISCORD_PRIVATE_CONFIG) {
    if (process.argv.includes('--register')) throw new Error('Webhook mode has no administrator commands');
    const privateConfig = JSON.parse(await readFile(process.env.LEONIDA_DISCORD_PRIVATE_CONFIG, 'utf8'));
    const rest = new WebhookRest(privateConfig.webhookUrl);
    const port = Number(process.env.DARNER_ADMIN_PORT);
    const token = process.env.DARNER_ADMIN_TOKEN ?? '';
    if (!Number.isInteger(port) || port < 1 || port > 65535 || token.length < 32 || token.length > 256) throw new Error('Invalid private bridge configuration');
    const stop = new AbortController();
    for (const name of ['SIGINT', 'SIGTERM']) process.once(name, () => stop.abort());
    await pollEvents({ bridgePort: port, bridgeToken: token }, rest, stop.signal);
    return;
  }
  const config = configFromEnv(process.env);
  const rest = new DiscordRest(config.botToken);
  if (process.argv.includes('--register')) {
    await rest.request('PUT', `/applications/${config.applicationId}/guilds/${config.guildId}/commands`, commands);
    console.log('Guild commands registered.'); return;
  }
  const server = createInteractionServer(config, { rest });
  const stop = new AbortController();
  for (const name of ['SIGINT', 'SIGTERM']) process.once(name, () => { stop.abort(); server.close(); });
  server.listen(config.port, '127.0.0.1', () => console.log('Discord interaction listener ready on loopback.'));
  await pollEvents(config, rest, stop.signal);
}
if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) main().catch(() => { console.error('Discord admin startup failed; verify private configuration and service logs.'); process.exitCode = 1; });
