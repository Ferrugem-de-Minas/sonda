package io.github.ferrugemdeminas.sonda;

import java.sql.Connection;
import java.sql.ResultSet;
import java.sql.ResultSetMetaData;
import java.sql.SQLException;
import java.sql.Statement;
import java.util.ArrayList;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.concurrent.ExecutorService;
import java.util.concurrent.Executors;

/** One JDBC connection, whose commands run one after the other. */
final class Session {
    private static final int FETCH = 1000;
    /** After spaces and comments; nothing else can be told apart so cheaply. */
    private static final java.util.regex.Pattern SELECT = java.util.regex.Pattern.compile(
            "(?:\\s|--[^\\n]*(?:\\n|$)|/\\*(?s:.*?)\\*/|\\()*(?:select|with|values)\\b", java.util.regex.Pattern.CASE_INSENSITIVE);

    private static final java.util.regex.Pattern CHANGES = java.util.regex.Pattern.compile(
            "\\b(?:insert|update|delete|merge|into)\\b", java.util.regex.Pattern.CASE_INSENSITIVE);

    final Connection connection;
    final ExecutorService queue;
    final Names names;
    private volatile Statement running;
    private ResultSet rows;
    private ResultSetMetaData shape;
    private long left;
    /** The statement may give more than one result. */
    private boolean several;
    /** The server keeps what PL/SQL prints until it is asked for. */
    private final boolean prints;
    /** The limit of rows is a SET ROWCOUNT, which reaches changes too. */
    private final boolean counts;

    /** PostgreSQL's own text for each value, as Sonda gets without the driver. */
    private final boolean postgres;

    Session(Connection connection) throws SQLException {
        this.connection = connection;
        this.names = new Names(connection);
        this.prints = connection.getClass().getName().startsWith("oracle.") && Names.ask(() -> {
            try (Statement st = connection.createStatement()) {
                st.execute("BEGIN DBMS_OUTPUT.ENABLE(NULL); END;");
            }
            return true;
        });
        this.counts = connection.getClass().getName().matches("(?i).*(sqlserver|jtds|sybase).*");
        this.postgres = connection.getClass().getName().startsWith("org.postgresql.");
        this.queue = Executors.newSingleThreadExecutor(r -> {
            Thread t = new Thread(r, "session");
            t.setDaemon(true);
            return t;
        });
    }

    /**
     * Runs a statement. Skips {@code skip} rows, then gives up to
     * {@code batch} of them; {@link #next} gives the others. A negative
     * {@code limit} means all rows.
     */
    Map<String, Object> run(String sql, long skip, long limit, int batch) throws SQLException {
        finish();
        Statement st = connection.createStatement();
        running = st;
        try {
            // The text goes as it was written: `{`, `?` and `:new` mean
            // nothing to a plain statement.
            Names.ask(() -> { st.setEscapeProcessing(false); return true; });
            // One more row than asked tells whether there are others.
            long most = limit < 0 ? 0 : skip + limit + 1;
            if (most > 0 && most < Integer.MAX_VALUE && canLimit(sql)) {
                int rows = (int) most;
                Names.ask(() -> { st.setMaxRows(rows); return true; });
            }
            int fetch = (int) Math.min(most > 0 ? most : FETCH, FETCH);
            Names.ask(() -> { st.setFetchSize(fetch); return true; });

            several = !SELECT.matcher(sql).lookingAt();
            Map<String, Object> out = result(st, st.execute(sql), limit, batch, skip);
            return out;
        } catch (SQLException | RuntimeException | Error e) {
            finish();
            close(st);
            throw e;
        }
    }

    /**
     * Whether the server may be told to stop at some row. SQL Server applies
     * that number to the rows an INSERT, an UPDATE or a DELETE touches too,
     * so changes would silently stop halfway; there the reading just ends.
     */
    private boolean canLimit(String sql) {
        return !counts && SELECT.matcher(sql).lookingAt() && !CHANGES.matcher(sql).find();
    }

    /** Moves to the next result of a statement that gives several. */
    Map<String, Object> result(long limit, int batch) throws SQLException {
        Statement st = running;
        if (st == null) return new LinkedHashMap<>();
        rows = null;
        try {
            return result(st, st.getMoreResults(), limit, batch, 0);
        } catch (SQLException e) {
            finish();
            // A driver without this says so with an error.
            if (e.getSQLState() == null || e.getSQLState().startsWith("0A") || e.getSQLState().startsWith("IM")) return new LinkedHashMap<>();
            throw e;
        } catch (RuntimeException | Error e) {
            finish();
            throw e;
        }
    }

    private Map<String, Object> result(Statement st, boolean isRows, long limit, int batch, long skip) throws SQLException {
        long changed = -1;
        // A batch may count changes before it gives rows.
        while (!isRows) {
            long n = st.getUpdateCount();
            if (n < 0) break;
            changed = Math.max(changed, 0) + n;
            try {
                isRows = st.getMoreResults();
            } catch (SQLException e) {
                // A driver that has no more results may say so with an error;
                // a server error in the middle of a batch is a real one.
                if (e.getSQLState() == null || e.getSQLState().startsWith("0A") || e.getSQLState().startsWith("IM")) break;
                throw e;
            }
        }
        Map<String, Object> out = new LinkedHashMap<>();
        out.put("messages", messages(st));
        if (!isRows) {
            out.put("affected", changed < 0 ? null : changed);
            running = null;
            close(st);
            return out;
        }
        rows = st.getResultSet();
        shape = rows.getMetaData();
        left = limit < 0 ? Long.MAX_VALUE : limit;
        out.put("columns", postgres ? Cells.postgresColumns(shape) : Cells.columns(shape));
        boolean some = true;
        for (long i = 0; i < skip && some; i++) some = rows.next();
        if (!some) left = 0;
        page(out, batch, some);
        return out;
    }

    Map<String, Object> next(int batch) throws SQLException {
        Map<String, Object> out = new LinkedHashMap<>();
        try {
            page(out, batch, rows != null);
        } catch (SQLException | RuntimeException | Error e) {
            finish();
            throw e;
        }
        return out;
    }

    private void page(Map<String, Object> out, int batch, boolean some) throws SQLException {
        List<Object> page = new ArrayList<>();
        int width = some ? shape.getColumnCount() : 0;
        boolean truncated = false;
        while (some && page.size() < batch) {
            if (!rows.next()) {
                some = false;
            } else if (left == 0) {
                truncated = true;
                some = false;
            } else {
                List<Object> row = new ArrayList<>(width);
                for (int i = 1; i <= width; i++) row.add(postgres ? Cells.postgres(rows, shape, i) : Cells.cell(rows, shape, i));
                page.add(row);
                left--;
            }
        }
        out.put("rows", page);
        out.put("truncated", truncated);
        out.put("more", some);
        // The statement stays open while it may have other results.
        out.put("again", !some && several);
        if (!some && !several) finish();
    }

    /** What the server printed (PRINT, warnings), at most a few lines. */
    private List<Object> messages(Statement st) {
        List<Object> out = new ArrayList<>();
        try {
            for (java.sql.SQLWarning w = st.getWarnings(); w != null && out.size() < 100; w = w.getNextWarning()) {
                if (w.getMessage() != null) out.add(w.getMessage());
            }
            st.clearWarnings();
            if (several && prints) printed(out);
        } catch (SQLException | RuntimeException | AbstractMethodError e) {
            // Only extra information.
        }
        return out;
    }

    /** What PL/SQL wrote with DBMS_OUTPUT. */
    private void printed(List<Object> out) throws SQLException {
        try (java.sql.CallableStatement read = connection.prepareCall(
                "DECLARE l VARCHAR2(32767); s INTEGER; c CLOB; BEGIN LOOP DBMS_OUTPUT.GET_LINE(l, s); EXIT WHEN s <> 0;"
                        + " c := c || l || CHR(10); END LOOP; ? := c; END;")) {
            read.registerOutParameter(1, java.sql.Types.CLOB);
            read.execute();
            java.sql.Clob text = read.getClob(1);
            if (text == null) return;
            String all = text.getSubString(1, (int) Math.min(text.length(), 1 << 20));
            for (String line : all.split("\n")) out.add(line);
        }
    }

    /** Ends the statement whose rows are being read. */
    void finish() {
        Statement st = running;
        running = null;
        rows = null;
        shape = null;
        if (st != null) close(st);
    }

    private void close(Statement st) {
        if (running == st) running = null;
        try {
            st.close();
        } catch (SQLException | RuntimeException e) {
            // Nothing else to do with it.
        }
    }

    /** Called from another thread. */
    void cancel() throws SQLException {
        Statement st = running;
        if (st != null) st.cancel();
    }

    void transaction(String op) throws SQLException {
        finish();
        if (op.equals("begin")) {
            connection.setAutoCommit(false);
            return;
        }
        if (connection.getAutoCommit()) return;
        try {
            if (op.equals("commit")) connection.commit();
            else connection.rollback();
        } finally {
            // Ends the transaction even when the commit failed, so what comes
            // next doesn't run inside it unnoticed.
            if (op.equals("rollback")) Names.ask(() -> { connection.setAutoCommit(true); return true; });
        }
        connection.setAutoCommit(true);
    }

    void use(String place) throws SQLException {
        Names.Place p = names.read(place);
        if (p.catalog != null && !p.catalog.equals(connection.getCatalog())) connection.setCatalog(p.catalog);
        if (p.schema != null) connection.setSchema(p.schema);
    }

    void end() {
        queue.shutdownNow();
        try {
            Statement st = running;
            if (st != null) st.cancel();
        } catch (SQLException | RuntimeException e) {
            // Closing below is what matters.
        }
        try {
            if (!connection.getAutoCommit()) connection.rollback();
        } catch (SQLException | RuntimeException e) {
            // The same.
        }
        try {
            connection.close();
        } catch (SQLException | RuntimeException e) {
            // The same.
        }
    }
}
