package io.github.ferrugemdeminas.sonda;

import java.io.BufferedInputStream;
import java.io.BufferedOutputStream;
import java.io.DataInputStream;
import java.io.DataOutputStream;
import java.io.FileDescriptor;
import java.io.FileOutputStream;
import java.io.IOException;
import java.sql.Connection;
import java.sql.DatabaseMetaData;
import java.sql.Driver;
import java.sql.SQLException;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.Properties;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/**
 * Runs JDBC drivers for Sonda: requests come through the standard input and
 * replies leave through the standard output. One process serves one saved
 * connection and ends with it.
 */
public final class Bridge {
    private final Map<Long, Session> sessions = new ConcurrentHashMap<>();
    private final ExecutorService others = Executors.newCachedThreadPool(r -> {
        Thread t = new Thread(r, "bridge");
        t.setDaemon(true);
        return t;
    });
    private final DataOutputStream out;
    private Driver driver;

    private Bridge(DataOutputStream out) {
        this.out = out;
    }

    public static void main(String[] args) throws IOException {
        DataOutputStream out = new DataOutputStream(new BufferedOutputStream(new FileOutputStream(FileDescriptor.out), 1 << 16));
        // Drivers print to the standard output; there it would break the messages.
        System.setOut(System.err);
        DataInputStream in = new DataInputStream(new BufferedInputStream(System.in, 1 << 16));
        Bridge bridge = new Bridge(out);
        for (Object message; (message = Codec.read(in)) != null;) {
            @SuppressWarnings("unchecked")
            Map<String, Object> request = (Map<String, Object>) message;
            bridge.receive(request);
        }
        // Sonda closed the connection, or ended.
        Runtime.getRuntime().halt(0);
    }

    private interface Work {
        Object run() throws Exception;
    }

    private void receive(Map<String, Object> r) {
        long id = (Long) r.get("id");
        String op = (String) r.get("op");
        Long key = (Long) r.get("session");
        switch (op) {
            case "classes": answer(others, id, () -> Drivers.classes((List<?>) r.get("jars"))); return;
            case "properties": answer(others, id, () -> Drivers.properties(Drivers.load((List<?>) r.get("jars"), (String) r.get("class")), (String) r.get("url"))); return;
            case "open": answer(others, id, () -> open(key, r)); return;
            case "cancel": answer(others, id, () -> { Session s = sessions.get(key); if (s != null) s.cancel(); return null; }); return;
            case "close": answer(others, id, () -> { Session s = sessions.remove(key); if (s != null) s.end(); return null; }); return;
            default:
        }
        Session s = sessions.get(key);
        if (s == null) {
            answer(others, id, () -> { throw new SQLException("connection closed", "08003"); });
            return;
        }
        answer(s.queue, id, () -> work(s, op, r));
    }

    private static Object work(Session s, String op, Map<String, Object> r) throws SQLException {
        switch (op) {
            case "run": return s.run((String) r.get("sql"), (Long) r.get("skip"), (Long) r.get("limit"), ((Long) r.get("batch")).intValue());
            case "next": return s.next(((Long) r.get("batch")).intValue());
            case "result": return s.result((Long) r.get("limit"), ((Long) r.get("batch")).intValue());
            case "stop": s.finish(); return null;
            case "begin": case "commit": case "rollback": s.transaction(op); return null;
            case "use": s.use((String) r.get("schema")); return null;
            case "schemas": return new Tree(s.connection, s.names).schemas();
            case "objects": return new Tree(s.connection, s.names).objects((String) r.get("schema"));
            case "table": return new Tree(s.connection, s.names).table((String) r.get("schema"), (String) r.get("name"));
            case "completion": return new Tree(s.connection, s.names).completion((String) r.get("schema"));
            case "references": return new Tree(s.connection, s.names).references((String) r.get("schema"), (String) r.get("name"));
            default: throw new SQLException("unknown request " + op);
        }
    }

    private Object open(long key, Map<String, Object> r) throws Exception {
        Driver d;
        synchronized (this) {
            if (driver == null) driver = Drivers.load((List<?>) r.get("jars"), (String) r.get("class"));
            d = driver;
            if (r.get("kerberos") != null) Kerberos.use((Map<?, ?>) r.get("kerberos"));
        }
        Thread.currentThread().setContextClassLoader(d.getClass().getClassLoader());
        Properties properties = new Properties();
        for (Map.Entry<?, ?> e : ((Map<?, ?>) r.get("properties")).entrySet()) properties.put(e.getKey(), e.getValue());
        String url = (String) r.get("url");
        Connection c = d.connect(url, properties);
        if (c == null) throw new SQLException("the driver " + d.getClass().getName() + " doesn't accept this address", "08001");
        if (Boolean.TRUE.equals(r.get("readOnly"))) Names.ask(() -> { c.setReadOnly(true); return true; });
        Names.ask(() -> { if (!c.getAutoCommit()) c.setAutoCommit(true); return true; });
        Session s = new Session(c);
        sessions.put(key, s);
        DatabaseMetaData meta = c.getMetaData();
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("product", text(meta::getDatabaseProductName));
        out.put("version", text(meta::getDatabaseProductVersion));
        out.put("driver", text(meta::getDriverName));
        out.put("driverVersion", text(meta::getDriverVersion));
        out.put("user", text(meta::getUserName));
        out.put("quote", text(meta::getIdentifierQuoteString));
        out.put("catalog", text(c::getCatalog));
        out.put("schema", text(c::getSchema));
        out.put("transactions", Names.ask(meta::supportsTransactions));
        return out;
    }

    private interface Text {
        String get() throws SQLException;
    }

    private static String text(Text t) {
        try {
            return t.get();
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            return null;
        }
    }

    private void answer(ExecutorService where, long id, Work work) {
        try {
            where.execute(() -> {
                Map<String, Object> reply = new LinkedHashMap<>();
                reply.put("id", id);
                try {
                    reply.put("ok", work.run());
                } catch (Throwable e) {
                    reply.put("error", error(e));
                }
                send(reply);
            });
        } catch (java.util.concurrent.RejectedExecutionException e) {
            Map<String, Object> reply = new LinkedHashMap<>();
            reply.put("id", id);
            reply.put("error", error(new SQLException("connection closed", "08003")));
            send(reply);
        }
    }

    private void send(Map<String, Object> reply) {
        try {
            byte[] body = Codec.encode(reply);
            synchronized (out) {
                out.writeInt(body.length);
                out.write(body);
                out.flush();
            }
        } catch (IOException e) {
            Runtime.getRuntime().halt(1);
        }
    }

    private static Map<String, Object> error(Throwable e) {
        Map<String, Object> out = new LinkedHashMap<>();
        StringBuilder message = new StringBuilder(describe(e));
        // The reason is often in the cause ("connection refused"), or in the
        // next exception of a batch.
        Throwable cause = e instanceof SQLException && ((SQLException) e).getNextException() != null ? ((SQLException) e).getNextException() : e.getCause();
        for (int depth = 0; cause != null && depth < 5; cause = cause.getCause(), depth++) {
            String text = describe(cause);
            if (message.indexOf(text) < 0) message.append("\n").append(text);
        }
        out.put("message", message.toString());
        if (e instanceof SQLException) {
            out.put("state", ((SQLException) e).getSQLState());
            out.put("code", ((SQLException) e).getErrorCode());
        }
        return out;
    }

    private static String describe(Throwable e) {
        if (e instanceof UnsupportedClassVersionError) return "this driver needs a newer Java than " + System.getProperty("java.version");
        String text = e.getMessage();
        if (text == null || text.isBlank()) return e.getClass().getSimpleName();
        if (e instanceof SQLException) return text.strip();
        String type = e.getClass().getSimpleName();
        return text.contains(type) ? text.strip() : type + ": " + text.strip();
    }
}
