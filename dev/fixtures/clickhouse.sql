CREATE DATABASE IF NOT EXISTS loja;
CREATE DATABASE `Banco Com Espaço`;

CREATE TABLE loja.clientes (
    id UInt32,
    nome String,
    cidade LowCardinality(String),
    atualizado DateTime
) ENGINE = ReplacingMergeTree(atualizado) ORDER BY id
COMMENT 'Clientes; a versão mais nova de cada id vence';

INSERT INTO loja.clientes SELECT number + 1, concat('Cliente ', toString(number + 1), if(number % 7 = 0, ' Ção 😀', '')),
    ['São Paulo', 'Recife', 'Porto Alegre'][number % 3 + 1], toDateTime('2026-01-01 00:00:00') + number
FROM numbers(5000);

CREATE TABLE loja.pedidos (
    id UInt64,
    cliente_id UInt32 COMMENT 'Referência a loja.clientes',
    status Enum8('novo' = 1, 'pago' = 2, 'enviado' = 3, 'cancelado' = 4),
    total Decimal(18, 2),
    feito_em DateTime64(3, 'America/Sao_Paulo'),
    tags Array(String),
    extra Map(String, String),
    ip IPv4,
    codigo UUID,
    obs Nullable(String),
    par Tuple(a Int32, b String),
    INDEX obs_idx obs TYPE bloom_filter GRANULARITY 4
) ENGINE = MergeTree
PARTITION BY toYYYYMM(feito_em)
ORDER BY (cliente_id, id);

INSERT INTO loja.pedidos SELECT
    number + 1, (number % 5000) + 1, toUInt8(number % 4 + 1), toDecimal64((number % 997) * 1.5, 2),
    toDateTime64('2026-01-01 00:00:00', 3, 'America/Sao_Paulo') + number * 61,
    if(number % 3 = 0, ['a', 'b;c'], []), map('canal', if(number % 2 = 0, 'site', 'loja')),
    toIPv4(concat('10.0.', toString(number % 256), '.', toString(number % 200))),
    generateUUIDv4(), if(number % 5 = 0, NULL, if(number % 11 = 0, 'linha 1\nlinha 2', 'ok')),
    (toInt32(number % 100), 'x')
FROM numbers(100000);

CREATE TABLE loja.numeros (
    u64 UInt64, i128 Int128, f Float64, d Decimal(38, 10), fs FixedString(4), b Bool, dt Date32
) ENGINE = MergeTree ORDER BY tuple();
INSERT INTO loja.numeros VALUES
    (18446744073709551615, -170141183460469231731687303715884105728, nan, 12345678901234567890.0123456789, 'ab', true, '1900-01-01'),
    (9007199254740993, 1, inf, 0.1, 'abcd', false, '2299-12-31');

CREATE VIEW loja.pedidos_resumo AS
SELECT cliente_id, count() AS pedidos, sum(total) AS total FROM loja.pedidos GROUP BY cliente_id;

CREATE TABLE loja.vendas_por_dia (dia Date, total Decimal(38, 2)) ENGINE = SummingMergeTree ORDER BY dia;
CREATE MATERIALIZED VIEW loja.vendas_por_dia_mv TO loja.vendas_por_dia AS
SELECT toDate(feito_em) AS dia, sum(total) AS total FROM loja.pedidos GROUP BY dia;

CREATE DICTIONARY loja.clientes_dic (id UInt32, nome String, cidade String)
PRIMARY KEY id
SOURCE(CLICKHOUSE(DB 'loja' TABLE 'clientes' USER 'sonda' PASSWORD 'sonda'))
LIFETIME(MIN 300 MAX 600)
LAYOUT(HASHED());

CREATE TABLE `Banco Com Espaço`.`Tabela "Estranha"` (`Coluna Com Espaço` String, `ação` Int32, `x;y` String)
ENGINE = MergeTree ORDER BY tuple();
INSERT INTO `Banco Com Espaço`.`Tabela "Estranha"` VALUES ('olá; mundo', 1, 'a;b');

CREATE FUNCTION dobro AS (x) -> x * 2;
