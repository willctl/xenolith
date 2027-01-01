// Compare the resolved dependency graph with the lock in Cargo's XenoLib checkout.
// Run with --fix to align shared registry versions, then review rust/Cargo.lock.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const xenolith = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../rust");
const meta = JSON.parse(cargo(["metadata", "--locked", "--format-version", "1"], xenolith));
// GTK 3 needs the backport of RUSTSEC-2024-0429. The patched and
// registry crates have the same version, so check the resolved source.
const gtkRevision = "ea720152f28e293ef4362ee844ee5cc499f32d2a";
const gtkSource = `git+https://github.com/gtk-rs/gtk-rs-core.git?rev=${gtkRevision}#${gtkRevision}`;
const bindings = new Set(["glib", "glib-macros", "glib-sys", "gio-sys", "gobject-sys"]);
const resolved = meta.packages.filter(p => bindings.has(p.name) ||
  p.source?.startsWith("git+https://github.com/gtk-rs/gtk-rs-core"));
if (resolved.length !== bindings.size ||
    resolved.some(p => p.source !== gtkSource || !bindings.has(p.name)) ||
    new Set(resolved.map(p => p.name)).size !== bindings.size) {
  throw new Error("Use the pinned GTK 3 backport for glib and its bindings");
}

const libs = meta.packages.filter(p => p.name.startsWith("xenolib-"));
const source = libs[0]?.source;
if (!/^git\+https:\/\/github\.com\/willctl\/xenolib\.git\?rev=([0-9a-f]{40})#\1$/.test(source) ||
    libs.some(p => p.source !== source) || meta.packages.some(p => p.name.startsWith("xenonet-"))) {
  throw new Error("Use one pinned XenoLib revision and no XenoNet application crates");
}
const root = path.resolve(path.dirname(libs[0].manifest_path), "../..");
const LIBS = ["xenolib-id", "xenolib-log", "xenolib-authz", "xenolib-net", "xenolib-harness"];

// Features Xenolith's own crates turn on in a package the libraries reach, and XenoLib's build
// doesn't, each with why the libraries behave the same with it. Another feature of the same package
// still fails.
const ONLY_XENOLITH = [
  { name: "windows-sys", features: /^(Win32|Wdk)(_[A-Za-z0-9]+)*$/, why: "Windows API declarations only; the tray and the service call more of them" },
  { name: "windows", features: /^(Win32|Wdk)(_[A-Za-z0-9]+)*$/, why: "Windows API declarations only, for the tray's window (wry, tao)" },
  { name: "winapi", features: /^[a-z0-9]+$/, why: "Windows API declarations only (one module per feature)" },
  { name: "objc2", features: /^(default|disable-encoding-assertions|exception)$/, why: "the tray's macOS menu (tao, muda): how Objective-C exceptions and type checks surface, in calls the libraries never make; its default is std alone, which the root turns on by name" },
  { name: "regex-automata", features: /^(nfa|perf)$/, why: "Xenolith's regex asks for perf and its engines: the same matches, found faster" },
  { name: "time", features: /^macros$/, why: "the tray's webview (wry, through cookie): the macros only, re-exported" },
  { name: "time-macros", features: /^(formatting|parsing)$/, why: "a proc macro, run at build time: what the macros may expand to, not what time does" },
  { name: "smallvec", features: /^union$/, why: "the tray on Linux (glib): a smaller layout for the same vector" },
  { name: "futures-executor", features: /^default$/, why: "the tray on Linux (glib): its executor, which the libraries never start" },
  { name: "dlopen2", features: /^(default|derive|dlopen2_derive|symbor|wrapper)$/, why: "the tray (tao) loads the system's libraries with it; the libraries never call it" },
  { name: "foldhash", features: /^(default|std)$/, why: "the tray's webview (wry, through dom_query): a seed per process for its hashers, which no library's results depend on" },
  { name: "stable_deref_trait", features: /^(alloc|default|std)$/, why: "the tray's webview (wry, through servo_arc): the trait for Box, Vec and String too" },
  { name: "toml_datetime", features: /^serde$/, why: "Xenolith's own TOML (the CLI's Codex config) and embed-resource's build script" },
  { name: "toml_edit", features: /^display$/, why: "Xenolith's own TOML (the CLI's edits of Grok's config); the libraries reach it only through proc-macro-crate, which reads Cargo.toml at build time" },
  { name: "toml_writer", features: /^(alloc|default|std)$/, why: "what toml_edit writes with" },
];

function cargo(args, cwd) {
  const r = spawnSync("cargo", args, { cwd, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (r.status !== 0) throw new Error(`cargo ${args.join(" ")} in ${path.basename(cwd)} failed:\n${r.stderr}`);
  return r.stdout;
}

// A Cargo.lock's [[package]] entries, with the text before the first.
function entries(dir) {
  const [head, ...rest] = fs.readFileSync(path.join(dir, "Cargo.lock"), "utf8").split(/^\[\[package\]\]\n/m);
  return {
    head,
    packages: rest.map((text) => {
      const field = (k) => new RegExp(`^${k} = "([^"]*)"`, "m").exec(text)?.[1] ?? null;
      return { text, name: field("name"), version: field("version"), source: field("source"), checksum: field("checksum") };
    }),
  };
}

// name@version -> the features cargo turns on in it, over the workspace's whole build (every unit of
// it, host and target).
function features(dir) {
  const out = new Map();
  for (const line of cargo(["tree", "--workspace", ...(dir === root ? ["--features", "xenolib-os/follow"] : []), "--locked", "--target", "all", "-e", "normal,build", "-f", "{p}|{f}", "--prefix", "none"], dir).split("\n")) {
    const m = /^(\S+) v(\S+)[^|]*\|([^ ]*)/.exec(line);
    if (!m) continue;
    const key = `${m[1]}@${m[2]}`;
    const set = out.get(key) ?? new Set();
    for (const f of m[3].split(",").filter(Boolean)) set.add(f);
    out.set(key, set);
  }
  return out;
}

// What one workspace reaches from the libraries: name -> [{version, source, checksum, features}].
function reached(dir) {
  const graph = dir === xenolith && !fixing ? meta : JSON.parse(cargo(["metadata", "--locked", "--format-version", "1"], dir));
  const sums = new Map(entries(dir).packages.map((p) => [`${p.name}@${p.version}|${p.source ?? ""}`, p.checksum]));
  const on = features(dir);
  const pkgs = new Map(graph.packages.map((p) => [p.id, p]));
  const nodes = new Map(graph.resolve.nodes.map((n) => [n.id, n]));
  const start = graph.packages.filter((p) => LIBS.includes(p.name)).map((p) => p.id);
  const missing = LIBS.filter((n) => !graph.packages.some((p) => p.name === n));
  if (missing.length) throw new Error(`${path.relative(root, dir) || "the root"} doesn't reach ${missing.join(", ")} in its graph`);
  const seen = new Set(start);
  const queue = [...start];
  while (queue.length) {
    for (const d of nodes.get(queue.shift())?.deps ?? []) {
      if (seen.has(d.pkg) || !d.dep_kinds.some((k) => k.kind !== "dev")) continue;
      seen.add(d.pkg);
      queue.push(d.pkg);
    }
  }
  const out = new Map();
  for (const id of seen) {
    const p = pkgs.get(id);
    const source = p.name.startsWith("xenolib-") ? "" : p.source ?? "";
    const entry = { version: p.version, source, checksum: p.source ? (sums.get(`${p.name}@${p.version}|${source}`) ?? null) : null, features: [...(on.get(`${p.name}@${p.version}`) ?? [])].sort() };
    out.set(p.name, [...(out.get(p.name) ?? []), entry].sort((a, b) => a.version.localeCompare(b.version)));
  }
  return out;
}

const show = (e) => `${e.version}${e.source.startsWith("registry+") ? "" : ` (${e.source || "path"})`}`;

function compare() {
  const a = reached(root);
  const b = reached(xenolith);
  const problems = [];
  let versions = 0;
  for (const name of [...a.keys()].filter((n) => b.has(n)).sort()) {
    const ours = a.get(name);
    const theirs = b.get(name);
    const key = (e) => `${e.version}|${e.source}|${e.checksum}`;
    // Every version Xenolith builds is one XenoLib's lock tests. A version
    // only XenoLib reaches is fine, as a feature only the root turns on is:
    // XenoLib's other crates bring it (a dev-dependency's features, which
    // cargo metadata unifies over the workspace), and Xenolith never builds it.
    if (theirs.some((t) => !ours.some((o) => key(o) === key(t)))) {
      versions++;
      const same = ours.length === theirs.length && ours.every((e, i) => e.version === theirs[i].version);
      problems.push(`${name}: XenoLib's lock has ${ours.map(show).join(", ")}, Xenolith's ${theirs.map(show).join(", ")}${same ? " (the same versions from another source or with another checksum)" : ""}`);
      continue;
    }
    for (const t of theirs) {
      const o = ours.find((e) => key(e) === key(t));
      const allowed = ONLY_XENOLITH.find((x) => x.name === name);
      const added = t.features.filter((f) => !o.features.includes(f) && !allowed?.features.test(f));
      if (added.length) problems.push(`${name} ${o.version}: only Xenolith's build turns on ${added.join(", ")}`);
    }
  }
  return { problems, versions, shared: [...a.keys()].filter((n) => b.has(n)).length };
}

// Every registry package both lockfiles hold takes XenoLib's entries (all its versions), and cargo
// then settles Xenolith's lock around them: what only Xenolith uses keeps its versions where it can.
// One cargo update --precise at a time can't do it: a family like icu_* moves together.
function fix() {
  const ours = entries(root);
  const theirs = entries(xenolith);
  const shared = new Set(ours.packages.filter((p) => p.source).map((p) => p.name));
  const xen = new Set(theirs.packages.filter((p) => p.source).map((p) => p.name));
  const merged = [...theirs.packages.filter((p) => !p.source || !shared.has(p.name)), ...ours.packages.filter((p) => p.source && xen.has(p.name))];
  fs.writeFileSync(path.join(xenolith, "Cargo.lock"), theirs.head + merged.map((p) => `[[package]]\n${p.text}`).join(""));
  cargo(["metadata", "--format-version", "1"], xenolith);
}

// --locked refuses a lock its Cargo.toml has moved past, as Xenolith's is once a library's own
// requirement moves (a new major in XenoLib's Cargo.toml): that is what --fix is for.
function settled() {
  try {
    return compare();
  } catch (err) {
    if (!fixing || !/--locked was passed/.test(err.message)) throw err;
    return { problems: [], versions: 1, shared: 0 };
  }
}

const fixing = process.argv.includes("--fix");
let result = settled();
if (fixing && result.versions) {
  process.stderr.write("Moving rust/Cargo.lock to XenoLib's versions of the packages both hold\n");
  fix();
  result = compare();
}
if (result.problems.length) {
  process.stderr.write(
    `${result.problems.length} disagreement${result.problems.length === 1 ? "" : "s"} between Cargo.lock and rust/Cargo.lock, in what XenoLib reaches:\n  ${result.problems.join("\n  ")}\n` +
      (result.versions && !fixing ? "node scripts/xenolith-lock.mjs --fix moves Xenolith's lock to XenoLib's versions.\n" : "") +
      (result.problems.length > result.versions ? "A feature only Xenolith turns on: turn it off in Xenolith's Cargo.toml, or add it to ONLY_XENOLITH in scripts/xenolith-lock.mjs with why it can't change what a library does.\n" : ""),
  );
  process.exitCode = 1;
} else {
  process.stderr.write(`Both lockfiles agree on the ${result.shared} packages XenoLib reaches: the same versions, sources and checksums, and no feature only Xenolith turns on.\n`);
}
