// The installer (`xenolith install`), end to end in a sandbox. Its config-merge helpers have unit
// tests next to them in rust/crates/cli/src/install/.

import assert from 'node:assert/strict';
import { spawnSync } from 'node:child_process';
import fs from 'node:fs';
import fsp from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';
import { buildIcons } from '../scripts/build-icons.mjs';
import { rustBin } from './impl.mjs';

test('the installer: a sandboxed install merges into your files, re-runs as a no-op, and uninstalls cleanly', { timeout: 180_000 }, async () => {
  const repo = fileURLToPath(new URL('..', import.meta.url));
  if (!fs.existsSync(path.join(repo, 'dist', 'icons', 'xenolith-healthy.ico'))) buildIcons({ outDir: path.join(repo, 'dist', 'icons'), preview: false });
  const sb = await fsp.mkdtemp(path.join(os.tmpdir(), 'xenolith-rust-install-'));
  // The payload a release ships: the three programs, the window's files and the icons, in one folder.
  const from = path.join(sb, 'payload');
  const exe = process.platform === 'win32' ? '.exe' : '';
  await fsp.mkdir(from, { recursive: true });
  for (const name of [`xenolith${exe}`, `xenolith-service${exe}`, `xenolith-tray${exe}`, 'WebView2Loader.dll']) {
    const src = path.join(path.dirname(rustBin()), name);
    if (fs.existsSync(src)) await fsp.copyFile(src, path.join(from, name));
  }
  await fsp.cp(path.join(repo, 'dist', 'runtime', 'ui'), path.join(from, 'ui'), { recursive: true });
  await fsp.cp(path.join(repo, 'dist', 'icons'), path.join(from, 'icons'), { recursive: true });
  const bin = path.join(from, `xenolith${exe}`);
  const run = (cmd) => spawnSync(bin, [cmd, '--sandbox', sb, '--from', from], { encoding: 'utf8', timeout: 120_000 });
  try {
    // Your own files: instructions with your text, and a Claude desktop config (CRLF) with another server.
    const claudeMd = path.join(sb, '.claude', 'CLAUDE.md');
    await fsp.mkdir(path.dirname(claudeMd), { recursive: true });
    await fsp.writeFile(claudeMd, '# Mine\n\nBe terse.\n');
    const desktopDir =
      process.platform === 'win32' ? path.join(sb, 'AppData', 'Roaming', 'Claude') : process.platform === 'darwin' ? path.join(sb, 'Library', 'Application Support', 'Claude') : path.join(sb, '.config', 'Claude');
    const desktop = path.join(desktopDir, 'claude_desktop_config.json');
    await fsp.mkdir(desktopDir, { recursive: true });
    const mine = '{\r\n  "mcpServers": {\r\n    "other": {\r\n      "command": "x"\r\n    }\r\n  }\r\n}\r\n';
    await fsp.writeFile(desktop, mine);
    // Grok Build: its app's plugin folder, and the settings of the grok command.
    const grokConfig = path.join(sb, '.grok', 'config.toml');
    const grokMine = '# mine\r\n[ui]\r\nyolo = false # no\r\n';
    await fsp.mkdir(path.join(sb, '.cursor', 'plugins'), { recursive: true });
    await fsp.mkdir(path.dirname(grokConfig));
    await fsp.writeFile(grokConfig, grokMine);
    const grokCopies = [path.join(sb, '.cursor', 'plugins', 'local', 'xenolith'), path.join(sb, '.grok', 'plugins', 'xenolith')];

    let r = run('install');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /MCP over stdio OK: xenolith \d+\.\d+\.\d+, 5 tools, context_start OK/);
    assert.match(r.stdout, /hook OK under/);
    const alias=path.join(sb,'.local','bin','xenolith');
    const userPath=path.join(sb,'user-path.txt');
    const mac=process.platform==='darwin';
    const profile=path.join(sb,mac?'.zprofile':'.profile');
    if(process.platform!=='win32'){
      assert.ok(fs.lstatSync(alias).isSymbolicLink());
      const [shell,...args]=mac?['/bin/zsh','-lc','xenolith --version']:['/bin/sh','-c','. "$HOME/.profile" && xenolith --version'];
      const login=spawnSync(shell,args,{env:{HOME:sb,PATH:'/usr/bin:/bin'},encoding:'utf8'});
      assert.equal(login.status,0,login.stderr);
    }
    if(process.platform==='win32')assert.ok(fs.readFileSync(userPath,'utf8').endsWith('runtime'));
    const text = fs.readFileSync(desktop, 'utf8');
    assert.ok(text.includes('\r\n'), 'your line endings are kept');
    const d = JSON.parse(text);
    assert.deepEqual(Object.keys(d.mcpServers), ['other', 'xenolith']);
    assert.deepEqual(d.mcpServers['xenolith'].args, ['serve']);
    assert.ok(fs.existsSync(`${desktop}.bak-xenolith`), 'backed up once');
    assert.equal(fs.readFileSync(claudeMd, 'utf8'), '# Mine\n\nBe terse.\n');
    assert.ok(!fs.existsSync(path.join(sb,'.codex','AGENTS.md')));
    assert.ok(!fs.existsSync(path.join(sb,'.codex','hooks.json')));
    for (const file of ['.agents/plugins/marketplace.json', '.codex/config.toml', '.claude/settings.json']) {
      assert.ok(!fs.existsSync(path.join(sb, file)), file);
    }
    const findRendered = (dir) => {
      for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
        const p = path.join(dir, e.name);
        if (e.isDirectory() && e.name === 'xenolith' && fs.existsSync(path.join(p, '.mcp.json'))) return p;
        if (e.isDirectory()) {
          const f = findRendered(p);
          if (f) return f;
        }
      }
      return null;
    };
    const rendered = findRendered(sb);
    const mcp = JSON.parse(fs.readFileSync(path.join(rendered, '.mcp.json'), 'utf8'));
    assert.match(mcp.mcpServers['xenolith'].command, /xenolith(\.exe)?$/);
    assert.match(JSON.parse(fs.readFileSync(path.join(rendered, 'hooks', 'hooks.json'), 'utf8')).hooks.SessionStart[0].hooks[0].command, / hook$/);
    assert.ok(fs.existsSync(path.join(sb, 'Xenolith', 'index.md')), 'the wiki is set up');
    for (const copy of grokCopies) {
      assert.deepEqual(JSON.parse(fs.readFileSync(path.join(copy, '.mcp.json'), 'utf8')), mcp);
      const { hooks } = JSON.parse(fs.readFileSync(path.join(copy, 'hooks', 'hooks.json'), 'utf8'));
      assert.deepEqual(Object.keys(hooks).sort(), ['SessionStart', 'Stop']);
      assert.match(hooks.Stop[0].hooks[0].command, / hook stop$/);
      assert.ok(fs.existsSync(path.join(copy, 'skills', 'xenolith', 'SKILL.md')));
    }
    assert.equal(fs.readFileSync(grokConfig, 'utf8'), grokMine + '\r\n[plugins]\r\nenabled = ["xenolith"]\r\n\r\n[permission]\r\nallow = ["mcp__xenolith"]\r\n');

    r = run('install');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /xenolith(\.exe)?: unchanged/);
    assert.match(r.stdout, /Session hooks are supplied by the plugins/);
    assert.match(r.stdout, /ok\s+Grok Build: \S.*\(unchanged\)/);
    assert.match(r.stdout, /ok\s+Grok Build command line: \S.*\(unchanged\)/);

    // While Claude desktop runs (in the sandbox: this file), its config is left alone. Nothing for you to
    // do when it already has this install's entry; a step for you when it does not.
    const running = path.join(sb, 'claude-desktop-running');
    await fsp.writeFile(running, '');
    const current = fs.readFileSync(desktop, 'utf8');
    r = run('install');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /ok\s+Claude desktop MCP: already registered/);
    assert.equal(fs.readFileSync(desktop, 'utf8'), current);
    const stale = JSON.parse(current);
    stale.mcpServers['xenolith'].command = 'C:/old/xenolith.exe';
    await fsp.writeFile(desktop, JSON.stringify(stale));
    r = run('install');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.match(r.stdout, /manual\s+Claude desktop MCP: quit Claude desktop/);
    assert.equal(JSON.parse(fs.readFileSync(desktop, 'utf8')).mcpServers['xenolith'].command, 'C:/old/xenolith.exe', 'not edited while it runs');
    await fsp.writeFile(desktop, current);
    await fsp.rm(running);

    r = run('uninstall');
    if(process.platform!=='win32'){
      assert.equal(fs.existsSync(alias),false);
      assert.ok(!fs.readFileSync(profile,'utf8').includes('Xenolith CLI'));
    }
    if(process.platform==='win32')assert.equal(fs.readFileSync(userPath,'utf8'),'');
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.equal(fs.readFileSync(claudeMd, 'utf8'), '# Mine\n\nBe terse.\n', 'your text, without the block');
    assert.equal(fs.readFileSync(desktop, 'utf8'), mine, 'your config as it was');
    assert.equal(fs.readFileSync(grokConfig, 'utf8'), grokMine, 'your Grok settings as they were');
    for (const copy of grokCopies) assert.ok(!fs.existsSync(copy), copy);
    assert.ok(fs.existsSync(path.join(sb, 'Xenolith', 'index.md')), 'the wiki is never deleted');
    if(process.platform!=='win32'){
      await fsp.writeFile(alias,'existing command');
      assert.equal(run('install').status,0);
      assert.equal(run('uninstall').status,0);
      assert.equal(fs.readFileSync(alias,'utf8'),'existing command');
      await fsp.unlink(alias);
    }

    // Another app's config that is valid JSON but not an object stops the install and names the file.
    await fsp.writeFile(desktop, '[]');
    r = run('install');
    assert.notEqual(r.status, 0);
    assert.match(r.stdout + r.stderr, /claude_desktop_config\.json is not a JSON object/);
    assert.doesNotMatch(r.stderr, /panicked/);
    assert.equal(fs.readFileSync(desktop, 'utf8'), '[]', 'left as it was');
  } finally {
    await fsp.rm(sb, { recursive: true, force: true, maxRetries: 5 });
  }
});

test('an app that says no, or never answers, does not keep the others from being connected', { timeout: 120_000, skip: process.platform === 'win32' && 'the stand-ins for the apps are shell scripts' }, async () => {
  const repo = fileURLToPath(new URL('..', import.meta.url));
  const sb = fs.realpathSync.native(await fsp.mkdtemp(path.join(os.tmpdir(), 'xenolith-apps-')));
  const from = path.join(sb, 'payload');
  const bin = path.join(sb, 'bin');
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(XENOLITH_|XDG_|CODEX_HOME|GROK_HOME)/.test(k)));
  // The folders a --sandbox install uses, on every system (install::environment).
  Object.assign(env, { HOME: sb, XDG_CONFIG_HOME: path.join(sb, '.config'), XDG_DATA_HOME: path.join(sb, '.local', 'share'), XDG_STATE_HOME: path.join(sb, '.local', 'state'), XDG_CACHE_HOME: path.join(sb, '.cache') });
  try {
    for (const d of [from, bin, path.join(sb, '.claude'), path.join(sb, '.codex')]) await fsp.mkdir(d);
    for (const name of ['xenolith', 'xenolith-service', 'xenolith-tray']) await fsp.copyFile(path.join(path.dirname(rustBin()), name), path.join(from, name));
    await fsp.cp(path.join(repo, 'dist', 'runtime', 'ui'), path.join(from, 'ui'), { recursive: true });
    await fsp.cp(path.join(repo, 'dist', 'icons'), path.join(from, 'icons'), { recursive: true });
    const stub = (name, script) => fsp.writeFile(path.join(bin, name), `#!/bin/sh\n${script}\n`, { mode: 0o755 });
    const install = () => spawnSync(path.join(from, 'xenolith'), ['install', '--sandbox', sb], { encoding: 'utf8', timeout: 100_000, env });
    const rendered = path.join(sb, '.local', 'share', 'xenolith', 'marketplace', 'plugins', 'xenolith');
    const program = path.join(rendered, '..', '..', '..', 'runtime', 'xenolith');
    const version = JSON.parse(fs.readFileSync(path.join(repo,'plugin','.codex-plugin','plugin.json'), 'utf8')).version;

    // Codex refuses the plugin; Claude Code takes it, as its own CLI does, into its cache.
    const cache = path.join(sb, '.claude', 'plugins', 'cache');
    const list = path.join(sb, '.claude', 'plugins', 'installed_plugins.json');
    await stub('codex', '[ "$2 $3" = "marketplace list" ] && echo personal && exit 0\n[ "$2" = add ] && echo "no such plugin" >&2 && exit 1\nexit 0');
    await stub(
      'claude',
      `case "$2" in
  install) mkdir -p "${cache}" && rm -rf "${cache}/x" && cp -R "${rendered}" "${cache}/x" && printf '%s' '{"plugins":{"xenolith@xenolith-local":[{"installPath":"${cache}/x"}]}}' > "${list}" ;;
  list) [ -f "${list}" ] && echo '[{"id":"xenolith@xenolith-local","installPath":"${cache}/x"}]' || echo '[]' ;;
esac
exit 0`,
    );
    let r = install();
    assert.equal(r.status, 1, r.stdout);
    assert.match(r.stdout, /hook OK under sh/, 'the self-test still ran');
    assert.match(r.stdout, /Installed, but not connected to every app/);
    assert.match(r.stderr, /1 app\(s\) could not be connected[^]*codex plugin add xenolith@xenolith-local failed:\nno such plugin/);
    assert.ok(!fs.existsSync(path.join(sb,'.claude','CLAUDE.md')));
    const doctor = () => Object.fromEntries(JSON.parse(spawnSync(program, ['doctor', '--json'], { encoding: 'utf8', env }).stdout).apps.map((a) => [a.name, a.problem]));
    assert.deepEqual(doctor(), { 'Claude Code': null, 'Codex and ChatGPT': 'it has no xenolith plugin' });

    // Codex answers again, and keeps its own copy of an older version: doctor says so until the next install.
    const codexCache = path.join(sb, '.codex', 'plugins', 'cache', 'xenolith-local', 'xenolith');
    await fsp.mkdir(path.join(codexCache, '2.0.1'), { recursive: true });
    assert.match(doctor()['Codex and ChatGPT'], /^its plugin is at 2\.0\.1, not /);
    await stub('codex', `[ "$2 $3" = "marketplace list" ] && echo personal\n[ "$2" = add ] && rm -rf "${codexCache}/${version}" && cp -R "${rendered}" "${codexCache}/${version}"\nexit 0`);
    r = install();
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const waits = { 'Claude Code': null, 'Codex and ChatGPT': 'Review and approve both Xenolith hooks with /hooks in Codex.' };
    assert.deepEqual(doctor(), waits);
    const hooksFile = path.join(sb, '.codex', 'hooks.json');
    const config = path.join(sb, '.codex', 'config.toml');
    const manifest = () => JSON.parse(fs.readFileSync(path.join(codexCache, version, '.codex-plugin', 'plugin.json'), 'utf8'));
    assert.deepEqual(Object.keys(manifest().hooks.hooks).sort(), ['SessionStart','Stop']);
    assert.ok(!fs.existsSync(hooksFile));
    const recorded = (key) => `\n[hooks.state."${key}:0:0"]\ntrusted_hash = "sha256:synthetic"\n`;
    const pluginKey = 'xenolith@xenolith-local:plugin.json#hooks[0]:';
    await fsp.appendFile(config,recorded(pluginKey+'session_start'));
    assert.deepEqual(doctor(), waits, 'Stop needs its own review');
    await fsp.appendFile(config,recorded(pluginKey+'stop'));
    assert.equal(install().status,0);
    assert.equal(doctor()['Codex and ChatGPT'],null);
    const approved = JSON.stringify(manifest().hooks);
    await fsp.writeFile(hooksFile,approved);
    assert.match(doctor()['Codex and ChatGPT'],/Duplicate/);
    // An installed hooks.json has its own approvals. Preserve its bytes and suppress plugin hooks.
    for (const e of ['session_start','stop']) await fsp.appendFile(config,recorded(hooksFile+':'+e));
    r=install();
    assert.equal(r.status,0,r.stdout+r.stderr);
    assert.equal(fs.readFileSync(hooksFile,'utf8'),approved);
    assert.deepEqual(manifest().hooks.hooks,{});
    assert.equal(doctor()['Codex and ChatGPT'],null);
    const twice=JSON.parse(approved);
    twice.hooks.SessionStart.push(twice.hooks.SessionStart[0]);
    await fsp.writeFile(hooksFile,JSON.stringify(twice));
    assert.match(doctor()['Codex and ChatGPT'],/Duplicate/);
    assert.notEqual(install().status,0);
    assert.deepEqual(JSON.parse(fs.readFileSync(hooksFile)),twice);
    await fsp.writeFile(hooksFile,approved);
    const user=path.join(sb,'.claude','settings.json');
    const saved=fs.readFileSync(user);
    await fsp.writeFile(user,approved);
    assert.match(doctor()['Claude Code'],/Conflicting/);
    assert.notEqual(install().status,0);
    await fsp.writeFile(user,saved);
    const original=fs.readFileSync(config);
    await fsp.appendFile(config,'\n[mcp_servers.xenolith]\ncommand = "other"\n');
    assert.match(doctor()['Codex and ChatGPT'],/direct Xenolith MCP/);
    assert.notEqual(install().status,0);
    await fsp.writeFile(config,original);
    for (const [entry, message] of [
      ['[marketplaces.xenolith-local]\nsource_type = "local"\nsource = "/other"', /Conflicting Codex marketplace/],
      ['[plugins."xenolith@another"]\nenabled = true', /another Xenolith plugin/],
    ]) {
      await fsp.appendFile(config, '\n' + entry + '\n');
      assert.match(doctor()['Codex and ChatGPT'], message);
      assert.notEqual(install().status, 0);
      await fsp.writeFile(config, original);
    }
    // The hook an app kept runs the program installed now, whatever that hook asks.
    const hook = JSON.parse(approved).hooks.SessionStart[0].hooks[0].command;
    const run = (command) => spawnSync('sh', ['-c', command], { encoding: 'utf8', env, input: '{}' });
    assert.equal(JSON.parse(run(hook).stdout).hookSpecificOutput.hookEventName, 'SessionStart');
    for (const event of ['stop', 'an-event-from-a-newer-plugin']) assert.deepEqual([run(`${hook} ${event}`).status, run(`${hook} ${event}`).stdout], [0, ''], event);
    // Turned off by the person: said, and left to them.
    await fsp.writeFile(path.join(sb, '.claude', 'settings.json'), JSON.stringify({ enabledPlugins: { 'xenolith@xenolith-local': false } }));
    assert.equal(doctor()['Claude Code'], 'its Xenolith plugin is turned off');
  } finally {
    await fsp.rm(sb, { recursive: true, force: true, maxRetries: 5 });
  }
});

test('Grok Build gets one copy of Xenolith, and what you set up yourself stays', { timeout: 120_000, skip: process.platform === 'win32' && 'the stand-in for Claude Code is a shell script' }, async () => {
  const repo = fileURLToPath(new URL('..', import.meta.url));
  const sb = fs.realpathSync.native(await fsp.mkdtemp(path.join(os.tmpdir(), 'xenolith-grok-')));
  const from = path.join(sb, 'payload');
  const env = Object.fromEntries(Object.entries(process.env).filter(([k]) => !/^(XENOLITH_|XDG_|CODEX_HOME|CLAUDE_CONFIG_DIR|GROK_HOME)/.test(k)));
  Object.assign(env, { HOME: sb, XDG_CONFIG_HOME: path.join(sb, '.config'), XDG_DATA_HOME: path.join(sb, '.local', 'share'), XDG_STATE_HOME: path.join(sb, '.local', 'state'), XDG_CACHE_HOME: path.join(sb, '.cache') });
  try {
    for (const d of [from, path.join(sb, 'bin'), path.join(sb, '.cursor', 'plugins'), path.join(sb, '.grok', 'bin')]) await fsp.mkdir(d, { recursive: true });
    for (const name of ['xenolith', 'xenolith-service', 'xenolith-tray']) await fsp.copyFile(path.join(path.dirname(rustBin()), name), path.join(from, name));
    await fsp.cp(path.join(repo, 'dist', 'runtime', 'ui'), path.join(from, 'ui'), { recursive: true });
    await fsp.cp(path.join(repo, 'dist', 'icons'), path.join(from, 'icons'), { recursive: true });
    await fsp.writeFile(path.join(sb, '.grok', 'bin', 'grok'), '');
    const xenolith = (...args) => spawnSync(path.join(from, 'xenolith'), [...args, '--sandbox', sb], { encoding: 'utf8', timeout: 60_000, env });
    const install = (...args) => {
      const r = xenolith('install', ...args);
      assert.equal(r.status, 0, r.stdout + r.stderr);
      return r.stdout;
    };
    const rendered = path.join(sb, '.local', 'share', 'xenolith', 'marketplace', 'plugins', 'xenolith');
    const program = path.join(rendered, '..', '..', '..', 'runtime', 'xenolith');
    const problems = () => Object.fromEntries(JSON.parse(spawnSync(program, ['doctor', '--json'], { encoding: 'utf8', env }).stdout).apps.map((a) => [a.name, a.problem]));
    const own = path.join(sb, '.cursor', 'plugins', 'local', 'xenolith');
    const command = path.join(sb, '.grok', 'plugins', 'xenolith');
    const config = path.join(sb, '.grok', 'config.toml');
    const settings = () => fs.readFileSync(config, 'utf8');

    // Without Claude Code both get their own copy, and grok gets a config.toml.
    install();
    assert.deepEqual(problems(), { 'Grok Build': null, 'Grok Build command line': null });
    assert.match(settings(), /enabled = \["xenolith"\][^]*allow = \["mcp__xenolith"\]/);

    // The app loads Claude Code's plugin too, so its own copy goes. grok keeps one per name.
    const cache = path.join(sb, '.claude', 'plugins', 'cache', 'x');
    const list = path.join(sb, '.claude', 'plugins', 'installed_plugins.json');
    const on = path.join(sb, '.claude', 'settings.json');
    await fsp.mkdir(path.dirname(cache), { recursive: true });
    await fsp.writeFile(
      path.join(sb, 'bin', 'claude'),
      `#!/bin/sh
case "$2" in
  install) rm -rf "${cache}"; cp -R "${rendered}" "${cache}"; printf '%s' '{"plugins":{"xenolith@xenolith-local":[{"scope":"user","installPath":"${cache}"}]}}' > "${list}"; printf '%s' '{"enabledPlugins":{"xenolith@xenolith-local":true}}' > "${on}" ;;
  list) [ -f "${list}" ] && echo '[{"id":"xenolith@xenolith-local","installPath":"${cache}"}]' || echo '[]' ;;
esac
exit 0
`,
      { mode: 0o755 },
    );
    assert.match(install(), /ok\s+Grok Build: uses the Claude Code plugin/);
    assert.ok(!fs.existsSync(own) && fs.existsSync(command));
    const fine = { 'Claude Code': null, 'Grok Build': null, 'Grok Build command line': null };
    assert.deepEqual(problems(), fine);
    await fsp.cp(command, own, { recursive: true });
    assert.match(problems()['Grok Build'], /loads Xenolith more than once/);
    install();
    assert.deepEqual(problems(), fine);

    // Claude Code's plugin turned off is not there for the app.
    await fsp.writeFile(on, '{"enabledPlugins":{"xenolith@xenolith-local":false}}');
    assert.equal(problems()['Grok Build'], 'it has no xenolith plugin');
    await fsp.rm(path.join(sb, '.claude'), { recursive: true });
    await fsp.rm(path.join(sb, 'bin', 'claude'));
    install('--no-approve');
    assert.ok(fs.existsSync(own));
    assert.doesNotMatch(settings(), /mcp__xenolith|permission/);
    assert.match(settings(), /enabled = \["xenolith"\]/);
    install('--approve');
    assert.match(settings(), /allow = \["mcp__xenolith"\]/);

    // A copy someone changed is replaced. A link, and another plugin of that name, are not.
    await fsp.writeFile(path.join(own, '.mcp.json'), '{}');
    assert.match(problems()['Grok Build'], /not this install's/);
    install();
    assert.equal(problems()['Grok Build'], null);
    const checkout = path.join(sb, 'checkout');
    await fsp.rename(own, checkout);
    await fsp.symlink(checkout, own);
    await fsp.rm(command, { recursive: true });
    await fsp.mkdir(command);
    await fsp.writeFile(path.join(command, 'plugin.json'), '{"name":"xenolith"}');
    let said = install();
    assert.match(said, /check\s+Grok Build: \S+ is not Xenolith's own copy/);
    assert.match(said, /check\s+Grok Build command line: \S+ is not Xenolith's own copy/);
    assert.ok(fs.lstatSync(own).isSymbolicLink());
    assert.deepEqual(fs.readdirSync(command), ['plugin.json']);
    await fsp.rm(own);
    await fsp.rm(command, { recursive: true });

    // Servers you added yourself stay, with no plugin beside them.
    install();
    assert.ok(fs.existsSync(own) && fs.existsSync(command));
    await fsp.writeFile(path.join(sb, '.cursor', 'mcp.json'), '{"mcpServers":{"xenolith":{"command":"mine"}}}');
    const entry = '[mcp_servers.xenolith]\ncommand = "mine"\n';
    await fsp.writeFile(config, `${entry}\n[plugins]\nenabled = ["xenolith"]\n`);
    assert.match(problems()['Grok Build command line'], /Keep one/);
    said = install();
    assert.match(said, /check\s+Grok Build: kept the xenolith server you added/);
    assert.match(said, /check\s+Grok Build command line: kept the xenolith server you added/);
    assert.ok(!fs.existsSync(own) && !fs.existsSync(command));
    assert.equal(settings(), entry);
    assert.deepEqual([problems()['Grok Build'], problems()['Grok Build command line']], [null, null]);
    await fsp.rm(path.join(sb, '.cursor', 'mcp.json'));

    // One from `grok plugin install` is enough.
    await fsp.cp(path.join(repo, 'plugin'), path.join(sb, '.grok', 'installed-plugins', 'plugin-0123abcd'), { recursive: true });
    await fsp.writeFile(config, '[plugins]\nenabled = ["xenolith"]\n');
    assert.match(install(), /ok\s+Grok Build command line: kept the plugin you installed/);
    assert.ok(!fs.existsSync(command));
    assert.equal(problems()['Grok Build command line'], null);
    await fsp.rm(path.join(sb, '.grok', 'installed-plugins'), { recursive: true });

    // Turned off in grok: said, and left off.
    const off = '[plugins]\ndisabled = ["user/0123abcd/xenolith"]\n';
    await fsp.writeFile(config, off);
    assert.match(install(), /check\s+Grok Build command line: its Xenolith plugin is turned off/);
    assert.equal(settings(), off);
    assert.equal(problems()['Grok Build command line'], 'its Xenolith plugin is turned off');

    // Settings grok can't read stop its part alone.
    await fsp.writeFile(config, 'not = = toml');
    const r = xenolith('install');
    assert.equal(r.status, 1, r.stdout);
    assert.match(r.stderr, /1 app\(s\) could not be connected[^]*Grok Build command line: \S+config\.toml is not valid TOML/);
    assert.match(r.stdout, /ok\s+Grok Build: /);
    assert.equal(settings(), 'not = = toml');
  } finally {
    await fsp.rm(sb, { recursive: true, force: true, maxRetries: 5 });
  }
});
