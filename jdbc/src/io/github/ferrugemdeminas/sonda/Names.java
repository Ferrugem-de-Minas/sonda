package io.github.ferrugemdeminas.sonda;

import java.sql.Connection;
import java.sql.DatabaseMetaData;
import java.sql.ResultSet;
import java.sql.SQLException;
import java.util.ArrayList;
import java.util.List;

/**
 * Sonda's tree has one level above the tables, and JDBC has two (catalog and
 * schema). A place is written as {@code schema}, or as {@code catalog.schema}
 * when the catalog is not the one in use. Parts with a dot or a quote are
 * quoted, so the text always reads back as the same place.
 */
final class Names {
    /** Null means "any" in the calls to {@link DatabaseMetaData}. */
    static final class Place {
        final String catalog;
        final String schema;

        Place(String catalog, String schema) {
            this.catalog = catalog;
            this.schema = schema;
        }
    }

    /** The database has schemas; otherwise the tree shows its catalogs. */
    final boolean schemas;
    /** Names can carry the catalog as well as the schema. */
    final boolean both;
    /** The catalog in use, left out of the names. */
    final String current;

    Names(Connection c) throws SQLException {
        DatabaseMetaData meta = c.getMetaData();
        boolean hasSchemas = ask(meta::supportsSchemasInDataManipulation) || ask(meta::supportsSchemasInTableDefinitions);
        boolean hasCatalogs = ask(meta::supportsCatalogsInDataManipulation) || ask(meta::supportsCatalogsInTableDefinitions);
        if (!hasSchemas && !hasCatalogs) hasSchemas = any(meta, true);
        schemas = hasSchemas;
        both = hasSchemas && hasCatalogs;
        String now = null;
        try {
            now = c.getCatalog();
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            // Not every driver knows it.
        }
        current = now == null || now.isEmpty() ? null : now;
    }

    interface Question {
        boolean ask() throws SQLException;
    }

    static boolean ask(Question q) {
        try {
            return q.ask();
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return false;
        }
    }

    private static boolean any(DatabaseMetaData meta, boolean schemas) {
        try (ResultSet rs = schemas ? meta.getSchemas() : meta.getCatalogs()) {
            return rs.next();
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return false;
        }
    }

    String write(String catalog, String schema) {
        if (!schemas) return part(catalog == null ? "" : catalog);
        if (!both || catalog == null || catalog.isEmpty() || catalog.equals(current)) return part(schema == null ? "" : schema);
        return part(catalog) + "." + part(schema == null ? "" : schema);
    }

    Place read(String text) {
        List<String> parts = split(text);
        if (!schemas) return new Place(parts.get(0).isEmpty() ? null : parts.get(0), null);
        if (parts.size() > 1) return new Place(parts.get(0), parts.get(1));
        String schema = parts.get(0);
        return new Place(both ? current : null, schema.isEmpty() ? null : schema);
    }

    private static String part(String s) {
        return s.indexOf('.') < 0 && s.indexOf('"') < 0 ? s : '"' + s.replace("\"", "\"\"") + '"';
    }

    static List<String> split(String text) {
        List<String> out = new ArrayList<>();
        StringBuilder part = new StringBuilder();
        boolean quoted = false;
        for (int i = 0; i < text.length(); i++) {
            char c = text.charAt(i);
            if (c == '"') {
                if (quoted && i + 1 < text.length() && text.charAt(i + 1) == '"') {
                    part.append('"');
                    i++;
                } else {
                    quoted = !quoted;
                }
            } else if (c == '.' && !quoted) {
                out.add(part.toString());
                part.setLength(0);
            } else {
                part.append(c);
            }
        }
        out.add(part.toString());
        return out;
    }
}
