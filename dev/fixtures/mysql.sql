SET NAMES utf8mb4;
SET SESSION cte_max_recursion_depth = 100000;
CREATE DATABASE IF NOT EXISTS loja CHARACTER SET utf8mb4 COLLATE utf8mb4_0900_ai_ci;
USE loja;
CREATE TABLE clientes (
  id INT UNSIGNED AUTO_INCREMENT PRIMARY KEY,
  nome VARCHAR(120) NOT NULL COMMENT 'Nome completo',
  email VARCHAR(190) UNIQUE,
  criado_em DATETIME(3) NOT NULL DEFAULT CURRENT_TIMESTAMP(3),
  nascimento DATE NULL,
  ativo TINYINT(1) NOT NULL DEFAULT 1,
  preferencias JSON,
  saldo DECIMAL(14,4) DEFAULT 0,
  flags BIT(5) DEFAULT b'00101',
  avatar BLOB,
  categoria ENUM('bronze','prata','ouro') DEFAULT 'bronze',
  ano_inicio YEAR
) COMMENT='Clientes da loja';
CREATE TABLE pedidos (
  id BIGINT AUTO_INCREMENT PRIMARY KEY,
  cliente_id INT UNSIGNED NOT NULL,
  total DECIMAL(12,2) NOT NULL,
  feito_em TIMESTAMP NULL DEFAULT CURRENT_TIMESTAMP,
  obs TEXT,
  INDEX idx_cliente_data (cliente_id, feito_em),
  CONSTRAINT fk_pedido_cliente FOREIGN KEY (cliente_id) REFERENCES clientes(id) ON DELETE CASCADE ON UPDATE RESTRICT
);
CREATE TABLE `tabela com espaço` (`coluna;estranha` VARCHAR(10), `ação` INT, grande BIGINT UNSIGNED);
INSERT INTO `tabela com espaço` VALUES ('a;b', 1, 18446744073709551615);
CREATE VIEW resumo AS SELECT c.nome, COUNT(p.id) pedidos, SUM(p.total) total FROM clientes c LEFT JOIN pedidos p ON p.cliente_id = c.id GROUP BY c.nome;

INSERT INTO clientes (nome, email, nascimento, ativo, preferencias, saldo, avatar, categoria, ano_inicio)
WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 3000)
SELECT CONCAT('Cliente ', n, IF(n % 7 = 0, ' Ção 😀', '')), CONCAT('cliente', n, '@exemplo.com'),
       DATE_ADD('1970-01-01', INTERVAL (n * 37 % 18000) DAY), n % 5 <> 0,
       JSON_OBJECT('newsletter', n % 2 = 0, 'tema', IF(n % 3 = 0, 'escuro', 'claro')),
       n * 1.2345, IF(n % 10 = 0, UNHEX('89504E470D0A1A0A'), NULL), ELT(1 + n % 3, 'bronze', 'prata', 'ouro'), 2000 + n % 26
FROM seq;
SET SESSION cte_max_recursion_depth = 20000;
INSERT INTO pedidos (cliente_id, total, feito_em, obs)
WITH RECURSIVE seq(n) AS (SELECT 1 UNION ALL SELECT n + 1 FROM seq WHERE n < 10000)
SELECT 1 + n % 3000, (n % 997) * 1.5, TIMESTAMP('2026-01-01') + INTERVAL n * 17 MINUTE, IF(n % 9 = 0, 'linha 1\nlinha 2', NULL) FROM seq;

DELIMITER //
CREATE PROCEDURE total_cliente(IN p_id INT)
BEGIN
  SELECT SUM(total) FROM pedidos WHERE cliente_id = p_id;
END //
CREATE TRIGGER clientes_nome BEFORE INSERT ON clientes FOR EACH ROW
BEGIN
  IF NEW.nome = '' THEN SET NEW.nome = 'Sem nome'; END IF;
END //
DELIMITER ;
