// Puts Trevo inside the installer: its JAR without the engines, and the engine
// of the system being built as a program of its own, which opens faster than
// one that has to be taken out of the JAR. Runs before every `tauri build`.
import { createHash } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, renameSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { inflateRawSync } from 'node:zlib';

const here = dirname(fileURLToPath(import.meta.url));
const out = join(here, 'bundled');
const { version, sha256 } = JSON.parse(readFileSync(join(here, '../crates/core/src/domain/trevo.json'), 'utf8'));

const os = { linux: 'linux', darwin: 'macos', macos: 'macos', win32: 'windows', windows: 'windows' }[process.env.TAURI_ENV_PLATFORM || process.platform];
const arch = { x64: 'x86_64', x86_64: 'x86_64', arm64: 'arm64', aarch64: 'arm64' }[process.env.TAURI_ENV_ARCH || process.arch];
const program = os === 'windows' ? 'trevo.exe' : 'trevo';
const engine = `native/${os}-${arch}/${program}`;

// Out of the folder, which goes whole in the installer.
const stamp = join(here, '.trevo-ready');
const wanted = `${sha256} ${engine}`;
const ready = existsSync(stamp) && readFileSync(stamp, 'utf8') === wanted;
if (ready && existsSync(join(out, 'trevo.jar')) && existsSync(join(out, program))) process.exit(0);
for (const old of [stamp, ...['trevo.jar', 'trevo', 'trevo.exe'].map((f) => join(out, f))]) rmSync(old, { force: true });

const jar = await download(`https://github.com/Ferrugem-de-Minas/trevo/releases/download/v${version}/trevo-jdbc-${version}.jar`);
if (createHash('sha256').update(jar).digest('hex') !== sha256) throw new Error(`Trevo ${version} is not the file that trevo.json describes`);

const files = entries(jar);
const found = files.find((f) => f.name === engine);
if (!found) throw new Error(`Trevo ${version} has no ${engine}`);
mkdirSync(out, { recursive: true });
save(program, content(found), 0o755);
save('trevo.jar', pack(files.filter((f) => !f.name.startsWith('native/'))), 0o644);
writeFileSync(stamp, wanted);
console.log(`Trevo ${version} (${os}-${arch}) ready to go in the installer`);

async function download(address) {
  for (let attempt = 1; ; attempt++) {
    try {
      const r = await fetch(address);
      if (!r.ok) throw new Error(`${r.status} from ${address}`);
      return Buffer.from(await r.arrayBuffer());
    } catch (e) {
      if (attempt === 4) throw e;
      await new Promise((done) => setTimeout(done, attempt * 3000));
    }
  }
}

function save(name, bytes, mode) {
  const part = join(out, `.${name}.part`);
  writeFileSync(part, bytes, { mode });
  renameSync(part, join(out, name));
}

/** The files of a ZIP, still compressed, with their record in its directory. */
function entries(zip) {
  const end = zip.lastIndexOf(Buffer.from('PK\x05\x06', 'latin1'));
  if (end < 0) throw new Error('not a ZIP');
  const list = [];
  let at = zip.readUInt32LE(end + 16);
  for (let left = zip.readUInt16LE(end + 10); left > 0; left--) {
    const name = zip.readUInt16LE(at + 28);
    const size = 46 + name + zip.readUInt16LE(at + 30) + zip.readUInt16LE(at + 32);
    const local = zip.readUInt32LE(at + 42);
    const start = local + 30 + zip.readUInt16LE(local + 26) + zip.readUInt16LE(local + 28);
    list.push({
      name: zip.toString('utf8', at + 46, at + 46 + name),
      method: zip.readUInt16LE(at + 10),
      record: zip.subarray(at, at + size),
      data: zip.subarray(start, start + zip.readUInt32LE(at + 20)),
    });
    at += size;
  }
  return list;
}

function content(file) {
  return file.method === 0 ? file.data : inflateRawSync(file.data);
}

/** A ZIP with these files, as they were compressed. */
function pack(list) {
  const parts = [];
  const directory = [];
  let at = 0;
  for (const f of list) {
    const name = f.record.subarray(46, 46 + f.record.readUInt16LE(28));
    // Sizes and CRC go in the header, so nothing is left for after the data.
    const flags = f.record.readUInt16LE(8) & ~8;
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    f.record.copy(head, 4, 6, 28);
    head.writeUInt16LE(flags, 6);
    head.writeUInt16LE(name.length, 26);
    const record = Buffer.from(f.record);
    record.writeUInt16LE(flags, 8);
    record.writeUInt32LE(at, 42);
    parts.push(head, name, f.data);
    directory.push(record);
    at += head.length + name.length + f.data.length;
  }
  const index = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(list.length, 8);
  end.writeUInt16LE(list.length, 10);
  end.writeUInt32LE(index.length, 12);
  end.writeUInt32LE(at, 16);
  return Buffer.concat([...parts, index, end]);
}
