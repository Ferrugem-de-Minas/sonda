package io.github.ferrugemdeminas.sonda;

import java.io.ByteArrayOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.EOFException;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;

/**
 * The messages exchanged with Sonda: a length, then one value. A value is a
 * tag followed by its content; the other side is
 * {@code infrastructure/db/jdbc/codec.rs}.
 */
final class Codec {
    private static final int NULL = 0, TRUE = 1, FALSE = 2, LONG = 3, DOUBLE = 4, STRING = 5, LIST = 6, MAP = 7;

    private Codec() {}

    /** The next message, or null when Sonda closed the pipe. */
    static Object read(DataInputStream in) throws IOException {
        int length;
        try {
            length = in.readInt();
        } catch (EOFException e) {
            return null;
        }
        byte[] body = new byte[length];
        in.readFully(body);
        return value(new DataInputStream(new java.io.ByteArrayInputStream(body)));
    }

    static byte[] encode(Object message) throws IOException {
        ByteArrayOutputStream bytes = new ByteArrayOutputStream(4096);
        write(new DataOutputStream(bytes), message);
        return bytes.toByteArray();
    }

    private static Object value(DataInputStream in) throws IOException {
        int tag = in.readUnsignedByte();
        switch (tag) {
            case NULL: return null;
            case TRUE: return Boolean.TRUE;
            case FALSE: return Boolean.FALSE;
            case LONG: return in.readLong();
            case DOUBLE: return in.readDouble();
            case STRING: return text(in);
            case LIST: {
                int n = in.readInt();
                List<Object> list = new ArrayList<>(Math.min(n, 1 << 16));
                for (int i = 0; i < n; i++) list.add(value(in));
                return list;
            }
            case MAP: {
                int n = in.readInt();
                Map<String, Object> map = new LinkedHashMap<>();
                for (int i = 0; i < n; i++) {
                    String key = text(in);
                    map.put(key, value(in));
                }
                return map;
            }
            default: throw new IOException("unknown tag " + tag);
        }
    }

    private static String text(DataInputStream in) throws IOException {
        byte[] bytes = new byte[in.readInt()];
        in.readFully(bytes);
        return new String(bytes, StandardCharsets.UTF_8);
    }

    private static void write(DataOutputStream out, Object v) throws IOException {
        if (v == null) {
            out.writeByte(NULL);
        } else if (v instanceof Boolean) {
            out.writeByte((Boolean) v ? TRUE : FALSE);
        } else if (v instanceof Integer || v instanceof Long || v instanceof Short) {
            out.writeByte(LONG);
            out.writeLong(((Number) v).longValue());
        } else if (v instanceof Double) {
            out.writeByte(DOUBLE);
            out.writeDouble((Double) v);
        } else if (v instanceof List) {
            List<?> list = (List<?>) v;
            out.writeByte(LIST);
            out.writeInt(list.size());
            for (Object item : list) write(out, item);
        } else if (v instanceof Map) {
            Map<?, ?> map = (Map<?, ?>) v;
            out.writeByte(MAP);
            out.writeInt(map.size());
            for (Map.Entry<?, ?> e : map.entrySet()) {
                text(out, String.valueOf(e.getKey()));
                write(out, e.getValue());
            }
        } else {
            out.writeByte(STRING);
            text(out, v.toString());
        }
    }

    private static void text(DataOutputStream out, String s) throws IOException {
        byte[] bytes = s.getBytes(StandardCharsets.UTF_8);
        out.writeInt(bytes.length);
        out.write(bytes);
    }
}
