/** Columns of a file that look personal, by their names or by what they hold. */
import { headerAt } from './header';

const NAMES = /\b(cpf|cnpj|rg|documento|document|nome|name|cliente|customer|client|funcionario|employee|paciente|patient|aluno|student|razao social|e-?mail|telefone|celular|phone|mobile|endereco|address|nascimento|birth|cartao|card|conta|account|pix|passaporte|passport|ssn)\b/;
const VALUES = /^(?:\d{3}\.\d{3}\.\d{3}-\d{2}|\d{2}\.\d{3}\.\d{3}\/\d{4}-\d{2}|[^\s@]+@[^\s@]+\.[a-z]{2,})$/i;
const INSIDE = /\d{3}\.\d{3}\.\d{3}-\d{2}|\d{2}\.\d{3}\.\d{3}\/\d{4}-\d{2}|[^\s@=:<"]+@[^\s@]+\.[a-z]{2,}/i;

/** The titles of the columns that look personal, or their numbers from 1. */
export function personalIn(rows: string[][]): string[] {
  const at = headerAt(rows);
  return personalAt(rows).map((i) => (at < 0 ? '' : rows[at][i].trim()) || `${i + 1}`);
}

export function personalAt(rows: string[][]): number[] {
  const at = headerAt(rows);
  if (rows[0]?.length === 1) return rows.slice(0, 200).some((r) => INSIDE.test(r[0])) ? [0] : [];
  const plain = (s: string) => s.replace(/([a-z])([A-Z])/g, '$1 $2').normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase().replace(/[_.]/g, ' ');
  return (rows[0] ?? []).flatMap((_, i) => {
    const title = at < 0 ? '' : rows[at][i].trim();
    return NAMES.test(plain(title)) || rows.slice(at + 1, at + 40).some((r) => VALUES.test(r[i].trim())) ? [i] : [];
  });
}
