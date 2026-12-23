package io.github.ferrugemdeminas.sonda;

import java.sql.Connection;
import java.sql.DatabaseMetaData;
import java.sql.ResultSet;
import java.sql.SQLException;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.LinkedHashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.TreeMap;

/** Schemas, tables, columns and keys, as {@link DatabaseMetaData} tells them. */
final class Tree {
    private static final int MOST_CATALOGS = 200;

    private final Connection connection;
    private final DatabaseMetaData meta;
    private final Names names;

    Tree(Connection connection, Names names) throws SQLException {
        this.connection = connection;
        this.meta = connection.getMetaData();
        this.names = names;
    }

    List<Object> schemas() throws SQLException {
        Set<String> out = new LinkedHashSet<>();
        if (names.schemas && !names.both) {
            try (ResultSet rs = meta.getSchemas()) {
                while (rs.next()) out.add(names.write(null, rs.getString(1)));
            }
        } else if (names.schemas) {
            if (names.current != null) schemasOf(names.current, out);
            for (String catalog : catalogs()) if (!catalog.equals(names.current)) schemasOf(catalog, out);
            if (out.isEmpty()) {
                try (ResultSet rs = meta.getSchemas()) {
                    while (rs.next()) out.add(names.write(null, rs.getString(1)));
                }
            }
        } else {
            for (String catalog : catalogs()) out.add(names.write(catalog, null));
        }
        // A database with neither (CSV files, some embedded ones) has one
        // nameless place.
        if (out.isEmpty()) out.add("");
        return new ArrayList<>(out);
    }

    private List<String> catalogs() throws SQLException {
        List<String> out = new ArrayList<>();
        try (ResultSet rs = meta.getCatalogs()) {
            while (rs.next() && out.size() < MOST_CATALOGS) {
                String name = rs.getString(1);
                if (name != null && !name.isEmpty()) out.add(name);
            }
        }
        return out;
    }

    /** A catalog that can't be read (offline, no permission) is left out. */
    private void schemasOf(String catalog, Set<String> out) {
        try (ResultSet rs = meta.getSchemas(catalog, null)) {
            while (rs.next()) {
                String owner = rs.getString(2);
                // Drivers that ignore the filter still name the catalog.
                if (owner != null && !owner.isEmpty() && !owner.equalsIgnoreCase(catalog)) continue;
                out.add(names.write(catalog, rs.getString(1)));
            }
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            // Left out.
        }
    }

    /** Name, kind, comment and detail of each object. */
    List<Object> objects(String place) throws SQLException {
        Names.Place p = names.read(place);
        List<Object> out = new ArrayList<>();
        Set<String> seen = new LinkedHashSet<>();
        try (ResultSet rs = meta.getTables(p.catalog, like(p.schema), "%", null)) {
            while (rs.next()) {
                if (!same(p.schema, rs.getString(2))) continue;
                String name = rs.getString(3);
                String type = rs.getString(4);
                String kind = kind(type);
                if (name == null || kind == null || name.startsWith("BIN$") || !seen.add(kind + " " + name)) continue;
                out.add(entry(name, kind, text(rs, 5), detail(type)));
            }
        }
        code(out, seen, p, true);
        code(out, seen, p, false);
        return out;
    }

    /** Functions or procedures; many drivers don't list them, which is fine. */
    private void code(List<Object> out, Set<String> seen, Names.Place p, boolean functions) {
        try (ResultSet rs = functions ? meta.getFunctions(p.catalog, like(p.schema), "%") : meta.getProcedures(p.catalog, like(p.schema), "%")) {
            while (rs != null && rs.next()) {
                String name = rs.getString(3);
                if (name == null || !same(p.schema, rs.getString(2))) continue;
                // SQL Server writes the number of the version after the name.
                int version = name.lastIndexOf(';');
                if (version > 0) name = name.substring(0, version);
                boolean function = functions;
                if (!functions && number(rs, 8) == DatabaseMetaData.procedureReturnsResult) function = true;
                if (seen.contains("function " + name) || !seen.add((function ? "function " : "procedure ") + name)) continue;
                String package_ = p.schema != null && names.schemas && !names.both ? text(rs, 1) : null;
                out.add(entry(name, function ? "function" : "procedure", text(rs, 7), package_ == null || package_.isEmpty() ? null : package_));
            }
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            // Not supported by this driver.
        }
    }

    private static List<Object> entry(String name, String kind, String comment, String detail) {
        List<Object> row = new ArrayList<>();
        row.add(name);
        row.add(kind);
        row.add(comment == null || comment.isBlank() ? null : comment);
        row.add(detail);
        return row;
    }

    private static String kind(String type) {
        String t = type == null ? "TABLE" : type.toUpperCase(Locale.ROOT);
        if (t.contains("INDEX") || t.contains("TYPE")) return null;
        if (t.contains("SEQUENCE")) return "sequence";
        if (t.contains("SYSTEM")) return "system";
        if (t.contains("MATERIALIZED")) return "matview";
        if (t.contains("VIEW")) return "view";
        if (t.contains("FOREIGN") || t.contains("EXTERNAL")) return "foreign";
        return "table";
    }

    private static String detail(String type) {
        if (type == null) return null;
        String t = type.toUpperCase(Locale.ROOT);
        if (t.contains("SYNONYM") || t.contains("ALIAS") || t.contains("NICKNAME") || t.contains("TEMPORARY")) return type.toLowerCase(Locale.ROOT);
        return null;
    }

    /** Everything the table screen shows, or null when it doesn't exist. */
    Map<String, Object> table(String place, String name) throws SQLException {
        Names.Place p = names.read(place);
        Map<String, Object> out = new LinkedHashMap<>();
        boolean found = false;
        try (ResultSet rs = meta.getTables(p.catalog, like(p.schema), like(name), null)) {
            while (rs.next()) {
                if (!name.equals(rs.getString(3)) || !same(p.schema, rs.getString(2))) continue;
                String kind = kind(rs.getString(4));
                if (kind == null) continue;
                out.put("kind", kind);
                out.put("comment", text(rs, 5));
                found = true;
                break;
            }
        }
        List<Object> columns = new ArrayList<>();
        try (ResultSet rs = meta.getColumns(p.catalog, like(p.schema), like(name), "%")) {
            while (rs.next()) {
                if (!name.equals(rs.getString(3)) || !same(p.schema, rs.getString(2))) continue;
                List<Object> c = new ArrayList<>();
                // In the order of the columns: some drivers read them only once.
                String column = rs.getString(4);
                int type = (int) number(rs, 5);
                String typeName = rs.getString(6);
                long size = number(rs, 7);
                Long digits = maybe(rs, 9);
                long nullable = number(rs, 11);
                String comment = text(rs, 12);
                String value = text(rs, 13);
                c.add(column);
                c.add(Types.write(type, typeName, size, digits));
                c.add(nullable != DatabaseMetaData.columnNoNulls);
                c.add(value);
                c.add(comment == null || comment.isBlank() ? null : comment);
                c.add("YES".equalsIgnoreCase(named(rs, "IS_AUTOINCREMENT")) ? "IDENTITY"
                        : "YES".equalsIgnoreCase(named(rs, "IS_GENERATEDCOLUMN")) ? "GENERATED" : null);
                columns.add(c);
            }
        }
        if (!found && columns.isEmpty()) return null;
        out.putIfAbsent("kind", "table");
        out.put("columns", columns);
        out.put("primary", primary(p, name));
        out.put("foreign", foreign(p, name));
        out.put("indexes", indexes(p, name));
        return out;
    }

    private List<Object> primary(Names.Place p, String name) {
        TreeMap<Long, String> columns = new TreeMap<>();
        String key = null;
        try (ResultSet rs = meta.getPrimaryKeys(p.catalog, p.schema, name)) {
            while (rs.next()) {
                String column = rs.getString(4);
                columns.put(number(rs, 5), column);
                key = text(rs, 6);
            }
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return null;
        }
        if (columns.isEmpty()) return null;
        List<Object> out = new ArrayList<>();
        out.add(key);
        out.add(new ArrayList<>(columns.values()));
        return out;
    }

    private List<Object> foreign(Names.Place p, String name) {
        Map<String, Map<String, Object>> keys = new LinkedHashMap<>();
        try (ResultSet rs = meta.getImportedKeys(p.catalog, p.schema, name)) {
            int unnamed = 0;
            while (rs.next()) {
                String catalog = rs.getString(1);
                String schema = rs.getString(2);
                String table = rs.getString(3);
                String target = rs.getString(4);
                String column = rs.getString(8);
                long position = number(rs, 9);
                long update = number(rs, 10);
                long delete = number(rs, 11);
                String key = text(rs, 12);
                if (key == null || key.isEmpty()) {
                    if (position <= 1) unnamed++;
                    key = "fk_" + unnamed;
                }
                Map<String, Object> fk = keys.computeIfAbsent(key, k -> new LinkedHashMap<>());
                fk.putIfAbsent("name", key);
                fk.putIfAbsent("schema", names.write(catalog, schema));
                fk.putIfAbsent("table", table);
                fk.putIfAbsent("update", rule(update));
                fk.putIfAbsent("delete", rule(delete));
                list(fk, "columns").add(column);
                list(fk, "targets").add(target);
            }
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return new ArrayList<>();
        }
        return new ArrayList<>(keys.values());
    }

    @SuppressWarnings("unchecked")
    private static List<Object> list(Map<String, Object> map, String key) {
        return (List<Object>) map.computeIfAbsent(key, k -> new ArrayList<Object>());
    }

    private static String rule(long rule) {
        switch ((int) rule) {
            case DatabaseMetaData.importedKeyCascade: return "CASCADE";
            case DatabaseMetaData.importedKeySetNull: return "SET NULL";
            case DatabaseMetaData.importedKeySetDefault: return "SET DEFAULT";
            case DatabaseMetaData.importedKeyRestrict: return "RESTRICT";
            default: return "NO ACTION";
        }
    }

    private List<Object> indexes(Names.Place p, String name) {
        Map<String, Map<String, Object>> out = new LinkedHashMap<>();
        // The quick, approximate answer: an exact one makes Oracle analyse the table.
        try (ResultSet rs = meta.getIndexInfo(p.catalog, p.schema, name, false, true)) {
            while (rs.next()) {
                boolean repeats = rs.getBoolean(4);
                String index = rs.getString(6);
                long type = number(rs, 7);
                String column = rs.getString(9);
                if (type == DatabaseMetaData.tableIndexStatistic || index == null) continue;
                Map<String, Object> i = out.computeIfAbsent(index, k -> new LinkedHashMap<>());
                i.putIfAbsent("name", index);
                i.putIfAbsent("unique", !repeats);
                if (column != null) list(i, "columns").add(column);
                else list(i, "columns");
            }
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return new ArrayList<>();
        }
        return new ArrayList<>(out.values());
    }

    /** Pairs of table and column, sorted by table, for the autocomplete. */
    List<Object> completion(String place) throws SQLException {
        Names.Place p = names.read(place);
        List<Object> out = new ArrayList<>();
        try (ResultSet rs = meta.getColumns(p.catalog, like(p.schema), "%", "%")) {
            while (rs.next()) {
                if (!same(p.schema, rs.getString(2))) continue;
                out.add(List.of(String.valueOf(rs.getString(3)), String.valueOf(rs.getString(4))));
            }
        }
        return out;
    }

    /** Tables of other schemas that point at this one. */
    List<Object> references(String place, String name) throws SQLException {
        Names.Place p = names.read(place);
        List<Object> out = new ArrayList<>();
        try (ResultSet rs = meta.getExportedKeys(p.catalog, p.schema, name)) {
            while (rs.next()) {
                String target = rs.getString(4);
                String where = names.write(rs.getString(5), rs.getString(6));
                String table = rs.getString(7);
                String column = rs.getString(8);
                String key = text(rs, 12);
                out.add(List.of(where, table, column, target, key == null ? "" : key));
            }
        }
        return out;
    }

    /** Escapes the wildcards of a name used as a pattern. */
    private String like(String name) throws SQLException {
        if (name == null || (name.indexOf('_') < 0 && name.indexOf('%') < 0)) return name;
        String escape;
        try {
            escape = meta.getSearchStringEscape();
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return name;
        }
        // Without an escape `_` still matches itself; the exact name is
        // checked on what comes back.
        if (escape == null || escape.isEmpty()) return name;
        return name.replace(escape, escape + escape).replace("_", escape + "_").replace("%", escape + "%");
    }

    private static boolean same(String wanted, String found) {
        return wanted == null || found == null || wanted.equals(found);
    }

    private static String text(ResultSet rs, int i) {
        try {
            return rs.getString(i);
        } catch (SQLException | RuntimeException e) {
            return null;
        }
    }

    private static String named(ResultSet rs, String column) {
        try {
            return rs.getString(column);
        } catch (SQLException | RuntimeException e) {
            return null;
        }
    }

    private static long number(ResultSet rs, int i) {
        Long n = maybe(rs, i);
        return n == null ? 0 : n;
    }

    private static Long maybe(ResultSet rs, int i) {
        try {
            long n = rs.getLong(i);
            return rs.wasNull() ? null : n;
        } catch (SQLException | RuntimeException e) {
            return null;
        }
    }

    /** Writes a column's type with its length, the way it was declared. */
    static final class Types {
        private Types() {}

        static String write(int type, String name, long size, Long digits) {
            if (name == null || name.isEmpty()) return "";
            // Db2 and Derby leave a gap for it: CHAR () FOR BIT DATA.
            if (name.contains("()")) return size > 0 ? name.replace("()", "(" + size + ")") : name.replace(" ()", "");
            if (name.indexOf('(') >= 0) return name;
            switch (type) {
                case java.sql.Types.CHAR: case java.sql.Types.VARCHAR: case java.sql.Types.NCHAR: case java.sql.Types.NVARCHAR:
                case java.sql.Types.BINARY: case java.sql.Types.VARBINARY: {
                    if (size <= 0) return name;
                    String base = name.toLowerCase(Locale.ROOT);
                    if (!base.contains("char") && !base.contains("binary") && !base.equals("raw")) return name;
                    // "no limit", said by each driver in its own way.
                    if (size >= 1_000_000_000L) return base.startsWith("n") || base.startsWith("var") && size == Integer.MAX_VALUE ? name + "(max)" : name;
                    return name + "(" + size + ")";
                }
                case java.sql.Types.NUMERIC: case java.sql.Types.DECIMAL: {
                    String base = name.toLowerCase(Locale.ROOT);
                    if (!base.startsWith("num") && !base.startsWith("dec")) return name;
                    if (size <= 0 || name.indexOf(' ') >= 0) return name;
                    // Oracle's NUMBER without a precision.
                    if (digits != null && digits < 0) return name;
                    return digits != null && digits > 0 ? name + "(" + size + "," + digits + ")" : name + "(" + size + ")";
                }
                default: return name;
            }
        }
    }
}
