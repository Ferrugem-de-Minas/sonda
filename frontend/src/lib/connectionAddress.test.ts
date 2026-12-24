import { expect, it } from 'vitest';
import type { DriverStatus } from '../api/generated/DriverStatus';
import { fillAddress, readAddress, readJdbc } from './connectionAddress';

it('reads the addresses people paste', () => {
  expect(readAddress('postgres://ana:a%40b@db.example.com/shop?sslmode=require')).toEqual({ driver: 'postgres', fields: { host: 'db.example.com', port: 5432, user: 'ana', password: 'a@b', database: 'shop', sslMode: 'require', name: 'shop' } });
  expect(readAddress('mariadb://root@localhost:3307/')).toMatchObject({ driver: 'mysql', fields: { port: 3307, user: 'root', database: '', name: 'localhost' } });
  expect(readAddress('sqlite:///home/ana/my%20shop.db')).toEqual({ driver: 'sqlite', fields: { file: '/home/ana/my shop.db', name: 'my shop.db' } });
  expect(readAddress('what is this')).toBeNull();
  expect(readAddress('https://example.com/')).toBeNull();
});
it('knows ClickHouse by its HTTP address, and HTTPS by its port', () => {
  expect(readAddress('http://10.0.0.1:8123/?database=events')).toMatchObject({ driver: 'clickhouse', fields: { port: 8123, sslMode: 'disable', database: 'events' } });
  expect(readAddress('clickhouse://h/events?secure=true')).toMatchObject({ fields: { port: 8443, sslMode: 'verify-full' } });
  expect(readAddress('https://h.example.com', 'clickhouse')).toMatchObject({ driver: 'clickhouse', fields: { port: 8443 } });
});
it('takes the account from the parameters of a JDBC address', () => {
  expect(readAddress('jdbc:postgresql://db:5433/shop?user=ana&password=x')).toMatchObject({ driver: 'postgres', fields: { host: 'db', port: 5433, user: 'ana', password: 'x' } });
  expect(readAddress('jdbc:sqlite:/tmp/a.db')).toMatchObject({ driver: 'sqlite', fields: { file: '/tmp/a.db' } });
});
it('finds the driver of any other JDBC address', () => {
  const oracle = { id: 'oracle', url: 'jdbc:oracle:thin:@//{host}:{port}[/{database}]' } as DriverStatus;
  expect(readJdbc('jdbc:oracle:thin:@//db:1521/XE', [oracle])).toEqual({ driver: oracle, host: 'db', port: 1521 });
  expect(readJdbc('jdbc:other:x', [oracle])).toBeNull();
  expect(fillAddress(oracle.url, { host: 'db', port: '1521', database: '' })).toBe('jdbc:oracle:thin:@//db:1521');
  expect(fillAddress(oracle.url, { host: 'db', port: '1521', database: 'XE' })).toBe('jdbc:oracle:thin:@//db:1521/XE');
});
