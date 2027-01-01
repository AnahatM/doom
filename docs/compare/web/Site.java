import java.lang.foreign.*;
import java.lang.invoke.MethodHandle;
import static java.lang.foreign.ValueLayout.*;
import com.sun.net.httpserver.HttpServer;
class Site {
    static final Linker L = Linker.nativeLinker();
    static final SymbolLookup LIB = SymbolLookup.libraryLookup(java.nio.file.Path.of(System.getProperty("sqlite")), Arena.global());
    static MethodHandle f(String name, MemoryLayout r, MemoryLayout... p) { return L.downcallHandle(LIB.find(name).orElseThrow(), FunctionDescriptor.of(r, p)); }
    static final MethodHandle OPEN = f("sqlite3_open", JAVA_INT, ADDRESS, ADDRESS), EXEC = f("sqlite3_exec", JAVA_INT, ADDRESS, ADDRESS, ADDRESS, ADDRESS, ADDRESS),
        PREPARE = f("sqlite3_prepare_v2", JAVA_INT, ADDRESS, ADDRESS, JAVA_INT, ADDRESS, ADDRESS), TEXT = f("sqlite3_bind_text", JAVA_INT, ADDRESS, JAVA_INT, ADDRESS, JAVA_INT, ADDRESS),
        INT = f("sqlite3_bind_int64", JAVA_INT, ADDRESS, JAVA_INT, JAVA_LONG), STEP = f("sqlite3_step", JAVA_INT, ADDRESS), RESET = f("sqlite3_reset", JAVA_INT, ADDRESS), COLUMN = f("sqlite3_column_int64", JAVA_LONG, ADDRESS, JAVA_INT);
    static final MemorySegment COPY = MemorySegment.ofAddress(-1), NONE = MemorySegment.NULL;
    static void ok(int r, int want) { if (r != want) throw new IllegalStateException("sqlite " + r); }
    static MemorySegment prepare(Arena a, MemorySegment db, String sql) throws Throwable {
        var p = a.allocate(ADDRESS); ok((int) PREPARE.invokeExact(db, a.allocateFrom(sql), -1, p, NONE), 0); return p.get(ADDRESS, 0);
    }
    static final MethodHandle CTEXT = f("sqlite3_column_text", ADDRESS, ADDRESS, JAVA_INT);
    static String column(MemorySegment row, int i) throws Throwable { return ((MemorySegment) CTEXT.invokeExact(row, i)).reinterpret(Long.MAX_VALUE).getString(0); }
    static String escape(String s) {
        var r = new StringBuilder();
        for (char c : s.toCharArray()) switch (c) {
            case '<' -> r.append("&lt;");
            case '>' -> r.append("&gt;");
            case '&' -> r.append("&amp;");
            case '"' -> r.append("&quot;");
            case '\'' -> r.append("&#x27;");
            default -> r.append(c);
        }
        return r.toString();
    }
    static MemorySegment open(Arena a, String file) throws Throwable {
        var p = a.allocate(ADDRESS); ok((int) OPEN.invokeExact(a.allocateFrom(file), p), 0); var db = p.get(ADDRESS, 0);
        ok((int) EXEC.invokeExact(db, a.allocateFrom("PRAGMA journal_mode = WAL"), NONE, NONE, NONE), 0);
        return db;
    }
    public static void main(String[] args) throws Throwable {
        var a = Arena.global(); var db = open(a, args[0]);
        ok((int) EXEC.invokeExact(db, a.allocateFrom("BEGIN; CREATE TABLE people (id TEXT PRIMARY KEY, name TEXT, city TEXT); CREATE INDEX by_city ON people (city)"), NONE, NONE, NONE), 0);
        var in = prepare(a, db, "INSERT INTO people VALUES (?, ?, ?)");
        for (int n = 0; n < 1000; n++) try (var b = Arena.ofConfined()) {
            ok((int) TEXT.invokeExact(in, 1, b.allocateFrom(java.util.UUID.randomUUID().toString()), -1, COPY), 0); ok((int) TEXT.invokeExact(in, 2, b.allocateFrom("Person " + n + " <b>"), -1, COPY), 0); ok((int) TEXT.invokeExact(in, 3, b.allocateFrom("city" + n % 50), -1, COPY), 0);
            ok((int) STEP.invokeExact(in), 101); int r = (int) RESET.invokeExact(in);
        }
        ok((int) EXEC.invokeExact(db, a.allocateFrom("COMMIT"), NONE, NONE, NONE), 0);
        // One connection for each thread, with its statement kept ready.
        int threads = Math.min(8, Runtime.getRuntime().availableProcessors());
        var ready = new java.util.concurrent.ArrayBlockingQueue<MemorySegment>(threads);
        for (int n = 0; n < threads; n++) ready.add(prepare(a, open(a, args[0]), "SELECT id, name, city FROM people WHERE city = ? LIMIT 20"));
        var server = HttpServer.create(new java.net.InetSocketAddress("127.0.0.1", 18083), 0);
        server.setExecutor(java.util.concurrent.Executors.newFixedThreadPool(threads));
        server.createContext("/hello", x -> answer(x, "<p>hello</p>"));
        server.createContext("/people/", x -> {
            String city = x.getRequestURI().getPath().substring(8);
            var page = new StringBuilder("<h1>").append(escape(city)).append("</h1><ul>");
            var find = ready.remove();
            try (var b = Arena.ofConfined()) {
                ok((int) TEXT.invokeExact(find, 1, b.allocateFrom(city), -1, COPY), 0);
                while ((int) STEP.invokeExact(find) == 100) page.append("<li><a href=\"/person/").append(escape(column(find, 0))).append("\">").append(escape(column(find, 1))).append("</a> ").append(escape(column(find, 2))).append("</li>");
                int r = (int) RESET.invokeExact(find);
            } catch (Throwable t) { throw new java.io.IOException(t); } finally { ready.add(find); }
            answer(x, page.append("</ul>").toString());
        });
        server.start();
    }
    static void answer(com.sun.net.httpserver.HttpExchange x, String page) throws java.io.IOException {
        byte[] body = page.getBytes(java.nio.charset.StandardCharsets.UTF_8); x.getResponseHeaders().set("Content-Type", "text/html; charset=utf-8");
        x.sendResponseHeaders(200, body.length); try (var o = x.getResponseBody()) { o.write(body); }
    }
}
