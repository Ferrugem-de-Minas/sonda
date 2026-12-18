-- Banco de teste com tipos e nomes chatos de propósito.
CREATE EXTENSION IF NOT EXISTS citext;
CREATE SCHEMA loja;
COMMENT ON SCHEMA loja IS 'Loja de exemplo';
CREATE SCHEMA "Esquema Com Espaço";
CREATE TYPE loja.status_pedido AS ENUM ('novo', 'pago', 'enviado', 'cancelado');

CREATE TABLE loja.clientes (
    id bigint GENERATED ALWAYS AS IDENTITY PRIMARY KEY,
    nome text NOT NULL,
    email citext UNIQUE,
    criado_em timestamptz NOT NULL DEFAULT now(),
    nascimento date,
    ativo boolean NOT NULL DEFAULT true,
    preferencias jsonb DEFAULT '{}'::jsonb,
    tags text[] DEFAULT '{}'
);
COMMENT ON TABLE loja.clientes IS 'Clientes cadastrados';
COMMENT ON COLUMN loja.clientes.email IS 'E-mail sem diferenciar maiúsculas';

CREATE TABLE loja.produtos (
    id serial PRIMARY KEY,
    sku varchar(32) NOT NULL UNIQUE,
    nome text NOT NULL,
    preco numeric(12,2) NOT NULL CHECK (preco >= 0),
    peso_kg real,
    foto bytea,
    dimensoes int[],
    preco_com_imposto numeric(12,2) GENERATED ALWAYS AS (preco * 1.17) STORED
);

CREATE TABLE loja.pedidos (
    id bigserial PRIMARY KEY,
    cliente_id bigint NOT NULL REFERENCES loja.clientes(id) ON DELETE CASCADE,
    status loja.status_pedido NOT NULL DEFAULT 'novo',
    total money,
    prazo interval,
    ip inet,
    feito_em timestamp(3) without time zone DEFAULT now(),
    entrega tstzrange,
    codigo uuid DEFAULT gen_random_uuid()
);
CREATE INDEX pedidos_cliente_idx ON loja.pedidos (cliente_id, feito_em DESC);
CREATE INDEX pedidos_status_parcial ON loja.pedidos (status) WHERE status <> 'cancelado';

CREATE TABLE loja.itens_pedido (
    pedido_id bigint REFERENCES loja.pedidos(id) ON UPDATE CASCADE ON DELETE CASCADE,
    produto_id int REFERENCES loja.produtos(id) ON DELETE RESTRICT,
    quantidade int NOT NULL DEFAULT 1,
    PRIMARY KEY (pedido_id, produto_id)
);

CREATE TABLE "Esquema Com Espaço"."Tabela ""Estranha""" (
    "Coluna Com Espaço" text,
    "ação" int,
    "select" bit varying(16),
    "x;y" char(3)
);
INSERT INTO "Esquema Com Espaço"."Tabela ""Estranha""" VALUES ('olá; mundo', 1, B'1011', 'a;b');

CREATE VIEW loja.pedidos_resumo AS
  SELECT c.nome, count(p.id) AS pedidos, sum(p.total) AS total
  FROM loja.clientes c LEFT JOIN loja.pedidos p ON p.cliente_id = c.id
  GROUP BY c.nome;
CREATE MATERIALIZED VIEW loja.vendas_por_dia AS
  SELECT date_trunc('day', feito_em) AS dia, count(*) AS pedidos FROM loja.pedidos GROUP BY 1;

CREATE TABLE loja.eventos (id bigint, quando date NOT NULL, dados jsonb) PARTITION BY RANGE (quando);
CREATE TABLE loja.eventos_2026 PARTITION OF loja.eventos FOR VALUES FROM ('2026-01-01') TO ('2027-01-01');

CREATE FUNCTION loja.total_cliente(p_cliente bigint) RETURNS money LANGUAGE sql STABLE AS $$
  SELECT coalesce(sum(total), 0::money) FROM loja.pedidos WHERE cliente_id = p_cliente; -- ; dentro do corpo
$$;
CREATE PROCEDURE loja.cancelar(p_id bigint) LANGUAGE plpgsql AS $body$
BEGIN
  UPDATE loja.pedidos SET status = 'cancelado' WHERE id = p_id;
END;
$body$;
CREATE SEQUENCE loja.numero_nota START 1000;

INSERT INTO loja.clientes (nome, email, nascimento, ativo, preferencias, tags)
SELECT 'Cliente ' || g || CASE WHEN g % 7 = 0 THEN ' Ção 😀' ELSE '' END,
       'cliente' || g || '@exemplo.com',
       date '1970-01-01' + (g * 37 % 18000),
       g % 5 <> 0,
       jsonb_build_object('newsletter', g % 2 = 0, 'tema', CASE WHEN g % 3 = 0 THEN 'escuro' ELSE 'claro' END),
       ARRAY['vip', 'g' || (g % 4)]
FROM generate_series(1, 5000) g;
INSERT INTO loja.clientes (nome, email) VALUES ('Sem nascimento', NULL);

INSERT INTO loja.produtos (sku, nome, preco, peso_kg, foto, dimensoes)
SELECT 'SKU-' || lpad(g::text, 5, '0'), 'Produto ' || g, round((random() * 900 + 10)::numeric, 2),
       (g % 13) * 0.25, CASE WHEN g % 10 = 0 THEN decode('89504e470d0a1a0a', 'hex') END, ARRAY[g % 30, g % 20, g % 10]
FROM generate_series(1, 300) g;

INSERT INTO loja.pedidos (cliente_id, status, total, prazo, ip, feito_em, entrega)
SELECT 1 + (g % 5000), (ARRAY['novo','pago','enviado','cancelado'])[1 + g % 4]::loja.status_pedido,
       (g % 997) * 1.5, make_interval(days => g % 15, hours => g % 24), ('10.0.' || (g % 255) || '.' || (g % 200))::inet,
       timestamp '2026-01-01' + g * interval '17 minutes',
       tstzrange(timestamptz '2026-02-01' + g * interval '1 hour', timestamptz '2026-02-03' + g * interval '1 hour')
FROM generate_series(1, 20000) g;
INSERT INTO loja.itens_pedido SELECT p.id, 1 + (p.id % 300), 1 + (p.id % 5) FROM loja.pedidos p;
INSERT INTO loja.eventos VALUES (1, '2026-03-04', '{"a": [1, 2, {"b": null}]}');

-- Tabela grande para testar paginação.
CREATE TABLE public.grande AS SELECT g AS id, md5(g::text) AS hash, g * 1.0001 AS valor, 9007199254740993 + g AS bigint_grande
FROM generate_series(1, 1000000) g;
ANALYZE;
REFRESH MATERIALIZED VIEW loja.vendas_por_dia;
