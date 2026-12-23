export const FORBIDDEN = ['trevo', 'information_schema'];

/** The name a connection gets in the FROM of databases joined together. */
export function aliasFor(name: string, taken: string[]) {
  const base =
    name
      .normalize('NFD')
      .replace(/[\u0300-\u036f]/g, '')
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, '_')
      .replace(/^[^a-z]+|_+$/g, '')
      .slice(0, 20) || 'db';
  const first = FORBIDDEN.includes(base) ? `${base}_db` : base;
  let alias = first;
  for (let n = 2; taken.includes(alias); n++) alias = `${base}_${n}`;
  return alias;
}
