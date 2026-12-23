import { tr } from '../lib/i18n';
import { rpc } from '../api';
import type { DownloadProgress } from '../api/generated/DownloadProgress';
import type { DriverStatus } from '../api/generated/DriverStatus';
import type { JavaRuntime } from '../api/generated/JavaRuntime';
import type { JdbcDriver } from '../api/generated/JdbcDriver';
import { driverNames } from '../lib/dialects.svelte';

/** The JDBC drivers Sonda knows, and the ones on this computer. */
class Drivers {
  list = $state<DriverStatus[]>([]);
  java = $state<JavaRuntime | null>(null);
  loaded = $state(false);
  /** What is being downloaded, by driver. */
  downloads = $state<Record<string, DownloadProgress>>({});

  async load() {
    const s = await rpc('jdbcStatus');
    this.list = s.drivers;
    this.java = s.java ?? null;
    for (const d of s.drivers) driverNames[d.id] = d.id === 'csv' ? tr('Arquivos CSV', 'CSV files') : d.name;
    this.loaded = true;
  }

  get(id: string | null | undefined) {
    return this.list.find((d) => d.id === id);
  }

  /** Size of what is still missing for this driver, in bytes; null when its files don't say. */
  pending(d: DriverStatus): number | null {
    if (d.installed) return 0;
    if (d.files.some((f) => !f.size && !f.path)) return null;
    return d.files.reduce((n, f) => n + f.size, 0);
  }

  /** Downloads the driver, and Java if there is none, following the progress. */
  async install(id: string) {
    if (this.downloads[id]) return;
    this.downloads[id] = { done: 0, total: 0 };
    const timer = setInterval(() => {
      rpc('downloadProgress', { id }).then(
        (p) => p && this.downloads[id] && (this.downloads[id] = p),
        () => {},
      );
    }, 300);
    try {
      await rpc('installDriver', { id });
    } finally {
      clearInterval(timer);
      delete this.downloads[id];
      await this.load().catch(() => {});
    }
  }

  /** Follows the download that an action (testing, connecting) may start, for as long as it runs. */
  async following<T>(id: string | null | undefined, action: () => Promise<T>): Promise<T> {
    const d = this.get(id);
    if (!d || (d.installed && this.java)) return action();
    await this.install(d.id);
    return action();
  }

  async save(d: JdbcDriver) {
    const saved = await rpc('saveDriver', d);
    await this.load();
    return saved;
  }

  async remove(id: string) {
    await rpc('deleteDriver', { id });
    delete driverNames[id];
    await this.load();
  }

  async removeFiles(id: string) {
    await rpc('removeDriverFiles', { id });
    await this.load();
  }
}

export const drivers = new Drivers();

export function megabytes(bytes: number) {
  return `${(bytes / 1048576).toLocaleString(undefined, { maximumFractionDigits: bytes < 10485760 ? 1 : 0 })} MB`;
}
