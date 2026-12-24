import { expect, it } from 'vitest';
import type { ErLink } from '../../api/generated/ErLink';
import type { ErTable } from '../../api/generated/ErTable';
import { boundsOf, boxesIn, columnAt, edgesIn, edgesOf, HEAD, ROW, rowY, shapesOf } from './geometry';

const col = (name: string, extra = {}) => ({ name, dataType: 'int', nullable: false, primaryKey: false, foreignKey: false, unique: false, ...extra });
const tables = [
  { name: 'customers', kind: 'table', rowEstimate: 1500, columns: [col('id', { primaryKey: true }), col('name')] },
  { name: 'orders', kind: 'table', rowEstimate: 3, columns: [col('id', { primaryKey: true }), col('customer_id', { foreignKey: true }), col('total')] },
  { name: 'report', kind: 'view', rowEstimate: null, columns: [col('id')] },
] as unknown as ErTable[];
const links = [{ name: 'fk', from: 'orders', to: 'customers', fromColumns: ['customer_id'], toColumns: ['id'] }] as unknown as ErLink[];
const fonts = { head: '13px a', mono: '12px b' };
const pos = { customers: { x: 0, y: 0 }, orders: { x: 600, y: 100 }, report: { x: 0, y: 5000 } };
const shapes = shapesOf(tables, 'all', fonts);

it('shows every column, only the keys or none', () => {
  expect(shapes.get('orders')!.cols).toHaveLength(3);
  expect(shapesOf(tables, 'keys', fonts).get('orders')!.cols.map((c) => c.name)).toEqual(['id', 'customer_id']);
  expect(shapesOf(tables, 'none', fonts).get('orders')!.h).toBe(HEAD);
  expect(boundsOf(new Map(), pos)).toBeNull();
});
it('draws a link between the facing sides, at the height of its columns', () => {
  const [e] = edgesOf(links, shapes, pos);
  expect(e.a).toEqual({ x: 600, y: rowY(shapes, pos, 'orders', 'customer_id'), dir: -1 });
  expect(e.b).toEqual({ x: shapes.get('customers')!.w, y: rowY(shapes, pos, 'customers', 'id'), dir: 1 });
});
it('finds the column under the pointer; the header means the key', () => {
  expect(columnAt(shapes, pos, 610, 100 + HEAD + 5 + ROW * 1.5)).toEqual({ table: 'orders', col: 'customer_id' });
  expect(columnAt(shapes, pos, 10, 10)).toEqual({ table: 'customers', col: 'id' });
  expect(columnAt(shapes, pos, 10, 5010)).toBeNull();
  expect(columnAt(shapes, pos, 400, 400)).toBeNull();
});
it('draws only what shows, keeping the chosen table and cutting the lines', () => {
  const r = { x1: 0, y1: 0, x2: 300, y2: 300 };
  expect(boxesIn(shapes, pos, r, [null]).map((s) => s.t.name)).toEqual(['customers']);
  expect(boxesIn(shapes, pos, r, ['orders']).map((s) => s.t.name)).toEqual(['customers', 'orders']);
  const all = edgesOf(links, shapes, pos);
  expect(edgesIn(all, { x1: -10, y1: -10, x2: 2000, y2: 2000 }, 1)).toEqual(all);
  expect(edgesIn(all, r, 1)[0].d).not.toBe(all[0].d);
  expect(edgesIn(all, { x1: 3000, y1: 3000, x2: 4000, y2: 4000 }, 1)).toEqual([]);
});
