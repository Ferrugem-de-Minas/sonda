// Points trevo.json at the latest release of Trevo. Says "version=…" to the
// workflow when that changed something, and nothing when it is up to date.
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';

const file = 'crates/core/src/domain/trevo.json';
const { GITHUB_OUTPUT: output, GH_TOKEN: token } = process.env;

const r = await fetch('https://api.github.com/repos/Ferrugem-de-Minas/trevo/releases/latest', {
  headers: { Accept: 'application/vnd.github+json', ...(token && { Authorization: `Bearer ${token}` }) },
});
if (!r.ok) throw new Error(`GitHub answered ${r.status}`);
const release = await r.json();
const version = release.tag_name.replace(/^v/, '');
if (!/^\d+\.\d+\.\d+$/.test(version)) throw new Error(`"${release.tag_name}" is not a version`);
const jar = release.assets.find((a) => a.name === `trevo-jdbc-${version}.jar`);
const sha256 = /^sha256:([0-9a-f]{64})$/.exec(jar?.digest ?? '')?.[1];
if (!sha256) throw new Error(`Trevo ${version} has no JAR, or GitHub doesn't say its SHA-256`);

// The same version can get another JAR, when the engine for macOS arrives later.
const old = JSON.parse(readFileSync(file, 'utf8'));
if (old.version === version && old.sha256 === sha256) {
  console.log(`Trevo ${version} is the latest`);
} else {
  writeFileSync(file, `{ "version": "${version}", "sha256": "${sha256}", "size": ${jar.size} }\n`);
  if (output) appendFileSync(output, `version=${version}\n`);
  console.log(`Trevo ${old.version} → ${version}`);
}
