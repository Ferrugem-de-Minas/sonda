/** The conversation with Claude, in English, and the place apart where its program runs. */
import { runInWorker } from '../extensionHost';
import type { Kind } from './source';
import { FIELD_TYPES, type Output, type Spec } from './spec';

const SHAPE = `{"table": "snake_case_name", "start": 3, "numbers": "comma" | "dot", "dates": "dmy" | "mdy" | "ymd", "fields": [{"name": "snake_case", "type": ${FIELD_TYPES.map((t) => `"${t}"`).join(' | ')}, "from": [0], "fillDown": false}]}`;

const SPEC_RULES = `The specification says what the table is:
${SHAPE}
- "start" is the number, in the list of lines, of the first line with data, after titles and headers.
- One field for each column of the file that has data, in the same order, named after its header, in the language of the header, without accents. "from" has the column or columns of the file it comes from, counting from 0. A column that holds two things may become two fields.
- "numbers" says how the file writes decimals: "comma" for 1.234,56 and "dot" for 1,234.56. "dates" says the order of its dates.
- Codes are "text", even when they only have digits: documents (CPF, CNPJ), phone numbers, postal codes, barcodes, account numbers and anything with zeros at the left or more than 15 digits. Use "integer" and "decimal" only for amounts, quantities and plain ids.
- "fillDown" is true only when a value is written once and left blank in the lines below that belong to it.`;

const CODE_RULES = `The program is the body of a JavaScript function that receives "cells", the texts of one line (an array of strings, one for each column of the file, already with "fillDown" applied), and returns an object with every field of the specification:
- text: a string, cleaned of spaces to spare, never translated, abbreviated or completed; only the zeros at the left that the spreadsheet lost may be put back (a CPF has 11 digits, a CNPJ 14);
- integer and decimal: a string such as "-1234.56", with a dot and no separators, never a JavaScript number;
- date: "YYYY-MM-DD"; datetime: "YYYY-MM-DD HH:MM:SS"; boolean: true or false;
- null when the cell is empty or says there is no value.
For a line that is not a row of the table (a total, a repeated header, a note, a blank line) or that has a value that can't be read, it returns {skip: "short reason"}. Never guess, never invent a value, never drop one in silence: every cell is compared with the result.
No imports, no network, no state kept between lines.`;

/** Lines as Claude reads them: their number and their cells. */
const show = (lines: { at: number; cells: string[] }[]) =>
  lines
    .map((l) => {
      const most = l.cells.length === 1 ? 600 : 160;
      return `${l.at}: ${JSON.stringify(l.cells.map((c) => (c.length > most ? `${c.slice(0, most)}…` : c)))}`;
    })
    .join('\n');

const KINDS: Record<Kind, string> = {
  table: '',
  json: 'It is a file of JSON objects: line 0 has the paths of the keys, and each other line the values of an object, with an empty text where the key is missing. Lists stay as JSON text.',
  text: 'It has no columns: each line is a single cell with its whole text, so "from" is always [0] and the program takes each value out of the text. A field that is not in a line is null.',
};

export interface Trouble {
  at: number;
  cells: string[];
  problem: string;
}
export interface Ask {
  file: string;
  total: number;
  kind: Kind;
  sample: { at: number; cells: string[] }[];
  /** What the person asked for, in their words. */
  wish: string;
  language?: string;
  /** Already accepted: only the program is written. */
  fixed?: Spec;
  /** The attempt before and what the app found wrong in it. */
  last?: { spec?: Spec; code?: string; error?: string; troubles: Trouble[]; more: number };
}

export function promptFor(a: Ask): string {
  const spec = (s: Spec) => JSON.stringify({ table: s.table, start: s.start, numbers: s.numbers, dates: s.dates, fields: s.fields.map((f) => ({ name: f.key, type: f.type, from: f.from, fillDown: !!f.fillDown })) });
  return [
    `Turn the lines of the file ${JSON.stringify(a.file)} into the rows of a table. It has ${a.total} lines; some of them are below, each with its number.`,
    KINDS[a.kind],
    show(a.sample),
    a.wish.trim() && `The person asks: ${a.wish.trim()}`,
    a.fixed ? `The specification is fixed and can't change:\n${spec(a.fixed)}` : SPEC_RULES,
    CODE_RULES,
    a.language && `Write the reasons of the skipped lines in ${a.language}.`,
    a.last &&
      [
        'Your last answer was not accepted.',
        a.last.spec && !a.fixed && `Its specification:\n${spec(a.last.spec)}`,
        a.last.code && `Its program:\n\`\`\`js\n${a.last.code}\n\`\`\``,
        a.last.error && `Error: ${a.last.error}`,
        a.last.troubles.length && `Lines whose result doesn't match the file${a.last.more ? ` (and ${a.last.more} more)` : ''}:\n${a.last.troubles.map((t) => `${show([t])}\n   ${t.problem}`).join('\n')}`,
        a.fixed ? '' : "Correct what is wrong. Don't weaken the specification only to be accepted: an amount is never text.",
      ]
        .filter(Boolean)
        .join('\n\n'),
    a.fixed ? 'Answer with one ```js block with the program.' : 'Answer with one ```json block with the specification and one ```js block with the program.',
  ]
    .filter(Boolean)
    .join('\n\n');
}

/** What Claude wrote, taken out of its answer. */
export function readAnswer(text: string, fixed?: Spec): { spec: Spec; code: string } {
  const block = (lang: string) => new RegExp(`\`\`\`(?:${lang})\\b[^\\n]*\\n([\\s\\S]*?)\`\`\``, 'i').exec(text)?.[1].trim();
  let code = block('js|javascript|typescript|ts');
  if (!code) throw new Error('the answer has no program');
  // It may come as a whole function instead of a body.
  const whole = /^(?:(?:const|let|var)\s+\w+\s*=\s*)?(?:function\s*\w*\s*\(\s*cells\s*\)|\(?\s*cells\s*\)?\s*=>)\s*\{([\s\S]*)\}\s*;?\s*$/.exec(code);
  if (whole) code = whole[1].trim();
  if (fixed) return { spec: fixed, code };
  const json = block('json');
  if (!json) throw new Error('the answer has no specification');
  const s = JSON.parse(json) as Spec;
  if (Array.isArray(s.fields)) s.fields = s.fields.map((f) => ({ name: f?.name, key: f?.name, type: f?.type, from: f?.from, ...(f?.fillDown === true && { fillDown: true }) }));
  return { spec: s, code };
}

/** What each line became, or the error the program gave in it. */
export type Ran = { out: Output } | { error: string };

/** Runs the program over the lines, in a worker without network, files, storage or the rest of the app. */
export async function runProgram(code: string, lines: string[][]): Promise<Ran[]> {
  let answer: string | null = null;
  const script = `sonda.command('extract', async (lines) => {
  const extract = (cells) => { 'use strict';
${code}
  };
  const out = [];
  for (const cells of lines) {
    try { out.push({ out: extract([...cells]) ?? null }); } catch (e) { out.push({ error: String((e && e.message) || e).slice(0, 200) }); }
  }
  await sonda.save(JSON.stringify(out));
});`;
  const job = runInWorker(script, 'extract', lines, '"', async (method, args) => {
    if (method !== 'save') throw new Error(`there is no sonda.${method}`);
    answer = String(args[0]);
  });
  await job.done;
  const ran = answer === null ? null : (JSON.parse(answer) as Ran[]);
  if (!Array.isArray(ran) || ran.length !== lines.length) throw new Error('the program did not answer for every line');
  return ran;
}
