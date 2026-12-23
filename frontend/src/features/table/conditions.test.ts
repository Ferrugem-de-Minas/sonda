import { expect, it } from 'vitest';
import { conditions, unwrap } from './conditions';

it('splits only what can be removed without changing the rest', () => {
  expect(conditions('')).toEqual([]);
  expect(conditions("status = 'a and b' and total > 1")).toEqual(["status = 'a and b'", 'total > 1']);
  expect(conditions('((a = 1) AND b = 2) AND c IS NULL')).toEqual(['(a = 1)', 'b = 2', 'c IS NULL']);
  expect(conditions('a between 1 and 2 and b = 3')).toEqual(['a between 1 and 2', 'b = 3']);
  expect(conditions('(a = 1 OR b = 2) AND c = 3')).toEqual(['(a = 1 OR b = 2)', 'c = 3']);
  expect(conditions('case when a and b then 1 else 0 end = 1 and c')).toEqual(['case when a and b then 1 else 0 end = 1', 'c']);
  expect(conditions("nome = 'it''s' and \"and\" = 1")).toEqual(["nome = 'it''s'", '"and" = 1']);
});

it('keeps in one piece what it does not understand', () => {
  for (const w of ['a = 1 or b = 2 and c = 3', 'a || b and c', "a = 'x\\' and b' and c", 'a = 1 -- and b', "a = 'x and b", 'a) and (b', 'a and']) expect(conditions(w)).toEqual([w]);
});

it('takes off only the parentheses around everything', () => {
  expect(unwrap('(a or b)')).toBe('a or b');
  expect(unwrap('(a) or (b)')).toBe('(a) or (b)');
  expect(unwrap("(a = ')')")).toBe("a = ')'");
});
