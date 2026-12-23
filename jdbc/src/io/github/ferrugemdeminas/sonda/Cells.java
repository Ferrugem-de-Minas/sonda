package io.github.ferrugemdeminas.sonda;

import java.math.BigDecimal;
import java.math.BigInteger;
import java.sql.Blob;
import java.sql.Clob;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.sql.SQLException;
import java.sql.SQLXML;
import java.sql.Struct;
import java.sql.Types;
import java.util.ArrayList;
import java.util.Collection;
import java.util.List;
import java.util.Map;

/** Turns what a driver returns into what Sonda's grid shows. */
final class Cells {
    /** Integers beyond this lose digits in the window, so they travel as text. */
    private static final long EXACT = 1L << 53;

    private static final java.util.regex.Pattern ZONED =
            java.util.regex.Pattern.compile("(.*:\\d\\d)(\\.\\d+)? ([+-])(\\d{1,2})(:\\d\\d)");

    private Cells() {}

    /** Name, type name and kind of each column. */
    static List<Object> columns(ResultSetMetaData meta) throws SQLException {
        List<Object> out = new ArrayList<>();
        for (int i = 1; i <= meta.getColumnCount(); i++) {
            String name = meta.getColumnLabel(i);
            if (name == null || name.isEmpty()) name = meta.getColumnName(i);
            String type = typeName(meta, i);
            out.add(List.of(name == null ? "" : name, type, kind(meta.getColumnType(i), type)));
        }
        return out;
    }

    private static String typeName(ResultSetMetaData meta, int i) {
        try {
            String name = meta.getColumnTypeName(i);
            return name == null ? "" : name;
        } catch (SQLException | RuntimeException e) {
            return "";
        }
    }

    /** The kinds of {@code ValueKind}, in lower case. */
    static String kind(int type, String name) {
        String upper = name.toUpperCase(java.util.Locale.ROOT);
        if (upper.startsWith("JSON") || upper.equals("VARIANT") || upper.equals("OBJECT") || upper.equals("SUPER")) return "json";
        switch (type) {
            case Types.TINYINT: case Types.SMALLINT: case Types.INTEGER: case Types.BIGINT:
            case Types.REAL: case Types.FLOAT: case Types.DOUBLE: case Types.NUMERIC: case Types.DECIMAL:
                return "number";
            case Types.BOOLEAN: return "bool";
            case Types.BIT: return "bool";
            case Types.DATE: case Types.TIME: case Types.TIMESTAMP:
            case Types.TIME_WITH_TIMEZONE: case Types.TIMESTAMP_WITH_TIMEZONE:
                return "date";
            case Types.BINARY: case Types.VARBINARY: case Types.LONGVARBINARY: case Types.BLOB:
                return "binary";
            case Types.ARRAY: return "array";
            case Types.STRUCT: return "json";
            default:
                // Oracle's TIMESTAMP WITH TIME ZONE and SQL Server's
                // datetimeoffset have numbers of their own.
                if (upper.startsWith("TIMESTAMP") || upper.startsWith("DATETIME")) return "date";
                if (upper.equals("BINARY_FLOAT") || upper.equals("BINARY_DOUBLE") || upper.equals("HUGEINT")
                        || upper.equals("DECFLOAT")) return "number";
                return "text";
        }
    }

    /** The columns with the names that PostgreSQL's types have in Sonda. */
    static List<Object> postgresColumns(ResultSetMetaData meta) throws SQLException {
        List<Object> out = new ArrayList<>();
        for (int i = 1; i <= meta.getColumnCount(); i++) {
            String type = typeName(meta, i);
            boolean list = type.startsWith("_");
            if (list) type = type.substring(1);
            switch (type) {
                case "serial": type = "int4"; break;
                case "bigserial": type = "int8"; break;
                case "smallserial": type = "int2"; break;
                case "bpchar": type = "char"; break;
                default:
            }
            String shown = type.toUpperCase(java.util.Locale.ROOT) + (list ? "[]" : "");
            out.add(List.of(meta.getColumnLabel(i), shown, list ? "array" : type.equals("interval") ? "date" : type.endsWith("bit") ? "binary" : kind(meta.getColumnType(i), type)));
        }
        return out;
    }

    /** The server's own text, except for what the grid shows as a number. */
    static Object postgres(ResultSet rs, ResultSetMetaData meta, int i) throws SQLException {
        switch (meta.getColumnType(i)) {
            case Types.SMALLINT: case Types.INTEGER: case Types.BIGINT: case Types.REAL: case Types.DOUBLE:
                if (!typeName(meta, i).equals("money")) return plain(rs.getObject(i), true);
                break;
            case Types.BIT: case Types.BOOLEAN:
                if (typeName(meta, i).equals("bool")) return plain(rs.getObject(i), true);
                break;
            default:
        }
        return rs.getString(i);
    }

    static Object cell(ResultSet rs, ResultSetMetaData meta, int i) throws SQLException {
        int type = meta.getColumnType(i);
        switch (type) {
            case Types.DATE: case Types.TIME: case Types.TIMESTAMP:
            case Types.TIME_WITH_TIMEZONE: case Types.TIMESTAMP_WITH_TIMEZONE:
                // The driver's own text: java.sql.Timestamp would move the
                // value to this computer's time zone.
                return time(rs.getString(i));
            case Types.CHAR: case Types.VARCHAR: case Types.LONGVARCHAR:
            case Types.NCHAR: case Types.NVARCHAR: case Types.LONGNVARCHAR:
                return rs.getString(i);
            case Types.BINARY: case Types.VARBINARY: case Types.LONGVARBINARY:
                return hex(rs.getBytes(i));
            default:
        }
        Object v = rs.getObject(i);
        if (v == null) return null;
        String name = typeName(meta, i).toUpperCase(java.util.Locale.ROOT);
        if (name.startsWith("TIMESTAMP") || name.startsWith("DATETIME") || name.startsWith("INTERVAL")) return time(rs.getString(i));
        return plain(v, true);
    }

    /** Drops the ".0" that JDBC adds to whole seconds. */
    static String time(String s) {
        if (s == null || s.indexOf(':') < 0) return s;
        if (s.endsWith(".0")) return s.substring(0, s.length() - 2);
        // Oracle writes "03:04:05.0 -3:00".
        java.util.regex.Matcher m = ZONED.matcher(s);
        if (!m.matches()) return s;
        String fraction = m.group(2) == null || m.group(2).equals(".0") ? "" : m.group(2);
        return m.group(1) + fraction + " " + m.group(3) + (m.group(4).length() == 1 ? "0" : "") + m.group(4) + m.group(5);
    }

    private static Object plain(Object v, boolean top) throws SQLException {
        if (v == null || v instanceof Boolean) return v;
        if (v instanceof Integer || v instanceof Short) return ((Number) v).longValue();
        if (v instanceof Byte) return (long) (Byte) v;
        if (v instanceof Long) return integer(BigInteger.valueOf((Long) v));
        if (v instanceof BigInteger) return integer((BigInteger) v);
        if (v instanceof BigDecimal) {
            BigDecimal d = (BigDecimal) v;
            if (d.signum() == 0 && d.scale() <= 0) return 0L;
            if (d.scale() <= 0 && d.precision() - d.scale() < 40) return integer(d.toBigInteger());
            return d.precision() - d.scale() > 200 || d.scale() > 200 ? d.toString() : d.toPlainString();
        }
        if (v instanceof Float || v instanceof Double) {
            // Float goes through its text, so 0.1f stays 0.1.
            double d = v instanceof Float ? Double.parseDouble(v.toString()) : (Double) v;
            if (Double.isNaN(d) || Double.isInfinite(d)) return v.toString();
            return d == Math.rint(d) && Math.abs(d) < EXACT ? (Object) (long) d : (Object) d;
        }
        if (v instanceof byte[]) return hex((byte[]) v);
        if (v instanceof Blob) {
            Blob b = (Blob) v;
            return hex(b.getBytes(1, (int) Math.min(b.length(), Integer.MAX_VALUE - 16)));
        }
        if (v instanceof Clob) {
            Clob c = (Clob) v;
            return c.getSubString(1, (int) Math.min(c.length(), Integer.MAX_VALUE - 16));
        }
        if (v instanceof SQLXML) return ((SQLXML) v).getString();
        if (v instanceof java.sql.Timestamp || v instanceof java.sql.Time) return time(v.toString());
        if (v instanceof java.sql.Array || v instanceof Struct || v instanceof Collection || v instanceof Map || v.getClass().isArray()) {
            StringBuilder out = new StringBuilder();
            json(out, v);
            return out.toString();
        }
        if (v instanceof ResultSet) return top ? table((ResultSet) v) : v.toString();
        return v.toString();
    }

    private static Object integer(BigInteger v) {
        return v.bitLength() < 63 && Math.abs(v.longValue()) <= EXACT ? (Object) v.longValue() : v.toString();
    }

    /** A cursor returned as a value (Oracle), as a JSON list of rows. */
    private static String table(ResultSet rs) throws SQLException {
        ResultSetMetaData meta = rs.getMetaData();
        StringBuilder out = new StringBuilder("[");
        for (int n = 0; n < 1000 && rs.next(); n++) {
            out.append(n > 0 ? ",{" : "{");
            for (int i = 1; i <= meta.getColumnCount(); i++) {
                if (i > 1) out.append(',');
                quote(out, meta.getColumnLabel(i));
                out.append(':');
                json(out, cell(rs, meta, i));
            }
            out.append('}');
        }
        rs.close();
        return out.append(']').toString();
    }

    private static void json(StringBuilder out, Object v) throws SQLException {
        if (v instanceof java.sql.Array) v = ((java.sql.Array) v).getArray();
        if (v instanceof Struct) v = ((Struct) v).getAttributes();
        if (v == null) {
            out.append("null");
        } else if (v instanceof Map) {
            out.append('{');
            boolean first = true;
            for (Map.Entry<?, ?> e : ((Map<?, ?>) v).entrySet()) {
                if (!first) out.append(',');
                first = false;
                quote(out, String.valueOf(e.getKey()));
                out.append(':');
                json(out, e.getValue());
            }
            out.append('}');
        } else if (v instanceof Collection) {
            json(out, ((Collection<?>) v).toArray());
        } else if (v.getClass().isArray() && !(v instanceof byte[])) {
            out.append('[');
            for (int i = 0; i < java.lang.reflect.Array.getLength(v); i++) {
                if (i > 0) out.append(',');
                json(out, java.lang.reflect.Array.get(v, i));
            }
            out.append(']');
        } else {
            Object p = v instanceof String ? v : plain(v, false);
            if (p instanceof Number || p instanceof Boolean || v instanceof BigDecimal || v instanceof Long) out.append(p);
            else quote(out, String.valueOf(p));
        }
    }

    private static void quote(StringBuilder out, String s) {
        out.append('"');
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c == '"' || c == '\\') out.append('\\').append(c);
            else if (c == '\n') out.append("\\n");
            else if (c < ' ') out.append(String.format("\\u%04x", (int) c));
            else out.append(c);
        }
        out.append('"');
    }

    private static final char[] DIGITS = "0123456789ABCDEF".toCharArray();

    private static String hex(byte[] bytes) {
        if (bytes == null) return null;
        StringBuilder out = new StringBuilder(bytes.length * 2 + 3).append("X'");
        for (byte b : bytes) out.append(DIGITS[(b >> 4) & 15]).append(DIGITS[b & 15]);
        return out.append('\'').toString();
    }
}
