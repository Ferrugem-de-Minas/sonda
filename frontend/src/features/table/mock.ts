import { tr } from '../../lib/i18n';
import type { Cell, ColumnMeta } from '../../api/types';

export type MakerId = 'skip' | 'null' | 'sequence' | 'int' | 'decimal' | 'bool' | 'date' | 'datetime' | 'time' | 'uuid' | 'first' | 'person' | 'email' | 'phone' | 'city' | 'state' | 'country' | 'street' | 'zip' | 'company' | 'product' | 'url' | 'ip' | 'color' | 'word' | 'sentence' | 'text' | 'json' | 'list' | 'reference';

export interface Maker {
  id: MakerId;
  /** Range for numbers, first value for a sequence, options for a list (one per line). */
  min: number;
  max: number;
  options: string;
  /** From 0 to 100: how many rows get NULL. */
  nulls: number;
}

export const MAKERS: [MakerId, string][] = [
  ['skip', tr('Deixar o padrão da coluna', "Leave the column's default")],
  ['null', 'NULL'],
  ['reference', tr('Valor da tabela referenciada', 'Value from the referenced table')],
  ['list', tr('Um destes valores', 'One of these values')],
  ['sequence', tr('Sequência', 'Sequence')],
  ['int', tr('Número inteiro', 'Whole number')],
  ['decimal', tr('Número com casas', 'Number with decimals')],
  ['bool', tr('Sim ou não', 'Yes or no')],
  ['date', tr('Data', 'Date')],
  ['datetime', tr('Data e hora', 'Date and time')],
  ['time', tr('Hora', 'Time')],
  ['uuid', 'UUID'],
  ['first', tr('Primeiro nome', 'First name')],
  ['person', tr('Nome completo', 'Full name')],
  ['email', 'E-mail'],
  ['phone', tr('Telefone', 'Phone')],
  ['company', tr('Empresa', 'Company')],
  ['product', tr('Produto', 'Product')],
  ['street', tr('Endereço', 'Address')],
  ['city', tr('Cidade', 'City')],
  ['state', tr('Estado', 'State')],
  ['country', tr('País', 'Country')],
  ['zip', tr('CEP', 'Postcode')],
  ['url', 'URL'],
  ['ip', 'IP'],
  ['color', tr('Cor', 'Colour')],
  ['word', tr('Palavra', 'Word')],
  ['sentence', tr('Frase', 'Sentence')],
  ['text', tr('Parágrafo', 'Paragraph')],
  ['json', 'JSON'],
];

const FIRST = 'Ana Bruno Carla Davi Elisa Felipe Gabriela Heitor Isabela João Karina Lucas Marina Nicolas Olívia Pedro Rafaela Samuel Teresa Vitor Alice Caio Helena Igor Laura Miguel Paula Renato Sofia Tiago'.split(' ');
const LAST = 'Silva Santos Oliveira Souza Lima Pereira Ferreira Alves Ribeiro Gomes Martins Araújo Barbosa Rocha Dias Nunes Moreira Teixeira Cardoso Mendes'.split(' ');
const CITY = [['Belo Horizonte', 'MG'], ['Ouro Preto', 'MG'], ['Uberlândia', 'MG'], ['São Paulo', 'SP'], ['Campinas', 'SP'], ['Rio de Janeiro', 'RJ'], ['Curitiba', 'PR'], ['Porto Alegre', 'RS'], ['Salvador', 'BA'], ['Recife', 'PE'], ['Fortaleza', 'CE'], ['Manaus', 'AM'], ['Goiânia', 'GO'], ['Florianópolis', 'SC']];
const COUNTRY = ['Brasil', 'Argentina', 'Portugal', 'Chile', 'Uruguai', 'México', 'Espanha', 'Canadá'];
const WORD = 'café montanha rio ferro minas trilha vento pedra lua campo ponte janela barro folha estrada sino sombra maré cobre areia'.split(' ');
const THING = ['Caneca', 'Mochila', 'Luminária', 'Cadeira', 'Teclado', 'Garrafa', 'Caderno', 'Relógio', 'Fone', 'Mesa'];
const KINDOF = ['compacta', 'clássica', 'leve', 'grande', 'azul', 'de madeira', 'preta', 'dobrável'];
const COMPANY = ['Comércio', 'Tecnologia', 'Alimentos', 'Transportes', 'Engenharia', 'Consultoria'];

/** A repeatable source of chance, so a preview shows what will be written. */
export function chance(seed: number) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = Math.imul(a ^ (a >>> 15), 1 | a);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}

const plain = (s: string) => s.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

export function limitOf(type: string): number {
  return Number(/char[^(]*\((\d+)/i.exec(type)?.[1] ?? Infinity);
}

/** The maker that suits a column, from its type and its name. */
export function suggest(c: ColumnMeta, refers: boolean): Maker {
  const base: Maker = { id: 'word', min: 1, max: 1000, options: '', nulls: c.nullable ? 10 : 0 };
  const t = c.dataType.toLowerCase();
  const n = plain(c.name);
  // Lists and shapes have a syntax of their own.
  if (/\[\]|^array|^map|^tuple|range$|geometry|geography|^point|^polygon|bytea|blob|binary|xml|tsvector/.test(t)) return { ...base, id: c.nullable && !c.default ? 'null' : 'skip', nulls: 0 };
  if (refers) return { ...base, id: 'reference' };
  if (/identity|auto_increment|generated|autoincrement|computed/i.test(c.extra ?? '') || /nextval\(/i.test(c.default ?? '')) return { ...base, id: 'skip', nulls: 0 };
  const list = /^enum\((.*)\)$/i.exec(c.dataType)?.[1];
  if (list) return { ...base, id: 'list', options: [...list.matchAll(/'((?:[^']|'')*)'/g)].map((m) => m[1].replace(/''/g, "'")).join('\n') };
  if (/^tinyint\(1\)|^bool|^bit$|^bit\(1\)/.test(t)) return { ...base, id: 'bool' };
  if (/uuid|uniqueidentifier/.test(t)) return { ...base, id: 'uuid', nulls: 0 };
  if (/json/.test(t)) return { ...base, id: 'json' };
  if (/inet|cidr/.test(t)) return { ...base, id: 'ip' };
  if (/timestamp|datetime/.test(t)) return { ...base, id: 'datetime' };
  if (/^date/.test(t)) return { ...base, id: 'date' };
  if (/^time/.test(t)) return { ...base, id: 'time' };
  const size = /\((\d+)(?:\s*,\s*(\d+))?\)/.exec(t);
  if (/^number/.test(t) ? !Number(size?.[2] ?? (size ? 0 : 1)) : /int|serial/.test(t)) {
    if (c.primaryKey) return { ...base, id: 'sequence', nulls: 0 };
    return { ...base, id: 'int', max: /tinyint|int8$/.test(t) && !/^int8$/.test(t) ? 100 : /year|ano/.test(n) ? 2030 : 1000, min: /year|ano/.test(n) ? 1990 : 1 };
  }
  if (/numeric|decimal|number|float|double|real|money/.test(t)) {
    const whole = size ? Number(size[1]) - Number(size[2] ?? 0) : 9;
    return { ...base, id: 'decimal', max: Math.min(1000, 10 ** whole - 1), min: whole ? 1 : 0 };
  }
  if (/char|text|string|clob/.test(t)) {
    const named: [RegExp, MakerId][] = [[/e.?mail/, 'email'], [/phone|fone|celular|tel\b/, 'phone'], [/first.?name|primeiro/, 'first'], [/company|empresa|razao/, 'company'], [/product|produto|item/, 'product'], [/(user|full|customer|client)?.?(name|nome)$/, 'person'], [/city|cidade|municipio/, 'city'], [/^(uf|state|estado)$/, 'state'], [/country|pais/, 'country'], [/address|street|endereco|rua|logradouro/, 'street'], [/zip|cep|postal/, 'zip'], [/url|site|link/, 'url'], [/\bip\b|ip_/, 'ip'], [/colou?r|^cor$/, 'color'], [/uuid|guid/, 'uuid'], [/descri|note|obs|comment|title|titulo/, 'sentence']];
    return { ...base, id: named.find(([r]) => r.test(n))?.[1] ?? (/^(long|medium)?text|clob/.test(t) ? 'sentence' : 'word') };
  }
  return { ...base, id: c.nullable || c.default ? 'skip' : 'word' };
}

export function make(m: Maker, row: number, rnd: () => number, type: string, refs: Cell[] = []): Cell {
  // Always the same number of draws first, so changing one column leaves the others alone.
  if (m.id === 'null' || rnd() * 100 < m.nulls) return null;
  const pick = <T,>(l: readonly T[]) => l[Math.floor(rnd() * l.length)];
  const int = (a: number, b: number) => a + Math.floor(rnd() * (b - a + 1));
  const two = (n: number) => String(n).padStart(2, '0');
  const cap = (s: string) => s[0].toUpperCase() + s.slice(1);
  const words = (n: number) => Array.from({ length: n }, () => pick(WORD)).join(' ');
  const date = () => `${int(2020, 2026)}-${two(int(1, 12))}-${two(int(1, 28))}`;
  const time = () => `${two(int(0, 23))}:${two(int(0, 59))}:${two(int(0, 59))}`;
  const v = ((): Cell => {
    switch (m.id) {
      case 'sequence':
        return m.min + row;
      case 'int':
        return int(m.min, m.max);
      case 'decimal': {
        const places = Number(/,\s*(\d+)\)/.exec(type)?.[1] ?? 2);
        return (m.min + rnd() * (m.max - m.min)).toFixed(places);
      }
      case 'bool':
        return rnd() < 0.5;
      case 'date':
        return date();
      case 'datetime':
        return `${date()} ${time()}`;
      case 'time':
        return time();
      case 'uuid': {
        const h = Array.from({ length: 32 }, () => int(0, 15).toString(16));
        h[12] = '4';
        h[16] = pick(['8', '9', 'a', 'b']);
        return h.join('').replace(/^(.{8})(.{4})(.{4})(.{4})/, '$1-$2-$3-$4-');
      }
      case 'first':
        return pick(FIRST);
      case 'person':
        return `${pick(FIRST)} ${pick(LAST)}`;
      case 'email':
        // The row number keeps a unique column unique; example.com belongs to nobody.
        return `${plain(pick(FIRST))}.${plain(pick(LAST))}${row + 1}@example.com`;
      case 'phone':
        return `(${int(11, 99)}) 9${int(1000, 9999)}-${int(1000, 9999)}`;
      case 'city':
        return pick(CITY)[0];
      case 'state':
        return pick(CITY)[1];
      case 'country':
        return pick(COUNTRY);
      case 'street':
        return `Rua ${pick(FIRST)} ${pick(LAST)}, ${int(1, 2000)}`;
      case 'zip':
        return `${int(10000, 99999)}-${int(100, 999)}`;
      case 'company':
        return `${pick(LAST)} ${pick(COMPANY)}`;
      case 'product':
        return `${pick(THING)} ${pick(KINDOF)}`;
      case 'url':
        return `https://example.com/${pick(WORD).normalize('NFD').replace(/[\u0300-\u036f]/g, '')}/${row + 1}`;
      case 'ip':
        return `10.${int(0, 255)}.${int(0, 255)}.${int(1, 254)}`;
      case 'color':
        return `#${int(0, 0xffffff).toString(16).padStart(6, '0')}`;
      case 'word':
        return pick(WORD);
      case 'sentence':
        return cap(words(int(4, 9))) + '.';
      case 'text':
        return Array.from({ length: 4 }, () => cap(words(int(5, 10))) + '.').join(' ');
      case 'json':
        return JSON.stringify({ id: row + 1, tag: pick(WORD), ok: rnd() < 0.5 });
      case 'list': {
        const l = m.options.split('\n').filter(Boolean);
        return l.length ? pick(l) : null;
      }
      case 'reference':
        return refs.length ? pick(refs) : null;
      default:
        return null;
    }
  })();
  const most = limitOf(type);
  return typeof v === 'string' && [...v].length > most ? [...v].slice(0, most).join('') : v;
}
