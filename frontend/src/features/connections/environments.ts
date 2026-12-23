import { tr } from '../../lib/i18n';
import type { Environment } from '../../api/generated/Environment';

export const ENVIRONMENTS: { id: Environment; label: string; short: string; color: string | null }[] = [
  { id: 'none', label: tr('Nenhum', 'None'), short: '', color: null },
  { id: 'development', label: tr('Desenvolvimento', 'Development'), short: 'DEV', color: '#5ccf8e' },
  { id: 'test', label: tr('Homologação', 'Staging'), short: tr('HML', 'STG'), color: '#f0b429' },
  { id: 'production', label: tr('Produção', 'Production'), short: 'PROD', color: '#ef5a3c' },
];

export const environmentOf = (id: Environment | undefined) => ENVIRONMENTS.find((e) => e.id === id && e.color) ?? null;
