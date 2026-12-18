PRAGMA foreign_keys = ON;
CREATE TABLE clientes (
  id INTEGER PRIMARY KEY,
  nome TEXT NOT NULL,
  email TEXT UNIQUE COLLATE NOCASE,
  criado_em TEXT DEFAULT (datetime('now')),
  saldo REAL,
  foto BLOB,
  nome_maiusculo TEXT GENERATED ALWAYS AS (upper(nome)) VIRTUAL
);
CREATE TABLE pedidos (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  cliente_id INTEGER NOT NULL REFERENCES clientes(id) ON DELETE CASCADE,
  total NUMERIC,
  obs
);
CREATE INDEX pedidos_cliente ON pedidos(cliente_id, total DESC);
CREATE INDEX pedidos_expr ON pedidos(lower(obs));
CREATE TABLE "tabela [estranha]" ([coluna;x] TEXT, `ação` INTEGER);
INSERT INTO "tabela [estranha]" VALUES ('a;b', 1);
CREATE VIEW resumo AS SELECT c.nome, count(p.id) AS pedidos FROM clientes c LEFT JOIN pedidos p ON p.cliente_id = c.id GROUP BY c.id;
CREATE TRIGGER pedidos_obs AFTER INSERT ON pedidos WHEN NEW.obs IS NULL
BEGIN
  UPDATE pedidos SET obs = CASE WHEN NEW.total > 100 THEN 'grande' ELSE 'pequeno' END WHERE id = NEW.id;
END;
WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 2000)
INSERT INTO clientes (nome, email, saldo, foto) SELECT 'Cliente ' || n || CASE WHEN n % 7 = 0 THEN ' Ção 😀' ELSE '' END, 'c' || n || '@ex.com', n * 1.25, CASE WHEN n % 10 = 0 THEN x'89504E47' END FROM seq;
WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 8000)
INSERT INTO pedidos (cliente_id, total, obs) SELECT 1 + n % 2000, (n % 997) * 1.5, CASE WHEN n % 3 = 0 THEN 'mixed ' || n WHEN n % 5 = 0 THEN n ELSE NULL END FROM seq;
