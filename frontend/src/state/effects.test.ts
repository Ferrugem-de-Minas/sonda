import { expect, it } from 'vitest';

const files = import.meta.glob('../**/*.svelte', { query: '?raw', import: 'default', eager: true }) as Record<string, string>;

/** The text from an opening brace to the one that closes it. */
function block(s: string, from: number): string {
  let depth = 0;
  for (let i = s.indexOf('{', from); i < s.length; i++) {
    if (s[i] === '{') depth++;
    if (s[i] === '}' && --depth === 0) return s.slice(from, i + 1);
  }
  return s.slice(from);
}

// An effect that starts with a function reading and changing the same $state runs again
// when it ends, forever: a dashboard once read its databases a hundred times a second.
it('no effect starts a reading that wakes it up again', () => {
  const loops: string[] = [];
  for (const [path, s] of Object.entries(files)) {
    for (const e of s.matchAll(/\$effect\(\(\) => \{/g)) {
      const body = block(s, e.index).replace(/untrack\(\(\) => .*/g, '').replace(/set(Interval|Timeout)\(.*/g, '');
      for (const [, name] of body.matchAll(/(?<![.\w])(\w+)\(/g)) {
        const at = s.search(new RegExp(`async function ${name}\\(`));
        if (at < 0) continue;
        const f = block(s, at);
        // What is read before the first wait is what the effect follows.
        const early = f.split('await ')[0];
        for (const [, v] of early.matchAll(/if \((\w+)\b/g)) if (new RegExp(`let ${v} = \\$state`).test(s) && new RegExp(`\\b${v} = `).test(f)) loops.push(`${path}: ${name} follows ${v}`);
      }
    }
  }
  expect(Object.keys(files).length).toBeGreaterThan(50);
  expect(loops).toEqual([]);
});
