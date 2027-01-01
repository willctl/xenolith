// A client of another computer's library, and the server it uses: `xenolith install --client`, its
// Windows apps from WSL, and `xenolith install --server`. End to end against a real HTTPS service, with
// stand-ins for the apps' commands. Linux only: it trusts a test certificate through curl's own setting.

import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import { once } from 'node:events';
import fs from 'node:fs';
import https from 'node:https';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import { createInterface } from 'node:readline';
import { after, before, describe, test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { buildIcons } from '../scripts/build-icons.mjs';
import { enrollTest, rustBin, startService, testOwner } from './impl.mjs';

const repo = fileURLToPath(new URL('..', import.meta.url));
const skip = process.platform !== 'linux' && 'needs Linux curl and shell stand-ins';
const clean = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(XENOLITH_|XDG_|CODEX_HOME|CLAUDE_CONFIG_DIR|GROK_HOME|WSL)/.test(k)));
const json = (file) => JSON.parse(fs.readFileSync(file, 'utf8'));
const temp = (name) => fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), `xenolith-${name}-`)));
const homeEnv = (home) => ({ ...clean, HOME: home, XDG_CONFIG_HOME: path.join(home, '.config'), XDG_DATA_HOME: path.join(home, '.local/share'), XDG_STATE_HOME: path.join(home, '.local/state'), XDG_CACHE_HOME: path.join(home, '.cache') });
const freePort = () => new Promise((resolve) => {
  const probe = http.createServer();
  probe.listen(0, '127.0.0.1', () => { const { port } = probe.address(); probe.close(() => resolve(port)); });
});

describe('a client of a hosted library', { skip, timeout: 120_000 }, () => {
  const dir = skip ? '' : temp('client');
  const sb = path.join(dir, 'home');
  const win = path.join(sb, 'windows');
  const log = path.join(dir, 'calls');
  const program = path.join(sb, '.local/share/xenolith/runtime/xenolith');
  const settings = path.join(sb, '.config/xenolith');
  const desktop = path.join(win, 'AppData/Local/Claude-Data/claude_test/claude_desktop_config.json');
  const grok = path.join(win, '.grok/config.toml');
  let server, origin, env, code;

  // An app's command: it keeps the plugin it is given in its own cache, as the real ones do.
  const app = (file, root, native) => {
    const cache = path.join(root, '.claude/plugins/cache/x');
    const list = path.join(root, '.claude/plugins/installed_plugins.json');
    const market = path.join(root, native ? 'AppData/Local/Xenolith/marketplace' : '.local/share/xenolith/marketplace');
    const shown = native ? 'C:\\\\Users\\\\test\\\\.claude\\\\plugins\\\\cache\\\\x' : cache;
    const version = json(path.join(repo, 'plugin/.codex-plugin/plugin.json')).version;
    const codex = path.join(root, '.codex/plugins/cache/xenolith-local/xenolith', version);
    fs.mkdirSync(path.dirname(file), { recursive: true });
    fs.writeFileSync(file, `#!/bin/sh
printf '%s\\n' "$(basename "$0") $PWD $*" >> '${log}'
case "$(basename "$0") $2" in
  claude*" install") mkdir -p '${cache}'; rm -rf '${cache}'; cp -R '${market}/plugins/xenolith' '${cache}'; printf '%s' '{"plugins":{"xenolith@xenolith-local":[{"installPath":"${shown}"}]}}' > '${list}' ;;
  claude*" uninstall") rm -rf '${cache}' '${list}' ;;
  claude*" list") if [ -f '${list}' ]; then printf '%s' '[{"id":"xenolith@xenolith-local","installPath":"${shown}"}]'; else echo '[]'; fi ;;
  codex*" add") mkdir -p '${codex}'; rm -rf '${codex}'; cp -R '${market}/plugins/xenolith' '${codex}' ;;
esac
exit 0
`, { mode: 0o755 });
  };
  const install = (args = [], input = '') => spawnSync(rustBin(), ['install', '--sandbox', sb, ...args], { env, input, encoding: 'utf8', timeout: 60_000 });
  const run = (args, input = '') => spawnSync(program, args, { env, input, encoding: 'utf8', timeout: 20_000 });
  const doctor = () => { const r = run(['doctor', '--json', '--sandbox', sb]); return { status: r.status, ...JSON.parse(r.stdout) }; };
  const exchange = (...rows) => {
    const r = run(['serve'], rows.map((m, id) => JSON.stringify({ jsonrpc: '2.0', id: id + 1, ...m })).join('\n') + '\n');
    return r.stdout.trim().split('\n').map((l) => JSON.parse(l)).sort((a, b) => a.id - b.id);
  };
  const hello = (name) => ({ method: 'initialize', params: { clientInfo: { name }, protocolVersion: '2025-06-18', capabilities: {} } });
  const ask = (name, ...messages) => exchange(hello(name), ...messages);
  const tool = (name, args, _meta) => ({ method: 'tools/call', params: { name, arguments: args, ...(_meta ? { _meta } : {}) } });

  before(async () => {
    for (const d of [sb, path.join(sb, '.claude'), path.join(sb, '.codex'), path.join(win, '.claude'), path.join(win, '.codex'), path.dirname(desktop)]) fs.mkdirSync(d, { recursive: true });
    fs.writeFileSync(desktop, '{"mcpServers":{"other":{"command":"x"}}}');
    fs.mkdirSync(path.join(sb, '.cursor/plugins'), { recursive: true });
    fs.mkdirSync(path.join(win, '.grok'));
    fs.writeFileSync(grok, '[ui]\n');
    for (const name of ['claude', 'codex']) {
      app(path.join(sb, 'bin', name), sb, false);
      app(path.join(win, 'bin', `${name}.exe`), win, true);
    }
    const [cert, key] = ['chain.pem', 'key.pem'].map((f) => path.join(dir, f));
    assert.equal(spawnSync('openssl', ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-days', '1', '-subj', '/CN=localhost', '-addext', 'subjectAltName=IP:127.0.0.1', '-keyout', key, '-out', cert]).status, 0);
    const listen = `127.0.0.1:${await freePort()}`;
    origin = `https://${listen}`;
    const hosted = { ...clean, XENOLITH_HOME: path.join(dir, 'server'), XENOLITH_DIR: path.join(dir, 'library') };
    if (process.env.XENOLITH_UI_DIR) hosted.XENOLITH_UI_DIR = process.env.XENOLITH_UI_DIR;
    enrollTest(hosted);
    fs.writeFileSync(path.join(hosted.XENOLITH_HOME, 'config.json'), JSON.stringify({ writeMode: 'curated', https: { host: '127.0.0.1', listen, cert, key } }));
    server = await startService(hosted);
    const ca = fs.readFileSync(cert);
    const api = (p, body, headers = {}) => new Promise((resolve, reject) => {
      const q = https.request(origin + p, { ca, agent: false, method: 'POST', headers: { 'X-Xenolith': 'ui', Origin: origin, 'Content-Type': 'application/json', ...headers } }, (res) => {
        let text = '';
        res.on('data', (c) => (text += c));
        res.on('end', () => resolve(JSON.parse(text)));
      });
      q.on('error', reject);
      q.end(JSON.stringify(body));
    });
    const pair = spawnSync(rustBin(), ['pair'], { env: hosted, encoding: 'utf8' });
    const { session } = await api('/api/connect', { code: pair.stdout.trim() });
    code = async (access) => (await api('/api/pair-client', { access }, { 'X-Xenolith-Session': session })).code + '\n';
    env = { ...homeEnv(sb), NO_PROXY: '127.0.0.1', CURL_CA_BUNDLE: cert };
  });
  after(async () => { await server?.stop(); fs.rmSync(dir, { recursive: true, force: true, maxRetries: 5 }); });

  test('a wrong code changes nothing', () => {
    const r = install(['--client', origin], `xl_app_${'0'.repeat(32)}\n`);
    assert.equal(r.status, 1);
    assert.match(r.stderr, /could not be paired/);
    assert.ok(!fs.existsSync(program) && !fs.existsSync(settings) && !fs.existsSync(log));
    assert.match(install(['--client', 'http://memory.example']).stderr, /needs the server's address/);
    assert.equal(install(['--client', origin, '--server']).status, 2);
  });

  test('one code connects Claude Code and Codex here and on Windows', async () => {
    const r = install(['--client', `${origin}/ui/`, '--windows-apps'], await code('projects'));
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /answers: Xenolith \d+\.\d+\.\d+, access until \d{4}-/);
    assert.equal(fs.statSync(path.join(settings, 'remote.json')).mode & 0o777, 0o600);
    for (const none of ['config.json', '../systemd']) assert.ok(!fs.existsSync(path.join(settings, none)), none);
    assert.ok(!fs.existsSync(path.join(sb, 'Xenolith')) && !fs.existsSync(path.join(path.dirname(program), 'xenolith-service')), 'no library and no service');
    const here = path.join(sb, '.claude/plugins/cache/x'), there = path.join(win, '.claude/plugins/cache/x');
    assert.deepEqual(json(path.join(here, '.mcp.json')).mcpServers.xenolith, { command: program, args: ['serve'] });
    assert.deepEqual(json(path.join(there, '.mcp.json')).mcpServers.xenolith, { command: 'wsl.exe', args: ['-d', 'Test', '--exec', program, 'serve'] });
    for (const d of [here, there]) assert.equal(json(path.join(d, 'hooks/hooks.json')).hooks.PreToolUse[0].hooks[0].type, 'mcp_tool');
    const codexHook = json(path.join(win, 'AppData/Local/Xenolith/marketplace/plugins/xenolith/.codex-plugin/plugin.json')).hooks.hooks.SessionStart[0].hooks[0].command;
    assert.equal(codexHook, `wsl.exe -d Test --exec ${program} hook`);
    const calls = fs.readFileSync(log, 'utf8');
    assert.ok(calls.includes(`claude.exe ${win} plugin marketplace add C:\\Users\\test\\AppData\\Local\\Xenolith\\marketplace`), calls);
    assert.ok(calls.includes(`codex.exe ${win} plugin add xenolith@xenolith-local`));
    // Claude desktop can't show who is calling, so this pairing isn't for it.
    assert.match(r.stdout, /manual\s+Claude desktop: needs a pairing of its own/);
    assert.deepEqual(Object.keys(json(desktop).mcpServers), ['other']);
    for (const name of ['Grok Build', 'Grok Build command line']) assert.match(r.stdout, new RegExp(`manual\\s+${name}: needs a pairing of its own`));
    assert.match(doctor().apps.find((a) => a.name === 'Grok Build').problem, /^not connected\. It needs a pairing of its own/);
    assert.ok(!fs.existsSync(path.join(sb, '.cursor/plugins/local')) && !fs.existsSync(path.join(win, '.grok/plugins')));
    assert.equal(fs.readFileSync(grok, 'utf8'), '[ui]\n');
  });

  test('every app starts the same command and gets its own access', async () => {
    const event = { hook_event_name: 'PreToolUse', session_id: 's', agent_id: '', agent_type: '', tool_use_id: 'c1', tool_name: 'mcp__plugin_xenolith_xenolith__context_search' };
    const claude = ask('claude-code', tool('xenolith_pre_tool_use', event), tool('context_search', { query: 'x' }, { 'claudecode/toolUseId': 'c1' }), tool('context_search', { query: 'x' }, { 'claudecode/toolUseId': 'c2' }));
    assert.deepEqual(claude.slice(2).map((m) => Boolean(m.result.isError)), [false, true], 'only the call its hook announced');
    // The plugin's command hook, for a Claude Code without MCP hooks.
    assert.equal(run(['hook', 'role'], JSON.stringify({ ...event, agent_id: undefined, agent_type: undefined, tool_use_id: 'c3' })).status, 0);
    assert.ok(!ask('claude-code', tool('context_search', { query: 'x' }, { 'claudecode/toolUseId': 'c3' }))[1].result.isError);
    const user = { 'x-codex-turn-metadata': { thread_source: 'user', thread_id: 't', session_id: 't' } };
    assert.ok(!ask('codex-mcp-client', tool('context_search', { query: 'x' }, user))[1].result.isError);
    assert.ok(ask('claude-ai', tool('context_search', { query: 'x' }))[1].result.isError, 'refused without its own pairing');
    const broker = run(['remote', 'connect', origin, '--app'], await code('projects'));
    assert.equal(broker.status, 1);
    assert.match(broker.stderr, /token revoke tok_|token revoke \w+/);
    assert.equal(run(['remote', 'connect', origin, '--app'], await code('append')).status, 0);
    assert.ok(!ask('claude-ai', tool('context_search', { query: 'x' }))[1].result.isError);
    // Newer Claude versions probe before identifying themselves. The desktop grant
    // must not take the hook or let an unannounced call through.
    const save = tool('context_log', { app: 'claude-code', title: 'Routing check', body: 'The fixture is ready.' }, { 'claudecode/toolUseId': 'c4' });
    const announce = tool('xenolith_pre_tool_use', { ...event, tool_use_id: 'c4', tool_name: 'mcp__plugin_xenolith_xenolith__context_log' });
    const [probe, , hook, allowed, blocked] = exchange({ method: 'server/discover' }, hello('claude-code'), announce, save, save);
    assert.equal(probe.error.code, -32601);
    assert.equal(hook.result.content[0].text, '{}');
    assert.match(allowed.result.content[0].text, /^Saved note /);
    assert.equal(blocked.result.isError, true);
    const r = run(['install', '--sandbox', sb]);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.doesNotMatch(r.stdout, /no Claude desktop config folder/, 'Claude desktop is on the Windows side alone');
    const entry = { command: 'wsl.exe', args: ['-d', 'Test', '--exec', program, 'serve'] };
    assert.deepEqual(json(desktop).mcpServers.xenolith, entry);
    // Grok Build's copies have no access check for Claude Code's calls, and start the same client.
    assert.deepEqual(json(path.join(win, '.grok/plugins/xenolith/.mcp.json')).mcpServers.xenolith, entry);
    const own = path.join(sb, '.cursor/plugins/local/xenolith');
    assert.deepEqual(json(path.join(own, '.mcp.json')).mcpServers.xenolith, { command: program, args: ['serve'] });
    assert.deepEqual(Object.keys(json(path.join(own, 'hooks/hooks.json')).hooks).sort(), ['SessionStart', 'Stop']);
    // Windows' own path to wsl.exe is the same client: nothing to do while Claude desktop runs.
    const saved = fs.readFileSync(desktop, 'utf8');
    fs.writeFileSync(desktop, JSON.stringify({ mcpServers: { other: { command: 'x' }, xenolith: { ...entry, command: 'C:\\Windows\\System32\\wsl.exe' } } }));
    fs.writeFileSync(path.join(sb, 'claude-desktop-running'), '');
    assert.match(run(['install', '--sandbox', sb]).stdout, /ok\s+Windows: Claude desktop MCP: already registered/);
    fs.rmSync(path.join(sb, 'claude-desktop-running'));
    fs.writeFileSync(desktop, saved);
  });

  test('open plugin connections follow client replacements without replaying a save', { timeout: 25_000 }, async () => {
    const logs = path.join(dir, 'server/logs');
    const saves = () => fs.readdirSync(logs).filter((name) => /^requests-.*\.jsonl$/.test(name))
      .flatMap((name) => fs.readFileSync(path.join(logs, name), 'utf8').split('\n').filter(Boolean))
      .map((line) => JSON.parse(line)).filter((entry) => entry.tool === 'context_log');
    const before = saves().length;
    // The installer replaces the executable by rename. Check the actual running
    // image, even though both files come from the same build.
    const update = (broken = false) => {
      const fresh = program + '.next';
      if (broken) fs.writeFileSync(fresh, '#!/bin/sh\nexec sleep 60\n', { mode: 0o755 });
      else fs.copyFileSync(rustBin(), fresh);
      fs.renameSync(fresh, program);
    };
    const session = async (name, check) => {
      const app = spawn(program, ['serve'], { cwd: sb, env });
      const closed = once(app, 'close');
      const replies = createInterface({ input: app.stdout })[Symbol.asyncIterator]();
      let id = 0;
      const call = async (request) => {
        app.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: ++id, ...request }) + '\n');
        const { value } = await replies.next();
        assert.ok(value, 'client closed the original pipe');
        const response = JSON.parse(value);
        assert.equal(response.id, id, 'one reply per call, no second handshake');
        assert.ok(response.result, JSON.stringify(response.error));
        return response.result;
      };
      const children = () => fs.readFileSync('/proc/' + app.pid + '/task/' + app.pid + '/children', 'utf8').trim().split(/\s+/).filter(Boolean);
      const active = () => {
        const ids = children();
        assert.equal(ids.length, 1);
        assert.equal(fs.statSync('/proc/' + ids[0] + '/exe').ino, fs.statSync(program).ino);
        return ids[0];
      };
      try {
        await call(hello(name));
        app.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
        await call({ method: 'ping' });
        assert.deepEqual(children(), []);
        await check(call, active, children);
      } finally {
        app.stdin.end();
        const [status] = await closed;
        assert.equal(status, 0);
      }
    };
    await session('claude-code', async (call, active, children) => {
      const event = { hook_event_name: 'PreToolUse', session_id: 's', agent_id: '', agent_type: '', tool_use_id: 'save', tool_name: 'mcp__plugin_xenolith_xenolith__context_log' };
      const save = tool('context_log', { app: 'claude-code', title: 'First build', body: 'The build passed.' }, { 'claudecode/toolUseId': 'save' });
      await call(tool('xenolith_pre_tool_use', event));
      update();
      assert.match((await call(save)).content[0].text, /^Saved note /);
      assert.deepEqual(children(), [], 'finish the hook and its call on the old version');
      assert.equal((await call(save)).isError, true, 'the grant was consumed');
      const first = active();
      await call(tool('xenolith_pre_tool_use', { ...event, agent_id: 'worker' }));
      update();
      assert.equal((await call(save)).isError, true, 'worker still cannot write');
      await call({ method: 'ping' });
      assert.notEqual(active(), first, 'replace the child instead of nesting bridges');
    });
    assert.equal(spawnSync('git', ['init', '--quiet', sb], { env }).status, 0);
    await session('codex-mcp-client', async (call, active, children) => {
      const parent = { thread_source: 'user', thread_id: 't', session_id: 't' };
      const write = (meta) => tool('context_log', { app: 'codex', space: 'project:current', title: 'Second build', body: 'The second build passed.' }, { 'x-codex-turn-metadata': meta });
      update(true);
      await call({ method: 'ping' });
      assert.deepEqual(children(), [], 'a stalled replacement leaves the connection usable');
      update();
      const saved = await call(write(parent));
      const [, id] = saved.content[0].text.match(/^Saved note ([\w-]+)/);
      active();
      update();
      const read = await call(tool('context_read', { space: 'project:current', target: 'note:' + id }, { 'x-codex-turn-metadata': parent }));
      assert.match(read.content[0].text, /The second build passed/);
      active();
      assert.equal((await call(write({ ...parent, thread_source: 'subagent', thread_id: 'w', parent_thread_id: 't' }))).isError, true);
      assert.equal((await call(write(undefined))).isError, true);
    });
    await session('claude-ai', async (call, active, children) => {
      const profile = path.join(settings, 'remote-app.json');
      const previous = fs.readFileSync(profile);
      try {
        assert.equal(run(['remote', 'connect', origin, '--app'], await code('append')).status, 0);
        assert.ok(json(profile).token !== JSON.parse(previous).token);
        update();
        await call({ method: 'ping' });
        assert.deepEqual(children(), [], 'the session cannot switch pairings');
      } finally {
        fs.writeFileSync(profile, previous);
      }
      update();
      assert.ok(!(await call(tool('context_search', { query: 'build' }))).isError);
      active();
    });
    assert.deepEqual(saves().slice(before).map((entry) => entry.app), ['claude-code', 'codex']);
  });

  test('doctor checks the server and every app, and a grant about to end is said', () => {
    let d = doctor();
    assert.equal(d.mode, 'client');
    assert.equal(d.server, `${origin}/mcp`);
    const problems = Object.fromEntries(d.apps.map((a) => [a.name, a.problem]));
    const review = 'Review and approve both Xenolith hooks with /hooks in Codex.';
    assert.deepEqual(problems, { 'Claude Code': null, 'Codex and ChatGPT': review, 'Grok Build': null, 'Windows: Claude Code': null, 'Windows: Codex and ChatGPT': review, 'Windows: Claude desktop': null, 'Windows: Grok Build command line': null });
    for (const root of [sb, win]) fs.appendFileSync(path.join(root, '.codex/config.toml'), ['session_start', 'stop'].map((e) => `\n[hooks.state."xenolith@xenolith-local:plugin.json#hooks[0]:${e}:0:0"]\ntrusted_hash = "sha256:synthetic"\n`).join(''));
    d = doctor();
    assert.deepEqual([d.ok, d.status], [true, 0], JSON.stringify(d));
    const hook = () => JSON.parse(run(['hook'], '{}').stdout).hookSpecificOutput.additionalContext;
    assert.doesNotMatch(hook(), /access to Xenolith/);
    const file = path.join(settings, 'remote.json');
    const saved = fs.readFileSync(file, 'utf8');
    fs.writeFileSync(file, JSON.stringify({ ...JSON.parse(saved), expiresAt: Date.now() + 2.5 * 86400000 }));
    assert.match(hook(), /ends in 3 day\(s\)\. `xenolith install --client https:\S+ --pair` renews it/);
    fs.writeFileSync(file, saved);
  });

  test('a client never makes a library of its own', () => {
    for (const args of [['spaces'], ['serve', '--init'], ['status'], ['pair']]) {
      const r = run(args);
      assert.equal(r.status, 2, args.join(' '));
      assert.match(r.stderr, /this computer is a client of https:/);
    }
    assert.ok(!fs.existsSync(path.join(sb, 'Xenolith')) && !fs.existsSync(path.join(sb, '.local/share/xenolith/context')));
    const conflict = install(['--server']);
    assert.equal(conflict.status, 1);
    assert.match(conflict.stderr, /is a client of another Xenolith/);
  });

  test('leaving out the Windows apps, and uninstalling, take back what was added', () => {
    let r = install(['--no-windows-apps']);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.deepEqual(json(desktop), { mcpServers: { other: { command: 'x' } } });
    assert.ok(!fs.existsSync(path.join(win, 'AppData/Local/Xenolith/marketplace')));
    assert.ok(!fs.existsSync(path.join(win, '.grok/plugins/xenolith')));
    assert.equal(fs.readFileSync(grok, 'utf8'), '[ui]\n');
    assert.ok(fs.existsSync(path.join(sb, '.local/share/xenolith/marketplace')));
    r = run(['uninstall', '--sandbox', sb]);
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.ok(!fs.existsSync(path.join(sb, '.local/share/xenolith/marketplace')) && !fs.existsSync(path.join(sb, '.cursor/plugins/local/xenolith')));
    assert.equal(json(path.join(sb, '.local/state/xenolith/install-state.json')).mode, null);
  });
});

test('a server under its own unit: updated in place, and put back when the new version is not healthy', { skip, timeout: 170_000 }, async () => {
  if (!fs.existsSync(path.join(repo, 'dist/icons/xenolith-healthy.ico'))) buildIcons({ outDir: path.join(repo, 'dist/icons'), preview: false });
  const sb = temp('server');
  const env = { ...homeEnv(sb), PATH: `${sb}/bin:/usr/bin:/bin` };
  const runtime = path.join(sb, '.local/share/xenolith/runtime');
  const units = path.join(sb, '.config/systemd/user');
  const config = path.join(sb, '.config/xenolith/config.json');
  const payload = (name, change) => {
    const to = path.join(sb, name);
    fs.mkdirSync(to);
    for (const f of ['xenolith', 'xenolith-service', 'xenolith-tray']) fs.copyFileSync(path.join(path.dirname(rustBin()), f), path.join(to, f));
    fs.cpSync(path.join(repo, 'dist/runtime/ui'), path.join(to, 'ui'), { recursive: true });
    fs.cpSync(path.join(repo, 'dist/icons'), path.join(to, 'icons'), { recursive: true });
    change?.(path.join(to, 'xenolith-service'), to);
    return to;
  };
  const install = (from, ...args) => spawnSync(path.join(from, 'xenolith'), ['install', ...args], { env, encoding: 'utf8', timeout: 100_000 });
  let unit;
  try {
    // systemctl --user, as far as the installer uses it: it runs the curator from the owner's own unit.
    fs.mkdirSync(path.join(sb, 'bin'));
    fs.writeFileSync(path.join(sb, 'bin/systemctl'), `#!/bin/sh
echo "$*" >> '${sb}/systemctl'
[ "$2" = restart ] || exit 0
[ -f '${sb}/curator.pid' ] && kill "$(cat '${sb}/curator.pid')" 2>/dev/null
setsid '${runtime}/xenolith-service' curator >/dev/null 2>&1 </dev/null &
echo $! > '${sb}/curator.pid'
`, { mode: 0o755 });
    const port = await freePort();
    const first = payload('first');
    let r = install(first, '--server', '--sandbox', sb, '--port', String(port), '--wiki-dir', path.join(sb, 'library'));
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.ok(!fs.existsSync(path.join(sb, '.local/share/xenolith/tray')) && !fs.existsSync(path.join(sb, '.local/share/xenolith/marketplace')), 'no tray and no app plugins');
    // The owner's own units: a loop here stands for systemd's Restart=always.
    fs.mkdirSync(units, { recursive: true });
    fs.writeFileSync(path.join(units, 'xenolith-curator.service'), '# mine\n');
    unit = spawn('/bin/sh', ['-c', `while :; do '${runtime}/xenolith-service' serve --http --port ${port} --exit-on-upgrade; sleep 0.2; done`], { env, stdio: 'ignore', detached: true });
    const build = () => new Promise((resolve) => {
      let headers = {};
      try { headers = testOwner({ XENOLITH_HOME: path.join(sb, '.local/state/xenolith') }); } catch {} // not started yet
      http.get({ host: '127.0.0.1', port, path: '/health', agent: false, headers }, (res) => {
        let text = '';
        res.on('data', (c) => (text += c));
        res.on('end', () => resolve(JSON.parse(text).build));
      }).on('error', () => resolve(null));
    });
    for (let i = 0; i < 50 && !(await build()); i++) await new Promise((ok) => setTimeout(ok, 100));
    const old = await build();
    assert.ok(old);

    r = install(first);
    assert.equal(r.status, 1, 'it would start a second server');
    assert.match(r.stderr, /Nothing was changed[^]*--keep-service/);

    // Another build of the same version: a byte after the program's end changes only its hash.
    const next = payload('next', (service) => fs.appendFileSync(service, '\n'));
    r = install(next, '--server', '--keep-service');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const updated = await build();
    assert.notEqual(updated, old);
    assert.deepEqual(fs.readdirSync(units), ['xenolith-curator.service'], 'no unit was added');
    assert.equal(fs.readFileSync(path.join(units, 'xenolith-curator.service'), 'utf8'), '# mine\n');

    const before = fs.readFileSync(config, 'utf8');
    // Stopped halfway, after the programs were replaced.
    r = install(first, '--wiki-dir', '/proc/nowhere');
    assert.equal(r.status, 1, r.stdout);
    assert.match(r.stderr, /cannot set up the wiki/);
    assert.match(r.stdout, /The previous version is back and healthy/);
    assert.equal(await build(), updated);
    assert.equal(fs.readFileSync(config, 'utf8'), before);
    const broken = payload('broken', (service, to) => { fs.writeFileSync(service, '#!/bin/sh\nexit 1\n'); fs.writeFileSync(path.join(to, 'ui/index.html'), 'broken'); });
    r = install(broken); // It remembers what it is, as `xenolith update` needs.
    assert.equal(r.status, 1, r.stdout);
    assert.match(r.stderr, /not healthy[^]*The previous version is back and healthy/);
    assert.equal(await build(), updated);
    assert.equal(fs.readFileSync(config, 'utf8'), before);
    assert.notEqual(fs.readFileSync(path.join(runtime, 'ui/index.html'), 'utf8'), 'broken');
    assert.deepEqual(fs.readdirSync(runtime).sort(), ['ui', 'xenolith', 'xenolith-service']);
    assert.ok(!fs.readFileSync(path.join(sb, 'systemctl'), 'utf8').includes('enable'));
  } finally {
    if (unit) try { process.kill(-unit.pid); } catch {}
    try { process.kill(Number(fs.readFileSync(path.join(sb, 'curator.pid'), 'utf8'))); } catch {}
    fs.rmSync(sb, { recursive: true, force: true, maxRetries: 5 });
  }
});
